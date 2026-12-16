#!/bin/sh
# Handoffs are items awaiting the user, and every reply-list row says how long its items have
# waited and what waits on them. TUI on a private tmux server, stub providers (nmk_provider.rb),
# an isolated HOME and GSDV_STORE_PATH, Chinese UI. One task "flow" with steps Alpha … Delta, one
# open change each (c1 … c4); the ledger already holds d1, a question to Alpha asked 10 hours ago.
#
# Rows (each prints PASS):
# handoff  The user opens the task N and says a line in it; it adds step 导出按钮 and hands it
#          over while that step's N is not running: the reply list shows 「交接 导出按钮：<note>」
#          at once, gsdv starts the step N to prepare, its digest has the prepare note and the
#          handoff, its `show` lists the handoff in `awaiting_user` (with its age).
# draft    The prepared step N drafts its next step (submit development): pending, not run.
# done     The user opens it from the reply list and types done once: the handoff is settled
#          (「已确认 交接 …」), the submit runs (a development change of that step), the row goes.
# backlog  A second step 导入按钮 is handed over while its N hangs before connecting; gsdv quits.
#          After a restart the handoff is still in the list, gsdv prepares that N from its
#          startup backlog and the note arrives; after another restart and the user's open it
#          has arrived exactly once; done settles it.
# age      Alpha's row says 「已等 10 小时」 (the oldest item, d1).
# blocks   M holds c2, c3 and c4 waiting for d1: Alpha's row ends with 「d1 → 挡住 c2、c3 等 3 项」,
#          its hover lists 「d1 → 挡住 c2、c3、c4」 with the age; `show` gives the same blocks.
# Example: sh tests/e2e/third_party/nmk_handoff_awaiting.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require File.expand_path('tests/e2e/fixtures/nmk_for_user.rb')
require 'shellwords'
require 'timeout'
require 'digest'
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/nmk_attend.rb')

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

# Ns gsdv started to prepare since journal row `from`. Example: started(0) -> ["n-…-aaaaaa"].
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
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkForUser.args(args))
  abort "FAIL nmk #{args.join(' ')} as #{env['GSDV_AGENT_ID']}: #{err}" unless status.success?
  JSON.parse(out)
end

# Make an agent run `gsdv nmk ARGV` inside one turn of its own and return what it printed.
# Example: in_turn(n, ['submit', 'development', 'x']) -> {"status"=>0, ...}.
def in_turn(id, args)
  ran = prefix(id) + '.ran'
  File.delete(ran) if File.exist?(ran)
  File.write(prefix(id) + '.run', args.to_json)
  until_true("#{id} did not run #{args.first}") { JSON.parse(File.read(ran)) if File.exist?(ran) }
end

# Whether a screen line is the reply-list title row of `label` (its title cell, then the
# oldest item's age, then its count). Example: reply_row?("Alpha   已等 10 小时 1│…", 'Alpha') -> true.
def reply_row?(line, label)
  line.split('│').any? { |cell| cell.strip.sub(/\s+\d+\z/, '').sub(/\s+已等 .*\z/, '') == label && cell.strip.match?(/\d\z/) }
end

# The reply-list row pair of `label`: [title line, detail line], or nil while it is not shown.
# Example: reply_rows('Alpha') -> ["Alpha … 已等 10 小时 1", "d1  Alpha 的超时取多少？ … d1 → 挡住 …"].
def reply_rows(label, frame = screen)
  lines = frame.lines
  at = lines.index { |line| reply_row?(line, label) } or return nil
  [lines[at], lines[at + 1].to_s, at]
end

# Open an N's reply pane from the reply list and wait until the pane shows `text`.
# Example: open_reply('导出按钮', '待发出 · 输入 done 执行 1 项').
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
  tmux('send-keys', '-t', @pane, screen.include?('Typing is paused') ? 'Escape' : 'F7')
  until_true('the terminal did not close') { !screen.include?('[F7 Back]') }
end

# Type `done` once in the open N terminal and return the `done` journal row it wrote.
# Example: type_done(step)['items'] -> ["已确认 交接 …", …].
def type_done(id)
  from = journal.size
  tmux('send-keys', '-l', '-t', @pane, 'done')
  tmux('send-keys', '-t', @pane, 'Enter')
  until_true("#{id} did not run done") { journal.drop(from).find { |row| row['ev'] == 'done' && row['agent'] == id } }
end

