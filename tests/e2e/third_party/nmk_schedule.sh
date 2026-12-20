#!/bin/sh
# gsdv picks the K of every dispatch and orders the waiting work (M only writes the assignment),
# in the real TUI on a private tmux server with an isolated HOME / GSDV_STORE_PATH and the stub
# provider (nmk_provider.rb). Each row runs in its own gsdv (its own caps) and prints OBSERVED
# with its evidence, then compares it with EXPECT (PASS row).
#
# a  k1 works on c1 in a long turn (no worktree cap, free disk): M dispatches c2, c3, c4 without
#    naming a K and gsdv starts k2, k3, k4 for them (no `queued_behind`, each gets its assignment).
# b  One worktree (GSDV_NMK_MAX_WORKTREES=1), k1 on c1; c2 (nobody waits on it) is dispatched
#    before c3, which c4 waits on (M's `block c4 --wait c3`); both wait. The N cancels c1: k1
#    takes c3 first.
# c  k1 holds c1, k2 holds c2; the N cancels c1 (k1 free) and amends c2 (k2's work void, k2
#    free too). M dispatches c2 plan 1 without naming a K: it goes to k2, which holds c2's branch,
#    and its own tree moves to plan 1 in place. Every scene reaches its folder through a symlink
#    (a symlinked home or macOS /tmp): git lists k2's tree resolved, and the old gsdv took it for
#    an external worktree (journal worktree_failed, c2 blocked).
# d  No concurrency cap: five ready changes get five Ks that all start at once (nothing waits
#    for a K).
# e  A multi-line digest reaches k1 as the one line `消息在 /tmp/gsdv/<workspace hash>/<id>.agent.md`;
#    that file holds the whole digest with mode 0600, and once its mtime is a day old the NMK
#    tick deletes it (younger files stay).
#
# On a gsdv without these rules (M had to pick: `--to K` / `--new`), a dispatch without a K is
# refused; rows a, b and d then fall back to what M did in the replays (pile onto k1, or
# `--new`) so the row shows what happens; row c has no fallback (gsdv picks nothing).
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; the old NMK_SCHED_ONLY=a|b|c|d
# still works): spawn-for-busy (a), dependee-first (b), amend-same-k (c), ready-all-start (d),
# digest-file (e).
# NMK_SCHED_KEEP=1 keeps the scene on failure.
# Example: sh tests/e2e/third_party/nmk_schedule.sh [gsdv binary]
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
require File.expand_path('tests/e2e/fixtures/xxh3.rb')

E2eCases.declare({
  'spawn-for-busy' => 'a: dispatches with no K while k1 is busy start new Ks (no queued_behind)',
  'dependee-first' => 'b: one worktree; the change another waits on gets the freed K first',
  'amend-same-k' => 'c: after an amend, a dispatch naming no K returns to the K holding the branch, tree moves in place',
  'ready-all-start' => 'd: five ready changes get five Ks that start at once',
  'digest-file' => 'e: a multi-line digest arrives as one line naming a 0600 file; the tick sweeps a day-old file',
}, legacy: 'NMK_SCHED_ONLY', legacy_map: {'a' => 'spawn-for-busy', 'b' => 'dependee-first', 'c' => 'amend-same-k', 'd' => 'ready-all-start'})

# Expected facts per row. Example: EXPECT[:a][:workers] -> ['k2', 'k3', 'k4'].
EXPECT = {
  a: {workers: %w[k2 k3 k4], queued_behind: [], started: true},
  b: {waiting: %w[c2 c3], k1_next: 'c3', c2_left_waiting: true},
  c: {refused: false, worker: 'k2', assignment: true, branch_kept: true, tree_failed: [], tree_plan: 1},
  d: {workers: %w[k1 k2 k3 k4 k5], all_started: true, waited_for_k: false},
}.freeze

# The refusal a gsdv without these rules gives a dispatch that names no K.
OLD_REFUSAL = 'needs --to K or --new'

# Print the screen and stop (NMK_SCHED_KEEP=1 keeps tmux and the temp folder).
# Example: fail('k3 never started').
def fail(message)
  screen = (TmuxCapture.capture(@socket, 'nmk:0.0') rescue '')
  @keep = ENV['NMK_SCHED_KEEP'] == '1'
  warn "kept: socket #{@socket}, dir #{@tmp}" if @keep
  abort "FAIL: #{message}\nscreen:\n#{screen}"
end

# Print a row's observed facts with evidence and compare them with EXPECT.
# Example: judge(:a, {workers: […]}, ['reply: …']).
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
# Example: within(5) { digests('k3').any? } -> nil when k3 got nothing.
def within(seconds)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  nil
end

