#!/usr/bin/env ruby
# Offline stand-in for `codex` and `claude` in NMK v2 E2E (docs/nmk-v2.md §9): scripts symlink
# this file as both names on PATH. It records everything the agent receives and acts only on the
# trigger files a test publishes (tests/e2e/fixtures/nmk_trigger.rb `publish_trigger`).
#
# Files under <prefix> = <NMK_FIXTURE_DIR>/<sha256 of GSDV_AGENT_ID>:
#   written by the fake
#     .json      launch facts: gsdv env, TMPDIR, GSDV_NMK_PROC, cwd, argv (JSON), env_names (every
#                variable name, JSON)
#     .pids      one pid per launch;  .sessions  {"thread", "resumed"} per launch
#     .inputs    JSONL {"via","text","at"}: every input the agent got. via = argv (first prompt
#                on the command line), terminal (a submitted typed line), queue (`codex queue`),
#                inbox (Claude inbox socket). An N or main dialogue that gsdv never wrote to has
#                only `terminal` rows from the user.
#     .nudges    JSONL {"via","text","at"}: the queue / inbox rows of .inputs (gsdv's nudges)
#     .stdin     raw bytes typed into the terminal
#     .hooks     JSONL {"payload","status","err"}: every hook event sent to gsdv
#     .ran       the last command result {"status","out","err","argv","thread"} (atomic);
#                a batch writes an array. .runs appends each result as one JSONL row.
#   triggers, consumed (publish whole with publish_trigger)
#     .run       COMMAND (below): one turn that runs it
#     .hook      one hook payload object or an array: sent to gsdv as is (session_id added
#                when missing), e.g. {"hook_event_name":"Stop"} as a CLI started under an older
#                gsdv still sends
#     .status    JSON array of OSC 7501 report bodies printed as they are, e.g.
#                ["state=blocked:kind=permission:app=codex"]; .status-done appears after them
#     .classic   {"payload":{…},"env":{…}}: sent through `agent-status-hook` without `--nmk`, as the
#                globally installed hook does; its result in .classic-done
#     .busy      seconds: one long turn; .busy-done appears just before it ends
#     .busy-run  COMMAND: one turn starts, waits for <prefix>.go, then runs it (in-turn command)
#     .spawn     leave two detached runners: `nohup runner &` (pid in .child) and one that also
#                called setsid (pid in .child-setsid)
#     .print     text: printed on the terminal as a line of output (no turn)
#     .storm     N: N empty turns back to back (anti-spin breaker)
#     .queue-error  error text: the next `codex queue` to this agent fails with it
#   persistent (read on each use, never consumed)
#     .on-line   COMMAND run in the turn each submitted typed line starts
#     .on-nudge  COMMAND run in the turn each nudge (queue / inbox) starts
#     .no-session  while it exists at launch, Claude does not report SessionStart
#     .no-status  while it exists at launch, the CLI knows no OSC 7501: it never reports a state
#     .hold      while it exists at launch the CLI is not ready: the terminal stays in canonical
#                mode, so gsdv holds typed input
#     .slow      seconds: at launch the CLI reads keys at once but is at its prompt only then, as one
#                that resumes a long session: until then it asks nothing, reports nothing, has no
#                bracketed paste and takes what arrives, Enter included, as text of its prompt; the
#                prompt of its command line starts its turn only then
#     .deaf      N: the next N Enters are lost, their text stays in the prompt
# Folder-wide: <folder>/reject-queue fails every `codex queue`; <folder>/fail-start-<suffix>
# (an error line) makes the agent whose id ends with -<suffix> print it and exit 1 at launch;
# <folder>/dialog-<id> (its text) holds agent <id> at launch like a trust or login dialog: it shows
# the text and registers no session until the file is gone.
#
# COMMAND, the arguments of `gsdv nmk`:
#   ["inbox"]                                  M's own turn runs `gsdv nmk inbox`
#   {"argv":["inbox"],"as":"k13"}              K k13 inside M: `gsdv nmk --as k13 inbox`, run in
#                                              k13's sub-agent context (below)
#   {"argv":["inbox"],"sub":"k13"}             k13's context without `--as` (refusal tests);
#                                              "as" with "sub": null runs `--as` from M itself
#   {"argv":["whoami"],"detached":true}        from a process whose starting command exited, so it
#                                              no longer descends from this agent
#   {"argv":["whoami"],"env":{"X":"y"}}        with extra environment
#   {"argv":["run","tasks"],"as":"k13","tool":"verify","dir":"/w"}  `gsdv verify --as k13 run tasks` in /w
#   [{...},{...}]                              a batch: all run at once (concurrent K)
# A sub-agent context is what a K inside M looks like to gsdv: Codex gives its shell the
# sub-thread's id in CODEX_THREAD_ID (a stable UUID per K name) and its state stays as it is;
# Claude lists the K as a record below its own (`id=…`) and stays working until the K is done.
# States (OSC 7501, as observed): Codex reports from its first frame, without asking: idle; working
# at a turn's start; done at its end; idle once the user presses a key. Claude first asks
# (`OSC 7501 ; ?`) and reports only after the terminal's answer, BEL-ended; its turn is over (done)
# only when nothing it started in the background runs any more.
#
# Sessions: Claude reports SessionStart (with CLAUDE_CODE_MESSAGING_SOCKET) at launch; Codex,
# like the real one, reports it at its first turn, and every Codex command carries
# CODEX_THREAD_ID. Hooks go to `$GSDV_BIN agent-status-hook --nmk`.
# Turns run one at a time in arrival order; a batch runs its commands concurrently in one turn.
require 'digest'
require 'json'
require 'open3'
require 'socket'
require 'securerandom'
require 'time'
require File.join(File.dirname(File.realpath(__FILE__)), 'nmk_why')

