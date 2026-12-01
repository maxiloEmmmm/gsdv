#!/bin/sh
# Exercise the real TUI, Unix socket and store writer through an isolated write failure.
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'digest'
require 'fileutils'
require 'json'
require 'open3'
require 'tmpdir'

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
  Open3.capture3(scope, @binary, 'nmk', *args)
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

source = File.realpath(ARGV.fetch(0))
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
Dir.mktmpdir('gsdv-store-fault-', '/tmp') do |run|
  run = File.realpath(run)
  workspace = File.join(run, 'workspace')
  @peers = File.join(run, 'peers')
  store = File.join(run, 'store.json')
  bin = File.join(run, 'bin')
  @binary = File.join(run, 'gsdv')
  FileUtils.mkdir_p([File.join(workspace, 'gsdv-spec'), @peers, bin])
  raise 'copy fixture binary failed' unless system('cp', '-c', source, @binary)
  unless system('codesign', '--verify', @binary, err: File::NULL)
    raise 'sign fixture binary failed' unless system('codesign', '--force', '--sign', '-', @binary)
  end
  File.symlink(fixture, File.join(bin, 'codex'))
  File.write(File.join(workspace, 'gsdv-spec', 'r001.root.md'), "# Requirements\n")
  nmk = {
    enabled: true, managers: {'m1' => 'Manager'}, workers: {'k1' => {manager: 'm1', label: 'Worker'}},
    changes: {'c1' => {source_n: 'n-root-r001', manager: 'm1', kind: 'research',
                       text: 'Check the native save path', workers: ['k1'], results: {}},
              'c2' => {source_n: 'n-root-r001', manager: 'm1', kind: 'research',
                       text: 'Check reload', workers: [], results: {}}}
  }
  File.write(store, JSON.generate(active: 0, runtime_settings: {remote_server_enabled: false},
                                 workspaces: [{path: workspace, agent_kind: 'codex', nmk: nmk}]))
  server = ['tmux', '-L', "gsdv-store-fault-#{Process.pid}", '-f', '/dev/null']
  env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'),
         'NMK_FIXTURE_DIR' => @peers, 'GSDV_STORE_PATH' => store, 'TMPDIR' => run}
  raise 'could not start isolated TUI' unless system(env, *server, 'new-session', '-d', '-x', '120', '-y', '40',
    '-c', workspace, @binary, 'tui', '--fps', '60')
  begin
    manager = identity('m1')
    raise 'worker did not start' unless cli(manager, 'resume-work', 'c1', 'k1').fetch('delivered')
    worker = identity('k1')
    rejected(worker, 'Only its manager', 'rename-k', 'k1', 'Unauthorized rename')
    rejected(manager, 'unfinished assignment', 'park-k', 'k1')
    question = cli(worker, 'ask', 'c1', 'Which fixture should verify the rollback?').fetch('question_id')
    retry_reply = cli(worker, 'ask', 'c1', 'Which fixture should verify the rollback?')
    raise 'retry duplicated an execution question' unless retry_reply.fetch('duplicate') && retry_reply.fetch('question_id') == question
    rejected(worker, 'Only the assigned manager', 'answer', question, 'Unauthorized answer')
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
    recovered = cli(manager, 'list')
    raise 'execution question was lost on reopen' unless recovered.fetch('pending_manager_questions') == [question]
    answer = cli(manager, 'answer', question, 'Use the isolated rollback fixture')
    raise 'answer started an idle worker' if answer.fetch('delivered') || cli(manager, 'list').fetch('running_workers').include?('k1')
    raise 'worker did not resume after reopen' unless cli(manager, 'resume-work', 'c1', 'k1').fetch('delivered')
    worker = wait_for('worker restored after manager reply') do
      restored = identity('k1')
      restored if restored.fetch('GSDV_NMK_TOKEN') != worker.fetch('GSDV_NMK_TOKEN')
    end
    raise 'worker lost its offline answer' unless cli(worker, 'list').dig('manager_questions', question, 'answer') == 'Use the isolated rollback fixture'
    prior_worker_starts = File.readlines(peer_file('k1', '.pids')).size
    fault = File.join(@peers, 'reject-queue')
    File.write(fault, '')
    rejected(manager, 'fixture provider rejected', 'send', 'k1', 'Undeliverable message')
    failed = cli(manager, 'dispatch', 'c1', 'k1', 'Retry this assignment')
    raise 'failed dispatch was reported as delivered' if failed.fetch('delivered')
    raise 'missing provider failure' unless failed.fetch('delivery_error').include?('fixture provider rejected')
    File.unlink(fault)
    raise 'failed assignment could not be resumed' unless cli(manager, 'resume-work', 'c1', 'k1').fetch('delivered')
    raise 'resume repeated a confirmed delivery' if cli(manager, 'resume-work', 'c1', 'k1').fetch('resumed')

    # Replace the store with a directory so the application cannot complete a save.
    File.rename(store, store + '.baseline')
    Dir.mkdir(store)
    cli(worker, 'progress', 'c1', 'Checkpoint recorded before save failed', '--plan', '0')
    wait_for('manager pending confirmation') do
      `#{server.join(' ')} capture-pane -p`.include?('Confirm recovery')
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
    raise 'blocked dispatch reached provider' if File.read(peer_file('k1', '.messages')).include?('Must not launch')

    Dir.rmdir(store)
    File.rename(store + '.baseline', store)
    wait_for('durable pause after store recovery') do
      nmk = JSON.parse(File.read(store)).fetch('workspaces').first.fetch('nmk')
      saved = nmk.fetch('changes').fetch('c1')
      nmk['environment_pause'] && saved.fetch('results').empty? &&
        saved.fetch('progress').fetch('k1') == 'Checkpoint recorded before save failed'
    end
    raise 'worker restarted before confirmation' unless File.readlines(peer_file('k1', '.pids')).size == prior_worker_starts
    system(*server, 'send-keys', 'Tab', 'Enter')
    manager = wait_for('manager opened for manual confirmation') do
      next_manager = identity('m1')
      next_manager if next_manager['GSDV_NMK_TOKEN'] != manager['GSDV_NMK_TOKEN']
    end
    wait_for('storage error clears independently of execution pause') do
      status = cli(manager, 'list')
      status['environment_pause'] && !status['storage_paused']
    end
    rejected(manager, 'environment confirmation', 'dispatch', 'c1', 'k1', 'Must remain stopped')
    system(*server, 'send-keys', 'F7')
    wait_for('recovery control is visible') do
      system(*server, 'capture-pane', '-p', out: File.join(run, 'frame'))
      File.read(File.join(run, 'frame')).include?('Confirm recovery')
    end
    system(*server, 'send-keys', '-l', 'r')
    wait_for('execution resumes only after confirmation') { !cli(manager, 'list')['environment_pause'] }
    raise 'dispatch failed after recovery' unless cli(manager, 'dispatch', 'c1', 'k1', 'Recovered work').fetch('delivered')
    messages = File.readlines(peer_file('k1', '.messages')).map { |line| JSON.parse(line) }
    raise 'recovery replayed the new dispatch' unless messages.count { |line| line.include?('Recovered work') } == 1
    worker = identity('k1')
    cli(worker, 'result', 'c1', 'Native save path verified', '--plan', '0')
    prior_session = JSON.parse(File.readlines(peer_file('k1', '.sessions')).last).fetch('thread')
    released_pid = File.readlines(peer_file('k1', '.pids')).last.to_i
    cli(manager, 'park-k', 'k1')
    wait_for('manager released the worker process and card') do
      state = cli(manager, 'list')
      stopped = begin
        Process.kill(0, released_pid)
        false
      rescue Errno::ESRCH
        true
      end
      stopped && state.dig('workers', 'k1', 'parked') && !state.fetch('running_workers').include?('k1') &&
        !Open3.capture3(*server, 'capture-pane', '-p').first.include?('K1 Worker')
    end
    rejected(manager, 'Dispatch a new assignment', 'send', 'k1', 'Stay parked')
    cli(manager, 'rename-k', 'k1', 'Verify reload')
    raise 'reused worker did not receive new assignment' unless cli(manager, 'dispatch', 'c2', 'k1', 'Verify settings reload').fetch('delivered')
    worker = wait_for('same worker registered its resumed conversation') do
      current = identity('k1')
      current if current.fetch('GSDV_NMK_TOKEN') != worker.fetch('GSDV_NMK_TOKEN')
    end
    session = JSON.parse(File.readlines(peer_file('k1', '.sessions')).last)
    raise 'reused worker lost its conversation' unless session.fetch('thread') == prior_session && session.fetch('resumed')
    wait_for('new name is shown and the old result is preserved') do
      state = cli(manager, 'list')
      !state.dig('workers', 'k1', 'parked') && state.dig('changes', 'c1', 'results', 'k1') == 'Native save path verified' &&
        Open3.capture3(*server, 'capture-pane', '-p').first.include?('K1 Verify reload')
    end
    cli(worker, 'report-environment-failure', 'Shared toolchain is unavailable')
    wait_for('worker report appears on the manager tab') do
      `#{server.join(' ')} capture-pane -p`.include?('Shared toolchain')
    end
    puts 'PASS native NMK manager parks and reuses workers, with shared-fault recovery'
  rescue
    system(*server, 'capture-pane', '-p', '-S', '-40')
    raise
  ensure
    system(*server, 'kill-server', err: File::NULL)
  end
end
RUBY