# Run tmux against the private server. Example: tmux('send-keys', '-t', 'nmk:0.0', 'F7').
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# The pane's finished frame. Example: screen.include?('Tools').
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

# The private ledger. Example: registry['changes']['c1'].
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# Stub provider file prefix of an agent. Example: prefix('k1') + '.busy'.
def prefix(id)
  File.join(@log, Digest::SHA256.hexdigest(id))
end

# The environment the stub provider of an agent recorded. Example: identity('m1')['GSDV_NMK_TOKEN'].
def identity(id)
  until_true("provider #{id} did not start") { JSON.parse(File.read(prefix(id) + '.json')) if File.size?(prefix(id) + '.json') }
end

# The workspace journal. Example: journal.select { |row| row['ev'] == 'turn_queued' }.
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

# Run `gsdv nmk` as an agent: [ok, parsed reply or error text]. Example: nmk(m1, 'show').
def nmk(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *args)
  status.success? ? [true, JSON.parse(out)] : [false, err.strip]
end

# Run `gsdv nmk` as an agent; stop on failure. Example: cli(n, 'cancel', 'c1', 'not needed').
def cli(scope, *args)
  ok, reply = nmk(scope, *args)
  fail("nmk #{args.join(' ')} as #{scope['GSDV_AGENT_ID']}: #{reply}") unless ok
  reply
end

# M dispatches `change` naming no K. A gsdv that refuses it (M had to pick) gets `fallback`
# instead when the row has one. Returns [reply or nil, refusal or nil].
# Example: dispatch('c2', ['--to', 'k1']) -> [{"worker_id"=>"k2", …}, nil].
def dispatch(change, fallback, plan = 0)
  ok, reply = nmk(@m1, 'dispatch', change, "Build #{change}", '--plan', plan.to_s)
  return [reply, nil] if ok
  fail("dispatch #{change}: #{reply}") unless reply.include?(OLD_REFUSAL)
  return [nil, reply] unless fallback
  [cli(@m1, 'dispatch', change, "Build #{change}", '--plan', plan.to_s, *fallback), reply]
end

# Journal rows written after `rows` rows. Example: since(rows, 'turn_queued').
def since(rows, event)
  journal.drop(rows).select { |row| row['ev'] == event }
end

# Start a gsdv with `extra` environment, let the user talk to the intent's N (opened from the
# step row) and submit `count` development changes; sets @n (the N's scope) and @m1. Example: scene(4, ['GSDV_NMK_MAX_WORKTREES=1']).
def scene(count, extra)
  root = File.join(@tmp, "r#{@scenes += 1}")
  # The scene is reached through a symlink, as through a symlinked home or macOS /tmp.
  FileUtils.mkdir_p(root + '-real')
  File.symlink(root + '-real', root)
  @workspace = File.join(root, 'ws')
  @log = File.join(root, 'providers')
  @store = File.join(root, 'store', 'store.json')
  home = File.join(root, 'home')
  @home = home
  @binary = File.join(root, 'gsdv')
  bin = File.join(root, 'bin')
  project = File.join(@workspace, 'gsdv-spec', 'ps', 'p001.app')
  FileUtils.mkdir_p([project, @log, File.dirname(@store), home, bin], mode: 0o700)
  fail('could not clone binary') unless system('cp', '-c', @source_binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  %w[codex claude].each { |name| File.symlink(@fixture, File.join(bin, name)) }
  File.write(File.join(home, '.gitconfig'), "[user]\n\tname = Sched Fixture\n\temail = sched@example.test\n")
  # 仓库兜底意图 e2e（一条意图线一个 M），store 里这条线归 m1。
  File.write(File.join(@workspace, 'gsdv-spec', 'r001.root.md'), "# Requirements\n\n意图：e2e\n\n目标分支：main\n")
  File.write(File.join(project, 'root.md'), "# App\n")
  File.write(File.join(project, 't001.task-tools.md'), "# Tools\n\n## [ ]aaaaaa Tools\nFour tools.\n\n### 需要验证如下\n#### Tools case {#t1a2}\n")
  git_env = {'HOME' => home, 'GIT_CONFIG_NOSYSTEM' => '1'}
  [%w[init -q -b main], %w[add -A], %w[commit -q -m base]].each do |args|
    _, err, status = Open3.capture3(git_env, 'git', '-C', @workspace, *args)
    fail("git #{args.join(' ')}: #{err}") unless status.success?
  end
  # One N per intent: the step's N is the intent's.
  leaf = 'n-i-e2e'
  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: {enabled: true, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}}}]}.to_json)
  env = ['env', '-i', "HOME=#{home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1',
         'GSDV_NMK_PARK_AFTER_SECS=600', 'GSDV_NMK_EVICT_IDLE_SECS=600', *extra]
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  E2eCleanup.stop_tmux(@socket) if @started
  @started = true
  tmux('new-session', '-d', '-x', '200', '-y', '50', '-c', @workspace, '-s', 'nmk', "exec #{command}")
  @nmk_dir = until_true('NMK folder missing') do
    Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'spec')).map { |f| File.dirname(f) }.first
  end
  until_true('NMK canvas not shown') { screen.include?('[ ▤ ]') }
  until_true('git check still running') { !screen.include?('Checking git') }
  # The intent's N, opened from the step row and talked to by the user, submits the changes.
  node_menu(/Tools >_/, 'Start agent')
  @n = identity(leaf)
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
  changes = (1..count).map { |i| cli(@n, 'submit', 'development', 'aaaaaa', "Tool #{i}").fetch('change_id') }
  fail("changes #{changes}") unless changes == (1..count).map { |i| "c#{i}" }
  @m1 = identity('m1')