# Open a node's Agent like the user: click the `>_` after its name in the tree.
# Example: open_node('flow').
def open_node(label)
  frame = until_true("no >_ for #{label}") { text = screen; text if text.match?(/#{Regexp.escape(label)}[^│]*>_/) }
  row = frame.lines.index { |line| line.match?(/#{Regexp.escape(label)}[^│]*>_/) }
  line = frame.lines[row]
  x = line.index('>_', line.index(label))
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
  sleep 1
  tmux('send-keys', '-t', @pane, 'F8') unless screen.include?('Charlie')
  tmux('send-keys', '-t', @pane, 'Home')
  3.times do
    break if screen.include?('Delta')
    tmux('send-keys', '-t', @pane, 'Right')
    sleep 0.3
  end
  until_true('the tree lacks Delta') { screen.include?('Delta') }
end

# Quit gsdv like the user (Ctrl+Q) and wait for its process to end.
def quit
  pid = tmux('display-message', '-p', '-t', @pane, '#{pane_pid}').to_i
  tmux('send-keys', '-t', @pane, 'C-q')
  until_true('gsdv did not quit', 30) do
    Process.kill(0, pid)
    false
  rescue Errno::ESRCH
    true
  end
  system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL)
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
  owners = steps.keys.each_with_index.to_h { |id, i| ["c#{i + 1}", "#{task}-#{id}"] }
  changes = owners.to_h do |id, source|
    [id, {source_n: source, manager: 'm1', kind: 'development', text: "#{id} work", workers: [], results: {}}]
  end
  # d1 was asked 10 hours and 5 minutes ago.
  asked = (Time.now.to_f * 1000).to_i - (10 * 60 + 5) * 60_000
  decisions = {d1: {source_n: alpha, manager: 'm1', worker: nil, change_id: 'c1', question: 'Alpha 的超时取多少？',
                    answer: nil, at: asked}}
  nmk = {enabled: false, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}, changes: changes, decisions: decisions}
  File.write(@store, {active: 0, language: 'chinese', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
  host_path = ENV.fetch('PATH').split(':').reject { |path| %w[codex claude].any? { |name| File.executable?(File.join(path, name)) } }
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{[bin, *host_path].join(':')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600',
         'GSDV_NMK_CONNECT_TIMEOUT_SECS=30', 'GSDV_NMK_PROVIDER_RETRY_SECS=1']
  launch(env)
  m1 = identity('m1')

  # handoff: the user's task N adds a step and hands it over; the step's N is not running.
  open_node('flow')
  t = identity(task)
  # The user talks to it, so its add-step and handoff act at once (an opened, silent N drafts them).
  say_to_n(@log, task)
  back
  File.write(File.join(root, 'step-export.md'), "点导出按钮的行为。\n\n### 需要验证如下\n#### 导出按钮 case\n点导出按钮，得到一份 CSV。\n")
  added = cli(t, 'spec', 'add-step', task, '--title', '导出按钮', '--file', File.join(root, 'step-export.md'))
  export = added.fetch('spec_id')
  note = '背景：从 Alpha 拆出导出按钮；下一步和用户定验收后提交开发'
  from = journal.size
  handed = cli(t, 'handoff', export, note)
  step_n = handed.fetch('node')
  row = until_true('OLD: no reply-list item for the handoff', 10) { rows = reply_rows('导出按钮'); rows if rows && rows[1].include?("交接 导出按钮：#{note[0, 8]}") }
  until_true('OLD: the handed-over N was not started to prepare', 15) { started(from).include?(step_n) }
  digest = received(step_n, "[交接 from #{task}]")
  abort "FAIL the prepare digest lacks the prepare note: #{digest}" unless digest.start_with?('[NMK prepare]') && digest.include?(note)
  shown = cli(t.merge('GSDV_AGENT_ID' => step_n, 'GSDV_NMK_TOKEN' => identity(step_n)['GSDV_NMK_TOKEN']), 'show')
  item = shown.fetch('awaiting_user').find { |i| i['kind'] == 'handoff' } or abort "FAIL show lacks the handoff: #{shown['awaiting_user']}"
  abort "FAIL show handoff #{item}" unless item['description'] == "Handoff 导出按钮：#{note}" && item['waited'] == 'waited <1 min'
  puts "PASS handoff: reply row #{row[1].split('│').map(&:strip).find { |c| c.include?('交接') }.inspect}; #{step_n} prepared; show: #{item['description']}"

  # draft: the prepared N drafts its next step.
  ran = in_turn(step_n, ['submit', 'development', '导出按钮：点按钮导出 CSV'])
  reply = (JSON.parse(ran['out']) rescue {})
  abort "FAIL the submit did not become a draft: #{ran}" unless ran['status'].zero? && reply['pending'] == true
  puts "PASS draft: #{reply['draft']}"

  # done: the user opens it from the reply list and types done once.
  open_reply('导出按钮', '待发出 · 输入 done 执行 1 项')
  row = type_done(step_n)
  settled = row['items'].find { |i| i.start_with?('已确认 交接 导出按钮：') }
  abort "FAIL done items #{row}" unless settled && row['items'].any? { |i| i.start_with?('已发出 ') } && row['kept'].empty?
  until_true('the handoff stayed in the ledger after done') { registry.dig('handoffs', step_n).to_a.empty? }
  change = until_true('no development change of the step') { registry['changes'].find { |_, c| c['source_n'] == step_n } }
  back
  until_true('the reply row stayed after done') { reply_rows('导出按钮').nil? }
  puts "PASS done: #{row['items'].join('；')}; change #{change[0]}"

  # backlog: a second handoff while that N hangs before connecting; restart.
  File.write(File.join(root, 'step-import.md'), "点导入按钮的行为。\n\n### 需要验证如下\n#### 导入按钮 case\n选一份 CSV 导入。\n")
  added = cli(t, 'spec', 'add-step', task, '--title', '导入按钮', '--file', File.join(root, 'step-import.md'))
  import = added.fetch('spec_id')
  File.write(File.join(@log, "hang-n-#{import.split('/').last}"), '')
  second = '背景：导入是导出的反向；先和用户定格式'
  from = journal.size
  import_n = cli(t, 'handoff', import, second).fetch('node')
  until_true('the hanging N was not started') { started(from).include?(import_n) }
  sleep 1
  abort 'FAIL the hanging N received the note' if digests(import_n).any? { |d| d.include?(second) }
  quit
  File.delete(File.join(@log, "hang-n-#{import.split('/').last}"))
  from = journal.size
  launch(env)
  until_true('the handoff left the list over the restart') { rows = reply_rows('导入按钮'); rows if rows && rows[1].include?('交接 导入按钮：') }
  until_true('the N was not prepared after the restart') { started(from).include?(import_n) }
  received(import_n, second)
  sleep 2
  quit
  from = journal.size
  launch(env)
  until_true('the handoff left the list over the second restart') { reply_rows('导入按钮') }
  sleep 2
  abort "FAIL an N that read its handoff was prepared again: #{started(from)}" if started(from).include?(import_n)
  open_reply('导入按钮', '[F7 Back]')
  identity(import_n)
  sleep 3
  count = digests(import_n).count { |d| d.include?(second) }
  abort "FAIL the handoff arrived #{count} times" unless count == 1
  row = type_done(import_n)
  abort "FAIL done #{row}" unless row['items'] == ["已确认 交接 导入按钮：#{second}"]
  until_true('the second handoff stayed') { registry.dig('handoffs', import_n).to_a.empty? }
  back
  puts 'PASS backlog: kept over two restarts, delivered once from the startup backlog of a prepare start, settled by done'

  # age + blocks: M holds three changes waiting for d1.
  m1 = identity('m1', m1.fetch('GSDV_NMK_TOKEN'))
  %w[c2 c3 c4].each { |c| cli(m1, 'block', c, "#{c} 等 Alpha 的超时", '--wait', 'd1') }
  title, detail, at = until_true('Alpha row lacks the blocks segment') do
    rows = reply_rows('Alpha')
    rows if rows && rows[1].include?('d1 → 挡住 c2、c3 等 3 项')
  end
  abort "FAIL Alpha row lacks its age: #{title}" unless title.include?('已等 10 小时')
  puts "PASS age: #{title.split('│').map(&:strip).find { |c| c.start_with?('Alpha') }.inspect}"
  hover(4, at + 2)
  tip = until_true('the detail hover lists no blocks') { text = screen; text if text.include?('d1 → 挡住 c2、c3、c4') }
  line = tip.lines.find { |l| l.include?('d1 → 挡住 c2、c3、c4') }
  abort "FAIL the tip lacks the age: #{line}" unless line.include?('已等 10 小时')
  hover(190, 3)
  # Alpha read d1 before the restarts and is not running: the user opens it to ask `show`.
  old = (JSON.parse(File.read(prefix(alpha) + '.json'))['GSDV_NMK_TOKEN'] rescue nil)
  open_reply('Alpha', '[F7 Back]')
  a = identity(alpha, old)
  shown = cli(m1.merge('GSDV_AGENT_ID' => alpha, 'GSDV_NMK_TOKEN' => a['GSDV_NMK_TOKEN']), 'show')
  item = shown.fetch('awaiting_user').find { |i| i['id'] == 'd1' }
  abort "FAIL show d1 #{item}" unless item && item['blocks'] == %w[c2 c3 c4] && item['waited'] == 'waited 10 h'
  puts "PASS blocks: row #{detail.split('│').map(&:strip).find { |c| c.include?('挡住') }.inspect}; hover #{line.strip.inspect}; show #{item['blocks']}"
ensure
  system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL)
  FileUtils.rm_rf(dir)
end
RUBY
