#!/bin/sh
# Exercise the NMK agent protocol end to end in the terminal UI on a private tmux server
# (no desktop window): restart summary, digests, await, deterministic routing, K<->K CC,
# worktree merge queue and cap, repeat breaker, process cleanup, user pause and the disk guard,
# halt keeping its caller until the turn ends, every resume restarting open work, the offline N
# catch-up digest, session providers, cargo-only cache seeding, legacy-tree base migration and
# keeping a tree while its result is ruled on.
# Example: nmk_protocol.sh target/debug/gsdv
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
require 'securerandom'

# Poll until the block returns a value. Example: wait for k1's first digest.
def until_true(label, seconds = 30)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  abort "timed out: #{label}\n#{File.read(@store) rescue ''}"
end

# Run only against the private tmux server. Example: send F8 to the NMK pane.
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# Wait for terminal text. Example: shown('Keyboard').
def shown(text)
  until_true("missing #{text}") { tmux('capture-pane', '-p', '-t', 'nmk:0.0').include?(text) }
end

# Read the private ledger. Example: registry['changes']['c1'].
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# Fixture-recorded scope of a running agent. Example: identity('m1') -> its env.
def identity(id)
  path = File.join(@log, Digest::SHA256.hexdigest(id) + '.json')
  until_true("provider #{id} did not start") { JSON.parse(File.read(path)) if File.size?(path) }
end

# Fixture file prefix of an agent. Example: prefix('m1') + '.run'.
def prefix(id)
  File.join(@log, Digest::SHA256.hexdigest(id))
end

# Journal rows of this workspace. Example: journal.select { |row| row['ev'] == 'stop' }.
def journal
  path = File.join(@nmk_dir, 'events.jsonl')
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Digests an agent received, one per provider handoff.
def digests(id)
  path = File.join(@log, Digest::SHA256.hexdigest(id) + '.messages')
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Wait for a digest containing text. Example: received('k1', 'recovery for k1').
def received(id, text, seconds = 30)
  until_true("#{id} never received #{text.inspect}; got #{digests(id).inspect}", seconds) do
    digests(id).find { |digest| digest.include?(text) }
  end
end

# Run `gsdv nmk` as an agent. Example: cli(m1, 'show').
def cli(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *args)
  abort "nmk #{args.join(' ')}: #{err}" unless status.success?
  JSON.parse(out)
end

