#!/bin/sh
# Exercise the real TUI, Unix socket and store writer through an isolated write failure.
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'digest'
require 'fileutils'
require 'json'
require 'open3'
require File.expand_path('tests/e2e/fixtures/lease_gate.rb')
require File.expand_path('tests/e2e/fixtures/nmk_why.rb')
require 'tmpdir'
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')

# Wait until the real runtime exposes a condition, e.g. the provider reports its identity.
def wait_for(description)
  deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + 25
  loop do
    value = yield
    return value if value
    raise "timed out waiting for #{description}" if Process.clock_gettime(Process::CLOCK_MONOTONIC) >= deadline
    sleep 0.1
  end
end

# Use the real Unix socket CLI, e.g. list -> persisted and pending workflow state.
def command(scope, *args)
  Open3.capture3(scope, @binary, 'nmk', *NmkWhy.args(args))
end

# Require a successful CLI response and decode its JSON payload.
def cli(scope, *args)
  output, error, status = command(scope, *args)
  raise "#{args.first}: #{error}" unless status.success?
  JSON.parse(output)
end

# Confirm a command failed with the expected error, e.g. dispatch while the store is paused.
def rejected(scope, reason, *args)
  _, error, status = command(scope, *args)
  raise "#{args.first}: #{error}" if status.success? || !error.include?(reason)
end

# Find the actual environment handed to the separately launched provider.
def peer_file(id, suffix)
  File.join(@peers, Digest::SHA256.hexdigest(id) + suffix)
end

# Wait for the fixture's SessionStart handshake and read its scope.
def identity(id)
  wait_for(id) { JSON.parse(File.read(peer_file(id, '.json'))) if File.size?(peer_file(id, '.json')) }
end

source = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
Dir.mktmpdir('gsdv-store-fault-', '/tmp') do |run|
  run = File.realpath(run)
  workspace = File.join(run, 'workspace')
  @peers = File.join(run, 'peers')
  store = File.join(run, 'store.json')
  bin = File.join(run, 'bin')
  @binary = File.join(run, 'gsdv')
  FileUtils.mkdir_p([File.join(workspace, 'gsdv-spec'), @peers, bin, File.join(run, 'home')])
  raise 'copy fixture binary failed' unless system('cp', '-c', source, @binary)
  unless system('codesign', '--verify', @binary, err: File::NULL)
    raise 'sign fixture binary failed' unless system('codesign', '--force', '--sign', '-', @binary)
  end
  File.symlink(fixture, File.join(bin, 'codex'))
  File.write(File.join(workspace, 'gsdv-spec', 'r001.root.md'), "# Requirements\n\n目标分支：main\n")
  # NMK v2 starts workers only after it can read a committed trunk.
  git = ['git', '-C', workspace]
  raise 'cannot initialize fixture trunk' unless system(*git, 'init', '-q', '-b', 'main') &&
    system(*git, 'config', 'user.name', 'NMK Fixture') &&
    system(*git, 'config', 'user.email', 'nmk@example.test') &&
    system(*git, 'add', '--', 'gsdv-spec') &&
    system(*git, 'commit', '-qm', 'Fixture trunk')
  nmk = {
    enabled: true, managers: {'m1' => 'Manager'}, workers: {'k1' => {manager: 'm1', label: 'Worker'}},
    changes: {'c1' => {source_n: 'n-root-r001', manager: 'm1', kind: 'research',
                       text: 'Check the native save path', workers: ['k1'], results: {}},
              'c2' => {source_n: 'n-root-r001', manager: 'm1', kind: 'research',
                       text: 'Check reload', workers: [], results: {}}}
  }
  LeaseGate.local(workspace)
  File.write(store, JSON.generate(active: 0, runtime_settings: {remote_server_enabled: false},
                                 workspaces: [{path: workspace, agent_kind: 'codex', nmk: nmk}]))
  socket = "gsdv-store-fault-#{Process.pid}"
  server = ['tmux', '-L', socket, '-f', '/dev/null']
  env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'),
         'NMK_FIXTURE_DIR' => @peers, 'GSDV_STORE_PATH' => store, 'TMPDIR' => run,
         'GSDV_NMK_TICK_MS' => '300', 'GSDV_NMK_PARK_AFTER_SECS' => '2',
         'HOME' => File.join(run, 'home'), 'GSDV_BIN' => nil, 'GSDV_HOOK_ENDPOINT' => nil}
  raise 'could not start isolated TUI' unless system(env, *server, 'new-session', '-d', '-s', 'fault', '-x', '120', '-y', '40',
    '-c', workspace, @binary, 'tui', '--fps', '60')
  begin
    manager = identity('m1')
    # c1 is an open assignment, so gsdv resumes k1 itself. A K never handed its active
    # assignment gets it as the assignment itself (with its new worktree), not as a recovery.
    worker = identity('k1')
    wait_for('k1 resumed with c1') do
      text = File.read(peer_file('k1', '.messages')) rescue ''
      text.include?('[NMK recovery for k1]') || text.include?('assignment c1 plan 0')
    end
    rejected(worker, 'c1 belongs to m1', 'dispatch', 'c1', 'Unauthorized', '--plan', '0')
    question = cli(worker, 'ask', 'c1', 'Which fixture should verify the rollback?', '--plan', '0').fetch('question_id')
    retry_reply = cli(worker, 'ask', 'c1', 'Which fixture should verify the rollback?', '--plan', '0')
    raise 'retry duplicated an execution question' unless retry_reply.fetch('duplicate') && retry_reply.fetch('question_id') == question
    rejected(worker, 'c1 belongs to m1', 'answer', question, 'Unauthorized answer')
    wait_for('execution question is durable') do
      state = JSON.parse(File.read(store)).fetch('workspaces').first.fetch('nmk')
      state.dig('manager_questions', question, 'worker') == 'k1'
    end
    # A new app process rebuilds K-to-M questions from the store, without provider queue history.
    raise 'cannot restart isolated TUI' unless system(env, *server, 'respawn-pane', '-k',
      '-c', workspace, @binary, 'tui', '--fps', '60')
    manager = wait_for('manager restored from the persisted workspace') do
      restored = identity('m1')
      restored if restored.fetch('GSDV_NMK_TOKEN') != manager.fetch('GSDV_NMK_TOKEN')
    end
    wait_for('recovery summary lists the open question') do
      text = File.read(peer_file('m1', '.messages')) rescue ''
      # One quoted line per open question; the full text is in `show` (pending_questions).
      text.include?("- #{question} from k1 on c1: 「Which fixture should verify the rollback?」") &&
        text.include?('Open questions (run `\\"${GSDV_BIN:-gsdv}\\" nmk show` for their full text')
    end
    recovered = cli(manager, 'show')
    raise 'execution question was lost on reopen' unless recovered.fetch('pending_questions').keys == [question]
    worker = wait_for('worker resumed after reopen') do
      restored = identity('k1')
      restored if restored.fetch('GSDV_NMK_TOKEN') != worker.fetch('GSDV_NMK_TOKEN')
    end
    cli(manager, 'answer', question, 'Use the isolated rollback fixture')
    wait_for('answer reached the worker') { File.read(peer_file('k1', '.messages')).include?('Use the isolated rollback fixture') }
    answers = cli(worker, 'show').dig('assignments', 'c1', 'answers')
    raise 'worker lost its answer' unless answers.any? { |row| row['answer'] == 'Use the isolated rollback fixture' }
    prior_worker_starts = File.readlines(peer_file('k1', '.pids')).size
    # gsdv saves the answer's delivery mark (`delivered`) after its store debounce. Breaking the store
    # before that save lands makes it the failing save: NMK pauses and stops k1 before its question
    # below ("Unknown live agent"). Wait until the store on disk holds the mark.
    journal = Dir.glob(File.join(run, 'nmk', '*', 'events.jsonl')).first
    answer_mail = wait_for('answer mail journaled') do
      File.readlines(journal).map { |line| JSON.parse(line) }.find do |row|
        row['agent'] == 'k1' && row['ev'] == 'mail' && row['head'].to_s.start_with?("answer #{question} ")
      end
    end
    wait_for('answer delivery saved') do
      delivered = JSON.parse(File.read(store)).fetch('workspaces').first.dig('nmk', 'delivered', 'k1').to_a
      delivered.include?(answer_mail.fetch('hash').to_i(16))
    end

    # Replace the store with a directory so the application cannot complete a save.
    # The writer may land a save between the two calls (e.g. k1's worktree after reopen); retry.
    begin
      File.rename(store, store + '.baseline')
      Dir.mkdir(store)
    rescue Errno::EEXIST
      retry
    end
    # The K's command needs no change or plan: gsdv knows k1's assignment.
    cli(worker, 'ask', 'Recorded before the save failed?')
    wait_for('manager pending confirmation') do
      TmuxCapture.capture(socket, 'fault:0.0').include?('Confirm recovery')
    end
    old_worker_pid = File.readlines(peer_file('k1', '.pids')).last.to_i
    wait_for('worker process stopped') do
      begin
        Process.kill(0, old_worker_pid)
        false
      rescue Errno::ESRCH
        true
      end
    end
    _, _, status = command(worker, 'result', 'c1', 'Must not finish', '--plan', '0')
    raise 'stopped worker retained its capability' if status.success?

    # Put the baseline back only where gsdv has not saved since the directory went: a save in
    # between is newer, and renaming the baseline over it would leave a stale store that no
    # later save rewrites (gsdv has nothing dirty once that save landed).
    Dir.rmdir(store)
    begin
      File.link(store + '.baseline', store)
    rescue Errno::EEXIST
      nil
    end
    File.delete(store + '.baseline')
    wait_for('durable pause after store recovery') do
      nmk = JSON.parse(File.read(store)).fetch('workspaces').first.fetch('nmk')
      saved = nmk.fetch('changes').fetch('c1')
      nmk['environment_pause'] && saved.fetch('results').empty? &&
        nmk.fetch('manager_questions').values.any? { |q| q['question'] == 'Recorded before the save failed?' }
    end
    raise 'worker restarted before confirmation' unless File.readlines(peer_file('k1', '.pids')).size == prior_worker_starts
    system(*server, 'send-keys', 'Tab', 'Enter')
    manager = wait_for('manager opened for manual confirmation') do
      next_manager = identity('m1')
      next_manager if next_manager['GSDV_NMK_TOKEN'] != manager['GSDV_NMK_TOKEN']
    end
    # The storage pause lifts once a save lands with nothing left to save (the manager's restart
    # just dirtied the store again); the execution pause stays until the user confirms.
    status = wait_for('storage pause lifted') { shown = cli(manager, 'show'); shown unless shown['storage_paused'] }
    raise 'storage pause and execution pause are not independent' unless status['environment_pause']
    rejected(manager, 'environment confirmation', 'dispatch', 'c1', 'Must remain stopped', '--plan', '0')
    system(*server, 'send-keys', 'F7')
    wait_for('recovery control is visible') do
      File.write(File.join(run, 'frame'), TmuxCapture.capture(socket, 'fault:0.0'))
      File.read(File.join(run, 'frame')).include?('Confirm recovery')
    end
    # Recovery is a click on its control; a typed `r` (as in stray text) must not confirm it.
    system(*server, 'send-keys', '-l', 'r')
    sleep 1
    raise 'a typed r confirmed recovery' unless JSON.parse(File.read(store)).fetch('workspaces').first.fetch('nmk')['environment_pause']
    lines = File.read(File.join(run, 'frame')).lines
    row = lines.index { |line| line.include?('[Confirm recovery]') }
    col = lines[row].index('[Confirm recovery]') + 3
    system(*server, 'send-keys', '-l', "\e[<0;#{col};#{row + 1}M\e[<0;#{col};#{row + 1}m")
    wait_for('execution resumes only after confirmation') do
      !JSON.parse(File.read(store)).fetch('workspaces').first.fetch('nmk')['environment_pause']
    end
    cli(manager, 'dispatch', 'c1', 'Recovered work', '--plan', '0')
    worker = wait_for('worker restarted for the recovered assignment') do
      current = identity('k1')
      current if current.fetch('GSDV_NMK_TOKEN') != worker.fetch('GSDV_NMK_TOKEN')
    end
    wait_for('recovered assignment delivered once') do
      messages = File.readlines(peer_file('k1', '.messages')).map { |line| JSON.parse(line) }
      messages.count { |line| line.include?('Recovered work') } == 1
    end
    cli(worker, 'result', 'c1', 'Native save path verified', '--plan', '0')
    prior_session = JSON.parse(File.readlines(peer_file('k1', '.sessions')).last).fetch('thread')
    released_pid = File.readlines(peer_file('k1', '.pids')).last.to_i
    # No park command: a K without work is parked after GSDV_NMK_PARK_AFTER_SECS.
    wait_for('idle worker parked, process and card released') do
      state = JSON.parse(File.read(store)).fetch('workspaces').first.fetch('nmk')
      stopped = begin
        Process.kill(0, released_pid)
        false
      rescue Errno::ESRCH
        true
      end
      stopped && state.dig('workers', 'k1', 'parked') &&
        !TmuxCapture.capture(socket, 'fault:0.0').include?('K1 Worker')
    end
    rejected(manager, 'parked', 'tell', 'k1', 'Stay parked')
    cli(manager, 'dispatch', 'c2', 'Verify settings reload', '--plan', '0')
    worker = wait_for('same worker registered its resumed conversation') do
      current = identity('k1')
      current if current.fetch('GSDV_NMK_TOKEN') != worker.fetch('GSDV_NMK_TOKEN')
    end
    session = JSON.parse(File.readlines(peer_file('k1', '.sessions')).last)
    raise 'reused worker lost its conversation' unless session.fetch('thread') == prior_session && session.fetch('resumed')
    wait_for('gsdv reused the parked K and the old result is preserved') do
      state = JSON.parse(File.read(store)).fetch('workspaces').first.fetch('nmk')
      !state.dig('workers', 'k1', 'parked') && state.dig('changes', 'c1', 'results', 'k1') == 'Native save path verified' &&
        TmuxCapture.capture(socket, 'fault:0.0').include?('K1 Worker')
    end
    # A provider that keeps refusing the same digest trips the breaker instead of retrying forever.
    File.write(File.join(@peers, 'reject-queue'), '')
    cli(manager, 'tell', 'k1', 'Undeliverable note')
    wait_for('delivery breaker') do
      JSON.parse(File.read(store)).fetch('workspaces').first.fetch('nmk').dig('unhealthy', 'k1').to_s.include?('delivery failed')
    end
    File.unlink(File.join(@peers, 'reject-queue'))
    cli(manager, 'halt', 'Shared toolchain is unavailable')
    # The compact tree names the pause under the manager tab; the reason is in the ledger.
    wait_for('halt pause appears on the manager tab with its reason') do
      TmuxCapture.capture(socket, 'fault:0.0').include?('Workspace paused') &&
        JSON.parse(File.read(store)).fetch('workspaces').first.fetch('nmk').dig('environment_pause', 'reason').to_s.include?('Shared toolchain')
    end
    puts 'PASS NMK auto-resumes, auto-parks and reuses workers, breaks on failing delivery, with shared-fault recovery'
  rescue
    puts(TmuxCapture.capture(socket, 'fault:0.0', '-S', '-40')) rescue nil
    raise
  ensure
    # gsdv and its agents exit before Dir.mktmpdir removes the folder they write into.
    E2eCleanup.stop_tmux(socket)
  end
end
RUBY