STDOUT.sync = true
UUID = /\A[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\z/
# Provider flags that take a value, skipped when looking for the prompt on the command line.
VALUE_FLAGS = %w[-c -C --cd -m --model --effort -p --profile --settings --add-dir --permission-mode
                 --append-system-prompt --system-prompt -s --sandbox -a --ask-for-approval
                 --session-id --resume -r --mcp-config --allowedTools --disallowedTools].freeze

# Append one JSON row to `path`. Example: append_row(prefix + '.inputs', {via: 'queue'}) -> one line.
def append_row(path, row)
  File.open(path, 'a') { |file| file.puts row.to_json }
end

# Write `path` in one rename so a polling test never reads it half-written.
# Example: publish(prefix + '.ran', '{"status":0}') -> .ran appears whole.
def publish(path, text)
  File.write(path + '.new', text)
  File.rename(path + '.new', path)
end

# Record an input the agent received and, for gsdv's nudges, the nudge.
# Example: record_input(prefix, 'inbox', '看看 inbox') -> a row in .inputs and .nudges.
def record_input(prefix, via, text)
  text = text.dup.force_encoding('UTF-8').scrub
  row = {via: via, text: text, at: Time.now.utc.iso8601(6)}
  # gsdv's own words are one line naming a file or two; the agent reads them. `shown` is that line.
  if (files = text.strip[/Read this first: (\S.*)\z/, 1])
    said = files.split(' and then ').map { |file| File.read(file, encoding: 'UTF-8') }.join("\n\n")
    row.merge!(text: text.sub(/Read this first: .*\z/m) { said }, shown: text.strip)
  end
  append_row(prefix + '.inputs', row)
  append_row(prefix + '.nudges', row) if %w[queue inbox].include?(via)
end

# The prompt given on the command line, if any: everything after `--`, else the words that are
# neither flags, flag values, `resume` nor a session UUID.
# Example: ["--no-daemon", "resume", "<uuid>", "看看 inbox"] -> "看看 inbox"; ["-c", "x=1"] -> nil.
def argv_prompt(argv)
  at = argv.index('--')
  return argv.drop(at + 1).join(' ') if at
  words = []
  skip = false
  argv.each do |arg|
    if skip
      skip = false
    elsif VALUE_FLAGS.include?(arg)
      skip = true
    elsif !arg.start_with?('-') && arg != 'resume' && !arg.match?(UUID)
      words << arg
    end
  end
  words.empty? ? nil : words.join(' ')
end

if ARGV.include?('--version')
  puts '1.0.0'
  exit
end
folder = ENV.fetch('NMK_FIXTURE_DIR')
if ARGV.first == 'queue'
  # `codex queue --thread T --message=TEXT`: gsdv's Codex nudge. Recorded here, then spooled for
  # the running agent, which takes a turn for it.
  thread = ARGV.fetch(ARGV.index('--thread') + 1)
  message = ARGV.find { |arg| arg.start_with?('--message=') }.delete_prefix('--message=')
  abort 'fixture provider rejected the queue request' if File.exist?(File.join(folder, 'reject-queue'))
  thread_file = File.join(folder, thread + '.thread')
  abort "fixture provider: unknown thread #{thread}" unless File.file?(thread_file)
  prefix = File.read(thread_file)
  queue_error = prefix + '.queue-error'
  if File.exist?(queue_error)
    error = File.read(queue_error)
    File.delete(queue_error)
    abort error
  end
  record_input(prefix, 'queue', message)
  spool = prefix + '.queued'
  Dir.mkdir(spool) unless Dir.exist?(spool)
  publish(File.join(spool, format('%020d-%s', Process.clock_gettime(Process::CLOCK_REALTIME, :nanosecond),
                                  SecureRandom.hex(4))), message)
  exit
end
# Any NMK agent has the process marker; it is how gsdv ends what the agent leaves behind.
unless ENV['GSDV_NMK_PROC']
  # Each plain Agent launch appends its argv, so a test can see resume / provider / first prompt.
  File.open(File.join(folder, 'plain.argv'), 'a') { |file| file.puts ARGV.to_json }
  puts 'Workspace terminal'
  if ENV['NMK_FIXTURE_PLAIN_TURNS'] && ENV['GSDV_SPEC_TOKEN']
    # A plain Agent terminal acting like Codex: each typed line starts a turn (working), which
    # lasts until the test drops <folder>/plain.stop (then done). <folder>/plain.json holds its
    # environment for `gsdv spec`.
    require 'io/console'
    plain = File.join(folder, 'plain')
    scope = ENV.to_h.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_SPEC_TOKEN', 'GSDV_AGENT_KIND')
    Open3.capture3(ENV.fetch('GSDV_BIN'), 'agent-status-hook',
                   stdin_data: {hook_event_name: 'SessionStart', session_id: SecureRandom.uuid}.to_json)
    print "\e]7501;state=idle:app=codex\e\\"
    publish(plain + '.json', scope.to_json)
    STDIN.raw! if STDIN.tty?
    line = ''
    loop do
      bytes = STDIN.readpartial(4096)
      File.open(plain + '.stdin', 'ab') { |file| file.write(bytes) }
      bytes.each_char do |char|
        unless char == "\r" || char == "\n"
          line += char
          next
        end
        print "\e]7501;state=working:app=codex\e\\"
        File.open(plain + '.prompts', 'a') { |file| file.puts line.to_json }
        sleep 0.05 until File.exist?(plain + '.stop')
        File.delete(plain + '.stop')
        print "\e]7501;state=done:app=codex\e\\"
        File.open(plain + '.stops', 'a') { |file| file.puts line.to_json }
        line = ''
      end
    rescue EOFError
      break
    end
  end
  STDIN.each_line {}
  exit
end

scope = ENV.to_h.slice('GSDV_HOOK_ENDPOINT', 'GSDV_AGENT_ID', 'GSDV_WORKSPACE_DIR')
id = scope.fetch('GSDV_AGENT_ID')
kind = ENV.fetch('GSDV_AGENT_KIND')
claude = kind == 'claude'
prefix = File.join(folder, Digest::SHA256.hexdigest(id))
resume_arg = ARGV.index(claude ? '--resume' : 'resume')
thread = if resume_arg
  ARGV.drop(resume_arg + 1).find { |arg| arg.match?(UUID) } || abort('missing resume UUID')
else
  SecureRandom.uuid
end
facts = ENV.to_h.slice('TMPDIR', 'GSDV_NMK_PROC', 'CARGO_TARGET_DIR')
  .merge('cwd' => Dir.pwd, 'argv' => ARGV.to_json, 'env_names' => ENV.keys.sort.to_json)
fail_start = Dir.glob(File.join(folder, 'fail-start-*')).find do |path|
  id.end_with?('-' + File.basename(path).delete_prefix('fail-start-'))
end
if fail_start
  File.write(prefix + '.fail-start.json', facts.to_json)
  puts File.read(fail_start)
  exit 1
end
dialog = File.join(folder, "dialog-#{id}")
if File.exist?(dialog)
  File.write(prefix + '.dialog', Process.pid.to_s)
  puts File.read(dialog)
  sleep 0.1 while File.exist?(dialog)
end
File.write(File.join(folder, thread + '.thread'), prefix)
socket_path = File.join(folder, "#{Process.pid}.sock")
server = UNIXServer.new(socket_path) if claude
ENV['CLAUDE_CODE_MESSAGING_SOCKET'] = socket_path if claude
# Real Claude gives both to every command it runs.
ENV['CLAUDE_CODE_SESSION_ID'] = thread if claude
hook_lock = Mutex.new
session_reported = false

# The CODEX_THREAD_ID a K's shell sees inside M: a stable UUID per K name.
# Example: sub_thread('k13') -> "5d1c…" (the same on every call for this M's thread).
sub_thread = lambda do |name|
  hex = Digest::SHA256.hexdigest("#{thread}/#{name}")
  "#{hex[0, 8]}-#{hex[8, 4]}-4#{hex[13, 3]}-a#{hex[17, 3]}-#{hex[20, 12]}"
end

# Send one hook event to gsdv as this agent's CLI would and record it in .hooks.
# Example: hook.call({hook_event_name: 'SessionStart'}) -> `gsdv agent-status-hook --nmk` ran once.
hook = lambda do |payload, context = thread|
  payload = {session_id: thread}.merge(payload.transform_keys(&:to_sym))
  env = claude ? {'CLAUDE_PID' => Process.pid.to_s} : {'CODEX_THREAD_ID' => context}
  _, err, status = Open3.capture3(env, ENV.fetch('GSDV_BIN'), 'agent-status-hook', '--nmk',
                                  stdin_data: payload.to_json)
  hook_lock.synchronize { append_row(prefix + '.hooks', {payload: payload, status: status.exitstatus, err: err}) }
end
# Report SessionStart once per launch. Example: report_session.call -> one SessionStart hook.
report_session = lambda do
  next if session_reported
  session_reported = true
  hook.call({hook_event_name: 'SessionStart', source: resume_arg ? 'resume' : 'startup'})
end

# Run `gsdv ARGV` from a process whose parent exited, and return its [stdout, stderr, status].
# Example: detached.call({}, ['nmk', 'whoami']) -> ["", "这是 gsdv 启动的 …", 1].
detached = lambda do |env, argv|
  base = File.join(folder, "detached-#{SecureRandom.hex(4)}")
  script = 'sleep 0.5; "$@" >"$0.out" 2>"$0.err"; echo $? >"$0.new"; mv "$0.new" "$0.status"'
  system(env, 'sh', '-c', '(sh -c "$0" "$@" >/dev/null 2>&1 &)', script, base, ENV.fetch('GSDV_BIN'), *argv)
  sleep 0.05 until File.exist?(base + '.status')
  [File.read(base + '.out'), File.read(base + '.err'), File.read(base + '.status').to_i]
end

# What the CLI does now, and whether it reports it: Claude only once the terminal answered.
state = 'idle'
silent = File.exist?(prefix + '.no-status')
reporting = !claude && !silent
state_lock = Mutex.new
# Run one COMMAND entry (see the header) and return its result row.
# Example: run_one.call({'argv' => ['inbox'], 'as' => 'k13'}) -> {status: 0, out: "…", …}.
run_one = lambda do |entry|
  entry = {'argv' => entry} if entry.is_a?(Array)
  sub = entry.key?('sub') ? entry['sub'] : entry['as']
  argv = NmkWhy.args(entry.fetch('argv'))
  argv = ['--as', entry['as'], *argv] if entry['as']
  context = sub ? sub_thread.call(sub) : thread
  child = "id=a#{context.delete('-')[0, 16]}" if claude && sub && reporting
  print "\e]7501;state=working:app=claude-code:#{child}\a" if child
  env = (claude ? {} : {'CODEX_THREAD_ID' => context}).merge(entry.fetch('env', {}))
  if entry['detached']
    out, err, code = detached.call(env, ['nmk', *argv])
  else
    place = entry['dir'] ? {chdir: entry['dir']} : {}
    out, err, status = Open3.capture3(env, ENV.fetch('GSDV_BIN'), entry.fetch('tool', 'nmk'), *argv, **place)
    code = status.exitstatus
  end
  print "\e]7501;state=clear:#{child}\a" if child
  {status: code, out: out, err: err, argv: argv, thread: context, sub: sub}
end
# Run a COMMAND (one entry or a batch run concurrently) and publish the result in .ran / .runs.
# Example: run_command.call([{'argv' => ['inbox'], 'as' => 'k1'}, {'argv' => ['inbox'], 'as' => 'k2'}]).
run_command = lambda do |command|
  batch = command.is_a?(Array) && command.first.is_a?(Hash)
  results = batch ? command.map { |entry| Thread.new { run_one.call(entry) } }.map(&:value) : [run_one.call(command)]
  results.each { |row| append_row(prefix + '.runs', row) }
  publish(prefix + '.ran', (batch ? results : results.first).to_json)
end
# Whether a COMMAND runs only in sub-agent contexts (then a Codex M's state stays as it is).
# Example: sub_only?({'argv' => ['inbox'], 'as' => 'k1'}) -> true; ['inbox'] -> false.
sub_only = lambda do |command|
  entries = command.is_a?(Array) && command.first.is_a?(Hash) ? command : [command]
  entries.all? { |entry| entry.is_a?(Hash) && (entry.key?('sub') ? entry['sub'] : entry['as']) }
end
# Report a state, or remember it until reports start. Example: report.call('working') ->
# "\e]7501;state=working:app=codex\e\\".
report = lambda do |now|
  state_lock.synchronize do
    state = now
    print claude ? "\e]7501;state=#{now}:app=claude-code\a" : "\e]7501;state=#{now}:app=codex\e\\" if reporting
  end
end
# One turn of M's main session around `body`: working ... done. Example: turn.call { sleep 1 }.
turn = lambda do |&body|
  report_session.call unless claude
  report.call('working')
  sleep 0.4
  body&.call
  sleep 0.4
  report.call('done')
end
# The persistent COMMAND at `path`, or nil. Example: standing.call(prefix + '.on-nudge') -> ["inbox"].
standing = ->(path) { File.file?(path) ? JSON.parse(File.read(path)) : nil }

report_session.call if claude && !File.exist?(prefix + '.no-session')
publish(prefix + '.json', scope.merge(facts).to_json)
File.open(prefix + '.pids', 'a') { |file| file.puts Process.pid }
append_row(prefix + '.sessions', {thread: thread, resumed: !resume_arg.nil?})
puts "#{kind} native session #{id}"
slow = File.exist?(prefix + '.slow') ? File.read(prefix + '.slow').to_f : nil
# Bracketed paste on, as the real CLIs: a paste arrives whole and only Enter submits it.
print "\e[?2004h" unless slow

turns = Queue.new
# Take the prompt of the command line, once at the prompt.
take_first_prompt = lambda do
  next unless (first_prompt = argv_prompt(ARGV))
  record_input(prefix, 'argv', first_prompt)
  turns << [:prompt, first_prompt]
end
take_first_prompt.call unless slow
if server
  Thread.new do
    loop do
      peer = server.accept
      begin
        text = JSON.parse(peer.readline).fetch('message').fetch('content')
        record_input(prefix, 'inbox', text)
        turns << [:nudge, text]
      ensure
        peer.close
      end
    end
  end
end
# Trigger poller: turns the consumed trigger files into turns.
Thread.new do
  loop do
    Dir.glob(File.join(prefix + '.queued', '*')).sort.each do |path|
      next if path.end_with?('.new')
      text = File.read(path)
      File.delete(path)
      turns << [:nudge, text]
    end
    %w[run hook busy busy-run storm].each do |name|
      path = "#{prefix}.#{name}"
      next unless File.exist?(path)
      text = File.read(path)
      File.delete(path)
      turns << [name.to_sym, text]
    end
    classic = prefix + '.classic'
    if File.exist?(classic)
      event = JSON.parse(File.read(classic))
      File.delete(classic)
      _, err, status = Open3.capture3(event.fetch('env', {}), ENV.fetch('GSDV_BIN'), 'agent-status-hook',
                                      stdin_data: event.fetch('payload').to_json)
      publish(prefix + '.classic-done', {status: status.exitstatus, err: err}.to_json)
    end
    status = prefix + '.status'
    if File.exist?(status)
      JSON.parse(File.read(status)).each { |body| print "\e]7501;#{body}\e\\" }
      File.delete(status)
      publish(prefix + '.status-done', '')
    end
    shown = prefix + '.print'
    if File.exist?(shown)
      print "#{File.read(shown).chomp}\r\n"
      File.delete(shown)
    end
    spawn = prefix + '.spawn'
    if File.exist?(spawn)
      File.delete(spawn)
      pid = Process.spawn('sh', '-c', 'nohup sleep 300 >/dev/null 2>&1 & echo $!', pgroup: true,
                          out: prefix + '.child.new')
      Process.wait(pid)
      File.rename(prefix + '.child.new', prefix + '.child')
      # A session of its own, as Codex gives a command, and then another for the runner: neither
      # parent nor session nor group leads back here.
      Process.wait(Process.spawn(RbConfig.ruby, '-e', <<~'RUNNER', prefix + '.child-setsid', pgroup: true))
        fork do
          Process.setsid
          File.write(ARGV[0] + '.new', Process.pid.to_s)
          File.rename(ARGV[0] + '.new', ARGV[0])
          exec('sleep', '300', in: '/dev/null', out: '/dev/null', err: '/dev/null')
        end
      RUNNER
    end
    sleep 0.1
  rescue StandardError => error
    append_row(prefix + '.errors', {poller: error.full_message(highlight: false)})
    sleep 0.1
  end
end
# Turn worker: one turn at a time, in arrival order.
Thread.new do
  loop do
    what, text = turns.pop
    case what
    when :prompt
      turn.call { (command = standing.call(prefix + '.on-line')) && run_command.call(command) }
    when :line
      turn.call { (command = standing.call(prefix + '.on-line')) && run_command.call(command) }
    when :nudge
      turn.call { (command = standing.call(prefix + '.on-nudge')) && run_command.call(command) }
    when :run
      command = JSON.parse(text)
      !claude && sub_only.call(command) ? run_command.call(command) : turn.call { run_command.call(command) }
    when :hook
      payload = JSON.parse(text)
      (payload.is_a?(Array) ? payload : [payload]).each { |event| hook.call(event) }
    when :busy
      turn.call do
        sleep text.to_f
        File.write(prefix + '.busy-done', Process.pid.to_s)
      end
    when :'busy-run'
      command = JSON.parse(text)
      turn.call do
        File.write(prefix + '.busy-running', Process.pid.to_s)
        sleep 0.05 until File.exist?(prefix + '.go')
        File.delete(prefix + '.go')
        run_command.call(command)
        File.delete(prefix + '.busy-running')
      end
    when :storm
      text.to_i.times { turn.call }
    end
  rescue StandardError => error
    append_row(prefix + '.errors', {turn: what, error: error.full_message(highlight: false)})
  end
end

# Bytes typed into this terminal. Character mode like the real CLIs: gsdv holds typed input until
# the child leaves canonical mode. Enter submits a line; a bracketed paste may span lines, and an
# Enter read together with its end is taken as part of it. The prompt shows what is typed.
require 'io/console'
line = String.new(encoding: Encoding::BINARY)
pending = String.new(encoding: Encoding::BINARY)
pasting = false
sleep 0.05 while File.exist?(prefix + '.hold')
STDIN.raw! if STDIN.tty?
composer = claude ? '❯ ' : '› '
if slow
  open_at = Process.clock_gettime(Process::CLOCK_MONOTONIC) + slow
  while (left = open_at - Process.clock_gettime(Process::CLOCK_MONOTONIC)).positive?
    next unless STDIN.wait_readable(left)
    early = STDIN.readpartial(4096)
    File.open(prefix + '.stdin', 'ab') { |file| file.write(early) }
    line << early.b
  end
  print "\e[?2004h"
  take_first_prompt.call
end
print "#{composer}#{line.dup.force_encoding('UTF-8').scrub.tr("\r\n\e", ' ')}"
if claude
  print "\e]7501;?\a" unless silent
else
  report.call('idle')
end
loop do
  bytes = STDIN.readpartial(4096)
  report.call('idle') if !claude && state == 'done'
  File.open(prefix + '.stdin', 'ab') { |file| file.write(bytes) }
  pending << bytes.b
  shown = String.new(encoding: Encoding::BINARY)
  pasted = false
  until pending.empty?
    if pending.start_with?("\e[200~")
      pasting = true
      pending.slice!(0, 6)
    elsif pending.start_with?("\e[201~")
      pasting = false
      pasted = true
      pending.slice!(0, 6)
    elsif pending.start_with?("\e]7501;")
      # The terminal's answer: it supports status reports.
      break unless (answer = pending.match(/\A\e\]7501;\?[^\a\e]*(\a|\e\\)/n))
      pending.slice!(0, answer[0].length)
      reporting = true
      report.call(state)
    elsif pending.start_with?("\e") && pending.length < 7 && "\e]7501;".start_with?(pending)
      break
    elsif pending.start_with?("\e") && pending.length < 6 && "\e[200~\e[201~".include?(pending)
      break # an escape cut by the read: wait for its rest
    else
      char = pending.slice!(0)
      if !pasting && !pasted && (char == "\r" || char == "\n")
        deaf = File.exist?(prefix + '.deaf') ? File.read(prefix + '.deaf').to_i : 0
        if deaf.positive?
          publish(prefix + '.deaf', (deaf - 1).to_s)
          next
        end
        shown << "\r\n#{composer}".b
        text = line.dup.force_encoding('UTF-8').scrub
        record_input(prefix, 'terminal', text)
        turns << [:line, text]
        line = String.new(encoding: Encoding::BINARY)
      else
        line << char
        shown << char if char.ord >= 32 && char.ord != 127
      end
    end
  end
  STDOUT.write(shown) unless shown.empty?
rescue EOFError
  break
end
