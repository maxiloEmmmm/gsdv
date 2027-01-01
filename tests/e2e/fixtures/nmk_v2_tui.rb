# One NMK v2 E2E run through the real TUI, socket and store writer with the fake provider v2
# (nmk_provider_v2.rb as `codex` and `claude`): a git workspace with a settled lease gate, a
# ledger.json written before gsdv starts, and helpers to open agents, make them run commands and
# read what they received. Agents open the way the user opens them (nmk_v2_nav.rb). Used by
# nmk_lifecycle.sh, nmk_mail_nudge.sh, nmk_antispin.sh, nmk_commands.sh, nmk_spec.sh, tui_nmk.sh
# and nmk_pending_flow.sh.
# Example:
#   NmkV2Tui.run('lifecycle', agents: {'m1' => {ns: 'main', role: 'm', label: 'a'}}) do |t|
#     t.start; t.open('m1'); t.run('m1', ['inbox'])
#   end
require 'digest'
require 'fileutils'
require 'json'
require 'open3'
require 'tmpdir'
require File.expand_path('e2e_cleanup.rb', __dir__)
require File.expand_path('lease_gate.rb', __dir__)
require File.expand_path('nmk_trigger.rb', __dir__)
require File.expand_path('nmk_v2_nav.rb', __dir__)
require File.expand_path('tmux_capture.rb', __dir__)
require File.expand_path('xxh3.rb', __dir__)

