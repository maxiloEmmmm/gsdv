#!/bin/sh
# Exercise the NMK agent protocol end to end in the terminal UI on a private tmux server
# (no desktop window): restart summary, digests, await, deterministic routing, K<->K CC,
# worktree merge queue, repeat breaker and the disk guard.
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

# Run git in a directory. Example: git(@workspace, 'status').
def git(dir, *args)
  out, err, status = Open3.capture3('git', '-c', 'user.name=t', '-c', 'user.email=t@t', *args, chdir: dir)
  abort "git #{args.join(' ')}: #{err}" unless status.success?
  out
end

binary = File.realpath(ARGV.fetch(0))
@socket = "gsdv-nmk-protocol-#{Process.pid}"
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
  @warm_mtime = Time.at(1_700_000_000)
  File.utime(@warm_mtime, @warm_mtime, @workspace + '/target/debug/deps/libwarm.rlib')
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
  nmk = {enabled: false, managers: {m1: 'M1'}, workers: {k1: {manager: 'm1', label: 'Legacy'}},
         changes: {c1: {source_n: leaf, manager: 'm1', kind: 'development', text: 'Legacy work',
                        workers: ['k1'], instructions: {k1: 'Finish the legacy work'}, results: {}}},
         sessions: {m1: {codex: m1_thread}, k1: {codex: k1_thread}}}
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
  @free = File.join(tmp, 'free-mb')
  File.write(@free, '100000')
  env = ['env', '-i', "HOME=#{tmp}/home", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{tmp}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1000', "GSDV_NMK_FAKE_FREE_FILE=#{@free}",
         'GSDV_NMK_PARK_AFTER_SECS=600']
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
  [m1_thread, k1_thread].each do |thread|
    left = JSON.parse(File.read(File.join(@log, thread + '.pending'))).map { |entry| entry['id'] }
    abort "backlog not dropped for #{thread}: #{left}" unless left == ['user']
  end
  abort 'k1 does not run in its worktree' unless k1.fetch('cwd') == @workspace
  puts 'PASS restart: one recovery summary per agent, backlog dropped, user input kept'

  # Open the leaf N from the graph.
  tmux('send-keys', '-t', 'nmk:0.0', 'Home')
  %w[Right Right Right].each { |key| tmux('send-keys', '-t', 'nmk:0.0', key) }
  shown('Keyboard')
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  n = identity(leaf)

  # 2. Batch digest: a K question and an N submit inside one coalescing window -> one M turn.
  before = digests('m1').size
  cli(k1, 'ask', 'c1', 'Keep the legacy flag?', '--plan', '0')
  c2 = cli(n, 'submit', 'development', 'Feature A').fetch('change_id')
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
  received('k2', 'Implement feature A')
  abort 'await did not register' unless cli(m1, 'await', c2).fetch('awaiting')
  File.write(File.join(tree, 'feature.txt'), "feature A\n")
  cli(k2, 'result', c2, 'Feature A done', '--plan', '0', '--evidence', '- [x] feature.txt exists')
  received('m1', "results #{c2} plan 0")
  until_true('feature.txt was not merged') { File.exist?(File.join(@workspace, 'feature.txt')) }
  until_true('merge status missing') { registry.dig('changes', c2, 'merges', 'k2').then { |s| s.is_a?(Hash) && s.key?('merged') } }
  abort 'awaited change went to review' if registry.dig('changes', c2, 'reviews')
  puts 'PASS show limit, await wake, per-K worktree with a seeded build cache, in-order merge'
  # NMK_PROTOCOL_ONLY=worktree stops after the worktree cases (restart and batch run first as setup).
  exit if ENV['NMK_PROTOCOL_ONLY'] == 'worktree'

  # 5. Deterministic review: k1 alone with complete evidence -> straight to N; M is not woken.
  quiet('m1') do
    cli(k1, 'result', 'c1', 'Legacy done', '--plan', '0', '--evidence', "- [x] unit tests\n- [x] smoke")
    received(leaf, 'delivery c1 round 1')
  end
  # 6. Return goes back to the same K with the user's words; M is not woken.
  quiet('m1') do
    cli(n, 'return', 'c1', '1', 'Please also handle the empty state.')
    received('k1', "Their feedback, verbatim:\nPlease also handle the empty state.")
  end
  until_true('return did not open plan 1 on k1') { registry.dig('changes', 'c1', 'dispatch_rounds', 'k1') == 1 }
  # The redispatch gave k1 its first worktree, so gsdv restarted it there (new capability).
  k1_tree = until_true('k1 worktree not saved') { registry.dig('worktrees', 'k1', 'path') }
  until_true('k1 restarted in its worktree') { identity('k1')['cwd'] == k1_tree }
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
  cli(k2, 'tell', 'k1', 'Same note again')
  until_true('breaker did not trip on k2') { registry.dig('unhealthy', 'k2') }
  received('m1', 'breaker tripped on k2')
  rejected(m1, 'repeat breaker', 'dispatch', 'c1', 'x', '--plan', '1', '--to', 'k2')
  # Provider replay storm: k1 starts 4 turns with no new input -> stopped.
  File.write(File.join(@log, Digest::SHA256.hexdigest('k1') + '.storm'), '5')
  until_true('turn-loop breaker did not trip on k1', 20) { registry.dig('unhealthy', 'k1') }
  puts 'PASS dedupe delivers once; repeated sends and replayed turns trip the breaker'

  # 11. Disk guard: free space under the floor pauses the workspace and refuses commands.
  File.write(@free, '10')
  until_true('disk guard did not pause') { registry.dig('environment_pause', 'reported_by') == 'disk guard' }
  # Pausing stops every live agent of the workspace, so their capabilities are revoked.
  rejected(m1, 'Unknown live agent', 'dispatch', c2, 'x', '--plan', '0')
  puts 'PASS disk floor pauses the workspace and stops its agents'
ensure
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
