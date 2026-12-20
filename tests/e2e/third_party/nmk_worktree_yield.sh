#!/bin/sh
# NMK worktree cap (O-47): a K idle with open, unheld work gives its worktree to a K queued for a
# slot, in the real TUI on a private tmux server with an isolated HOME / GSDV_STORE_PATH and the
# stub provider (nmk_provider.rb). GSDV_NMK_MAX_WORKTREES=2, GSDV_NMK_EVICT_IDLE_SECS=2.
#
# Each row prints OBSERVED with its evidence and compares it with EXPECT (PASS rN):
# r1  k1 and k2 work on c1 / c2 (uncommitted files, a progress turn each) and go idle; c3 goes to
#     a new k3: k1, idle longest, yields (journal worktree_yield, cause idle, for k3), its work is
#     the `wip (gsdv)` commit on its branch, it is neither parked nor stopped and the ledger marks
#     what it gave up; k3 gets the slot and its assignment.
# r2  k2 starts a turn that lasts the rest of the scene and k3 a long turn: c4's dispatch waits
#     for a K (no free K, no tree: journal dispatch_queued); neither busy K gives its tree up; once
#     k3's turn is over and it idled, gsdv starts a new k4 for c4 and k3 yields to it, k2 (still in
#     its turn) keeps its tree. (Deleted: a K holding a project lease,
#     a live `make lease-hold` child, keeping its tree although it idled longer, with journal
#     lease_holders. gsdv no longer scans for lease holders; k2's long turn only keeps it out of
#     the later choices, as its lease did.)
# r3  M tells the yielded k1: it queues for a tree again, gets the idle k4's, rebuilt from its
#     branch with its wip, starts there and reads the tell and the note that its worktree was
#     taken back while it was idle; the ledger mark is gone.
# r4  The user stops k1 (Stop agent) with new uncommitted work; M tells the yielded k3, which
#     queues: the stopped k1 (not running) yields to it, its work on its branch, still stopped.
#     The user starts k1 again (Start agent): it queues, gets k3's tree once k3 idled, rebuilt
#     with its work, and reads the note.
# r5  全部新会话 from the canvas menu (Ks holding open changes, some with a tree): the
#     confirmation appears; Cancel changes nothing; Confirm leaves no K in the ledger, their
#     trees gone and their branches kept, m1 started again in a new session (no resume) whose
#     first digest is its recovery summary, no N started, one fresh_sessions journal row, no
#     stall row.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them): idle-yield (r1),
# busy-keeps-tree (r2..r4, a sequence on r1's scene: r1 runs first as its setup) and
# fresh-sessions (r5: alone it dispatches c1 / c2 to k1 / k2 itself; in the full run it ends
# the r1..r4 scene). The old
# NMK_WY_ONLY=r1 still runs only r1 (to observe it on an older binary). NMK_WY_KEEP=1 keeps the
# scene on failure. Example: sh tests/e2e/third_party/nmk_worktree_yield.sh [gsdv binary]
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
require File.expand_path('tests/e2e/fixtures/lease_gate.rb')
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/nmk_tree.rb')
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'idle-yield' => 'r1: worktree cap 2; the K idle longest gives its tree (wip commit) to a new K, not parked/stopped',
  'busy-keeps-tree' => 'r2-r4 (after r1): busy Ks keep trees, a yielded K requeues and is rebuilt from its wip with a note, a stopped K yields too',
  'fresh-sessions' => 'r5: 全部新会话 asks first (Cancel changes nothing); Confirm removes every K and its tree, keeps branches, m1 restarts fresh with its recovery summary, no stall',
}, legacy: 'NMK_WY_ONLY', legacy_map: {'r1' => 'idle-yield'})

