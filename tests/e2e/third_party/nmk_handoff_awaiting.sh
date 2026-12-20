#!/bin/sh
# Takeover notes (the workspace N wrote documents carrying an intent: that intent's N owns them
# now) are news for that N (delivered once, then gone), never an item of the user, and every
# reply-list row of a question says how long it has waited and what waits on it. TUI on a
# private tmux server, stub providers (nmk_provider.rb), an isolated HOME and GSDV_STORE_PATH,
# Chinese UI. One task "flow" with steps Alpha … Delta under the repository's `意图：e2e`, one
# open change each (c1 … c4, written by an older gsdv with one N per step: they move to
# n-i-e2e); the ledger already holds d1, Alpha's N's question to the user asked 10 hours ago (now
# n-i-e2e's).
#
# Rows (each prints PASS):
# takeover The workspace N adds task 导出 (`意图：export`) with step 导出按钮 while n-i-export is
#          not running: no 「交接」 / 「接手」 anywhere on screen, gsdv starts n-i-export to work its
#          inbox, its digest has the prepare note and 「[接手 from n-ws]」 with the step and the
#          workspace N's --why, and once delivered the note leaves the ledger and the N's `show`
#          inbox.
# submit   n-i-export submits development of 导出按钮 at once in its own turn: a development
#          change of that step owned by n-i-export, nothing pending.
# backlog  The workspace N adds task 导入 (`意图：import`) with step 导入按钮 while n-i-import hangs
#          before connecting; gsdv quits. The ledger keeps the undelivered notes over the restart,
#          gsdv prepares n-i-import from its startup backlog and the note arrives; delivered, it
#          leaves the ledger; after another restart n-i-import is not prepared again and the note
#          arrived exactly once.
# age      The question row of 「N · e2e」 says 「已等 10 小时」.
# blocks   M holds c2, c3 and c4 waiting for d1: the row ends with 「d1 → 挡住 c2 等 3 项」, its
#          hover lists 「d1 → 挡住 c2、c3、c4」 with the age; `show` lists d1 in n-i-e2e's inbox with
#          its age.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; one scene per run):
# takeover-prepare (takeover + submit: the submit is of the step the takeover delivered),
# takeover-backlog (backlog), question-age-blocks (age + blocks).
# Example: sh tests/e2e/third_party/nmk_handoff_awaiting.sh [gsdv binary]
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
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'takeover-prepare' => 'takeover note for an intent N that is not running: gsdv prepares it, delivered once, gone from ledger and inbox; it submits at once',
  'takeover-backlog' => 'an undelivered takeover survives restarts, arrives from the startup backlog of a prepare start, exactly once',
  'question-age-blocks' => 'the 「N · e2e」 question row shows 已等 10 小时 and 「d1 → 挡住 c2 等 3 项」; hover and show list the blocked changes with the age',
})
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')

# Poll until the block returns a value. Example: until_true('m1 started') { File.exist?(path) }.
def until_true(label, seconds = 40)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  frame = (screen rescue '')
  abort "FAIL timed out: #{label}\njournal:\n#{journal.last(30).map(&:to_json).join("\n") rescue ''}\nscreen:\n#{frame}"
end

# Run against the private tmux server only. Example: tmux('send-keys', '-t', 'ha:0.0', 'F8').
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# The private ledger. Example: registry['handoffs'].
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# Fixture file prefix of an agent. Example: prefix('m1') + '.run'.
def prefix(id)
  File.join(@log, Digest::SHA256.hexdigest(id))
end

# Fixture-recorded environment of a running agent; `not_token` waits for a newer process.
# Example: identity('m1') -> its env.
def identity(id, not_token = nil)
  path = prefix(id) + '.json'
  until_true("provider #{id} did not start") do
    scope = JSON.parse(File.read(path)) if File.size?(path)
    scope if scope && scope['GSDV_NMK_TOKEN'] != not_token
  end
end