# Expect a rejection. Example: rejected(k1, 'tell goes', 'tell', 'm1', 'hi').
def rejected(scope, reason, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  _, err, status = Open3.capture3(env, @binary, 'nmk', *args)
  abort "#{args.join(' ')}: expected #{reason.inspect}, got #{err.inspect}" unless !status.success? && err.include?(reason)
end

# Assert that an agent was not woken during a short window. Example: quiet('m1') { ... }.
def quiet(id, seconds = 2.5)
  before = digests(id).size
  yield
  sleep seconds
  abort "#{id} was woken: #{digests(id).drop(before).inspect}" unless digests(id).size == before
end

# Make an agent leave a detached `nohup sleep` behind and return its PID. Example: detached_child('k2').
def detached_child(id)
  prefix = File.join(@log, Digest::SHA256.hexdigest(id))
  File.delete(prefix + '.child') if File.exist?(prefix + '.child')
  File.write(prefix + '.spawn', '')
  pid = until_true("#{id} did not spawn its runner") { File.size?(prefix + '.child') && File.read(prefix + '.child').to_i }
  abort "#{id} runner #{pid} is not running" unless alive?(pid)
  @children << pid
  pid
end

# Check a process without signalling it. Example: alive?(812) -> true.
def alive?(pid)
  Process.kill(0, pid)
  true
rescue Errno::ESRCH, Errno::EPERM
  false
end

# Right-click a visible label and pick a menu item. Example: node_menu('Keyboard', 'Pause workspace').
def node_menu(label, item)
  screen = until_true("missing #{label}") { text = tmux('capture-pane', '-p', '-t', 'nmk:0.0'); text if text.include?(label) }
  row = screen.lines.index { |line| line.include?(label) }
  x = screen.lines[row].index(label) + 2
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<2;#{x};#{row + 1}M\e[<2;#{x};#{row + 1}m")
  menu = until_true("menu lacks #{item}") { text = tmux('capture-pane', '-p', '-t', 'nmk:0.0'); text if text.include?(item) }
  row = menu.lines.index { |line| line.include?(item) }
  x = menu.lines[row].index(item) + item.length / 2 + 1
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
end

# Worktree folders on disk right now. Example: ["k1", "k2", "k3"].
def tree_dirs
  Dir.children(File.join(@nmk_dir, 'worktrees')).sort
end

# Run git in a directory. Example: git(@workspace, 'status').
def git(dir, *args)
  out, err, status = Open3.capture3('git', '-c', 'user.name=t', '-c', 'user.email=t@t', *args, chdir: dir)
  abort "git #{args.join(' ')}: #{err}" unless status.success?
  out
end

binary = File.realpath(ARGV.fetch(0))
@socket = "gsdv-nmk-protocol-#{Process.pid}"
# Detached runners this test made agents start; killed in `ensure` if gsdv missed one.
@children = []
dir = Dir.mktmpdir('nmk-protocol', '/tmp')
begin
  tmp = File.realpath(dir)
  @workspace = File.join(tmp, 'workspace')
  project = File.join(@workspace, 'gsdv-spec', 'ps', 'p001.desktop')
  @log = File.join(tmp, 'providers')
  @store = File.join(tmp, 'store', 'store.json')
  @binary = File.join(tmp, 'gsdv')
  bin = File.join(tmp, 'bin')
  FileUtils.mkdir_p([project, @log, File.dirname(@store), tmp + '/home', bin], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(@workspace + '/gsdv-spec/r001.root.md', "# Requirements\n")
  File.write(project + '/root.md', "# Desktop\n")
  File.write(project + '/t001.task-navigation.md', "# Navigation\n\n## [ ]aaaaaa Keyboard\n")
  File.write(@workspace + '/shared.txt', "line one\n")
  # Shared build output that a new K's cache is cloned from (debug/ only, never doc/).
  File.write(@workspace + '/.gitignore', "target/\n")
  FileUtils.mkdir_p([@workspace + '/target/debug/deps', @workspace + '/target/doc'])
  File.write(@workspace + '/target/debug/deps/libwarm.rlib', 'warm')
  File.write(@workspace + '/target/doc/index.html', 'doc')
  # Cargo's own tag is seeded; what Ks left in target/ (evidence, a nested CARGO_TARGET_DIR) is not.
  File.write(@workspace + '/target/CACHEDIR.TAG', 'Signature: 8a477f597d28d172789f06886806bc55')
  FileUtils.mkdir_p([@workspace + '/target/c17-evidence.abc', @workspace + '/target/c47-k12-cargo/debug/.fingerprint'])
  File.write(@workspace + '/target/c17-evidence.abc/shot.png', 'png')
  File.write(@workspace + '/target/c47-k12-cargo/CACHEDIR.TAG', 'tag')
  @warm_mtime = Time.at(1_700_000_000)
  File.utime(@warm_mtime, @warm_mtime, @workspace + '/target/debug/deps/libwarm.rlib')
  # A <triple>/<profile> tree is seeded too; an unreadable folder costs only itself.
  FileUtils.mkdir_p(@workspace + '/target/x86_64-apple-ios/debug/deps')
  File.write(@workspace + '/target/x86_64-apple-ios/debug/deps/libios.rlib', 'ios')
  File.utime(@warm_mtime, @warm_mtime, @workspace + '/target/x86_64-apple-ios/debug/deps/libios.rlib')
  @locked = @workspace + '/target/debug/locked'
  FileUtils.mkdir_p(@locked)
  File.write(@locked + '/secret', 'x')
  File.chmod(0o000, @locked)
  git(@workspace, 'init', '-q')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  leaf = 'n-root-r001-p001-t001-aaaaaa'
  # Restart scenario: k1 holds open work from before the restart and both M and K have a
  # backlog of old gsdv messages plus one typed user prompt in their Codex queues.
  m1_thread = SecureRandom.uuid
  k1_thread = SecureRandom.uuid
  [m1_thread, k1_thread].each do |thread|
    old = (1..5).map { |n| {id: "old#{n}", input: [{type: 'text', text: "[NMK message from k2]\nstale #{n}"}]} }
    File.write(File.join(@log, thread + '.pending'), (old + [{id: 'user', input: [{type: 'text', text: 'my own note'}]}]).to_json)
  end
  # c0 was accepted long ago: the restart summary and the first ledger delta leave it out.
  # k1's result on it was merged by a gsdv that did not yet advance the tree's base.
  accepted = {source_n: leaf, manager: 'm1', kind: 'development', text: 'Old accepted work', workers: ['k1'],
              results: {k1: 'old'}, merges: {k1: {merged: {files: ['legacy.txt']}}},
              reviews: [{round: 1, summary: 'done', results: {}, status: 'accepted'}]}
  nmk = {enabled: false, managers: {m1: 'M1'}, workers: {k1: {manager: 'm1', label: 'Legacy'}},
         changes: {c0: accepted,
                   c1: {source_n: leaf, manager: 'm1', kind: 'development', text: 'Legacy work',
                        workers: ['k1'], instructions: {k1: 'Finish the legacy work'}, results: {}}},
         sessions: {m1: {codex: m1_thread}, k1: {codex: k1_thread}}}
  # The workspace's own Agent runs on a named Codex provider; NMK sessions inherit it.
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex', agent_model_provider: 'fixtureprov',
                                    nmk: nmk}]}.to_json)
  # k1's thread predates recorded providers; its Codex rollout says it was created on archived-provider.
  rollout = File.join(tmp, 'home', '.codex', 'sessions', '2026', '11', '30')
  FileUtils.mkdir_p(rollout)
  File.write(File.join(rollout, "rollout-2026-11-30T01-00-00-#{k1_thread}.jsonl"),
             {type: 'session_meta', payload: {id: k1_thread, model_provider: 'archived-provider'}}.to_json + "\n")
  @free = File.join(tmp, 'free-mb')
  File.write(@free, '100000')
  env = ['env', '-i', "HOME=#{tmp}/home", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{tmp}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1000', "GSDV_NMK_FAKE_FREE_FILE=#{@free}",
         'GSDV_NMK_PARK_AFTER_SECS=600', 'GSDV_NMK_MAX_WORKTREES=3', 'GSDV_NMK_EVICT_IDLE_SECS=1']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '160', '-y', '48', '-c', @workspace, '-s', 'nmk', "exec #{command}")
  shown('Workflow')
  tmux('send-keys', '-t', 'nmk:0.0', 'F8')

  # 1. Restart: one summary per agent, provider backlog dropped, user input kept.
  m1 = identity('m1')
  k1 = identity('k1')
  received('m1', '[NMK recovery for m1]')
  received('k1', '[NMK recovery for k1]')
  received('k1', 'Finish the legacy work')
  sleep 1
  abort "m1 got more than the summary: #{digests('m1')}" unless digests('m1').size == 1
  abort "k1 got more than the summary: #{digests('k1')}" unless digests('k1').size == 1
  # Only open changes, no ledger dump of accepted work, and each closing tail exactly once.
  summary = digests('m1').first
  abort "m1 summary lists accepted c0 or a full ledger: #{summary}" if summary.include?('c0 ') || summary.include?('Ledger delta')
  abort 'm1 tail repeated' unless summary.scan('gsdv already handled the mechanical routing').size == 1
  abort 'k1 tail repeated' unless digests('k1').first.scan('Act on the current plan only').size == 1
  [m1_thread, k1_thread].each do |thread|
    left = JSON.parse(File.read(File.join(@log, thread + '.pending'))).map { |entry| entry['id'] }
    abort "backlog not dropped for #{thread}: #{left}" unless left == ['user']
  end
  # Work in flight before the restart resumes in a private worktree, never the shared checkout.
  k1_tree = until_true('k1 worktree not saved') { registry.dig('worktrees', 'k1', 'path') }
  abort "k1 resumed in #{k1['cwd']}, not its worktree #{k1_tree}" unless k1.fetch('cwd') == k1_tree
  abort 'k1 summary does not name its worktree' unless digests('k1').first.include?("Your private worktree: #{k1_tree}")
  @nmk_dir = File.dirname(File.dirname(k1_tree))
  abort "k1 TMPDIR #{k1['TMPDIR']}" unless k1['TMPDIR'] == File.join(@nmk_dir, 'tmp', 'k1') && File.directory?(k1['TMPDIR'])
  abort "m1 got a K TMPDIR: #{m1['TMPDIR']}" if m1['TMPDIR'].to_s.start_with?(@nmk_dir)
  abort "k1 process marker #{k1['GSDV_NMK_PROC']}" unless k1['GSDV_NMK_PROC'].to_s.include?('/k1/')
  # Codex sessions carry the workspace's provider and run no global hooks; a saved session
  # resumes on the provider it was created on (k1: read from its rollout), recorded and reported.
  { m1 => 'fixtureprov', k1 => 'archived-provider' }.each do |agent, provider|
    argv = JSON.parse(agent.fetch('argv'))
    abort "provider #{provider} missing: #{argv}" unless argv.include?("model_provider=\"#{provider}\"")
    abort "hooks not disabled: #{argv}" unless argv.include?('features.hooks=false')
  end
  until_true('session providers not recorded') do
    registry.dig('session_providers', 'm1', 'codex') == 'fixtureprov' &&
      registry.dig('session_providers', 'k1', 'codex') == 'archived-provider'
  end
  until_true('k1 provider mismatch not journaled') do
    journal.any? { |row| row['ev'] == 'session_provider' && row['agent'] == 'k1' && row['session_provider'] == 'archived-provider' }
  end
  puts 'PASS restart: one recovery summary per agent in a private worktree, backlog dropped, user input kept'

  # Open the leaf N from the graph.
  tmux('send-keys', '-t', 'nmk:0.0', 'Home')
  %w[Right Right Right].each { |key| tmux('send-keys', '-t', 'nmk:0.0', key) }
  shown('Keyboard')
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  n = identity(leaf)

  # 2. Batch digest: a K question and an N submit inside one coalescing window -> one M turn.
  before = digests('m1').size
  # Sent concurrently: two sequential CLI launches of a debug binary can exceed the 300 ms window.
  ask = Thread.new { cli(k1, 'ask', 'c1', 'Keep the legacy flag?', '--plan', '0') }
  c2 = cli(n, 'submit', 'development', 'Feature A').fetch('change_id')
  ask.value
  digest = received('m1', 'Feature A')
  abort "not one batched digest: #{digests('m1').drop(before)}" unless digests('m1').size == before + 1 &&
    digest.include?('· 2 events') && digest.include?('Keep the legacy flag?')
  rejected(n, 'descendants', 'submit', 'smoke', 'x', '--node', 'n-root-r001-p001-t001')
  puts 'PASS batch: K question and N submit arrive as one M digest'

  # 3. No in-turn polling: the 4th show in one turn is refused.
  errors = 4.times.map do
    env = m1.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
    Open3.capture3(env, @binary, 'nmk', 'show')[1]
  end
  abort "show was not limited: #{errors}" unless errors.last.include?('Stop polling')
  cli(m1, 'answer', 'q1', 'Keep it')
  received('k1', 'Keep it')

  # 4. Dispatch creates k2 (k1 is busy) in its own worktree; await turns a lone evidence result
  # into an M wake instead of the automatic review.
  dispatched = cli(m1, 'dispatch', c2, 'Implement feature A', '--plan', '0')
  abort "dispatch reused a busy K: #{dispatched}" unless dispatched.fetch('worker_id') == 'k2'
  k2 = identity('k2')
  tree = until_true('k2 worktree not saved') { registry.dig('worktrees', 'k2', 'path') }
  abort "k2 did not start in its worktree: #{k2['cwd']} vs #{tree}" unless tree && k2.fetch('cwd') == tree
  # The cache is seeded before k2 starts: debug/ cloned with its mtime, doc/ left out.
  build = File.join(File.dirname(File.dirname(tree)), 'build', 'k2')
  warm = File.join(build, 'debug', 'deps', 'libwarm.rlib')
  abort "k2 build cache not seeded: #{build}" unless File.file?(warm) && File.mtime(warm) == @warm_mtime
  abort 'doc/ was cloned into the build cache' if File.exist?(File.join(build, 'doc'))
  ios = File.join(build, 'x86_64-apple-ios', 'debug', 'deps', 'libios.rlib')
  abort "triple tree not seeded: #{ios}" unless File.file?(ios) && File.mtime(ios) == @warm_mtime
  abort 'unreadable folder was not skipped' if File.exist?(File.join(build, 'debug', 'locked', 'secret'))
  abort 'CACHEDIR.TAG not seeded' unless File.file?(File.join(build, 'CACHEDIR.TAG'))
  %w[c17-evidence.abc c47-k12-cargo].each { |junk| abort "#{junk} was cloned into the build cache" if File.exist?(File.join(build, junk)) }
  until_true('k2 session provider not recorded') { registry.dig('session_providers', 'k2', 'codex') == 'fixtureprov' }
  # The cold part is visible to the K and in M's next digest (CC), not only in a log.
  received('k2', 'build cache for k2 seeded from target/ without: debug/locked')
  received('k2', 'Implement feature A')
  abort 'await did not register' unless cli(m1, 'await', c2).fetch('awaiting')
  File.write(File.join(tree, 'feature.txt'), "feature A\n")
  cli(k2, 'result', c2, 'Feature A done', '--plan', '0', '--evidence', '- [x] feature.txt exists')
  digest = received('m1', "results #{c2} plan 0")
  abort "M's digest lacks the cold-cache CC: #{digest}" unless digest.include?('gsdv -> k2: build cache for k2')
  until_true('feature.txt was not merged') { File.exist?(File.join(@workspace, 'feature.txt')) }
  until_true('merge status missing') { registry.dig('changes', c2, 'merges', 'k2').then { |s| s.is_a?(Hash) && s.key?('merged') } }
  abort 'awaited change went to review' if registry.dig('changes', c2, 'reviews')
  puts 'PASS show limit, await wake, per-K worktree with a seeded build cache, in-order merge'
  # NMK_PROTOCOL_ONLY=worktree stops after the worktree cases (restart and batch run first as setup).
  exit if ENV['NMK_PROTOCOL_ONLY'] == 'worktree'

  # 5. Legacy tree: k1's tree still diffs from its snapshot although its c0 commit was merged
  # before the upgrade. Its next result must not re-send (and conflict on) legacy.txt.
  File.write(File.join(k1_tree, 'legacy.txt'), "legacy\n")
  git(k1_tree, 'add', 'legacy.txt')
  git(k1_tree, 'commit', '-q', '-m', 'c0 plan 0 by k1')
  File.write(File.join(@workspace, 'legacy.txt'), "legacy\n")
  # Deterministic review: k1 alone with complete evidence -> straight to N; M is not woken.
  quiet('m1') do
    cli(k1, 'result', 'c1', 'Legacy done', '--plan', '0', '--evidence', "- [x] unit tests\n- [x] smoke")
    received(leaf, 'delivery c1 round 1')
  end
  status = registry.dig('changes', 'c1', 'merges', 'k1')
  abort "legacy tree re-sent merged work: #{status}" unless status == 'empty' || (status.is_a?(Hash) && !status.dig('merged', 'files').include?('legacy.txt'))
  # 6. Return goes back to the same K with the user's words; M is not woken.
  quiet('m1') do
    cli(n, 'return', 'c1', '1', 'Please also handle the empty state.')
    received('k1', "Their feedback, verbatim:\nPlease also handle the empty state.")
  end
  until_true('return did not open plan 1 on k1') { registry.dig('changes', 'c1', 'dispatch_rounds', 'k1') == 1 }
  # The redispatch reset k1's tree to the latest shared state in place; k1 keeps running there.
  until_true('k1 left its worktree') { identity('k1')['cwd'] == k1_tree }
  k1 = identity('k1')
  # 7. Smoke goes to the K that last delivered on this leaf and is free (k2), without M.
  quiet('m1') do
    c3 = cli(n, 'submit', 'smoke', 'Smoke the keyboard leaf').fetch('change_id')
    until_true('smoke not routed to k2') { registry.dig('changes', c3, 'workers') == ['k2'] }
    received('k2', 'Smoke the keyboard leaf')
    # 8. K<->K note: delivered to the peer, copied to the ledger, M not woken.
    cli(k1, 'tell', 'k2', 'The empty-state API is empty_view()', '--change', 'c1')
    received('k2', 'note from k1 about c1')
  end
  rejected(k1, 'tell goes from M', 'tell', 'm1', 'freeform to M')
  until_true('note missing from ledger') { registry.fetch('log', []).any? { |note| note['from'] == 'k1' && note['to'] == 'k2' } }
  # The next M digest carries the CC and the ledger delta.
  cli(k1, 'ask', 'c1', 'Which empty-state copy?', '--plan', '1')
  digest = received('m1', 'Which empty-state copy?')
  abort "digest lacks CC/delta: #{digest}" unless digest.include?('k1 -> k2: The empty-state API') && digest.include?('Ledger delta')
  puts 'PASS deterministic review, return redispatch, smoke routing and K<->K CC without waking M'

  # 9. Merge conflict goes back to the producing K; after resolving, the result merges.
  File.write(File.join(@workspace, 'shared.txt'), "line one from the shared checkout\n")
  File.write(File.join(k1_tree, 'shared.txt'), "line one from k1\n")
  cli(k1, 'result', 'c1', 'Empty state handled', '--plan', '1', '--evidence', '- [x] empty state')
  received('k1', 'merge conflict c1 plan 1')
  abort 'conflict reached the shared checkout' unless File.read(File.join(@workspace, 'shared.txt')).include?('shared checkout')
  File.write(File.join(k1_tree, 'shared.txt'), "line one from the shared checkout\nline two from k1\n")
  cli(k1, 'result', 'c1', 'Empty state handled after rebase', '--plan', '1', '--evidence', '- [x] empty state')
  until_true('resolved result did not merge') { File.read(File.join(@workspace, 'shared.txt')).include?('line two from k1') }
  received(leaf, 'delivery c1 round 2')
  puts 'PASS merge conflict returned to its K, resolved result merged and reviewed'

  # 10. Dedupe and breaker: one delivery, then the 3rd repeat stops the sending K.
  3.times { cli(k2, 'tell', 'k1', 'Same note again') }
  received('k1', 'Same note again')
  sleep 2.5
  abort 'duplicate note delivered twice' unless digests('k1').count { |d| d.include?('Same note again') } == 1
  # k2 leaves a detached runner behind (nohup, own process group, PPID 1); the breaker stops it.
  k2_child = detached_child('k2')
  cli(k2, 'tell', 'k1', 'Same note again')
  until_true('breaker did not trip on k2') { registry.dig('unhealthy', 'k2') }
  until_true("k2's detached runner #{k2_child} survived the breaker", 10) { !alive?(k2_child) }
  received('m1', 'breaker tripped on k2')
  rejected(m1, 'repeat breaker', 'dispatch', 'c1', 'x', '--plan', '1', '--to', 'k2')
  # Provider replay storm: k1 starts 4 turns with no new input -> stopped.
  File.write(File.join(@log, Digest::SHA256.hexdigest('k1') + '.storm'), '5')
  until_true('turn-loop breaker did not trip on k1', 20) { registry.dig('unhealthy', 'k1') }
  puts 'PASS dedupe delivers once; repeated sends and replayed turns trip the breaker; detached runners stopped'

  # 11. Worktree cap (GSDV_NMK_MAX_WORKTREES=3). k1 and k2 (stopped by the breaker) keep their
  # trees, so a batch of four dispatches gets one tree now and the rest queue in order.
  c5 = cli(n, 'submit', 'development', 'Feature B').fetch('change_id')
  c6 = cli(n, 'submit', 'development', 'Feature C').fetch('change_id')
  workers = %w[one two three four].map { |part| cli(m1, 'dispatch', c5, "Part #{part}", '--plan', '0').fetch('worker_id') }
  abort "batch did not create new Ks: #{workers}" unless workers == %w[k3 k4 k5 k6]
  k3 = identity('k3')
  k3_tree = until_true('k3 worktree not saved') { registry.dig('worktrees', 'k3', 'path') }
  abort "k3 not in its worktree: #{k3['cwd']}" unless k3.fetch('cwd') == k3_tree
  15.times do
    abort "cap exceeded: #{tree_dirs} / #{registry['worktrees'].keys}" if tree_dirs.size > 3 || registry['worktrees'].size > 3
    %w[k4 k5 k6].each { |id| abort "#{id} started before a slot freed" if File.exist?(File.join(@log, Digest::SHA256.hexdigest(id) + '.json')) }
    sleep 0.1
  end
  puts 'PASS a batch over the worktree cap queues the extra Ks instead of creating trees'

  # 12. The same K delivers twice: the second merge carries only its new work (no false conflict),
  # including a second edit of a file the first result already changed.
  cli(m1, 'dispatch', c6, 'Feature C on the same K', '--plan', '0', '--to', 'k3')
  received('k3', 'Feature C on the same K')
  shared = File.join(k3_tree, 'shared.txt')
  File.write(File.join(k3_tree, 'b.txt'), "b\n")
  File.write(shared, File.read(shared) + "from c5\n")
  cli(k3, 'result', c5, 'Part one done', '--plan', '0', '--evidence', '- [x] b.txt')
  merged = ->(change) { registry.dig('changes', change, 'merges', 'k3').then { |s| s.is_a?(Hash) && s['merged'] } }
  until_true("first k3 result did not merge: #{registry.dig('changes', c5, 'merges')}") { merged.(c5) }
  File.write(File.join(k3_tree, 'c.txt'), "c\n")
  File.write(shared, File.read(shared) + "from c6\n")
  k3_child = detached_child('k3')
  cli(k3, 'result', c6, 'Feature C done', '--plan', '0', '--evidence', '- [x] c.txt')
  second = until_true("second k3 result did not merge: #{registry.dig('changes', c6, 'merges')}") { merged.(c6) }
  abort "second merge carried old work: #{second}" unless second['files'].sort == %w[c.txt shared.txt]
  abort 'shared checkout lacks both edits' unless File.read(File.join(@workspace, 'shared.txt')).end_with?("from c5\nfrom c6\n")
  received(leaf, "delivery #{c6} round 1")
  puts 'PASS two results of one K both merge cleanly'

  # 12b. k3's c6 result waits for the user's verdict: its tree stays although k4 is queued and
  # k3 idles past GSDV_NMK_EVICT_IDLE_SECS. A return goes back to k3 in place (no queue, no restart).
  sleep 2.5
  abort 'k3 tree evicted while its review is pending' unless File.directory?(k3_tree)
  abort 'k4 started before the verdict on c6' if File.exist?(prefix('k4') + '.json')
  k3_token = identity('k3').fetch('GSDV_NMK_TOKEN')
  cli(n, 'return', c6, '1', 'Also add d.txt')
  received('k3', "Their feedback, verbatim:\nAlso add d.txt")
  abort 'k3 was restarted or moved by the return' unless identity('k3')['GSDV_NMK_TOKEN'] == k3_token &&
    registry.dig('worktrees', 'k3', 'path') == k3_tree
  abort 'k4 took the slot of the returned K' if File.exist?(prefix('k4') + '.json')
  File.write(File.join(k3_tree, 'd.txt'), "d\n")
  cli(k3, 'result', c6, 'd.txt added', '--plan', '1', '--evidence', '- [x] d.txt')
  received(leaf, "delivery #{c6} round 2")
  cli(n, 'accept', c6, '2')
  puts 'PASS a K keeps its tree while its result is ruled on; a return reuses it in place'

  # 13. k3 is free now: its tree, TMPDIR and detached runner go, and the oldest queued K (k4)
  # starts in the freed slot; k5 and k6 follow one by one.
  k4 = identity('k4')
  abort "k4 not in its worktree: #{k4['cwd']}" unless k4.fetch('cwd') == File.join(@nmk_dir, 'worktrees', 'k4')
  until_true("k3's detached runner survived its eviction", 10) { !alive?(k3_child) }
  until_true('k3 tree or TMPDIR left behind') { !File.exist?(k3_tree) && !File.exist?(File.join(@nmk_dir, 'tmp', 'k3')) }
  abort "cap exceeded: #{tree_dirs}" if tree_dirs.size > 3
  abort 'k5 started before k4 delivered' if File.exist?(File.join(@log, Digest::SHA256.hexdigest('k5') + '.json'))
  %w[k4 k5 k6].each_cons(2) do |current, following|
    agent = identity(current)
    cli(agent, 'result', c5, "#{current} done", '--plan', '0')
    abort "#{following} not in its worktree" unless identity(following).fetch('cwd') == File.join(@nmk_dir, 'worktrees', following)
    abort "cap exceeded: #{tree_dirs}" if tree_dirs.size > 3
  end
  cli(identity('k6'), 'result', c5, 'k6 done', '--plan', '0')
  received('m1', "results #{c5} plan 0")
  puts 'PASS queued Ks start in order as slots free; evicted K loses its tree, TMPDIR and runners'

  # 14. The user pauses and resumes the workspace from a node's menu; pausing also stops
  # processes an agent detached (M here). k6 holds open work: every resume restarts it, and
  # M's summary names it as resumed.
  c7 = cli(n, 'submit', 'development', 'Feature D').fetch('change_id')
  cli(m1, 'dispatch', c7, 'Feature D work', '--plan', '0', '--to', 'k6')
  received('k6', 'Feature D work')
  m1_child = detached_child('m1')
  old_token = m1.fetch('GSDV_NMK_TOKEN')
  k6_token = identity('k6').fetch('GSDV_NMK_TOKEN')
  node_menu('Keyboard', 'Pause workspace')
  until_true('user pause not recorded') { registry.dig('environment_pause', 'reported_by') == 'user' }
  until_true("m1's detached runner survived the pause", 10) { !alive?(m1_child) }
  rejected(m1, 'Unknown live agent', 'show')
  node_menu('Keyboard', 'Resume workspace')
  until_true('resume not recorded') { registry['environment_pause'].nil? }
  m1 = until_true('m1 did not restart after resume') { identity('m1').then { |id| id if id['GSDV_NMK_TOKEN'] != old_token } }
  summary = until_true('no recovery summary after resume') do
    found = digests('m1').select { |d| d.include?('[NMK recovery for m1]') }
    found.last if found.size == 2
  end
  abort "m1 summary does not name k6 as resumed: #{summary}" unless summary.match?(/gsdv resumes these workers[^\n]*k6/)
  k6 = until_true('k6 did not restart after the first resume') { identity('k6').then { |id| id if id['GSDV_NMK_TOKEN'] != k6_token } }
  received('k6', '[NMK recovery for k6]')
  puts 'PASS user pause and resume from the node menu; pause stops detached runners; open work resumes'

  # 14b. M halts from inside its own turn: the command result reaches it, the others stop now,
  # M stops when its turn ends. After the user resumes (second resume in this process), M is
  # told the pause is over and not to halt again, and k6 restarts once more.
  k6_token = k6.fetch('GSDV_NMK_TOKEN')
  File.write(prefix('m1') + '.run', ['halt', 'Simulated disk full'].to_json)
  ran = until_true('halt result never reached m1') { JSON.parse(File.read(prefix('m1') + '.ran')) if File.exist?(prefix('m1') + '.ran') }
  abort "halt failed inside m1's turn: #{ran}" unless ran['status'] == 0 && JSON.parse(ran['out'])['environment_paused']
  until_true('halt pause not recorded') { registry.dig('environment_pause', 'reported_by') == 'm1' }
  rejected(k6, 'Unknown live agent', 'show')
  until_true('m1 kept running after its halt turn') do
    Open3.capture3(m1.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN'), @binary, 'nmk', 'show')[1].include?('Unknown live agent')
  end
  rows = journal
  halted = rows.rindex { |row| row['ev'] == 'cmd' && row['agent'] == 'm1' && row.dig('command', 'op') == 'halt' }
  stopped = rows.rindex { |row| row['ev'] == 'stop' && row['agent'] == 'm1' }
  abort 'm1 was stopped before its halt returned' unless halted && stopped && stopped > halted
  old_token = m1.fetch('GSDV_NMK_TOKEN')
  node_menu('Keyboard', 'Resume workspace')
  m1 = until_true('m1 did not restart after the second resume') { identity('m1').then { |id| id if id['GSDV_NMK_TOKEN'] != old_token } }
  summary = received('m1', 'by m1 (reason: Simulated disk full)')
  abort "m1 summary lacks the do-not-halt note: #{summary}" unless summary.include?('do not run `halt` again')
  k6 = until_true('k6 did not restart after the second resume') { identity('k6').then { |id| id if id['GSDV_NMK_TOKEN'] != k6_token } }
  received('k6', 'by m1 (reason: Simulated disk full)')
  until_true('resume note kept after everyone was told') { registry['resume_note'].nil? }
  puts 'PASS halt returns to its caller before it stops; every resume restarts open work with the pause explained'

  # 14c. N is offline (the pause stopped it) when M escalates a question and k6 delivers:
  # opening N gives one digest with both, and opening it again later repeats nothing.
  ask = cli(m1, 'escalate', c7, 'Which accent color?')
  cli(k6, 'result', c7, 'Feature D done', '--plan', '0', '--evidence', '- [x] feature D')
  until_true('c7 did not reach review') { registry.dig('changes', c7, 'reviews', 0, 'status') == 'pending' }
  node_menu('Keyboard', 'Start agent')
  n = identity(leaf)
  digest = received(leaf, "delivery #{c7} round 1")
  abort "catch-up digest lacks the question: #{digest}" unless digest.include?("decision #{ask.fetch('decision_id')}") && digest.include?('Which accent color?')
  old_token = m1.fetch('GSDV_NMK_TOKEN')
  node_menu('Keyboard', 'Pause workspace')
  until_true('pause not recorded') { registry.dig('environment_pause', 'reported_by') == 'user' }
  node_menu('Keyboard', 'Resume workspace')
  until_true('resume not recorded') { registry['environment_pause'].nil? }
  m1 = until_true('m1 did not restart after the third resume') { identity('m1').then { |id| id if id['GSDV_NMK_TOKEN'] != old_token } }
  old_n = n.fetch('GSDV_NMK_TOKEN')
  node_menu('Keyboard', 'Start agent')
  n = until_true('N did not restart') { identity(leaf).then { |id| id if id['GSDV_NMK_TOKEN'] != old_n } }
  sleep 2.5
  abort 'catch-up digest repeated' unless digests(leaf).count { |d| d.include?("delivery #{c7} round 1") } == 1
  puts 'PASS an N opened after missing a delivery and a question gets them once'

  # 15. Disk guard: free space under the floor pauses the workspace and refuses commands.
  File.write(@free, '10')
  until_true('disk guard did not pause') { registry.dig('environment_pause', 'reported_by') == 'disk guard' }
  # Pausing stops every live agent of the workspace, so their capabilities are revoked.
  rejected(m1, 'Unknown live agent', 'dispatch', c2, 'x', '--plan', '0')
  puts 'PASS disk floor pauses the workspace and stops its agents'

  # 16. Timestamped journal and the log file next to the store.
  journal = File.join(@nmk_dir, 'events.jsonl')
  wanted = %w[start stop mail digest delivered busy idle cmd worktree_prepare worktree_ready worktree_queued
              worktree_removed merge reaped breaker pause resume session_provider]
  events = until_true("journal incomplete: #{journal}") do
    rows = File.file?(journal) ? File.readlines(journal).map { |line| JSON.parse(line) } : []
    rows if (wanted - rows.map { |row| row['ev'] }).empty?
  end
  abort 'journal rows lack timestamps' unless events.all? { |row| row['at'].is_a?(Integer) && row['at'] > 1_600_000_000_000 }
  log = File.join(File.dirname(@store), 'gsdv.log')
  until_true('warnings missing from gsdv.log') { File.file?(log) && File.read(log).match?(/WARN .*build cache for k2/) }
  puts 'PASS journal has timestamped events; warnings reach gsdv.log'
ensure
  (@children || []).each { |pid| Process.kill('KILL', pid) rescue nil }
  File.chmod(0o755, @locked) if @locked && File.exist?(@locked)
  system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL)
  Timeout.timeout(8) do
    begin
      FileUtils.remove_entry_secure(dir) if File.exist?(dir)
    rescue Errno::ENOTEMPTY
      sleep 0.1
      retry
    end
  end
end
RUBY