# Expected facts per row. Example: EXPECT[:r1][:yielded] -> 'k1'.
EXPECT = {
  r1: {yielded: 'k1', change: 'c1', for: 'k3', cause: 'idle', queued: false, k3_in_tree: true,
       k1_tree_gone: true, wip: true, parked: false, stopped: false, mark: {'change' => 'c1', 'cause' => 'idle'}},
  r2: {c4_waited: true, yields_while_busy: [], yielded: 'k3', for: 'k4', k2_tree: true, k4_in_tree: true},
  r3: {requeued: true, yielded_for_k1: 'k4', k1_in_tree: true, wip_kept: true, tell: true, note: true,
       note_branch: true, mark: nil},
  r4: {yielded: 'k1', for: 'k3', cause: 'idle', wip: true, still_stopped: true, started_queued: true,
       k1_in_tree: true, wip_kept: true, note: true, mark: nil},
  r5: {asked: true, cancel_kept: true, workers: [], trees_gone: true, branches_kept: true, journal_rows: 1,
       m1_restarted: true, m1_resumed: false, recovery: true, n_started: [], stalls: []},
}.freeze

# Print the screen and stop (NMK_WY_KEEP=1 keeps tmux and the temp folder).
# Example: fail('k3 never started').
def fail(message)
  screen = (TmuxCapture.capture(@socket, 'nmk:0.0') rescue '')
  @keep = ENV['NMK_WY_KEEP'] == '1'
  warn "kept: socket #{@socket}, dir #{@tmp}" if @keep
  abort "FAIL: #{message}\nscreen:\n#{screen}"
end

# Print a row's observed facts with evidence and compare them with EXPECT.
# Example: judge(:r1, {yielded: 'k1', …}, ['yield row: …']).
def judge(row, facts, evidence)
  puts "OBSERVED #{row}: #{facts.to_json}"
  evidence.each { |line| puts "  #{line}" }
  want = EXPECT.fetch(row)
  diff = want.reject { |key, value| facts[key] == value }
  fail("#{row} differs: want #{diff.to_json}, got #{facts.slice(*diff.keys).to_json}") unless diff.empty?
  puts "PASS #{row}"
end

# Poll until the block returns a truthy value. Example: until_true('x') { File.exist?(path) }.
def until_true(label, seconds = 30)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  fail("timed out: #{label}")
end

# Poll like until_true, but give nil on timeout (an observation, not a failure).
# Example: within(10) { registry.dig('worktrees', 'k3') } -> nil when k3 never got a tree.
def within(seconds)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  nil
end

# Run tmux against the private server. Example: tmux('send-keys', '-t', 'nmk:0.0', 'F8').
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# The pane's finished frame. Example: screen.include?('Keyboard').
def screen
  TmuxCapture.capture(@socket, 'nmk:0.0')
end

# Terminal column of a text in a line (wide characters take two cells). Example: column('中a', 'a') -> 2.
def column(line, text)
  line[0, line.index(text)].each_char.sum do |char|
    code = char.ord
    code.between?(0x1100, 0x115F) || code.between?(0x2E80, 0xA4CF) || code.between?(0xAC00, 0xD7A3) ||
      code.between?(0xF900, 0xFAFF) || code.between?(0xFE30, 0xFE4F) || code.between?(0xFF00, 0xFF60) ? 2 : 1
  end
end

# Click a cell with a mouse button (0 left, 2 right). Example: click_at(3, 10, 2).
def click_at(row, x, button = 0)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<#{button};#{x};#{row + 1}M\e[<#{button};#{x};#{row + 1}m")
end

# The NMK tree (tests/e2e/fixtures/nmk_tree.rb) on the private server: rows are found by
# unfolding. Example: nmk_tree.menu('Tools', 'Start agent').
def nmk_tree
  @nmk_tree ||= NmkTree.new(@socket, 'nmk:0.0', ->(message) { fail(message) })
end

