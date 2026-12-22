#!/bin/sh
# NMK v2 ledger and command skeleton through the real TUI, socket and store writer, with the fake
# provider v2 (docs/nmk-v2-plan.md §9.2): a fresh store gets NS Main in ledger.json at
# <store dir>/nmk/<xxh3(workspace)>/ledger.json; the v1 `nmk` store key is neither read nor
# migrated (and gone after the next save); the ledger survives a restart (sessions resume); a
# failed ledger write pauses NMK and keeps the old file; `gsdv nmk whoami` for a main dialogue,
# an N and an M; `--as k1` inside M is m1:k1, `--as` from an N is refused, a K context without
# `--as` is refused; every M / K reply ends with the unread line.
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'digest'
require 'fileutils'
require 'json'
require 'tmpdir'
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require File.expand_path('tests/e2e/fixtures/lease_gate.rb')
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/xxh3.rb')
require File.expand_path('tests/e2e/fixtures/nmk_v2_nav.rb')
include NmkV2Nav

# The ledger as saved. Example: ledger.dig('agents', 'm1').
def ledger
  JSON.parse(File.read(@ledger_path))
end

# Wait until the block returns a truthy value, e.g. a file appears; fail after `seconds`.
# Example: wait_for('ledger') { File.file?(path) } -> true.
def wait_for(what, seconds = 30)
  deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + seconds
  loop do
    value = yield
    return value if value
    raise "timed out waiting for #{what}" if Process.clock_gettime(Process::CLOCK_MONOTONIC) > deadline
    sleep 0.1
  end
end

# The fake provider's file of agent `id`, e.g. peer('m1', '.ran').
def peer(id, suffix)
  File.join(@peers, Digest::SHA256.hexdigest(id) + suffix)
end

# Send keys to the TUI, e.g. keys('Down', 'Enter').
def keys(*names)
  system('tmux', '-L', @socket, 'send-keys', '-t', @pane, *names) || raise('tmux send-keys failed')
end

# Open agent `id` like the user (nmk_v2_nav.rb `show`), again until its process (a new pid)
# is there, since N and M wait for the lease gate. Example: open('m1') -> m1 runs.
def open(id)
  before = File.file?(peer(id, '.pids')) ? File.readlines(peer(id, '.pids')).size : 0
  wait_for("#{id} started", 60) do
    show(id)
    deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + 3
    started = false
    until started || Process.clock_gettime(Process::CLOCK_MONOTONIC) > deadline
      started = File.file?(peer(id, '.pids')) && File.readlines(peer(id, '.pids')).size > before
      sleep 0.1
    end
    started
  end
  wait_for("#{id} identity") { File.size?(peer(id, '.json')) }
end

# Make agent `id` run COMMAND (the fake provider's form, see nmk_provider_v2.rb) and return the
# result row {status, out, err}. Example: run('m1', ['whoami']) -> {"status" => 0, "out" => "你是 m1…"}.
def run(id, command)
  File.delete(peer(id, '.ran')) if File.exist?(peer(id, '.ran'))
  publish_trigger(peer(id, '.run'), command.to_json)
  wait_for("#{id} ran #{command.to_json}") { File.size?(peer(id, '.ran')) && JSON.parse(File.read(peer(id, '.ran'))) }
end

# Fail with `message` and the result unless `ok`. Example: check(row['status'] == 0, 'whoami', row).
def check(ok, message, row = nil)
  raise "FAIL #{message}#{row ? ": #{row.to_json}" : ''}" unless ok
end

# The unread line an M (or K `k`) reply ends with. Example: unread_line(nil) -> "未读 0 条（`gsdv nmk inbox`）".
def unread_line(k)
  command = k ? "gsdv nmk --as #{k} inbox" : 'gsdv nmk inbox'
  "未读 0 条（`#{command}`）"
end

# Start the TUI in a fresh tmux server. Example: start_tui -> the NMK list is on screen.
def start_tui
  system(@env, 'tmux', '-L', @socket, '-f', '/dev/null', 'new-session', '-d', '-s', 'ledger', '-x', '140',
         '-y', '40', '-c', @workspace, @binary, 'tui', '--fps', '30') || raise('cannot start the TUI')
  wait_for('the NMK NS list') { screen.include?('Overview') && screen.include?('+ NS') }
end

source = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider_v2.rb')
Dir.mktmpdir('gsdv-nmk-ledger-', '/tmp') do |run|
  run = File.realpath(run)
  @workspace = File.join(run, 'workspace')
  @peers = File.join(run, 'peers')
  bin = File.join(run, 'bin')
  store = File.join(run, 'store.json')
  @binary = File.join(run, 'gsdv')
  FileUtils.mkdir_p([File.join(@workspace, 'gsdv-spec'), @peers, bin, File.join(run, 'home')])
  FileUtils.cp(source, @binary)
  system('codesign', '--force', '--sign', '-', @binary, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  File.symlink(fixture, File.join(bin, 'codex'))
  File.write(File.join(@workspace, 'gsdv-spec', 'r001.root.md'), "# Requirements\n")
  git = ['git', '-C', @workspace]
  raise 'cannot create the trunk' unless system(*git, 'init', '-q', '-b', 'main') &&
    system(*git, 'config', 'user.name', 'NMK Fixture') &&
    system(*git, 'config', 'user.email', 'nmk@example.test') &&
    system(*git, 'add', '--', 'gsdv-spec') && system(*git, 'commit', '-qm', 'trunk')
  LeaseGate.local(@workspace)
  # A v1 ledger under the old `nmk` key: never read, never migrated.
  old = {enabled: true, managers: {'m1' => 'Old manager'}, workers: {'k1' => {manager: 'm1', label: 'K1'}},
         changes: {'c1' => {source_n: 'n-ws', manager: 'm1', kind: 'research', text: 'old work',
                            workers: ['k1'], results: {}}}}
  File.write(store, JSON.generate(active: 0, runtime_settings: {remote_server_enabled: false},
                                 workspaces: [{path: @workspace, agent_kind: 'codex', nmk: old,
                                               nmk_settings: {mode: 'nmk'}}]))
  nmk_dir = File.join(run, 'nmk', Xxh3.hex(@workspace))
  ledger_path = File.join(nmk_dir, 'ledger.json')
  @ledger_path = ledger_path
  @socket = "gsdv-nmk-ledger-#{Process.pid}"
  @pane = 'ledger:0.0'
  @env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'NMK_FIXTURE_DIR' => @peers,
          'GSDV_STORE_PATH' => store, 'TMPDIR' => run, 'HOME' => File.join(run, 'home'),
          'GSDV_BIN' => nil, 'GSDV_HOOK_ENDPOINT' => nil, 'GSDV_AGENT_ID' => nil, 'GSDV_NMK_PROC' => nil,
          'CODEX_THREAD_ID' => nil}
  begin
    # 1. A fresh store: NS Main in ledger.json at the workspace's NMK dir; the v1 key is ignored.
    start_tui
    ledger = wait_for('ledger.json at the workspace NMK dir') { File.size?(ledger_path) && JSON.parse(File.read(ledger_path)) }
    check(ledger.dig('ns', 'main', 'label') == 'Main', 'NS Main', ledger)
    check(ledger.fetch('agents').keys == ['c-main'], 'only the Main dialogue: no v1 m1 / k1', ledger)
    check(!ledger.key?('changes'), 'no v1 change migrated', ledger)
    wait_for('the next store save drops the old nmk key') do
      saved = JSON.parse(File.read(store)).fetch('workspaces').first
      !saved.key?('nmk') && saved.dig('nmk_settings', 'mode') == 'nmk'
    end
    puts 'ok fresh store: NS Main in ledger.json, v1 nmk key neither read nor migrated'

    # 2. The main dialogue: whoami, no unread line (it has no mailbox).
    open('c-main')
    row = run('c-main', ['whoami'])
    check(row['status'].zero? && row['out'].include?('你是 c-main') && row['out'].include?('主对话'), 'main whoami', row)
    check(!row['out'].include?('未读'), 'no unread line for the main dialogue', row)
    row = run('c-main', ['--json', 'whoami'])
    who = JSON.parse(row['out'])
    check(who['role'] == 'c' && who['ns'] == 'main' && !who.key?('unread'), 'main whoami --json', row)
    thread = JSON.parse(File.readlines(peer('c-main', '.sessions')).last).fetch('thread')
    wait_for('c-main session in ledger.json') do
      JSON.parse(File.read(ledger_path)).dig('agents', 'c-main', 'sessions', 'codex') == thread
    end
    puts 'ok main dialogue: whoami, session recorded'

    # 3. Restart with an N, a spare N and an M added to the ledger file.
    E2eCleanup.stop_tmux(@socket)
    ledger = JSON.parse(File.read(ledger_path))
    ledger['agents']['n1'] = {ns: 'main', role: 'n', label: 'ui'}
    ledger['agents']['n2'] = {ns: 'main', role: 'n', label: 'spare'}
    ledger['agents']['m1'] = {ns: 'main', role: 'm', label: 'billing'}
    ledger['serials'] = (ledger['serials'] || {}).merge('n' => 2, 'm' => 1)
    File.write(ledger_path, JSON.pretty_generate(ledger))
    start_tui
    open('c-main')
    session = JSON.parse(File.readlines(peer('c-main', '.sessions')).last)
    check(session['resumed'] && session['thread'] == thread, 'c-main resumed its session after the restart', session)
    puts 'ok ledger persists across restart: c-main resumes its thread'

    # 4. An N: whoami, and `--as` is refused.
    open('n1')
    row = run('n1', ['--json', 'whoami'])
    who = JSON.parse(row['out'])
    check(who['role'] == 'n' && who['agent'] == 'n1' && !who.key?('unread'), 'N whoami', row)
    row = run('n1', {argv: ['whoami'], as: 'k1', sub: nil})
    check(row['status'] == 1 && row['err'].include?('--as is for a K inside its M'), '--as from an N refused', row)
    puts 'ok N: whoami, --as refused'

    # 5. An M and its K: whoami, attribution, rules, inbox, every reply with the unread line.
    open('m1')
    row = run('m1', ['whoami'])
    check(row['status'].zero? && row['out'].include?('你是 m1') && row['out'].rstrip.end_with?(unread_line(nil)), 'M whoami', row)
    row = run('m1', {argv: ['--json', 'whoami'], as: 'k1'})
    who = JSON.parse(row['out'])
    check(who['name'] == 'm1:k1' && who['role'] == 'k' && who['unread'] == 0, '--as k1 inside M is m1:k1', row)
    row = run('m1', {argv: ['whoami'], as: 'k1', sub: nil})
    check(row['status'].zero? && row['out'].include?('m1:k1') && row['out'].rstrip.end_with?(unread_line('k1')), '--as k1 from M itself', row)
    row = run('m1', ['rules'])
    check(row['status'].zero? && row['out'].start_with?('# NMK · 所有角色') && row['out'].include?('# M · 调度') && row['out'].rstrip.end_with?(unread_line(nil)), 'M rules', row)
    row = run('m1', {argv: ['rules'], as: 'k1'})
    check(row['status'].zero? && row['out'].start_with?('# NMK · 所有角色') && row['out'].include?('# K · 执行') && row['out'].rstrip.end_with?(unread_line('k1')), 'K rules', row)
    row = run('m1', ['inbox'])
    check(row['status'].zero? && row['out'].include?('没有新信') && row['out'].rstrip.end_with?(unread_line(nil)), 'M inbox', row)
    row = run('m1', {argv: ['inbox'], as: 'k1'})
    check(row['status'] == 1 && row['err'].include?('k1 is not declared in m1') && row['err'].rstrip.end_with?(unread_line('k1')), 'undeclared K refused', row)
    row = run('m1', ['--json', 'inbox'])
    reply = JSON.parse(row['out'])
    check(reply == {'mail' => [], 'wake' => [], 'questions' => [], 'unread' => 0}, 'M inbox --json', row)
    row = run('m1', {argv: ['inbox'], sub: 'k2'})
    check(row['status'] == 1 && row['err'].include?("not in m1's own thread"), 'a K context without --as refused', row)
    events = Dir.glob(File.join(nmk_dir, 'events.jsonl')).flat_map { |path| File.readlines(path).map { |line| JSON.parse(line) } }
    check(events.any? { |event| event['ev'] == 'cmd' && event['agent'] == 'm1:k1' }, 'journal names m1:k1')
    puts 'ok M and K: whoami, --as attribution, rules, inbox, unread line on every reply'

    # 6. A failed ledger write pauses NMK and keeps the old file; the next good save resumes.
    before = File.read(ledger_path)
    FileUtils.chmod(0o555, nmk_dir)
    begin
      open('n2')
      run('n2', ['whoami'])
      wait_for('NMK paused') do
        reason = JSON.parse(run('n2', ['--json', 'whoami'])['out'])['paused']
        reason&.include?('ledger.json')
      end
      row = run('m1', ['inbox'])
      check(row['status'] == 1 && row['err'].include?('NMK is paused') && row['err'].rstrip.end_with?(unread_line(nil)), 'write command refused while paused', row)
      check(File.read(ledger_path) == before, 'the old ledger.json is kept')
    ensure
      FileUtils.chmod(0o755, nmk_dir)
    end
    wait_for('a good save resumes NMK') { JSON.parse(run('n2', ['--json', 'whoami'])['out'])['paused'].nil? }
    wait_for('n2 session written') { JSON.parse(File.read(ledger_path)).dig('agents', 'n2', 'sessions', 'codex') }
    puts 'ok ledger write failure: NMK paused, old file kept, resumed after the next save'

    # 7. Every session survives another restart.
    E2eCleanup.stop_tmux(@socket)
    agents = JSON.parse(File.read(ledger_path)).fetch('agents')
    check(%w[c-main n1 n2 m1].all? { |id| agents.dig(id, 'sessions', 'codex') }, 'every session in ledger.json', agents)
    puts 'PASS nmk_ledger'
  rescue
    puts(screen(@pane, '-S', '-40')) rescue nil
    raise
  ensure
    E2eCleanup.stop_tmux(@socket)
  end
end
RUBY
