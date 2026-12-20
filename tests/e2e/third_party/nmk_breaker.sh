#!/bin/sh
# The repeat breaker stops loops, not work. TUI on a private tmux server, stub providers
# (nmk_provider.rb), an isolated HOME and GSDV_STORE_PATH. One task (`意图：flow`) with four
# steps; the ledger holds c1..c4 (Alpha..Delta), all managed by m1, all of the intent's N n-i-flow.
#
# Rows (each prints PASS or FAIL with what it saw; the script exits 1 if any row failed, so a run
# against an older binary shows that binary's behavior row by row):
# 1 progress  The env-baseline replay (0:20): the N amends c1..c4 (opened from each step's row),
#             m1 gets the four amend
#             digests before it starts a turn, then works them off in four consecutive turns,
#             each redispatching one change (distinct commands). m1 keeps running: no
#             `breaker` row, not unhealthy, the same process.
# 2 loop      A provider replay storm on m1 (turns with no new input and no command) still trips
#             the breaker; m1 has open work, so gsdv restarts it once (journal `breaker` with
#             restart true, a new process, a 「[NMK 熔断重启]」 note).
# 3 again     The restarted m1 loops again before a turn of real progress: it stays stopped
#             (unhealthy), an N's amend waits in its mailbox, and the N's `show` lists the stall
#             (m1, breaker, 4 changes, ≥1 message); the journal has a `stall` row.
# 4 shown     The TUI's 待确认 shows 「M1 stopped by the breaker [Restart]」 over 「blocks …」
#             instead of 「No questions for you」, 进度 shows it above the change lines, and its
#             [Restart] starts m1, which gets the waiting amend; the stall clears.
#
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; both use one scene,
# built once): progress-no-trip (row 1), loop-restart-stall (rows 2-4, one sequence: the second
# loop needs the restarted m1, the TUI rows need its stall).
# Example: sh tests/e2e/third_party/nmk_breaker.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require File.expand_path('tests/e2e/fixtures/lease_gate.rb')
require File.expand_path('tests/e2e/fixtures/nmk_why.rb')
require 'shellwords'
require 'timeout'
require 'digest'
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'progress-no-trip' => 'four amends worked off in four redispatching turns do not trip the repeat breaker',
  'loop-restart-stall' => 'a replay storm trips the breaker and restarts m1 once; a second loop stalls it, shown in the TUI with [Restart]',
})

# Poll until the block returns a value. Example: until_true('m1 started') { File.exist?(path) }.
def until_true(label, seconds = 40)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  frame = (screen rescue '')
  abort "FAIL timed out: #{label}\njournal:\n#{journal.last(30).map(&:to_json).join("\n") rescue ''}\nscreen:\n#{frame}"
end

# Poll like until_true but give nil on timeout. Example: within(5) { File.exist?(x) } -> nil.
def within(seconds)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  nil
end

# Run against the private tmux server only. Example: tmux('send-keys', '-t', @pane, 'F8').
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# The pane's text. Example: screen.include?('[Ctrl+Q]').
def screen
  TmuxCapture.capture(@socket, @pane)
end

# Record one row's verdict with its evidence. Example: judge('1 progress', ok, ['breaker: none']).
def judge(row, ok, evidence)
  @failed << row unless ok
  puts "#{ok ? 'PASS' : 'FAIL'} #{row}"
  evidence.each { |line| puts "  #{line}" }
end

# The private ledger. Example: registry['changes']['c1'].
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# Fixture file prefix of an agent. Example: prefix('m1') + '.run'.
def prefix(id)
  File.join(@log, Digest::SHA256.hexdigest(id))
end

# Fixture-recorded scope of a running agent. Example: identity('m1') -> its env.
def identity(id)
  path = prefix(id) + '.json'
  until_true("provider #{id} did not start") { JSON.parse(File.read(path)) if File.size?(path) }
end

# Journal rows of this workspace (the store's NMK folder). Example: journal.select { |row| row['ev'] == 'breaker' }.
def journal
  path = Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'events.jsonl')).first
  path ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Digests an agent received, one per provider handoff.
def digests(id)
  path = prefix(id) + '.messages'
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Wait for a digest containing text. Example: received('m1', 'amend c1').
def received(id, text)
  until_true("#{id} never received #{text.inspect}; got #{digests(id).inspect}") do
    digests(id).find { |digest| digest.include?(text) }
  end
end

# Run `gsdv nmk` as an agent and return [ok, reply]. Example: nmk(m1, 'show').
def nmk(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkWhy.args(args))
  [status.success?, status.success? ? JSON.parse(out) : err.strip]
end