# Journal rows of this workspace. Example: journal.select { |row| row['ev'] == 'prepare' }.
def journal
  path = Dir.glob(File.join(File.dirname(@store), '**', 'events.jsonl')).first
  path ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Ns gsdv started to prepare since journal row `from`. Example: started(0) -> ["n-i-export"].
def started(from)
  journal.drop(from).select { |row| row['ev'] == 'prepare' && row['state'] == 'started' }.map { |row| row['agent'] }
end

# Digests an agent received, one per provider handoff.
def digests(id)
  path = prefix(id) + '.messages'
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Wait for a digest containing text. Example: received('m1', 'x').
def received(id, text, seconds = 40)
  until_true("#{id} never received #{text.inspect}; got #{digests(id).inspect}", seconds) do
    digests(id).find { |digest| digest.include?(text) }
  end
end

# Run `gsdv nmk` as an agent. Example: cli(m1, 'escalate', 'c1', 'Which?').
def cli(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkWhy.args(args))
  abort "FAIL nmk #{args.join(' ')} as #{env['GSDV_AGENT_ID']}: #{err}" unless status.success?
  JSON.parse(out)
end

# Make an agent run `gsdv nmk ARGV` inside one turn of its own and return what it printed.
# Example: in_turn(n, ['submit', 'development', 'a1b2c3', 'x']) -> {"status"=>0, ...}.
def in_turn(id, args)
  ran = prefix(id) + '.ran'
  File.delete(ran) if File.exist?(ran)
  publish_trigger(prefix(id) + '.run', args.to_json)
  until_true("#{id} did not run #{args.first}") { JSON.parse(File.read(ran)) if File.exist?(ran) }
end

# Whether a screen line is the reply-list title row of `label` (its title cell, then the
# oldest item's age, then its count). Example: reply_row?("N · e2e   已等 10 小时 1│…", 'N · e2e') -> true.
def reply_row?(line, label)
  line.split('│').any? { |cell| cell.strip.sub(/\s+\d+\z/, '').sub(/\s+已等 .*\z/, '') == label && cell.strip.match?(/\d\z/) }
end

# The reply-list row pair of `label`: [title line, detail line], or nil while it is not shown.
# Example: reply_rows('N · e2e') -> ["N · e2e … 已等 10 小时  1", "问题 Alpha 的超时取多少？ … d1 → 挡住 …"].
def reply_rows(label, frame = screen)
  lines = frame.lines
  at = lines.index { |line| reply_row?(line, label) } or return nil
  [lines[at], lines[at + 1].to_s, at]
end

