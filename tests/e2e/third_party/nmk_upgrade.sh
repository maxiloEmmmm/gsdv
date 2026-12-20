#!/bin/sh
# Upgrade hazards of an older NMK ledger, in the real TUI on a private tmux server with an isolated
# HOME / GSDV_STORE_PATH and the stub provider (nmk_provider.rb).
#
# Setup: the binary builds a real ledger (an N submits c1..c3, m1 gives them to new k1..k3, each
# gets its tree). gsdv quits (Ctrl+Q) and the store is aged into what an older gsdv left behind:
#   c1  k1's delivery sits in the removed Suite gate: `suite` {gate, k1, plan 0} plus its held
#       `suite` block item; k1 gave its tree up while held (`yielded`, cause held).
#   c2  k2 gave its tree up while idle (`yielded`, cause idle): nothing will bring it back.
#   c3  k3's worktree folder was deleted (the ledger entry stays) and k3 carries the breaker trip
#       "delivery failed 3 times: NMK delivery failed: No such file or directory (os error 2)".
# gsdv starts again with GSDV_NMK_MAX_WORKTREES=2.
#
# Rows (each prints OBSERVED with evidence and PASS/FAIL; the script exits 1 if any failed):
# a  the old Suite gate becomes an explicit next step: journal `suite_dropped` (c1, k1,
#    redeliver), c1 has no `suite` left; k1 is brought back with a tree and reads
#    「验收方式已更新」 for c1 plan 0, then acts on it (result with a --cmd case, exit 0); m1 reads
#    the one line 「[升级] c1 plan 0 …」; no stall names k1.
# b  the orphaned c2 is a stall: an N's `show` lists k2 with cause `unattended` (1 change) and
#    the TUI shows 「nobody is working on its change」.
# c  the phantom tree of k3 is dropped on load: journal `worktree_gone` (missing, breaker
#    cleared), k3 healthy again, rebuilt from nmk/… and started in its new folder (no breaker
#    row, no failed delivery). Then its folder is deleted while k3 runs and m1 tells it
#    something: the failed delivery drops the tree, k3 is rebuilt and gets the tell; no breaker.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; each row is one case on
# the aged-ledger scene, which every run sets up once): suite-gate-redeliver (a), orphan-stall (b),
# phantom-tree (c1 + c2, c2 needs the tree c1 rebuilt).
# NMK_UP_KEEP=1 keeps the scene. Example: sh tests/e2e/third_party/nmk_upgrade.sh [gsdv binary]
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
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'suite-gate-redeliver' => 'a: an old held Suite gate becomes k1\'s redeliver step (suite_dropped); k1 gets a tree back and acts; m1 reads one [升级] line',
  'orphan-stall' => 'b: an idle-yielded K with no tree is a stall: show lists it unattended, the TUI says nobody is working on it',
  'phantom-tree' => 'c: a deleted worktree folder is dropped on load (breaker cleared) and rebuilt; deleted while running, a tell rebuilds it',
})

# The breaker reason an older gsdv wrote for a K running in a deleted folder.
MISSING_TRIP = 'delivery failed 3 times: NMK delivery failed: No such file or directory (os error 2)'.freeze

# Stop with the screen (NMK_UP_KEEP=1 keeps tmux and the temp folder). Example: fail('no k1').
def fail(message)
  screen = (TmuxCapture.capture(@socket, 'nmk:0.0') rescue '')
  @keep = ENV['NMK_UP_KEEP'] == '1'
  warn "kept: socket #{@socket}, dir #{@tmp}" if @keep
  abort "FAIL: #{message}\nscreen:\n#{screen}"
end

# Record one row's verdict with its evidence. Example: judge('a', true, {note: true}, ['…']).
def judge(row, ok, facts, evidence)
  puts "OBSERVED #{row}: #{facts.to_json}"
  evidence.each { |line| puts "  #{line}" }
  puts "#{ok ? 'PASS' : 'FAIL'} #{row}"
  @failed << row unless ok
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