# Right-click the first line matching `pattern` and pick a menu item.
# Example: node_menu(/(?<=\A\S )K1\b/, 'Stop agent').
def node_menu(pattern, item)
  frame = until_true("missing #{pattern.inspect}") { text = screen; text if text.lines.any? { |line| line.match?(pattern) } }
  row = frame.lines.index { |line| line.match?(pattern) }
  line = frame.lines[row]
  click_at(row, column(line, line[pattern]) + 2, 2)
  entry = ->(text) { text.include?(item) && !text.include?("→ #{item}") }
  menu = until_true("menu lacks #{item}") { text = screen; text if text.lines.any?(&entry) }
  at = menu.lines.index(&entry)
  click_at(at, column(menu.lines[at], item) + item.length / 2 + 1)
end

# Right-click the canvas overflow control and pick an item of its menu.
# Example: canvas_menu('New sessions for all') (the palette clips long captions).
def canvas_menu(item)
  node_menu(/\[…\]/, item)
end

# Click a button of the open confirmation. Example: confirm_button('[Cancel]').
def confirm_button(label)
  both = ->(line) { line.include?('[Confirm]') && line.include?('[Cancel]') }
  frame = until_true('confirmation buttons missing') { text = screen; text if text.lines.any?(&both) }
  row = frame.lines.index(&both)
  click_at(row, column(frame.lines[row], label) + 2)
end

# The private ledger. Example: registry['worktrees'].
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# Stub provider file prefix of an agent. Example: prefix('k1') + '.run'.
def prefix(id)
  File.join(@log, Digest::SHA256.hexdigest(id))
end

# The environment the stub provider of an agent recorded. Example: identity('m1')['GSDV_NMK_TOKEN'].
def identity(id)
  until_true("provider #{id} did not start") { JSON.parse(File.read(prefix(id) + '.json')) if File.size?(prefix(id) + '.json') }
end

# The workspace journal. Example: journal.select { |row| row['ev'] == 'worktree_yield' }.
def journal
  path = File.join(@nmk_dir, 'events.jsonl')
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Digests an agent received. Example: digests('k1').last.
def digests(id)
  path = prefix(id) + '.messages'
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Wait for a digest containing text. Example: received('k1', 'assignment c1').
def received(id, text, seconds = 30)
  until_true("#{id} never received #{text.inspect}; got #{digests(id).last(3).inspect}", seconds) do
    digests(id).find { |digest| digest.include?(text) }
  end
end

# Run `gsdv nmk` as an agent; stop on failure. Example: cli(m1, 'show').
def cli(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *args)
  fail("nmk #{args.join(' ')} as #{env['GSDV_AGENT_ID']}: #{err}") unless status.success?
  JSON.parse(out)
end

# Run git without the user's global configuration. Example: git(dir, 'log', '-1').
def git(dir, *args)
  env = {'HOME' => @home, 'GIT_CONFIG_NOSYSTEM' => '1'}
  out, err, status = Open3.capture3(env, 'git', '-C', dir, *args)
  fail("git #{args.join(' ')} in #{dir}: #{err}") unless status.success?
  out
end

# A file as committed on a branch, or nil while it is not there.
# Example: committed('nmk/c1', 'k1-wip.txt') -> "k1 half done\n".
def committed(branch, file)
  out, _, status = Open3.capture3({'HOME' => @home, 'GIT_CONFIG_NOSYSTEM' => '1'}, 'git', '-C', @workspace,
                                  'show', "#{branch}:#{file}")
  status.success? ? out : nil
end

# Journal rows written after `rows` rows. Example: since(rows, 'worktree_yield').
def since(rows, event)
  journal.drop(rows).select { |row| row['ev'] == event }
end

# The tree folder of a K. Example: tree('k1') -> ".../nmk/3f2a…/worktrees/k1".
def tree(id)
  File.join(@nmk_dir, 'worktrees', id)
end

# The K's working directory as its current provider process reports it, resolved (/tmp is a
# link on macOS). Example: cwd('k3') -> "/private/tmp/gwy…/worktrees/k3".
def cwd(id)
  File.realpath(identity(id).fetch('cwd')) rescue identity(id).fetch('cwd')
end

# Whether the K's provider process runs in its own tree. Example: in_tree?('k3') -> true.
def in_tree?(id)
  File.exist?(tree(id)) && cwd(id) == File.realpath(tree(id))
