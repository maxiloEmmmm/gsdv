#!/bin/sh
# Prepare starts of N in the TUI on a private tmux server, with stub providers (nmk_provider.rb),
# an isolated HOME and GSDV_STORE_PATH. One task with five steps; the ledger already holds one
# open change for each of three steps. Nothing but the Alpha step N is opened by the user.
#
# Proves (each prints PASS):
# 1. Six Ns that are not running get a pending item each, of every kind: an escalation
#    (Charlie), a block item (Delta), a delivery to review (Echo), a report (Bravo), a request
#    (the task N) and a `request n-ws` (the workspace N). gsdv starts the first three at once
#    (journal `start`, `prepare started`) and queues the other three (`prepare queued`).
# 2. Each prepared N's first digest opens with `[NMK prepare]` and lists its pending item.
# 3. In a prepare turn `spec edit`, `request` and `accept` are refused with the prepare message,
#    while `answer` drafts (the draft waits in 待发出); each prepare turn's end gives its slot to
#    the next queued N, so no more than three are ever preparing.
# 4. The user opening a queued N (the task N) starts it at once, past the cap; its first digest
#    has its request and no prepare note.
# 5. Prepared Ns keep running after their prepare turn: no `stop`, their processes alive.
# Example: sh tests/e2e/third_party/nmk_n_prestart.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require 'shellwords'
require 'timeout'
require 'digest'

# Poll until the block returns a value. Example: until_true('m1 started') { File.exist?(path) }.
def until_true(label, seconds = 40)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  screen = (Open3.capture2('tmux', '-L', @socket, 'capture-pane', '-p', '-t', 'np:0.0').first rescue '')
  abort "FAIL timed out: #{label}\njournal:\n#{journal.last(40).map(&:to_json).join("\n") rescue ''}\nscreen:\n#{screen}"
end

# Run against the private tmux server only. Example: tmux('send-keys', '-t', 'np:0.0', 'F8').
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# The current screen. Example: screen.include?('Alpha').
def screen
  tmux('capture-pane', '-p', '-t', 'np:0.0')
end

# Wait for terminal text. Example: shown('Alpha').
def shown(text)
  until_true("missing #{text}") { screen.include?(text) }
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

# Journal rows of this workspace. Example: journal.select { |row| row['ev'] == 'prepare' }.
def journal
  path = Dir.glob(File.join(File.dirname(@store), '**', 'events.jsonl')).first
  path ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# `prepare` rows of one N, or of every N. Example: prepares('n-ws').map { |r| r['state'] }.
def prepares(id = nil)
  journal.select { |row| row['ev'] == 'prepare' && (id.nil? || row['agent'] == id) }
end

# Digests an agent received, one per provider handoff.
def digests(id)
  path = prefix(id) + '.messages'
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Wait for a digest containing text. Example: received('m1', 'recovery').
def received(id, text, seconds = 40)
  until_true("#{id} never received #{text.inspect}; got #{digests(id).inspect}", seconds) do
    digests(id).find { |digest| digest.include?(text) }
  end
end

# Run `gsdv nmk` as an agent. Example: cli(m1, 'escalate', 'c1', 'Which?').
def cli(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *args)
  abort "FAIL nmk #{args.join(' ')} as #{env['GSDV_AGENT_ID']}: #{err}" unless status.success?
  JSON.parse(out)
end

# Make an agent run `gsdv nmk ARGV` inside one turn of its own (Working ... Ready) and return
# what the command printed. Example: in_turn(n, ['answer', 'd1', 'x']) -> {"status"=>0, ...}.
def in_turn(id, args)
  ran = prefix(id) + '.ran'
  File.delete(ran) if File.exist?(ran)
  File.write(prefix(id) + '.run', args.to_json)
  until_true("#{id} did not run #{args.first}") { JSON.parse(File.read(ran)) if File.exist?(ran) }
end