# `nmk` that must succeed. Example: cli(m1, 'dispatch', 'c1', 'x', '--plan', '0', '--new').
def cli(scope, *args)
  ok, reply = nmk(scope, *args)
  abort "FAIL nmk #{args.join(' ')} as #{scope['GSDV_AGENT_ID']}: #{reply}" unless ok
  reply
end

# Make an agent run `gsdv nmk ARGV` inside one turn of its own (Working ... Ready); the command's
# outcome, or nil when the turn never finished (the breaker stopped the agent in it).
# Example: turn('m1', ['dispatch', 'c1', …]) -> {"status"=>0, …}.
def turn(id, args)
  ran = prefix(id) + '.ran'
  File.delete(ran) if File.exist?(ran)
  publish_trigger(prefix(id) + '.run', args.to_json)
  within(10) { JSON.parse(File.read(ran)) if File.exist?(ran) }
end

# Leave an open terminal for the tree. Example: back -> the tree shows Alpha … Delta.
def back
  tmux('send-keys', '-t', @pane, screen.include?('Typing is paused') ? 'Escape' : 'F7') if screen.include?('[F7 Back]')
  until_true('the terminal did not close') { !screen.include?('[F7 Back]') }
end

# Open a node's Agent like the user: click the `>_` after its name; wait for its terminal.
# Example: open_node('Alpha').
def open_node(label)
  back
  frame = until_true("no >_ for #{label}") { text = screen; text if text.match?(/#{Regexp.escape(label)}[^│]*>_/) }
  row = frame.lines.index { |line| line.match?(/#{Regexp.escape(label)}[^│]*>_/) }
  line = frame.lines[row]
  x = line.index('>_', line.index(label))
  tmux('send-keys', '-l', '-t', @pane, "\e[<0;#{x + 1};#{row + 1}M\e[<0;#{x + 1};#{row + 1}m")
  until_true("#{label}'s terminal did not open") { screen.include?('[F7 Back]') }
end

# Run git in a directory as the user would. Example: git(@workspace, 'status').
def git(dir, *args)
  out, err, status = Open3.capture3({ 'HOME' => @home }, 'git', *args, chdir: dir)
  abort "FAIL git #{args.join(' ')}: #{err}" unless status.success?
  out
end

# Start gsdv in the private tmux server and show the expanded workflow tree.
def launch(env)
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '180', '-y', '60', '-c', @workspace, '-s', 'nb', "exec #{command}")
  until_true('gsdv did not draw') { screen.include?('[Ctrl+Q]') }
  # The ledger has NMK off: gsdv opens the Agents view, F8 switches to the NMK tree.
  tmux('send-keys', '-t', @pane, 'F8') unless within(2) { screen.include?('[ ▤ ]') }
  until_true('the NMK view did not open') { screen.include?('[ ▤ ]') }
  tmux('send-keys', '-t', @pane, 'Home')
  3.times do
    break if screen.include?('Delta')
    tmux('send-keys', '-t', @pane, 'Right')
    sleep 0.3
  end
  until_true('the tree does not list Delta') { screen.include?('Delta') }
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@socket = "gsdv-nmk-breaker-#{Process.pid}"
@pane = 'nb:0.0'
@failed = []
dir = Dir.mktmpdir('nmk-breaker', '/tmp')
begin
  @root = File.realpath(dir)
  @workspace = File.join(@root, 'workspace')
  @log = File.join(@root, 'providers')
  @store = File.join(@root, 'store', 'store.json')
  @home = File.join(@root, 'home')
  @binary = File.join(@root, 'gsdv')
  bin = File.join(@root, 'bin')
  project = File.join(@workspace, 'gsdv-spec', 'ps', 'p001.desktop')
  task_doc = project + '/t001.task-flow.md'
  FileUtils.mkdir_p([project, @log, File.dirname(@store), @home, bin], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(@workspace + '/gsdv-spec/r001.root.md', "# Requirements\n\n目标分支：main\n")
  File.write(project + '/root.md', "# Desktop\n")
  names = %w[Alpha Bravo Charlie Delta]
  steps = names.to_h { |name| [name.downcase[0] * 6, name] }
  section = lambda do |id, name|
    "## [ ]#{id} #{name}\n\n#{name} 的行为。\n\n### 需要验证如下\n#### #{name} flow case {#c#{id[0]}01}\n"
  end
  File.write(task_doc, "# Flow\n\n意图：flow\n\n流程任务。\n\n#{steps.map { |id, name| section.(id, name) }.join("\n")}")
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'config', 'user.name', 'NMK Fixture')
  git(@workspace, 'config', 'user.email', 'nmk@example.test')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  # The changes were written by an older gsdv with one N per step; on load they are n-i-flow's,
  # and every step's row opens that one N.
  old = steps.keys.zip(names).to_h { |id, name| [name, "n-root-r001-p001-t001-#{id}"] }
  n = names.to_h { |name| [name, 'n-i-flow'] }
  changes = names.each_with_index.to_h do |name, i|
    ["c#{i + 1}", {source_n: old.fetch(name), manager: 'm1', kind: 'development', text: "#{name} work",
                   workers: [], results: {}}]
  end
  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: false, managers: {m1: 'M1'}, changes: changes}}]}.to_json)
  host_path = ENV.fetch('PATH').split(':').reject { |path| %w[codex claude].any? { |name| File.executable?(File.join(path, name)) } }
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{[bin, *host_path].join(':')}", "TMPDIR=#{@root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600',
         'GSDV_NMK_CONNECT_TIMEOUT_SECS=6', 'GSDV_NMK_PROVIDER_RETRY_SECS=1']
  launch(env)
  m1 = identity('m1')
  # Plan 0 of every change goes to a K gsdv picks (k1 for c1, new Ks for the rest).
  k = cli(m1, 'dispatch', 'c1', 'Alpha work', '--plan', '0').fetch('worker_id')
  %w[c2 c3 c4].each { |c| cli(m1, 'dispatch', c, "#{c} work", '--plan', '0') }

  if E2eCases.run?('progress-no-trip')
    # 1 progress: four amends reach m1 as digests before it starts a turn; then four turns, each
    # redispatching one change on its new plan.
    names.each_with_index do |name, i|
      open_node(name)
      cli(identity(n.fetch(name)), 'amend', "c#{i + 1}", '--invalidates', "#{name} flow case", "#{name}：实测前临时改安装标记，不提交")
    end
    back
    %w[c1 c2 c3 c4].each { |c| received('m1', "amend #{c} plan 1") }
    sleep 1
    from = journal.size
    outcomes = %w[c1 c2 c3 c4].map do |c|
      ran = turn('m1', ['dispatch', c, "#{c} plan 1：按新约定接着做", '--plan', '1'])
      ran ? ran['status'] : 'no outcome (turn cut off)'
    end
    sleep 1.5
    breakers = journal.drop(from).select { |row| row['ev'] == 'breaker' && row['agent'] == 'm1' }
    same = identity('m1')['GSDV_NMK_TOKEN'] == m1['GSDV_NMK_TOKEN']
    judge('1 progress: four turns that each redispatch a change do not trip the breaker',
          breakers.empty? && !registry.dig('unhealthy', 'm1') && same && outcomes.all?(0),
          ["turn outcomes (exit status): #{outcomes}",
           "breaker rows for m1: #{breakers.map { |r| r['reason'] }}",
           "unhealthy: #{registry['unhealthy'].inspect}; same m1 process: #{same}"])

  end

  if E2eCases.run?('loop-restart-stall')
    # 2 loop: a provider replaying turns with no new input and no command is still stopped; m1
    # has open work, so gsdv restarts it once (resumed session, a note after its summary).
    # (On a binary where row 1 failed, m1 is already stopped: the row reports that state.)
    from = journal.size
    before = identity('m1')['GSDV_NMK_TOKEN']
    seen = digests('m1').size
    publish_trigger(prefix('m1') + '.storm', '6') unless registry.dig('unhealthy', 'm1')
    tripped = within(20) { journal.drop(from).find { |row| row['ev'] == 'breaker' && row['agent'] == 'm1' } }
    fresh = within(20) { (scope = identity('m1'))['GSDV_NMK_TOKEN'] != before && scope }
    note = within(20) { digests('m1').drop(seen).find { |d| d.include?('[NMK 熔断重启]') } }
    judge('2 loop: turns with no new input and no command trip the breaker; gsdv restarts m1 once',
          !tripped.nil? && tripped['restart'] == true && fresh && note && !registry.dig('unhealthy', 'm1') &&
            registry['breaker_restarted'].to_a.include?('m1'),
          ["breaker row: #{tripped.to_json}", "new m1 process: #{!fresh.nil?}",
           "note: #{note.to_s[/\[NMK 熔断重启\][^\n]*/].to_s[0, 90]}",
           "unhealthy: #{registry['unhealthy'].inspect}; breaker_restarted: #{registry['breaker_restarted'].inspect}"])

    # 3 again: the restarted m1 loops again before any turn of real progress: it stays stopped,
    # its mail is kept, and the stall is in an N's `show`.
    m1 = fresh || m1
    # The restarted m1 has its mail delivered and is not in a turn: the storm's turns are then
    # the only ones, with no new input among them.
    within(20) do
      rows = journal.drop(from)
      start = rows.rindex { |row| row['ev'] == 'start' && row['agent'] == 'm1' }
      after = start ? rows.drop(start).select { |row| row['agent'] == 'm1' } : []
      start && after.any? { |row| row['ev'] == 'delivered' } && after.select { |row| %w[busy idle].include?(row['ev']) }.last&.dig('ev') != 'busy'
    end
    from = journal.size
    publish_trigger(prefix('m1') + '.storm', '6')
    again = within(20) { journal.drop(from).find { |row| row['ev'] == 'breaker' && row['agent'] == 'm1' } }
    stopped = within(10) { registry.dig('unhealthy', 'm1') }
    alpha = n.fetch('Alpha')
    open_node('Alpha')
    cli(identity(alpha), 'amend', 'c1', '--invalidates', 'Alpha flow case', 'Alpha：旧版本别再装回去')
    shown = within(10) do
      stall = cli(identity(alpha), 'show').fetch('stalls', []).find { |s| s['agent'] == 'm1' }
      stall if stall && stall['mails'].to_i >= 1
    end
    stall_row = journal.drop(from).reverse.find { |row| row['ev'] == 'stall' }
    judge('3 again: a second loop leaves m1 stopped; its mail waits and an N\'s show names the stall',
          again && again['restart'] == false && stopped && shown && shown['cause'] == 'breaker' &&
            shown['changes'] == 4 && stall_row,
          ["breaker row: #{again.to_json}", "unhealthy: #{registry['unhealthy'].inspect}",
           "show stalls: #{shown.to_json}", "journal stall: #{stall_row.to_json.to_s[0, 160]}"])

    # 4 shown: the TUI lists the stall in 待确认 (no 「No questions for you」) and atop 进度; its
    # [Restart] starts m1 again, which then gets the mail that waited.
    back
    head = /M1 stopped by the breaker/
    # The stall's row with its [Restart], else nil. Example: stall_at(frame) -> 34.
    stall_at = lambda do |text|
      text.lines.index { |l| l.match?(head) && l.include?('[Restart]') }
    end
    # Both stall rows of a frame, for the evidence. Example: "M1 stopped … | blocks 1 message, 4 changes".
    shown_rows = lambda do |text|
      at = text && stall_at.(text)
      at ? text.lines[at, 2].map { |l| l.split('│').first.to_s.strip }.join(' | ') : ''
    end
    awaiting = within(10) { frame = screen; frame if stall_at.(frame) }
    puts "  (screen without the stall line)\n#{screen}" unless awaiting
    no_questions = awaiting && awaiting.include?('No questions for you')
    frame = screen
    row = frame.lines.index { |l| l.include?('Awaiting reply') && l.include?('Progress') }
    if row
      x = frame.lines[row].index('Progress')
      tmux('send-keys', '-l', '-t', @pane, "\e[<0;#{x + 2};#{row + 1}M\e[<0;#{x + 2};#{row + 1}m")
    end
    progress = within(10) do
      text = screen
      at = stall_at.(text)
      first_change = text.lines.index { |l| l.split('│').first.to_s.match?(/(?:\A|\s)c[1-4]\b/) }
      text if at && first_change && at < first_change
    end
    seen = digests('m1').size
    before = identity('m1')['GSDV_NMK_TOKEN']
    frame = screen
    row = stall_at.(frame)
    if row
      x = frame.lines[row].index('[Restart]')
      tmux('send-keys', '-l', '-t', @pane, "\e[<0;#{x + 2};#{row + 1}M\e[<0;#{x + 2};#{row + 1}m")
    end
    restarted = within(20) { (scope = identity('m1'))['GSDV_NMK_TOKEN'] != before && scope }
    delivered = within(20) { digests('m1').drop(seen).find { |d| d.include?('旧版本别再装回去') } }
    cleared = within(10) { !screen.match?(head) && journal.reverse.find { |r| r['ev'] == 'stall' }&.dig('stalls').to_a.none? { |st| st['agent'] == 'm1' } }
    judge('4 shown: the TUI shows the stall in 待确认 and atop 进度; [Restart] runs m1 and it gets the waiting mail',
          awaiting && !no_questions && progress && restarted && delivered && cleared && !registry.dig('unhealthy', 'm1'),
          ["待确认 rows: #{shown_rows.(awaiting)}",
           "「No questions for you」 shown: #{no_questions.inspect}",
           "进度 first rows: #{shown_rows.(progress)}",
           "restarted: #{!restarted.nil?}; waiting mail delivered: #{!delivered.nil?}; stall cleared: #{cleared.inspect}"])
  end

  abort "FAIL rows: #{@failed.join('; ')}" unless @failed.empty?
ensure
  E2eCleanup.stop_tmux(@socket)
  E2eCleanup.remove_dir(dir)
end
RUBY