end

# Wait until an agent's provider process started again after `before` starts. Example:
# restarted('k1', 2).
def restarted(id, before, seconds = 40)
  within(seconds) { journal.count { |row| row['ev'] == 'start' && row['agent'] == id } > before }
end

# How many times an agent was started. Example: starts('k1') -> 1.
def starts(id)
  journal.count { |row| row['ev'] == 'start' && row['agent'] == id }
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
# Short paths: agent Unix socket paths have a length limit (SUN_LEN).
@tmp = Dir.mktmpdir('gwy', '/tmp')
@socket = "gsdv-nmk-yield-#{Process.pid}"
begin
  root = File.join(@tmp, 'r')
  @workspace = File.join(root, 'ws')
  @log = File.join(root, 'providers')
  @store = File.join(root, 'store', 'store.json')
  @home = File.join(root, 'home')
  @binary = File.join(root, 'gsdv')
  bin = File.join(root, 'bin')
  project = File.join(@workspace, 'gsdv-spec', 'ps', 'p001.app')
  FileUtils.mkdir_p([project, @log, File.dirname(@store), @home, bin], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = WY Fixture\n\temail = wy@example.test\n")
  # 仓库兜底意图 e2e（一条意图线一个 M：没有意图的提交会挂起），store 里这条线归 m1。
  File.write(File.join(@workspace, 'gsdv-spec', 'r001.root.md'), "# Requirements\n\n意图：e2e\n\n目标分支：main\n")
  File.write(File.join(project, 'root.md'), "# App\n")
  File.write(File.join(project, 't001.task-tools.md'), "# Tools\n\n## [ ]aaaaaa Tools\nFour tools.\n\n### 需要验证如下\n#### Tools case {#t1a2}\n")
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  # One N per intent: n-i-e2e is the N of the Tools step.
  leaf = 'n-i-e2e'
  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: {enabled: true, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}}}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1',
         'GSDV_NMK_PARK_AFTER_SECS=600', 'GSDV_NMK_MAX_WORKTREES=2', 'GSDV_NMK_EVICT_IDLE_SECS=2']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '200', '-y', '50', '-c', @workspace, '-s', 'nmk', "exec #{command}")
  @nmk_dir = until_true('NMK folder missing') do
    Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'spec')).map { |f| File.dirname(f) }.first
  end
  until_true('NMK canvas not shown') { screen.include?('[ ▤ ]') }
  until_true('git check still running') { !screen.include?('Checking git') }

  # The intent's N, opened from the step and talked to by the user, submits four development
  # changes of the step.
  nmk_tree.menu('Tools', 'Start agent')
  n = identity(leaf)
  input = prefix(leaf) + '.stdin'
  until_true('Tools terminal') do
    nmk_tree.open_n('Tools')
    sleep 0.5
    screen.include?('[F7 Back]')
  end
  tmux('send-keys', '-l', '-t', 'nmk:0.0', 'Submit the tools')
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  until_true('the N did not get the line') { File.binread(input).include?("Submit the tools\r".b) if File.exist?(input) }
  tmux('send-keys', '-t', 'nmk:0.0', 'F7')
  changes = (1..4).map { |i| cli(n, 'submit', 'development', 'aaaaaa', "Tool #{i}").fetch('change_id') }
  fail("changes #{changes}") unless changes == %w[c1 c2 c3 c4]
  m1 = identity('m1')
  puts 'PASS setup: c1..c4 submitted'

  # fresh-sessions alone needs only Ks with open work, some with a tree: k1 / k2 on c1 / c2.
  fresh_only = !E2eCases.any?('idle-yield', 'busy-keeps-tree')
  if fresh_only
    %w[c1 c2].each_with_index do |change, i|
      k = cli(m1, 'dispatch', change, "Build #{change}", '--plan', '0').fetch('worker_id')
      fail("dispatch #{change} -> #{k}") unless k == "k#{i + 1}"
      received(k, "assignment #{change} plan 0")
      File.write(File.join(until_true("#{k} tree") { registry.dig('worktrees', k, 'path') }, "#{k}-wip.txt"), "#{k} half done\n")
    end
  end
  unless fresh_only
  # r1. k1 and k2 idle with open, unheld work fill both slots; c3's K needs one.
  %w[c1 c2].each_with_index do |change, i|
    k = cli(m1, 'dispatch', change, "Build #{change}", '--plan', '0').fetch('worker_id')
    fail("dispatch #{change} -> #{k}") unless k == "k#{i + 1}"
    received(k, "assignment #{change} plan 0")
    File.write(File.join(until_true("#{k} tree") { registry.dig('worktrees', k, 'path') }, "#{k}-wip.txt"), "#{k} half done\n")
    take_turn(prefix(k))
    sleep 0.5
  end
  sleep 2.5
  rows = journal.size
  fail('dispatch of c3') unless cli(m1, 'dispatch', 'c3', 'Build c3', '--plan', '0').fetch('worker_id') == 'k3'
  yielded = within(15) { since(rows, 'worktree_yield').first }
  k3_tree = within(15) { registry.dig('worktrees', 'k3', 'path') }
  k3_started = k3_tree && within(15) { digests('k3').any? { |d| d.include?('assignment c3 plan 0') } }
  branch = registry.dig('changes', 'c1', 'branches', 'k1')
  wip_ok = k3_tree && within(10) do
    git(@workspace, 'log', '-1', '--format=%s', branch).strip == 'wip (gsdv)' &&
      git(@workspace, 'show', "#{branch}:k1-wip.txt") == "k1 half done\n"
  end
  judge(:r1, {yielded: yielded&.dig('agent'), change: yielded&.dig('change'), for: yielded&.dig('for'),
              cause: yielded&.dig('cause'), queued: since(rows, 'worktree_queued').any? { |row| row['agent'] == 'k3' } && !k3_tree,
              k3_in_tree: !!(k3_started && in_tree?('k3')), k1_tree_gone: !File.exist?(tree('k1')),
              wip: !!wip_ok, parked: !!registry.dig('workers', 'k1', 'parked'),
              stopped: !!registry.dig('agent_configs', 'k1', 'stopped'), mark: registry.dig('workers', 'k1', 'yielded')},
        ["yield row: #{yielded.to_json}", "queued rows: #{since(rows, 'worktree_queued').to_json}",
         "k3 cwd: #{cwd('k3') rescue nil}, k3 started: #{!!k3_started}", "trees: #{registry['worktrees'].to_h.keys}", "k1 branch #{branch} head: #{git(@workspace, 'log', '-1', '--format=%s', branch).strip}"])
  end
  # r2..r4 build on r1's scene (k3 holds a tree, k1 yielded): busy-keeps-tree runs r1 first.
  if E2eCases.run?('busy-keeps-tree')

  # r2. k2 runs a turn for the rest of the scene, k3 a long turn; c4's K queues until k3 idled.
  received('k3', 'assignment c3 plan 0')
  sleep 1
  rows = journal.size
  # k2's turn outlasts r2..r4 (it ends with the tmux server at cleanup).
  publish_trigger(prefix('k2') + '.busy', '300')
  publish_trigger(prefix('k3') + '.busy', '8')
  %w[k2 k3].each { |k| until_true("#{k} did not start its long turn") { since(rows, 'busy').any? { |row| row['agent'] == k } } }
  sleep 2.5
  reply4 = cli(m1, 'dispatch', 'c4', 'Build c4', '--plan', '0')
  fail("dispatch of c4: #{reply4}") unless reply4['queued'] && reply4['worker_id'].nil?
  queued = until_true('c4 did not wait for a K') { since(rows, 'dispatch_queued').find { |row| row['change'] == 'c4' } }
  sleep 3
  while_busy = since(rows, 'worktree_yield').map { |row| row['agent'] }
  until_true('k3 long turn did not end', 20) { File.exist?(prefix('k3') + '.busy-done') }
  yielded = within(20) { since(rows, 'worktree_yield').first }
  k4_in = within(20) { registry.dig('worktrees', 'k4') && digests('k4').any? { |d| d.include?('assignment c4 plan 0') } }
  judge(:r2, {c4_waited: !queued.nil?, yields_while_busy: while_busy,
              yielded: yielded&.dig('agent'), for: yielded&.dig('for'), k2_tree: !registry.dig('worktrees', 'k2').nil?,
              k4_in_tree: !!(k4_in && in_tree?('k4'))},
        ["queued row: #{queued.to_json}", "yield row: #{yielded.to_json}", "trees: #{registry['worktrees'].to_h.keys}"])

  # r3. M tells k1: it queues again and gets the idle k4's tree, rebuilt with its wip. Like a
  # real K, k4 works a turn after its assignment (the stub takes no turn for a digest alone).
  take_turn(prefix('k4'))
  sleep 2.5
  rows = journal.size
  before = starts('k1')
  cli(m1, 'tell', 'k1', 'Interface note: the window opened, go on', '--change', 'c1')
  requeued = within(10) { journal.drop(rows).find { |row| %w[worktree_queued worktree_prepare].include?(row['ev']) && row['agent'] == 'k1' } }
  yielded = within(20) { since(rows, 'worktree_yield').first }
  back = restarted('k1', before)
  told = within(30) { digests('k1').find { |d| d.include?('Interface note: the window opened') } }
  judge(:r3, {requeued: !requeued.nil?, yielded_for_k1: yielded && yielded['for'] == 'k1' ? yielded['agent'] : yielded&.dig('agent'),
              k1_in_tree: !!(back && in_tree?('k1')),
              wip_kept: File.exist?(File.join(tree('k1'), 'k1-wip.txt')) && File.read(File.join(tree('k1'), 'k1-wip.txt')) == "k1 half done\n",
              tell: !told.nil?, note: told.to_s.include?('Your worktree was taken back while you were idle'),
              note_branch: told.to_s.include?(branch), mark: registry.dig('workers', 'k1', 'yielded')},
        ["requeue row: #{requeued.to_json}", "yield row: #{yielded.to_json}",
         "k1 digest: #{told.to_s.gsub("\n", ' ⏎ ')[0, 500]}"])

  # r4. The user stops k1; the yielded k3 is told something and takes the stopped k1's tree.
  File.write(File.join(tree('k1'), 'k1-more.txt'), "k1 more\n")
  sleep 2.5
  node_menu(/(?<=\A\S )K1\b/, 'Stop agent')
  until_true('k1 was not stopped') { registry.dig('agent_configs', 'k1', 'stopped') }
  rows = journal.size
  cli(m1, 'tell', 'k3', 'Interface note for k3', '--change', 'c3')
  yielded = within(20) { since(rows, 'worktree_yield').first }
  wip = within(10) { committed(branch, 'k1-more.txt') == "k1 more\n" }
  k3_back = within(30) { registry.dig('worktrees', 'k3') && digests('k3').any? { |d| d.include?('Interface note for k3') } }
  still_stopped = registry.dig('agent_configs', 'k1', 'stopped') == true
  # The user starts k1 again: it queues and gets k3's tree once k3 worked a turn and idled.
  take_turn(prefix('k3')) if k3_back
  sleep 1
  rows2 = journal.size
  before = starts('k1')
  seen = digests('k1').size
  node_menu(/(?<=\A\S )K1\b/, 'Start agent')
  started_queued = within(10) { journal.drop(rows2).find { |row| %w[worktree_queued worktree_prepare].include?(row['ev']) && row['agent'] == 'k1' } }
  back = restarted('k1', before)
  note = within(30) { digests('k1').drop(seen).find { |d| d.include?('Your worktree was taken back while you were idle') } }
  judge(:r4, {yielded: yielded&.dig('agent'), for: yielded&.dig('for'), cause: yielded&.dig('cause'), wip: !!wip,
              still_stopped: still_stopped, started_queued: !started_queued.nil?, k1_in_tree: !!(back && in_tree?('k1')),
              wip_kept: File.exist?(File.join(tree('k1'), 'k1-more.txt')), note: !note.nil?,
              mark: registry.dig('workers', 'k1', 'yielded')},
        ["yield row (stopped k1): #{yielded.to_json}", "k3 back in a tree: #{!!k3_back}",
         "start queue row: #{started_queued.to_json}", "yields after start: #{since(rows2, 'worktree_yield').to_json}"])
  end

  # r5. 全部新会话: asked first; Cancel keeps everything; Confirm removes every K and its tree.
  if E2eCases.run?('fresh-sessions')
    ks = registry['workers'].keys
    fail('no K before 全部新会话') if ks.empty?
    trees = ks.select { |k| File.exist?(tree(k)) }
    fail('no K holds a tree before 全部新会话') if trees.empty?
    branches = registry['changes'].values.flat_map { |change| change.fetch('branches', {}).values }.uniq
    rows = journal.size
    canvas_menu('New sessions for all')
    asked = !within(10) { screen.include?('stop every N, M and K') }.nil?
    confirm_button('[Cancel]')
    until_true('confirmation stayed open after Cancel') { !screen.include?('stop every N, M and K') }
    # Cancel returns to the palette under it; Escape closes that too.
    tmux('send-keys', '-t', 'nmk:0.0', 'Escape')
    until_true('palette stayed open') { !screen.include?('┌ Quick actions') }
    sleep 1.5
    cancel_kept = registry['workers'].keys == ks && trees.all? { |k| File.exist?(tree(k)) } &&
                  since(rows, 'fresh_sessions').empty? && since(rows, 'stop').empty?
    m1_starts = starts('m1')
    m1_sessions = File.readlines(prefix('m1') + '.sessions').size
    m1_seen = digests('m1').size
    canvas_menu('New sessions for all')
    until_true('confirmation did not open again') { screen.include?('stop every N, M and K') }
    confirm_button('[Confirm]')
    until_true('K still in the ledger') { registry['workers'].to_h.empty? }
    trees_gone = !within(20) { trees.none? { |k| File.exist?(tree(k)) } }.nil?
    back = restarted('m1', m1_starts)
    session = within(20) { line = File.readlines(prefix('m1') + '.sessions').drop(m1_sessions).first; line && JSON.parse(line) }
    recovery = within(30) { digests('m1').drop(m1_seen).first }
    sleep 3
    stalls = since(rows, 'stall').flat_map { |row| row.fetch('stalls', []) }
    branches_kept = branches.all? { |name| !git(@workspace, 'branch', '--list', name).strip.empty? }
    fresh = since(rows, 'fresh_sessions')
    # Ns are only stopped: the user starts the one they want.
    n_started = since(rows, 'start').map { |row| row['agent'] }.select { |id| id.start_with?('n-') }
    judge(:r5, {asked: asked, cancel_kept: cancel_kept, workers: registry['workers'].to_h.keys,
                trees_gone: trees_gone, branches_kept: branches_kept, journal_rows: fresh.size,
                m1_restarted: !!back, m1_resumed: session&.fetch('resumed'),
                recovery: recovery.to_s.include?('[NMK recovery for m1]'), n_started: n_started, stalls: stalls},
          ["Ks #{ks}, trees #{trees}, branches #{branches}", "journal: #{fresh.to_json}",
           "m1 session: #{session.to_json}", "m1 first digest: #{recovery.to_s.gsub("\n", ' ⏎ ')[0, 300]}",
           "trees now: #{registry['worktrees'].to_h.keys}"])
  end
  puts 'PASS all rows'
ensure
  unless @keep
    E2eCleanup.stop_tmux(@socket)
    E2eCleanup.remove_dir(@tmp)
  end
end
RUBY