# Right-click a visible label and pick a menu item. Example: node_menu('Alpha', 'Start agent').
def node_menu(label, item)
  frame = until_true("missing #{label}") { text = screen; text if text.include?(label) }
  tree = /#{Regexp.escape(label)} >_/
  row = frame.lines.index { |line| line.match?(tree) } || frame.lines.index { |line| line.include?(label) }
  x = frame.lines[row].index(label) + 2
  tmux('send-keys', '-l', '-t', 'np:0.0', "\e[<2;#{x};#{row + 1}M\e[<2;#{x};#{row + 1}m")
  entry = /(?<!→ )#{Regexp.escape(item)}/
  menu = until_true("menu lacks #{item}") { text = screen; text if text.match?(entry) }
  row = menu.lines.index { |line| line.match?(entry) }
  x = menu.lines[row].index(entry) + item.length / 2 + 1
  tmux('send-keys', '-l', '-t', 'np:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
end

# Open a node's Agent like the user: click the `>_` after its name in the tree.
# Example: open_node('flow').
def open_node(label)
  frame = until_true("no >_ for #{label}") { text = screen; text if text.match?(/#{Regexp.escape(label)}[^│]*>_/) }
  row = frame.lines.index { |line| line.match?(/#{Regexp.escape(label)}[^│]*>_/) }
  line = frame.lines[row]
  x = line.index('>_', line.index(label))
  # Columns count terminal cells; the tree's box characters are one cell each.
  tmux('send-keys', '-l', '-t', 'np:0.0', "\e[<0;#{x + 1};#{row + 1}M\e[<0;#{x + 1};#{row + 1}m")
end

# Run git in a directory as the user would. Example: git(@workspace, 'status').
def git(dir, *args)
  out, err, status = Open3.capture3({ 'HOME' => @home }, 'git', *args, chdir: dir)
  abort "FAIL git #{args.join(' ')}: #{err}" unless status.success?
  out
end

# Most Ns preparing at the same time, replayed from the journal's `prepare` rows.
# Example: started a, b, c, done a, started d -> 3.
def most_preparing
  running = []
  peak = 0
  prepares.each do |row|
    case row['state']
    when 'started' then running << row['agent']
    when 'done', 'opened' then running.delete(row['agent'])
    end
    peak = [peak, running.size].max
  end
  peak
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@socket = "gsdv-nmk-prestart-#{Process.pid}"
dir = Dir.mktmpdir('nmk-prestart', '/tmp')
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
  File.write(@workspace + '/gsdv-spec/r001.root.md', "# Requirements\n\n目标分支：main\n")
  File.write(project + '/root.md', "# Desktop\n")
  steps = { 'aaaaaa' => 'Alpha', 'bbbbbb' => 'Bravo', 'cccccc' => 'Charlie', 'dddddd' => 'Delta', 'eeeeee' => 'Echo' }
  body = steps.map { |id, name| "## [ ]#{id} #{name}\n\n#{name} 的行为。\n\n### 需要验证如下\n#### #{name} flow case {#c#{id[0]}01}\n" }.join("\n")
  File.write(project + '/t001.task-flow.md', "# Flow\n\n流程任务。\n\n#{body}")
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'config', 'user.name', 'NMK Fixture')
  git(@workspace, 'config', 'user.email', 'nmk@example.test')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  n = ->(step) { "n-root-r001-p001-t001-#{step}" }
  task = 'n-root-r001-p001-t001'
  alpha, bravo, charlie, delta, echo = %w[aaaaaa bbbbbb cccccc dddddd eeeeee].map(&n)
  # One open, undispatched change each for Charlie, Delta and Echo (their Ns are not running).
  change = ->(source, text) { {source_n: source, manager: 'm1', kind: 'development', text: text, workers: [], results: {}} }
  nmk = {enabled: false, managers: {m1: 'M1'},
         changes: {c1: change.(charlie, 'Charlie work'), c2: change.(delta, 'Delta work'), c3: change.(echo, 'Echo work')}}
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '180', '-y', '50', '-c', @workspace, '-s', 'np', "exec #{command}")
  shown('[Ctrl+Q]')
  tmux('send-keys', '-t', 'np:0.0', 'F8')
  tmux('send-keys', '-t', 'np:0.0', 'Home')
  %w[Right Right Right].each { |key| tmux('send-keys', '-t', 'np:0.0', key) }
  shown('Charlie')
  m1 = identity('m1')
  node_menu('Alpha', 'Start agent')
  a = identity(alpha)
  sleep 1
  abort "FAIL an N was prepared before any pending item: #{prepares}" unless prepares.empty?

  # 1. Six pending items of every kind for six Ns that are not running.
  question = cli(m1, 'escalate', 'c1', 'Charlie 的超时取多少？').fetch('decision_id')
  cli(m1, 'block', 'c2', '等部署环境就绪', '--user')
  cli(m1, 'review', 'c3', 'Echo 已完成，证据见集成目录', '--plan', '0')
  report = cli(m1, 'report', 'c1', 'bbbbbb', 'Bravo 的输入在空列表时报错').fetch('decision_id')
  request = cli(a, 'request', task, 'Flow 的契约加一行超时说明').fetch('decision_id')
  proposal = cli(a, 'request', 'n-ws', '新建 task：重试').fetch('decision_id')
  first = [charlie, delta, echo]
  queued = [bravo, task, 'n-ws']
  until_true('three Ns prepared, three queued') do
    states = prepares.map { |row| [row['agent'], row['state']] }
    first.all? { |id| states.include?([id, 'started']) } && queued.all? { |id| states.include?([id, 'queued']) }
  end
  first.each { |id| identity(id) }
  sleep 1
  starts = journal.select { |row| row['ev'] == 'start' }.map { |row| row['agent'] }
  abort "FAIL started #{starts}" unless (first - starts).empty? && (queued & starts).empty?
  abort "FAIL more than three preparing: #{prepares}" unless most_preparing == 3
  puts 'PASS 1: six non-running Ns get an escalation, a block, a delivery, a report, a request and a request n-ws; three start, three wait'

  # 2. Each prepared N's first digest opens with the prepare note and lists its item.
  { charlie => question, delta => 'c2 m1 需要你：等部署环境就绪', echo => 'delivery c3 round 1' }.each do |id, item|
    digest = received(id, item)
    abort "FAIL #{id} digest lacks the prepare note: #{digest}" unless digest.include?('[NMK prepare]')
  end
  puts 'PASS 2: each prepared N gets [NMK prepare] with its escalation, block item or delivery'

  # 4. The user opens the queued task N: it starts at once, past the cap, with no prepare note.
  open_node('flow')
  until_true('the task N did not start') { journal.any? { |row| row['ev'] == 'start' && row['agent'] == task } }
  opened = prepares(task).map { |row| row['state'] }
  abort "FAIL task N prepare rows #{opened}" unless opened == %w[queued opened]
  abort "FAIL the cap moved: #{prepares}" unless most_preparing == 3
  digest = received(task, "request #{request}")
  abort "FAIL the task N opened by the user got the prepare note: #{digest}" if digest.include?('[NMK prepare]')
  puts 'PASS 4: the user opens the queued task N; it starts at once with its request, no prepare note'

  # 3. Prepare turns: spec edit, request and accept are refused, answer drafts; each turn's end
  # gives its slot to the next queued N.
  old = File.join(root, 'old.md')
  new = File.join(root, 'new.md')
  File.write(old, 'Charlie 的行为。')
  File.write(new, 'Charlie 的行为（改）。')
  ran = in_turn(charlie, ['spec', 'edit', 'cccccc', '--old-file', old, '--new-file', new])
  abort "FAIL spec edit in a prepare turn: #{ran}" unless ran['status'] != 0 && ran['err'].include?('这一轮由 gsdv 开启')
  until_true('Bravo did not start after Charlie\'s prepare turn') { prepares(bravo).any? { |row| row['state'] == 'started' } }
  abort "FAIL Charlie's prepare did not end: #{prepares(charlie)}" unless prepares(charlie).any? { |row| row['state'] == 'done' && row['why'] == 'idle' }
  ran = in_turn(delta, ['request', task, 'Delta 要改契约'])
  abort "FAIL request in a prepare turn: #{ran}" unless ran['status'] != 0 && ran['err'].include?('这一轮由 gsdv 开启')
  until_true('n-ws did not start after Delta\'s prepare turn') { prepares('n-ws').any? { |row| row['state'] == 'started' } }
  ran = in_turn(echo, ['accept', 'c3', '1'])
  abort "FAIL accept in a prepare turn: #{ran}" unless ran['status'] != 0 && ran['err'].include?('这一轮由 gsdv 开启')
  abort "FAIL more than three preparing: #{prepares}" unless most_preparing == 3
  { bravo => report, 'n-ws' => proposal }.each do |id, decision|
    digest = received(id, decision)
    abort "FAIL #{id} digest lacks the prepare note: #{digest}" unless digest.include?('[NMK prepare]')
    ran = in_turn(id, ['answer', decision, '草稿：建议先确认'])
    abort "FAIL answer in #{id}'s prepare turn: #{ran}" unless ran['status'].zero? && JSON.parse(ran['out'])['pending']
    until_true("#{id} draft not saved") { registry.dig('drafts', id).to_a.any? }
  end
  until_true('every prepare turn ended') do
    [charlie, delta, echo, bravo, 'n-ws'].all? { |id| prepares(id).any? { |row| row['state'] == 'done' } }
  end
  abort "FAIL Charlie's question was answered without the user: #{registry.dig('decisions', question)}" if registry.dig('decisions', question, 'answer')
  puts 'PASS 3: prepare turns refuse spec edit, request and accept; answer drafts into 待发出; slots pass to queued Ns (at most 3)'

  # 5. Prepared Ns keep running.
  sleep 2
  prepared = [charlie, delta, echo, bravo, 'n-ws']
  stopped = journal.select { |row| row['ev'] == 'stop' && prepared.include?(row['agent']) }
  abort "FAIL prepared Ns stopped: #{stopped}" unless stopped.empty?
  prepared.each do |id|
    pid = File.readlines(prefix(id) + '.pids').last.to_i
    begin
      Process.kill(0, pid)
    rescue Errno::ESRCH
      abort "FAIL #{id} process #{pid} is gone"
    end
  end
  puts 'PASS 5: prepared Ns keep running after their prepare turn'
ensure
  system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL)
  FileUtils.rm_rf(dir)
end
RUBY
