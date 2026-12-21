# One NMK v2 E2E session: a git workspace with gsdv-spec documents, the TUI in a private tmux
# server with the fake provider v2 (nmk_provider_v2.rb) on PATH, the workspace's ledger.json
# (written before a start, read back while it runs) and the agents' commands through their
# trigger files. A restart stops gsdv (after the ledger reached the disk), lets the test edit
# ledger.json (e.g. the NS focus, set by a click in the UI) and starts it again.
# Example: require File.expand_path('tests/e2e/fixtures/nmk_v2_session.rb')
#          s = NmkV2Session.new(run_dir, binary, 'spec'); s.workspace_files(files); s.start
require 'digest'
require 'fileutils'
require 'json'
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require File.expand_path('tests/e2e/fixtures/lease_gate.rb')
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/xxh3.rb')

class NmkV2Session
  # The workspace root, e.g. /tmp/gsdv-nmk-spec-x/workspace.
  attr_reader :workspace
  # The workspace's ledger.json.
  attr_reader :ledger_path
  # The bin directory on the agents' PATH (fake codex / claude, test wrappers).
  attr_reader :bin
  # The run directory, e.g. /tmp/gsdv-nmk-spec-x.
  attr_reader :dir

  # A session in `dir` (a fresh temporary directory) for `binary`; `name` names the tmux server.
  # Example: NmkV2Session.new('/tmp/x', 'target/release-fast/gsdv', 'spec').
  def initialize(dir, binary, name)
    @dir = dir
    @workspace = File.join(dir, 'workspace')
    @peers = File.join(dir, 'peers')
    @bin = File.join(dir, 'bin')
    @store = File.join(dir, 'store.json')
    @binary = File.join(dir, 'gsdv')
    FileUtils.mkdir_p([@workspace, @peers, @bin, File.join(dir, 'home')])
    FileUtils.cp(binary, @binary)
    system('codesign', '--force', '--sign', '-', @binary, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
    fixture = File.expand_path('tests/e2e/fixtures/nmk_provider_v2.rb')
    File.symlink(fixture, File.join(@bin, 'codex'))
    @ledger_path = File.join(dir, 'nmk', Xxh3.hex(@workspace), 'ledger.json')
    @socket = "gsdv-nmk-#{name}-#{Process.pid}"
    @pane = "#{name}:0.0"
    @name = name
  end

  # Write the workspace's files (relative path -> text), commit them on main and record the
  # local-only lease choice. Example: workspace_files('gsdv-spec/r001.root.md' => "# ws\n").
  def workspace_files(files)
    files.each do |path, text|
      full = File.join(@workspace, path)
      FileUtils.mkdir_p(File.dirname(full))
      File.write(full, text)
    end
    raise 'cannot create the repository' unless git('init', '-q', '-b', 'main') &&
      git('config', 'user.name', 'NMK Fixture') && git('config', 'user.email', 'nmk@example.test') &&
      git('add', '-A') && git('commit', '-qm', 'fixture')
    LeaseGate.local(@workspace)
    File.write(@store, JSON.generate(active: 0, runtime_settings: {remote_server_enabled: false},
                                     workspaces: [{path: @workspace, agent_kind: 'codex',
                                                   nmk_settings: {mode: 'nmk'}}]))
  end

  # Run git in the workspace; true when it succeeded. Example: git('commit', '-qam', 'x').
  def git(*args)
    system('git', '-C', @workspace, *args)
  end

  # Text of `path` on the workspace's main branch, e.g. show('gsdv-spec/ps/p001.app/t001.task-shop.md').
  def show(path)
    IO.popen(['git', '-C', @workspace, 'show', "main:#{path}"], err: File::NULL, &:read)
  end

  # The ledger as on disk, e.g. ledger['agents'].keys -> ["c-main", "m1"].
  def ledger
    JSON.parse(File.read(@ledger_path))
  end

  # Write the ledger (gsdv stopped), e.g. write_ledger(ledger.merge('bindings' => [])).
  def write_ledger(value)
    FileUtils.mkdir_p(File.dirname(@ledger_path))
    File.write(@ledger_path, JSON.pretty_generate(value))
  end

  # Wait until the block returns a truthy value; fail after `seconds`.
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

  # Wait until ledger.json on disk satisfies the block (the store writer debounces), e.g.
  # saved('d1 asked') { |l| l['questions']&.key?('d1') }.
  def saved(what, seconds = 30)
    wait_for("ledger.json: #{what}", seconds) do
      value = (ledger rescue nil)
      value && yield(value) ? value : nil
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

  # The TUI's current frame.
  def screen
    TmuxCapture.capture(@socket, @pane)
  end

  # Start the TUI. Example: start -> the agent list shows c-main.
  def start
    env = {'PATH' => @bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'NMK_FIXTURE_DIR' => @peers,
           'GSDV_STORE_PATH' => @store, 'TMPDIR' => @dir, 'HOME' => File.join(@dir, 'home'),
           'GSDV_BIN' => nil, 'GSDV_HOOK_ENDPOINT' => nil, 'GSDV_AGENT_ID' => nil, 'GSDV_NMK_TOKEN' => nil,
           'CODEX_THREAD_ID' => nil}
    system(env, 'tmux', '-L', @socket, '-f', '/dev/null', 'new-session', '-d', '-s', @name, '-x', '160',
           '-y', '45', '-c', @workspace, @binary, 'tui', '--fps', '30') || raise('cannot start the TUI')
    wait_for('the NMK agent list') { screen.include?('c-main') }
  end

  # Stop the TUI and every process under it. Example: stop -> gsdv and the fake agents exited.
  def stop
    E2eCleanup.stop_tmux(@socket)
  end

  # Stop, let the block edit the ledger, start again. Example: restart { |l| l['ns']['main']['focus'] = 'd1' }.
  def restart
    stop
    if block_given?
      value = ledger
      yield value
      write_ledger(value)
    end
    start
  end

  # Open the agent on list row `row` (0 = first) until a new process of it runs, e.g. open(3, 'm1').
  def open(row, id)
    before = File.file?(peer(id, '.pids')) ? File.readlines(peer(id, '.pids')).size : 0
    wait_for("#{id} started", 60) do
      keys('F7')
      sleep 0.2
      8.times { keys('Up') }
      row.times { keys('Down') }
      keys('Enter')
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

  # Make agent `id` run `gsdv nmk ARGV` (spec writes get a --why, nmk_why.rb) and return the
  # result row {status, out, err}. Example: run('c-main', ['whoami']) -> {"status" => 0, …}.
  def run(id, argv, seconds = 60)
    File.delete(peer(id, '.ran')) if File.exist?(peer(id, '.ran'))
    publish_trigger(peer(id, '.run'), argv.to_json)
    wait_for("#{id} ran #{argv.to_json}", seconds) do
      File.size?(peer(id, '.ran')) && JSON.parse(File.read(peer(id, '.ran')))
    end
  end

  # Fail with `message` and the row unless `ok`. Example: check(row['status'].zero?, 'whoami', row).
  def check(ok, message, row = nil)
    raise "FAIL #{message}#{row ? ": #{row.to_json}" : ''}" unless ok
  end

  # SIGKILL this session's gsdv (no cleanup of its own runs), e.g. to quit it mid-commit.
  def kill_gsdv
    system('pkill', '-KILL', '-f', "#{@binary} tui") || raise('gsdv was not running')
  end

  # Wait until NMK recorded the documents it routes changes against (the first load read
  # from the spec branches), e.g. after start.
  def baseline
    saved('the document baseline') { |l| l['doc_seen'].is_a?(Hash) && !l['doc_seen'].empty? }
  end
end