class NmkV2Tui
  include NmkV2Nav

  # Run directory, workspace, fake provider folder, ledger.json and events.jsonl paths.
  attr_reader :run_dir, :workspace, :peers, :ledger_path, :events_path

  # Set up a run named `name` with `ledger` (merged over NS Main + c-main) and `env` (extra gsdv
  # environment), yield it, and always stop gsdv. `:roles` in `env` sets a role's CLI in the workspace's role
  # settings. Example: NmkV2Tui.run('x', {...}, roles: {m: 'claude'}) { |t| … }.
  def self.run(name, ledger, env = {})
    roles, env = env.partition { |key, _| key == :roles }.map(&:to_h)
    source = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
    Dir.mktmpdir("gsdv-nmk-#{name}-", '/tmp') do |dir|
      tui = new(name, File.realpath(dir), source, ledger, env, roles.fetch(:roles, {}))
      begin
        yield tui
      rescue StandardError
        puts(tui.screen_text) rescue nil
        raise
      ensure
        tui.stop
      end
    end
  end

  # The NMK settings of NS Main with these CLIs; the main dialogue and N share one (`talk`).
  # Example: settings({m: 'claude'}) -> {mode: 'nmk', ns: {main: {m: {agent: 'claude'}}}}.
  def self.settings(roles)
    {mode: 'nmk', ns: {main: roles.transform_values { |cli| {agent: cli} }}}
  end

  # Build the workspace, binary copy, PATH with the fake provider and ledger.json.
  # Example: new('x', '/tmp/gsdv-nmk-x-1', '/…/gsdv', {agents: {…}}, {}, {}) -> ready to start.
  def initialize(name, run_dir, source, ledger, env, roles)
    @run_dir = run_dir
    @workspace = File.join(run_dir, 'workspace')
    @peers = File.join(run_dir, 'peers')
    bin = File.join(run_dir, 'bin')
    store = File.join(run_dir, 'store.json')
    @binary = File.join(run_dir, 'gsdv')
    FileUtils.mkdir_p([File.join(@workspace, 'gsdv-spec'), @peers, bin, File.join(run_dir, 'home')])
    FileUtils.cp(source, @binary)
    system('codesign', '--force', '--sign', '-', @binary, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
    fixture = File.expand_path('nmk_provider_v2.rb', __dir__)
    File.symlink(fixture, File.join(bin, 'codex'))
    File.symlink(fixture, File.join(bin, 'claude'))
    File.write(File.join(@workspace, 'gsdv-spec', 'r001.root.md'), "# Requirements\n")
    # One project, `workspace#p001`, for smoke / research requests (submit checks the node).
    FileUtils.mkdir_p(File.join(@workspace, 'gsdv-spec', 'ps', 'p001.shop'))
    File.write(File.join(@workspace, 'gsdv-spec', 'ps', 'p001.shop', 'root.md'), "# shop\n")
    # The fixture's own git sees the run's HOME, not the user's global config (e.g. autocrlf).
    git = [{'HOME' => File.join(run_dir, 'home'), 'GIT_CONFIG_NOSYSTEM' => '1'}, 'git', '-C', @workspace]
    raise 'cannot create the trunk' unless system(*git, 'init', '-q', '-b', 'main') &&
      system(*git, 'config', 'user.name', 'NMK Fixture') &&
      system(*git, 'config', 'user.email', 'nmk@example.test') &&
      system(*git, 'add', '--', 'gsdv-spec') && system(*git, 'commit', '-qm', 'trunk')
    LeaseGate.local(@workspace)
    File.write(store, JSON.generate(active: 0, runtime_settings: {remote_server_enabled: false},
                                   workspaces: [{path: @workspace, agent_kind: 'codex',
                                                 nmk_settings: NmkV2Tui.settings(roles)}]))
    nmk_dir = File.join(run_dir, 'nmk', Xxh3.hex(@workspace))
    FileUtils.mkdir_p(nmk_dir)
    @ledger_path = File.join(nmk_dir, 'ledger.json')
    @events_path = File.join(nmk_dir, 'events.jsonl')
    # Every document is being worked on, as most tests need; `doc_active: {workspace: false}` or
    # no word on another repository leaves it inactive (nmk_active.sh).
    repos = ledger.dig(:branches, :repos).to_h.keys.map { |rel| rel.to_s.empty? ? 'workspace' : File.basename(rel.to_s) }
    base = {doc_active: ['workspace', 'shop', *repos].to_h { |repo| [repo, true] }, ns: {main: {label: 'Main'}}, agents: {'c-main' => {ns: 'main', role: 'main', label: 'Main'}}}
    File.write(@ledger_path, JSON.pretty_generate(deep_merge(base, ledger)))
    @socket = "gsdv-nmk-#{name}-#{Process.pid}"
    @pane = "#{name}:0.0"
    @name = name
    @env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'NMK_FIXTURE_DIR' => @peers,
            'GSDV_STORE_PATH' => store, 'TMPDIR' => run_dir, 'HOME' => File.join(run_dir, 'home'),
            # gsdv clicks no item by itself, however old a seeded one is (nmk_pending_auto.sh).
            'GSDV_NMK_PENDING_CLICK_SECS' => '9999999999',
            'GSDV_NMK_TICK_MS' => '200', 'GSDV_NMK_MAIL_NUDGE_SECS' => '1', 'GSDV_BIN' => nil, 'GSDV_HOOK_ENDPOINT' => nil,
            'GSDV_AGENT_ID' => nil, 'GSDV_NMK_PROC' => nil, 'CODEX_THREAD_ID' => nil}.merge(env)
  end

  # Merge hash `b` into `a` recursively with string keys. Example: ({a: {b: 1}}, {a: {c: 2}}) ->
  # {"a" => {"b" => 1, "c" => 2}}.
  def deep_merge(a, b)
    a = JSON.parse(a.to_json)
    JSON.parse(b.to_json).each { |key, value| a[key] = value.is_a?(Hash) && a[key].is_a?(Hash) ? deep_merge(a[key], value) : value }
    a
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

  # Fail with `message` and `data` unless `ok`. Example: check(row['status'] == 0, 'whoami', row).
  def check(ok, message, data = nil)
    raise "FAIL #{message}#{data ? ": #{data.to_json}" : ''}" unless ok
  end

  # The fake provider's file of agent `id`, e.g. peer('m1', '.ran').
  def peer(id, suffix)
    File.join(@peers, Digest::SHA256.hexdigest(id) + suffix)
  end

  # JSONL rows of agent `id`'s file, e.g. rows('m1', '.nudges') -> [{"via" => "queue", …}].
  def rows(id, suffix)
    path = peer(id, suffix)
    File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
  end

  # Launches of agent `id` so far (its pids), e.g. pids('m1') -> [4242].
  def pids(id)
    path = peer(id, '.pids')
    File.file?(path) ? File.readlines(path).map(&:to_i) : []
  end

  # Whether process `pid` runs (a zombie counts as gone). Example: alive?(4242) -> true.
  def alive?(pid)
    state = IO.popen(['ps', '-o', 'stat=', '-p', pid.to_s], &:read).strip
    !state.empty? && !state.start_with?('Z')
  end

  # The launch argv of agent `id`'s last launch, e.g. ["--no-daemon", "-c", …].
  def argv(id)
    JSON.parse(JSON.parse(File.read(peer(id, '.json'))).fetch('argv'))
  end

  # What agent `id` was told it is: the one line it was launched with, and its role file. Example:
  # role('n1') -> ["你是 gsdv NMK 的 N：n1 … Read this first: /…/prompts/n1.md …", "gsdv 的命令一律 …"].
  def role(id)
    given = argv(id).find { |arg| arg.include?('你是 gsdv NMK') } or raise "#{id} was not told who it is: #{argv(id)}"
    file = given[%r{Read this first: (/\S+/prompts/#{Regexp.escape(id)}\.md) }, 1] or raise "no role file: #{given}"
    [given, File.read(file)]
  end

  # The ledger as last written, e.g. ledger.dig('agents', 'm1', 'stopped_by_main').
  def ledger
    full_ledger(@ledger_path)
  end

  # Journal rows, optionally of one kind, e.g. events('nudge') -> [{"agent" => "m1", "ok" => true}].
  def events(kind = nil)
    return [] unless File.file?(@events_path)
    rows = File.readlines(@events_path).map { |line| JSON.parse(line) rescue nil }.compact
    kind ? rows.select { |row| row['ev'] == kind } : rows
  end

  # Send keys to the TUI, e.g. keys('Down', 'Enter').
  def keys(*names)
    system('tmux', '-L', @socket, 'send-keys', '-t', @pane, *names) || raise('tmux send-keys failed')
  end

  # The pane's text, e.g. for a failure report.
  def screen_text
    TmuxCapture.capture(@socket, @pane, '-S', '-40')
  end

  # The TUI's finished frame. Example: screen.include?('NS:').
  def screen
    TmuxCapture.capture(@socket, @pane)
  end

  # The frame with its SGR colors, for SgrCells. Example: screen_inks.lines[3] -> "\e[38;2;…".
  def screen_inks
    TmuxCapture.capture(@socket, @pane, '-e')
  end

  # Start gsdv's TUI in a fresh tmux server and wait for the NS tabs, or for the
  # Agents view when `view` is 'agents' (the view the store then remembers for the workspace).
  # Example: start -> "NS: ● Main" on screen; start('agents') -> the plain agent's terminal.
  def start(view = 'nmk')
    store = @env.fetch('GSDV_STORE_PATH')
    saved = JSON.parse(File.read(store))
    (saved['workspaces'][0]['nmk_settings'] ||= {})['mode'] = view
    File.write(store, JSON.generate(saved))
    system(@env, 'tmux', '-L', @socket, '-f', '/dev/null', 'new-session', '-d', '-s', @name, '-x', '160',
           '-y', '45', '-c', @workspace, @binary, 'tui', '--fps', '30') || raise('cannot start the TUI')
    return wait_for('the Agents view') { screen.include?('Workspace terminal') } if view == 'agents'
    wait_for('the NMK view') { nmk_shown? }
  end

  # Stop gsdv and every process under its tmux server. Example: stop -> nothing left running.
  def stop
    E2eCleanup.stop_tmux(@socket)
  end

  # Close the visible terminal (the agent keeps running). Example: hide -> nothing shown.
  def hide
    keys('F7')
    sleep 0.2
  end

  # Open agent `id` like the user (nmk_v2_nav.rb `show`) and wait for a new launch of it (N and M
  # wait for the lease gate). Example: open('m1') -> m1 runs and its terminal is shown.
  def open(id)
    before = pids(id).size
    wait_for("#{id} started", 60) do
      show(id)
      deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + 3
      sleep 0.1 until pids(id).size > before || Process.clock_gettime(Process::CLOCK_MONOTONIC) > deadline
      pids(id).size > before
    end
    wait_for("#{id} identity") { File.size?(peer(id, '.json')) }
  end

  # Make agent `id` run COMMAND (nmk_provider_v2.rb's form) and return its result row.
  # Example: run('m1', ['whoami']) -> {"status" => 0, "out" => "你是 m1…"}.
  def run(id, command)
    File.delete(peer(id, '.ran')) if File.exist?(peer(id, '.ran'))
    publish_trigger(peer(id, '.run'), command.to_json)
    wait_for("#{id} ran #{command.to_json}") { File.size?(peer(id, '.ran')) && JSON.parse(File.read(peer(id, '.ran'))) }
  end

  # What c-main's `status` prints, spaced so a polling test stays under the read limit (20 a
  # minute); a refused read raises. Example: status -> "工作区 /…\nNS Main（main）· …".
  def status
    sleep 2.5
    row = run('c-main', ['status'])
    check(row['status'].zero?, 'c-main status', row)
    row['out']
  end

  # Publish trigger `suffix` of agent `id` with `text`, e.g. trigger('m1', '.busy', '2').
  def trigger(id, suffix, text)
    publish_trigger(peer(id, suffix), text)
  end

  # Whether agent `id`'s last turn edge in the journal is busy. Example: busy?('m1') -> false.
  def busy?(id)
    edge = events.reverse.find { |row| %w[busy idle].include?(row['ev']) && row['agent'] == id }
    edge && edge['ev'] == 'busy'
  end
end