# Right-click the first line matching `pattern` and pick a menu item.
# Example: node_menu(/Tools >_/, 'Start agent').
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

# The private ledger. Example: registry['worktrees'].
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# Stub provider file prefix of an agent. Example: prefix('k1') + '.run'.
def prefix(id)
  File.join(@log, Digest::SHA256.hexdigest(id))
end

# The environment the stub provider of an agent recorded. Example: identity('m1')['GSDV_NMK_TOKEN'].
def identity(id, seconds = 30)
  until_true("provider #{id} did not start", seconds) { JSON.parse(File.read(prefix(id) + '.json')) if File.size?(prefix(id) + '.json') }
end

# The workspace journal. Example: journal.select { |row| row['ev'] == 'worktree_gone' }.
def journal
  path = File.join(@nmk_dir, 'events.jsonl')
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Journal rows of one event after `rows` rows. Example: since(rows, 'breaker').
def since(rows, event)
  journal.drop(rows).select { |row| row['ev'] == event }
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

# Run `gsdv nmk` as an agent; give [ok, reply]. Example: nmk(m1, 'show').
def nmk(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *args)
  [status.success?, status.success? ? JSON.parse(out) : err.strip]
end

# `nmk` that must succeed. Example: cli(m1, 'show').
def cli(scope, *args)
  ok, reply = nmk(scope, *args)
  fail("nmk #{args.join(' ')} as #{scope['GSDV_AGENT_ID']}: #{reply}") unless ok
  reply
end

# Run git without the user's global configuration. Example: git(dir, 'log', '-1').
def git(dir, *args)
  env = {'HOME' => @home, 'GIT_CONFIG_NOSYSTEM' => '1'}
  out, err, status = Open3.capture3(env, 'git', '-C', dir, *args)
  fail("git #{args.join(' ')} in #{dir}: #{err}") unless status.success?
  out
end

# Make an agent run `gsdv nmk ARGS` in a turn of its own; give its outcome or nil.
# Example: turn('k1', %w[show]) -> {"status"=>0, …}.
def turn(id, args, seconds = 20)
  File.delete(prefix(id) + '.ran') rescue nil
  publish_trigger(prefix(id) + '.run', args.to_json)
  within(seconds) { JSON.parse(File.read(prefix(id) + '.ran')) if File.size?(prefix(id) + '.ran') }
end

# The tree folder of a K. Example: tree('k1') -> ".../nmk/3f2a…/worktrees/k1".
def tree(id)
  File.join(@nmk_dir, 'worktrees', id)
end

# Whether the K's current provider process runs in its own tree (/tmp is a link on macOS).
# Example: in_tree?('k3') -> true.
def in_tree?(id)
  cwd = identity(id).fetch('cwd')
  File.exist?(tree(id)) && (File.realpath(cwd) rescue cwd) == File.realpath(tree(id))
end

# How many times an agent was started. Example: starts('k1') -> 1.
def starts(id)
  journal.count { |row| row['ev'] == 'start' && row['agent'] == id }
end

# Start gsdv in the private tmux server and wait for the canvas and the git check.
def launch
  tmux('new-session', '-d', '-x', '200', '-y', '50', '-c', @workspace, '-s', 'nmk', "exec #{@command}")
  @nmk_dir ||= until_true('NMK folder missing') do
    Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'spec')).map { |f| File.dirname(f) }.first
  end
  until_true('NMK canvas not shown') { screen.include?('[ ▤ ]') }
end