# Open an N's reply pane from the reply list and wait until the pane shows `text`.
# Example: open_reply('N · e2e', '[F7 Back]').
def open_reply(label, text)
  4.times do
    _, _, row = until_true("reply row #{label}") { reply_rows(label) }
    line = screen.lines[row]
    x = line[0...line.index(label)].each_char.sum { |char| char.bytesize > 1 ? 2 : 1 } + 2
    tmux('send-keys', '-l', '-t', @pane, "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
    return if (Timeout.timeout(5) { sleep 0.1 until screen.include?(text); true } rescue false)
    tmux('send-keys', '-t', @pane, 'Escape')
  end
  abort "FAIL reply pane of #{label} did not show #{text.inspect}:\n#{screen}"
end

# Leave an open N terminal for the tree. Example: back.
def back
  until_true('no terminal to leave') { screen.include?('[F7 Back]') }
  tmux('send-keys', '-t', @pane, screen.include?('Typing is paused') ? 'Escape' : 'F7')
  until_true('the terminal did not close') { !screen.include?('[F7 Back]') }
end

# Open a row's Agent like the user: click the `>_` after its name (the workspace row's is the
# workspace N). Example: open_node('工作区').
def open_node(label)
  frame = until_true("no >_ for #{label}") { text = screen; text if text.match?(/#{Regexp.escape(label)}[^│]*>_/) }
  row = frame.lines.index { |line| line.match?(/#{Regexp.escape(label)}[^│]*>_/) }
  line = frame.lines[row]
  # Terminal cells, not characters: 工作区 takes two cells a character.
  x = line[0...line.index('>_', line.index(label))].each_char.sum { |char| char.bytesize > 1 ? 2 : 1 }
  tmux('send-keys', '-l', '-t', @pane, "\e[<0;#{x + 1};#{row + 1}M\e[<0;#{x + 1};#{row + 1}m")
end

# Move the pointer without a button (SGR motion). Example: hover(3, 30).
def hover(x, y)
  tmux('send-keys', '-l', '-t', @pane, "\e[<35;#{x};#{y}M")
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
  tmux('new-session', '-d', '-x', '200', '-y', '60', '-c', @workspace, '-s', 'ha', "exec #{command}")
  until_true('gsdv did not start') { screen.include?('Ctrl+Q') }
  # Under load the tree loads late: open the NMK view and expand until the flow task shows (its
  # steps, or the tasks the workspace N added beside it).
  until_true('the tree lacks the flow task', 120) do
    text = screen
    if !text.include?('◆ 工作区')
      tmux('send-keys', '-t', @pane, 'F8')
      sleep 1.5
    elsif !text.match?(/^flow\b/)
      tmux('send-keys', '-t', @pane, 'Home')
      tmux('send-keys', '-t', @pane, 'Right')
      sleep 0.5
    end
    screen.match?(/^flow\b/)
  end
end

# Quit gsdv like the user (Ctrl+Q) and wait for its process to end.
def quit
  pid = tmux('display-message', '-p', '-t', @pane, '#{pane_pid}').to_i
  # gsdv and every agent it started exit before anything else happens: a stub still alive
  # would take a trigger meant for its successor.
  procs = E2eCleanup.tree(pid)
  tmux('send-keys', '-t', @pane, 'C-q')
  until_true('gsdv did not quit', 30) do
    Process.kill(0, pid)
    false
  rescue Errno::ESRCH
    true
  end
  E2eCleanup.wait_exited(procs)
  E2eCleanup.stop_tmux(@socket)
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@socket = "gsdv-nmk-handoff-#{Process.pid}"
@pane = 'ha:0.0'
dir = Dir.mktmpdir('nmk-handoff', '/tmp')
begin
  root = File.realpath(dir)
  @workspace = File.join(root, 'workspace')
  @log = File.join(root, 'providers')
  @store = File.join(root, 'store', 'store.json')
  @home = File.join(root, 'home')
  @binary = File.join(root, 'gsdv')
  bin = File.join(root, 'bin')
  project = File.join(@workspace, 'gsdv-spec', 'ps', 'p001.desktop')
  FileUtils.mkdir_p([project, @log, File.dirname(@store), @home, bin], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(@workspace + '/gsdv-spec/r001.root.md', "# Requirements\n\n目标分支：main\n意图：e2e\n")
  File.write(project + '/root.md', "# Desktop\n")
  names = %w[Alpha Bravo Charlie Delta]
  steps = names.to_h { |name| [name.downcase[0] * 6, name] }
  section = ->(id, name) { "## [ ]#{id} #{name}\n\n#{name} 的行为。\n\n### 需要验证如下\n#### #{name} flow case {#c#{id[0]}01}\n" }
  File.write(project + '/t001.task-flow.md', "# Flow\n\n流程任务。\n\n#{steps.map { |id, name| section.(id, name) }.join("\n")}")
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'config', 'user.name', 'NMK Fixture')
  git(@workspace, 'config', 'user.email', 'nmk@example.test')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  task = 'n-root-r001-p001-t001'
  alpha, = steps.keys.map { |id| "#{task}-#{id}" }
  e2e = 'n-i-e2e'
  owners = steps.keys.each_with_index.to_h { |id, i| ["c#{i + 1}", "#{task}-#{id}"] }
  changes = owners.to_h do |id, source|
    [id, {source_n: source, manager: 'm1', kind: 'development', text: "#{id} work", workers: [], results: {}}]
  end
  # d1 was asked 10 hours and 5 minutes ago (by Alpha's N of an older gsdv: it moves to n-i-e2e).
  asked = (Time.now.to_f * 1000).to_i - (10 * 60 + 5) * 60_000
  decisions = {d1: {source_n: alpha, manager: '', worker: nil, change_id: '', kind: 'user',
                    question: 'Alpha 的超时取多少？', answer: nil, at: asked}}
  nmk = {enabled: false, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}, changes: changes, decisions: decisions}
  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'chinese', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
  host_path = ENV.fetch('PATH').split(':').reject { |path| %w[codex claude].any? { |name| File.executable?(File.join(path, name)) } }
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{[bin, *host_path].join(':')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600',
         'GSDV_NMK_CONNECT_TIMEOUT_SECS=30', 'GSDV_NMK_PROVIDER_RETRY_SECS=1']
  launch(env)
  m1 = identity('m1')
  # A task with its own intent and one step, written by the workspace N; returns the step's spec id.
  add_task = lambda do |ws, name, intent, title, body, why|
    File.write(File.join(root, "task-#{intent}.md"), "# #{name}\n\n意图：#{intent}\n\n#{name}相关。\n")
    made = cli(ws, 'spec', 'add-task', 'n-root-r001-p001', '--name', intent, '--file', File.join(root, "task-#{intent}.md"))
    File.write(File.join(root, "step-#{intent}.md"), body)
    cli(ws, 'spec', 'add-step', made.fetch('spec_id'), '--title', title, '--file', File.join(root, "step-#{intent}.md"),
        '--why', why).fetch('spec_id')
  end

  # The workspace N writes the documents of takeover-prepare and takeover-backlog.
  if E2eCases.any?('takeover-prepare', 'takeover-backlog')
    open_node('工作区')
    ws = identity('n-ws')
    back
  end

  if E2eCases.run?('takeover-prepare')
    # takeover: the workspace N writes task 导出 (意图：export) and its step; n-i-export is not running.
    note = '背景：从 Alpha 拆出导出按钮；下一步定验收后提交开发'
    from = journal.size
    export = add_task.(ws, '导出', 'export', '导出按钮',
                       "点导出按钮的行为。\n\n### 需要验证如下\n#### 导出按钮 case\n点导出按钮，得到一份 CSV。\n", note)
    export_n = 'n-i-export'
    until_true('the intent N was not started to prepare', 15) { started(from).include?(export_n) }
    digest = received(export_n, '[接手 from n-ws]')
    digest = received(export_n, note) unless digest.include?(note)
    abort "FAIL the takeover lacks the step: #{digest}" unless digest.include?('导出按钮')
    abort "FAIL no prepare digest: #{digests(export_n)}" unless digests(export_n).any? { |d| d.start_with?('[NMK prepare]') }
    until_true('the delivered takeover notes stayed in the ledger') { registry.dig('handoffs', export_n).to_a.empty? }
    abort "FAIL 交接 / 接手 on screen:\n#{screen}" if screen.include?('交接') || screen.include?('接手')
    shown = cli(ws.merge('GSDV_AGENT_ID' => export_n, 'GSDV_NMK_TOKEN' => identity(export_n)['GSDV_NMK_TOKEN']), 'show')
    abort "FAIL the inbox still lists the takeover: #{shown['inbox']}" if shown.fetch('inbox').any? { |i| i['kind'] == 'handoff' }
    puts "PASS takeover: nothing on screen; #{export_n} prepared with 「[接手 from n-ws]」; delivered, it left the ledger and the inbox"

    # submit: the prepared intent N submits the step at once.
    ran = in_turn(export_n, ['submit', 'development', export, '导出按钮：点按钮导出 CSV'])
    reply = (JSON.parse(ran['out']) rescue {})
    abort "FAIL the submit did not take effect: #{ran}" unless ran['status'].zero? && reply['change_id'] && !reply.key?('pending')
    change = until_true('no development change of the step') { registry['changes'].find { |_, c| c['source_n'] == export_n && c['kind'] == 'development' } }
    puts "PASS submit: #{reply['change_id']} at once (#{change[0]}, owned by #{export_n})"
  end

  if E2eCases.run?('takeover-backlog')
    # backlog: a second intent's documents while its N hangs before connecting; restart.
    import_n = 'n-i-import'
    File.write(File.join(@log, 'hang-n-import'), '')
    second = '背景：导入是导出的反向；格式和导出一致'
    from = journal.size
    add_task.(ws, '导入', 'import', '导入按钮', "点导入按钮的行为。\n\n### 需要验证如下\n#### 导入按钮 case\n选一份 CSV 导入。\n", second)
    until_true('the hanging N was not started') { started(from).include?(import_n) }
    sleep 1
    abort 'FAIL the hanging N received the note' if digests(import_n).any? { |d| d.include?(second) }
    quit
    abort "FAIL the undelivered takeover left the ledger: #{registry['handoffs']}" if registry.dig('handoffs', import_n).to_a.empty?
    File.delete(File.join(@log, 'hang-n-import'))
    from = journal.size
    launch(env)
    until_true('the N was not prepared after the restart') { started(from).include?(import_n) }
    received(import_n, second)
    until_true('the delivered second takeover stayed') { registry.dig('handoffs', import_n).to_a.empty? }
    quit
    from = journal.size
    launch(env)
    sleep 3
    abort "FAIL an N that read its takeover was prepared again: #{started(from)}" if started(from).include?(import_n)
    count = digests(import_n).count { |d| d.include?(second) }
    abort "FAIL the takeover arrived #{count} times" unless count == 1
    puts 'PASS backlog: kept over a restart until delivered from the startup backlog of a prepare start, then gone; delivered once'
  end

  if E2eCases.run?('question-age-blocks')
    # age + blocks: M holds three changes waiting for d1 (m1 has a new token after backlog's restarts).
    m1 = identity('m1', m1.fetch('GSDV_NMK_TOKEN')) if E2eCases.run?('takeover-backlog')
    %w[c2 c3 c4].each { |c| cli(m1, 'block', c, "#{c} 等 Alpha 的超时", '--wait', 'd1') }
    title, detail, at = until_true('the N · e2e row lacks the blocks segment') do
      rows = reply_rows('N · e2e')
      rows if rows && rows[1].include?('d1 → 挡住 c2 等 3 项')
    end
    abort "FAIL the N · e2e row lacks its age: #{title}" unless title.include?('已等 10 小时')
    puts "PASS age: #{title.split('│').map(&:strip).find { |c| c.start_with?('N · e2e') }.inspect}"
    hover(4, at + 2)
    tip = until_true('the detail hover lists no blocks') { text = screen; text if text.include?('d1 → 挡住 c2、c3、c4') }
    line = tip.lines.find { |l| l.include?('d1 → 挡住 c2、c3、c4') }
    abort "FAIL the tip lacks the age: #{line}" unless line.include?('已等 10 小时')
    hover(190, 3)
    # n-i-e2e is not running after backlog's restarts: the user opens it from its question row to
    # ask `show`. Alone (no restart) gsdv may still run the one it prepared on load: that one answers.
    old = (JSON.parse(File.read(prefix(e2e) + '.json'))['GSDV_NMK_TOKEN'] rescue nil)
    open_reply('N · e2e', '[F7 Back]')
    a = E2eCases.run?('takeover-backlog') ? identity(e2e, old) : identity(e2e)
    shown = cli(m1.merge('GSDV_AGENT_ID' => e2e, 'GSDV_NMK_TOKEN' => a['GSDV_NMK_TOKEN']), 'show')
    item = shown.fetch('inbox').find { |i| i['id'] == 'd1' }
    abort "FAIL show d1 #{item}" unless item && item['kind'] == 'decision' && item['waited'].to_s.match?(/\b10 h\b/)
    puts "PASS blocks: row #{detail.split('│').map(&:strip).find { |c| c.include?('挡住') }.inspect}; hover #{line.strip.inspect}; show inbox #{item.slice('id', 'waited')}"
  end
ensure
  E2eCleanup.stop_tmux(@socket)
  E2eCleanup.remove_dir(dir)
end
RUBY