end

# Start k1 on c1 and wait until it read its assignment. Example: first_k('k1').
def first_k(fallback)
  reply, = dispatch('c1', fallback)
  fail("c1 went to #{reply&.dig('worker_id')}") unless reply&.dig('worker_id') == 'k1'
  received('k1', 'assignment c1 plan 0')
end

@source_binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
# Short paths: agent Unix socket paths have a length limit (SUN_LEN).
@tmp = Dir.mktmpdir('gsc', '/tmp')
@socket = "gsdv-nmk-sched-#{Process.pid}"
@scenes = 0
begin
  if E2eCases.run?('spawn-for-busy')
    # a. k1 busy on c1; three more dispatches with room under the cap -> three new Ks.
    scene(4, [])
    first_k(['--new'])
    publish_trigger(prefix('k1') + '.busy', '60')
    until_true('k1 did not start its long turn') { journal.any? { |row| row['ev'] == 'busy' && row['agent'] == 'k1' } }
    replies = %w[c2 c3 c4].map { |change| dispatch(change, ['--to', 'k1']).first }
    workers = replies.map { |reply| reply['worker_id'] }
    behind = replies.filter_map { |reply| reply['queued_behind'] }
    started = workers.zip(%w[c2 c3 c4]).all? do |worker, change|
      worker != 'k1' && within(30) { digests(worker).any? { |d| d.include?("assignment #{change} plan 0") } }
    end
    judge(:a, {workers: workers, queued_behind: behind, started: !!started},
          replies.map { |reply| "dispatch reply: #{reply.to_json}" } + ["Ks in the ledger: #{registry['workers'].keys}"])
  end

  if E2eCases.run?('dependee-first')
    # b. One worktree: c2 (nobody waits) then c3 (c4 waits on it) wait for k1; k1 takes c3 first.
    scene(4, ['GSDV_NMK_MAX_WORKTREES=1'])
    first_k(['--new'])
    cli(@m1, 'block', 'c4', 'needs the c3 store API', '--wait', 'c3')
    replies = %w[c2 c3].map { |change| dispatch(change, ['--to', 'k1']).first }
    waiting = replies.select { |reply| reply['queued'] && (reply['worker_id'].nil? || reply['queued_behind']) }.map { |reply| reply['change_id'] }
    seen = digests('k1').size
    cli(@n, 'cancel', 'c1', 'not needed any more')
    nxt = within(30) do
      digests('k1').drop(seen).find { |d| d.match?(/assignment c[23] plan 0/) }
    end
    k1_next = nxt && nxt[/assignment (c[23]) plan 0/, 1]
    sleep 2
    other = k1_next == 'c3' ? 'c2' : 'c3'
    left = registry.dig('changes', other)
    left_waiting = !!(left && (left['queued'] || (left['workers'] || []).include?('k1')) &&
                      !digests('k1').any? { |d| d.include?("assignment #{other} plan 0") })
    judge(:b, {waiting: waiting, k1_next: k1_next, c2_left_waiting: left_waiting},
          replies.map { |reply| "dispatch reply: #{reply.to_json}" } +
          ["k1 digest after the cancel: #{nxt.to_s.lines.first.to_s.strip}",
           "c4 holds: #{registry.dig('changes', 'c4', 'blocks').to_json}",
           "ledger #{other}: queued=#{left&.dig('queued').to_json} workers=#{left&.dig('workers').to_json}"])
  end

  if E2eCases.run?('amend-same-k')
    # c. k2 holds c2's branch; after the amend, a dispatch naming no K goes back to k2.
    scene(2, [])
    first_k(['--new'])
    reply, = dispatch('c2', ['--new'])
    fail("c2 went to #{reply['worker_id']}") unless reply['worker_id'] == 'k2'
    received('k2', 'assignment c2 plan 0')
    branch = until_true('c2 branch') { registry.dig('changes', 'c2', 'branches', 'k2') }
    cli(@n, 'cancel', 'c1', 'not needed any more')
    cli(@n, 'amend', 'c2', '--invalidates', 'Tools case', 'The expected output changed')
    rows = journal.size
    reply, refusal = dispatch('c2', nil, 1)
    worker = reply&.dig('worker_id')
    assignment = worker && within(30) { digests(worker).any? { |d| d.include?('assignment c2 plan 1') } }
    # k2's own tree moves to plan 1 in place; it is not an external worktree.
    moved = within(15) { since(rows, 'worktree_ready').find { |row| row['agent'] == 'k2' } }
    failed = since(rows, 'worktree_failed')
    judge(:c, {refused: !refusal.nil?, worker: worker, assignment: !!assignment,
               branch_kept: registry.dig('changes', 'c2', 'branches', 'k2') == branch,
               tree_failed: failed.map { |row| row['error'] }, tree_plan: moved&.dig('plan')},
          ["dispatch reply: #{reply.to_json}", "refusal: #{refusal}", "c2 branches: #{registry.dig('changes', 'c2', 'branches').to_json}",
           "free Ks then: k1 (c1 cancelled), k2 (c2 amended)",
           "k2 tree: #{registry.dig('worktrees', 'k2', 'path')} (scene resolved: #{File.realpath(@workspace)})"])
  end

  if E2eCases.run?('ready-all-start')
    # d. Five ready changes, five Ks at once.
    scene(5, [])
    replies = %w[c1 c2 c3 c4 c5].map { |change| dispatch(change, ['--new']).first }
    workers = replies.map { |reply| reply['worker_id'] }
    started = workers.zip(%w[c1 c2 c3 c4 c5]).all? do |worker, change|
      worker && within(30) { digests(worker).any? { |d| d.include?("assignment #{change} plan 0") } }
    end
    waited_for_k = journal.any? { |row| row['ev'] == 'dispatch_queued' }
    judge(:d, {workers: workers, all_started: !!started, waited_for_k: waited_for_k},
          ["dispatch replies: #{replies.map { |r| r.slice('change_id', 'worker_id', 'queued_behind') }.to_json}"])
  end

  if E2eCases.run?('digest-file')
    # e. k1's assignment digest travels through /tmp/gsdv/<hash>/; a day-old file is swept.
    scene(1, [])
    first_k(['--new'])
    index = digests('k1').index { |d| d.include?('assignment c1 plan 0') }
    digest = digests('k1')[index]
    line = JSON.parse(File.readlines(prefix('k1') + '.lines')[index])
    path = line[%r{\A消息在 (/tmp/gsdv/[0-9a-f]{16}/[0-9a-f]{32}\.agent\.md)\z}, 1]
    fail("k1 got #{line.inspect}, not one line naming its file") unless path
    hashes = [@workspace, File.realpath(@workspace)].map { |ws| Xxh3.hex(ws) }
    dir = File.dirname(path)
    fail("#{dir} is not named by the workspace hash #{hashes}") unless hashes.include?(File.basename(dir))
    fail("the digest is not multi-line: #{digest.inspect}") unless digest.start_with?('[NMK digest for k1') && digest.include?("\n")
    fail('the file does not hold the whole digest') unless File.read(path, encoding: 'UTF-8') == digest
    mode = File.stat(path).mode & 0o777
    fail(format('the file has mode %o, not 600', mode)) unless mode == 0o600
    others = Dir.glob(File.join(dir, '*.agent.md')) - [path]
    fail('no younger file to keep (the launch instructions)') if others.empty?
    aged = Time.now - (25 * 60 * 60)
    File.utime(aged, aged, path)
    until_true('the day-old file was not swept') { !File.exist?(path) }
    kept = others.select { |other| File.exist?(other) }
    fail("younger files were swept: #{others - kept}") unless kept == others
    puts "PASS e: #{line} (mode 600, swept after a day, #{kept.size} younger kept)"
    FileUtils.rm_rf(dir)
  end

  puts 'PASS all rows'
ensure
  unless @keep
    E2eCleanup.stop_tmux(@socket)
    E2eCleanup.remove_dir(@tmp)
  end
end
RUBY