# Quit gsdv like the user (Ctrl+Q, the ledger is saved) and wait for its process to end.
def quit
  pid = tmux('display-message', '-p', '-t', 'nmk:0.0', '#{pane_pid}').to_i
  # gsdv and every agent it started exit before anything else happens: a stub still alive
  # would take a trigger meant for its successor.
  procs = E2eCleanup.tree(pid)
  tmux('send-keys', '-t', 'nmk:0.0', 'C-q')
  until_true('gsdv did not quit', 30) do
    Process.kill(0, pid)
    false
  rescue Errno::ESRCH
    true
  end
  E2eCleanup.wait_exited(procs)
  E2eCleanup.stop_tmux(@socket)
  Dir.glob(File.join(@log, '*.json')).each { |file| File.delete(file) }
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
# Short paths: agent Unix socket paths have a length limit (SUN_LEN).
@tmp = Dir.mktmpdir('gup', '/tmp')
@socket = "gsdv-nmk-upgrade-#{Process.pid}"
@failed = []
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
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = UP Fixture\n\temail = up@example.test\n")
  File.write(File.join(@workspace, 'gsdv-spec', 'r001.root.md'), "# Requirements\n\n意图：e2e\n\n目标分支：main\n")
  File.write(File.join(project, 'root.md'), "# App\n")
  File.write(File.join(project, 't001.task-tools.md'), "# Tools\n\n## [ ]aaaaaa Tools\nThree tools.\n\n### 需要验证如下\n#### Tools case {#t1a2}\n")
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  # One N per intent: the root's `意图：e2e` makes n-i-e2e the N of the Tools step.
  leaf = 'n-i-e2e'
  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: {enabled: true, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}}}]}.to_json)
  base_env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
              "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
              'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1',
              'GSDV_NMK_PARK_AFTER_SECS=600']
  @command = Shellwords.join([*base_env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  launch
  until_true('git check still running') { !screen.include?('Checking git') }

  # Setup: the intent's N, opened from the step and talked to by the user, submits three
  # development changes of the step; m1
  # gives each to a new K, which gets its tree and assignment.
  node_menu(/Tools >_/, 'Start agent')
  n = identity(leaf)
  input = prefix(leaf) + '.stdin'
  until_true('Tools terminal') do
    frame = screen
    row = frame.lines.index { |line| line.include?('Tools >_') }
    line = frame.lines[row] if row
    click_at(row, column(line, line[line.index('>_', line.index('Tools >_'))..]) + 1) if row
    sleep 0.5
    screen.include?('[F7 Back]')
  end
  tmux('send-keys', '-l', '-t', 'nmk:0.0', 'Submit the tools')
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  until_true('the N did not get the line') { File.binread(input).include?("Submit the tools\r".b) if File.exist?(input) }
  tmux('send-keys', '-t', 'nmk:0.0', 'F7')
  changes = (1..3).map { |i| cli(n, 'submit', 'development', 'aaaaaa', "Tool #{i}").fetch('change_id') }
  fail("changes #{changes}") unless changes == %w[c1 c2 c3]
  m1 = identity('m1')
  changes.each_with_index do |change, i|
    k = cli(m1, 'dispatch', change, "Build #{change}", '--plan', '0').fetch('worker_id')
    fail("dispatch #{change} -> #{k}") unless k == "k#{i + 1}"
    received(k, "assignment #{change} plan 0")
    until_true("#{k} tree") { registry.dig('worktrees', k, 'path') }
  end
  sleep 1
  quit

  # Age the ledger into what an older gsdv left behind (see the header).
  store = JSON.parse(File.read(@store))
  ledger = store.fetch('workspaces').first.fetch('nmk')
  branch = ->(change, k) { ledger.dig('changes', change, 'branches', k) || fail("no branch of #{k} on #{change}") }
  now = (Time.now.to_f * 1000).to_i
  c1 = ledger.fetch('changes').fetch('c1')
  c1['suite'] = {'purpose' => 'gate', 'worker' => 'k1', 'plan' => 0,
                 'head' => git(@workspace, 'rev-parse', branch.('c1', 'k1')).strip, 'branch' => branch.('c1', 'k1'),
                 'text' => 'Tool 1 done', 'reported' => {'p001/t1a2' => 'passed'}, 'state' => 'queued', 'attempt' => 3}
  c1['blocks'] = [{'id' => 4_281_810_491_492_791, 'action' => 'suite', 'since' => now - 60_000,
                   'reason' => "gate Suite produced no valid evidence after one automatic retry (environment problem?).\nInvalid: lease-acquire timed out"}]
  c1['suite_failures'] = ['Failed: t1a2: Failed (no evidence)']
  { 'k1' => %w[c1 held], 'k2' => %w[c2 idle] }.each do |k, (change, cause)|
    git(@workspace, 'worktree', 'remove', '--force', ledger.dig('worktrees', k, 'path'))
    ledger['worktrees'].delete(k)
    ledger['workers'][k]['yielded'] = {'change' => change, 'cause' => cause}
  end
  FileUtils.rm_rf(ledger.dig('worktrees', 'k3', 'path'))
  ledger['unhealthy'] = {'k3' => MISSING_TRIP}
  File.write(@store, JSON.pretty_generate(store))
  puts "SETUP aged ledger: worktrees #{ledger['worktrees'].keys}, yielded k1/k2, k3 folder deleted, c1 suite gate"

  @command = Shellwords.join([*base_env, 'GSDV_NMK_MAX_WORKTREES=2', @binary, 'tui', '--fps', '30', '--agent=codex'])
  rows = journal.size
  launch
  m1 = identity('m1')
  # The intent's N, opened by the user from the step, reads the stall lines with `show`.
  node_menu(/Tools >_/, 'Start agent')
  n = identity(leaf)
  # The latest stall list the journal recorded (`show` may be called only a few times a turn).
  stalls = -> { journal.reverse.find { |row| row['ev'] == 'stall' }&.fetch('stalls') || [] }

  # a. The old Suite gate becomes k1's next step; k1 comes back and acts; m1 hears one line.
  if E2eCases.run?('suite-gate-redeliver')
    dropped = within(20) { since(rows, 'suite_dropped').find { |row| row['change'] == 'c1' } }
    note = within(40) { digests('k1').find { |d| d.include?('验收方式已更新') } }
    k1_back = note && within(20) { in_tree?('k1') }
    File.write(File.join(tree('k1'), 'tool1.txt'), "tool 1\n") if k1_back
    git(tree('k1'), 'add', '-A') if k1_back
    git(tree('k1'), 'commit', '-q', '-m', 'tool 1') if k1_back
    acted = k1_back && turn('k1', ['result', 'c1', 'Tool 1 done under the new rules', '--plan', '0',
                                   '--case', 't1a2', '--cmd', 'test -f tool1.txt'])
    m1_line = within(40) { digests('m1').find { |d| d.include?('[升级] c1 plan 0') } }
    stalls_k1 = stalls.().select { |stall| stall['agent'] == 'k1' }
    facts_a = {dropped: dropped&.slice('agent', 'plan', 'next'), suite_left: registry.dig('changes', 'c1').key?('suite'),
               suite_blocks: registry.dig('changes', 'c1', 'blocks').to_a.count { |b| b['action'] == 'suite' },
               note: !note.nil?, note_scope: note.to_s.include?('c1 plan 0'), k1_in_tree: !!k1_back,
               acted: acted && acted['status'], m1_line: !m1_line.nil?, k1_stalls: stalls_k1.size}
    judge('a suite gate -> k1 redelivers', dropped && dropped['next'] == 'redeliver' && dropped['agent'] == 'k1' &&
            !facts_a[:suite_left] && facts_a[:suite_blocks].zero? && facts_a[:note] && facts_a[:note_scope] &&
            facts_a[:k1_in_tree] && facts_a[:acted] == 0 && facts_a[:m1_line] && stalls_k1.empty?,
          facts_a, ["k1 note: #{note.to_s.gsub("\n", ' ⏎ ')[/[^⏎]*验收方式已更新[^⏎]*/].to_s[0, 220]}",
                    "k1 result: #{acted.to_json[0, 300]}",
                    "m1 line: #{m1_line.to_s[/\[升级\][^\n]*/]}"])
  end

  # b. The orphaned c2: k2 is down without a tree, no mail, no hold: a stall line.
  if E2eCases.run?('orphan-stall')
    within(20) { stalls.().any? { |s| s['agent'] == 'k2' } }
    # What the N reads: one `show`.
    stall = cli(n, 'show').fetch('stalls', []).find { |s| s['agent'] == 'k2' }
    # The 待确认 column may cut the line's end.
    shown = within(20) { screen.include?('K2: nobody is working on') }
    journal_stall = journal.drop(rows).reverse.find { |row| row['ev'] == 'stall' && row['stalls'].any? { |s| s['agent'] == 'k2' } }
    facts_b = {cause: stall&.dig('cause'), changes: stall&.dig('changes'), shown: !!shown, journal: !journal_stall.nil?}
    judge('b orphaned c2 is a stall', facts_b == {cause: 'unattended', changes: 1, shown: true, journal: true},
          facts_b, ["stall: #{stall.to_json}",
                    "screen line: #{screen.lines.find { |l| l.include?('nobody is working') }.to_s.strip[0, 160]}"])
  end

  # c. k3's phantom tree is dropped on load, k3 healthy and rebuilt; then its folder goes while it
  # runs and a delivery to it rebuilds it instead of tripping the breaker.
  if E2eCases.run?('phantom-tree')
    gone = within(20) { since(rows, 'worktree_gone').find { |row| row['agent'] == 'k3' } }
    k3_back = within(40) { registry.dig('worktrees', 'k3') && File.directory?(tree('k3')) && in_tree?('k3') }
    k3_branch = k3_back && git(tree('k3'), 'symbolic-ref', '--short', 'HEAD').strip
    facts_c1 = {gone_missing: gone&.dig('missing'), breaker_cleared: gone&.dig('breaker_cleared'),
                unhealthy: registry.fetch('unhealthy', {}).key?('k3'), k3_in_tree: !!k3_back,
                on_branch: k3_branch == registry.dig('changes', 'c3', 'branches', 'k3'),
                breaker_rows: since(rows, 'breaker').count { |r| r['agent'] == 'k3' },
                failed_deliveries: since(rows, 'delivery_failed').count { |r| r['agent'] == 'k3' }}
    judge('c1 phantom tree dropped on load', facts_c1 == {gone_missing: true, breaker_cleared: true, unhealthy: false,
                                                          k3_in_tree: true, on_branch: true, breaker_rows: 0, failed_deliveries: 0},
          facts_c1, ["worktree_gone: #{gone.to_json}", "k3 branch: #{k3_branch}", "trees: #{registry['worktrees'].keys}"])

    sleep 2
    rows2 = journal.size
    before = starts('k3')
    FileUtils.rm_rf(tree('k3'))
    cli(m1, 'tell', 'k3', 'Interface note after the folder went', '--change', 'c3')
    regone = within(20) { since(rows2, 'worktree_gone').find { |row| row['agent'] == 'k3' } }
    restarted = within(40) { starts('k3') > before && File.directory?(tree('k3')) && in_tree?('k3') }
    told = within(40) { digests('k3').find { |d| d.include?('Interface note after the folder went') } }
    facts_c2 = {failed_deliveries: since(rows2, 'delivery_failed').count { |r| r['agent'] == 'k3' },
                gone_missing: regone&.dig('missing'), rebuilt: !!restarted, told: !told.nil?,
                tree_note: told.to_s.include?('is gone'),
                breaker_rows: since(rows2, 'breaker').count { |r| r['agent'] == 'k3' },
                unhealthy: registry.fetch('unhealthy', {}).key?('k3')}
    judge('c2 delivery to a deleted tree rebuilds it', facts_c2[:failed_deliveries] <= 1 && facts_c2[:gone_missing] == true &&
            facts_c2[:rebuilt] && facts_c2[:told] && facts_c2[:tree_note] && facts_c2[:breaker_rows].zero? && !facts_c2[:unhealthy],
          facts_c2, ["worktree_gone: #{regone.to_json}", "k3 digest: #{told.to_s.gsub("\n", ' ⏎ ')[0, 300]}"])
  end

  abort "FAIL rows: #{@failed.join('; ')}" unless @failed.empty?
  puts 'PASS all rows'
ensure
  unless @keep
    E2eCleanup.stop_tmux(@socket)
    E2eCleanup.remove_dir(@tmp)
  end
end
RUBY
