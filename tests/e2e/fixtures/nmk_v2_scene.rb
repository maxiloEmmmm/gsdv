# A NMK v2 scene for E2E scripts: a fresh workspace repository on `main` with one project and a
# task of steps (each with one case), local-only lease gate, a ledger with the Ms the script
# names, the TUI on a private tmux server with the fake provider v2
# (tests/e2e/fixtures/nmk_provider_v2.rb) as `codex`, and helpers that make an agent (or a K
# inside its M, `as:`) run `gsdv nmk` through the provider's trigger files.
# Example:
#   require File.expand_path('tests/e2e/fixtures/nmk_v2_scene.rb')
#   scene = NmkScene.new('verify', ms: %w[m1], steps: {'sa0001' => 'Alpha'})
#   scene.start; scene.open('m1'); scene.run('m1', ['start', scene.node('sa0001')])
require 'digest'
require 'fileutils'
require 'json'
require 'open3'
require 'tmpdir'
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require File.expand_path('tests/e2e/fixtures/lease_gate.rb')
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')
require File.expand_path('tests/e2e/fixtures/nmk_v2_nav.rb')
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/xxh3.rb')

class NmkScene
  include NmkV2Nav

  # Project folder and task file of the scene's steps.
  PROJECT = 'pa01.app'
  TASK = 'ta01.task-work.md'

  attr_reader :run_dir, :store, :workspace, :peers, :nmk_dir, :ledger_path, :socket, :pane, :binary

  # A scene in a fresh temporary directory: `ms` are the M agents put into the ledger (NS Main's
  # tab M), `steps` maps step IDs to titles, `root` (optional) is
  # where the run directory goes, e.g. a symlinked folder, `files` (optional) are more files of
  # the first commit, e.g. {'.gitignore' => "target/\n"}, `env` (optional) is more environment of
  # gsdv, e.g. {'GSDV_NMK_MACHINE_RETRY_SECS' => '1'}. Example: NmkScene.new('wt', ms:
  # %w[m1 m2], steps: {'sa0001' => 'Alpha'}).
  def initialize(name, ms:, steps:, root: '/tmp', files: {}, env: {})
    @name = name
    @ms = ms
    @steps = steps
    @tmp = Dir.mktmpdir("gsdv-nmk-#{name}-", root)
    @run_dir = @tmp
    @workspace = File.join(@run_dir, 'workspace')
    @peers = File.join(@run_dir, 'peers')
    @home = File.join(@run_dir, 'home')
    @bin = File.join(@run_dir, 'bin')
    @store = File.join(@run_dir, 'store.json')
    @binary = File.join(@run_dir, 'gsdv')
    @socket = "gsdv-nmk-#{name}-#{Process.pid}"
    @pane = "#{name}:0.0"
    FileUtils.mkdir_p([@workspace, @peers, @home, @bin])
    source = File.realpath(ENV['GSDV_E2E_BINARY'] || ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
    FileUtils.cp(source, @binary)
    system('codesign', '--force', '--sign', '-', @binary, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
    File.symlink(File.expand_path('tests/e2e/fixtures/nmk_provider_v2.rb'), File.join(@bin, 'codex'))
    File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = NMK Fixture\n\temail = nmk@example.test\n")
    write_spec
    files.each do |file, text|
      FileUtils.mkdir_p(File.dirname(File.join(@workspace, file)))
      File.write(File.join(@workspace, file), text)
    end
    git('init', '-q', '-b', 'main')
    git('add', '-A')
    git('commit', '-qm', 'trunk')
    LeaseGate.local(@workspace)
    File.write(@store, JSON.generate(active: 0, runtime_settings: {remote_server_enabled: false},
                                     workspaces: [{path: @workspace, agent_kind: 'codex',
                                                   nmk_settings: {mode: 'nmk'}}]))
    @nmk_dir = File.join(File.dirname(@store), 'nmk', Xxh3.hex(@workspace))
    @ledger_path = File.join(@nmk_dir, 'ledger.json')
    FileUtils.mkdir_p(@nmk_dir)
    agents = @ms.to_h { |m| [m, {ns: 'main', role: 'm', label: "#{m}-label"}] }
    File.write(@ledger_path, JSON.pretty_generate(doc_active: {workspace: true}, agents: agents, serials: {m: @ms.size}))
    @env = {'PATH' => @bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'NMK_FIXTURE_DIR' => @peers,
            # gsdv clicks no item by itself, however old a seeded one is (nmk_pending_auto.sh).
            'GSDV_NMK_PENDING_CLICK_SECS' => '9999999999',
            'GSDV_NMK_TICK_MS' => '200', 'GSDV_NMK_MAIL_NUDGE_SECS' => '1', 'GSDV_STORE_PATH' => @store, 'TMPDIR' => @run_dir, 'HOME' => @home,
            'GSDV_BIN' => nil, 'GSDV_HOOK_ENDPOINT' => nil, 'GSDV_AGENT_ID' => nil, 'GSDV_NMK_PROC' => nil,
            'CODEX_THREAD_ID' => nil, 'GIT_CONFIG_NOSYSTEM' => '1'}.merge(env)
  end

  # The scene's step document text: each step with one case `{#c<last 3 of its ID>}`.
  # Example: {'sa0001' => 'Alpha'} -> "## [ ]sa0001 Alpha\n…#### Alpha case {#c001}\n".
  def task_text
    steps = @steps.map do |id, title|
      "## [ ]#{id} #{title}\n#{title}的说明。\n\n### 需要验证如下\n#### #{title} case {#c#{id[-3..]}}\n#{title} 可用。\n\n"
    end
    "# work\n\n任务说明。\n\n#{steps.join}"
  end

  # Write the spec documents into the workspace. Example: write_spec -> gsdv-spec/r001.root.md, …
  def write_spec
    folder = File.join(@workspace, 'gsdv-spec', 'ps', PROJECT)
    FileUtils.mkdir_p(folder)
    File.write(File.join(@workspace, 'gsdv-spec', 'r001.root.md'), "# workspace\n\n目标分支：main\n")
    File.write(File.join(folder, 'root.md'), "# app\n\n项目说明。\n")
    File.write(File.join(folder, TASK), task_text)
  end

  # The case ID of a step, e.g. case_of('sa0001') -> "c001".
  def case_of(step)
    "c#{step[-3..]}"
  end

  # The graph ID of a step, e.g. node('sa0001') -> "workspace#pa01/ta01/sa0001".
  def node(step)
    "workspace##{PROJECT.split('.').first}/#{TASK.split('.').first}/#{step}"
  end

  # Run git in a directory with the scene's HOME, failing loudly. Example: git('log', '-1', dir: wt).
  def git(*args, dir: @workspace)
    out, err, status = Open3.capture3({'HOME' => @home, 'GIT_CONFIG_NOSYSTEM' => '1'}, 'git', '-C', dir, *args)
    raise "git #{args.join(' ')} in #{dir}: #{err}" unless status.success?
    out.strip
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

  # The fake provider's file of agent `id`, e.g. peer('m1', '.ran').
  def peer(id, suffix)
    File.join(@peers, Digest::SHA256.hexdigest(id) + suffix)
  end

  # Send keys to the TUI, e.g. keys('Down', 'Enter').
  def keys(*names)
    system('tmux', '-L', @socket, 'send-keys', '-t', @pane, *names) || raise('tmux send-keys failed')
  end

  # The TUI's finished frame. Example: screen.include?('c-main').
  def screen
    TmuxCapture.capture(@socket, @pane)
  end

  # Start the TUI on the private tmux server, in the NMK view or, when `view` is 'agents', in the
  # Agents view (the view the store then remembers). Example: start -> the NS tabs are on screen;
  # start('agents') -> the plain agent's terminal.
  def start(view = 'nmk')
    saved = JSON.parse(File.read(@store))
    (saved['workspaces'][0]['nmk_settings'] ||= {})['mode'] = view
    File.write(@store, JSON.generate(saved))
    system(@env, 'tmux', '-L', @socket, '-f', '/dev/null', 'new-session', '-d', '-s', @name, '-x', '160',
           '-y', '45', '-c', @workspace, @binary, 'tui', '--fps', '30') || raise('cannot start the TUI')
    return wait_for('the Agents view') { screen.include?('Workspace terminal') } if view == 'agents'
    wait_for('the NMK view') { nmk_shown? }
  end

  # Stop the TUI (and every process of the tmux server). Example: stop; start -> a restart.
  def stop
    E2eCleanup.stop_tmux(@socket)
  end

  # Open agent `id` like the user (nmk_v2_nav.rb `show`) until a new process of it runs.
  # Example: open('m1') -> m1 runs and its terminal is shown.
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

  # Make agent `id` run COMMAND (the fake provider's form: an argv array, or {argv:, as:} for a
  # K inside M) and return its result row {status, out, err}. Example: run('m1', {argv:
  # ['inbox'], as: 'k13'}) -> {"status" => 0, "out" => "…"}.
  def run(id, command, seconds = 60)
    File.delete(peer(id, '.ran')) if File.exist?(peer(id, '.ran'))
    publish_trigger(peer(id, '.run'), command.to_json)
    wait_for("#{id} ran #{command.to_json}", seconds) do
      File.size?(peer(id, '.ran')) && JSON.parse(File.read(peer(id, '.ran')))
    end
  end

  # Run COMMAND with `--json` and return the parsed reply (stdout, or stderr when refused),
  # raising unless the exit status is `want` (0 by default). Example: json('m1', ['inbox'],
  # as: 'k13') -> {"mail" => [...], "unread" => 0}.
  def json(id, argv, as: nil, want: 0, sub: :same)
    entry = {argv: ['--json', *argv]}
    entry[:as] = as if as
    entry[:sub] = sub unless sub == :same
    row = run(id, entry)
    raise "FAIL #{id} #{argv.join(' ')} exited #{row['status']}, wanted #{want}: #{row.to_json}" unless row['status'] == want
    text = want.zero? ? row['out'] : row['err']
    JSON.parse(text)
  rescue JSON::ParserError
    raise "FAIL #{id} #{argv.join(' ')}: not JSON: #{row.to_json}"
  end

  # The round of `change` its M has to decide: once the tests of what its K delivered have passed.
  # `round` waits for that one, e.g. after a second `result`. Example: pending_round('c1') -> 1.
  def pending_round(change, round: nil, seconds: 60)
    wait_for("#{change} delivered to its M", seconds) do
      entry = ledger.dig('changes', change) || {}
      last = entry['reviews'].to_a.last || {}
      last['round'] if last['status'] == 'pending' && last['manager_review'] && entry['verify'].nil? && [nil, last['round']].include?(round)
    end
  end

  # Accept what the K of `change` delivered, as its M, once the M is asked to; gsdv never accepts by
  # itself. Example: accept('c1') -> 1, the round; the change goes on to land.
  def accept(change, round: nil, seconds: 60)
    pending_round(change, round: round, seconds: seconds).tap do |due|
      json(ledger.dig('changes', change, 'm'), ['accept', change, due.to_s])
    end
  end

  # Accept what was delivered for `change` and wait until it has landed. Example: land('c1') -> its
  # landing time in Unix milliseconds.
  def land(change, round: nil, seconds: 120)
    accept(change, round: round)
    landed(change, seconds)
  end

  # Wait until an accepted change has landed. Its M lets it go on each time gsdv asks because the
  # target branch got other code after its tests. Example: landed('c1') -> its landing time.
  def landed(change, seconds = 120)
    wait_for("#{change} landed", seconds) do
      entry = ledger.dig('changes', change) || {}
      if !entry['landed_at'] && asked?(change)
        json(entry['m'], ['continue', change])
        wait_for("#{change} goes on") { !asked?(change) }
      end
      entry['landed_at']
    end
  end

  # Whether the landing of `change` waits for its M's word on other code its target branch got.
  # Example: main got src/b.txt after c1 was accepted -> asked?('c1') is true.
  def asked?(change)
    ledger.dig('changes', change, 'blocks').to_a.any? { |one| one['action'] == 'land' && one['reason'].to_s.include?('又进了别的代码') }
  end

  # The ledger as saved. Example: ledger.dig('changes', 'c1', 'landed_at').
  def ledger
    full_ledger(@ledger_path)
  end

  # The workspace journal rows. Example: journal.select { |row| row['ev'] == 'verify' }.
  def journal
    path = File.join(@nmk_dir, 'events.jsonl')
    File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
  end

  # Fail with `message` and `detail` unless `ok`. Example: check(row['status'].zero?, 'inbox', row).
  def check(ok, message, detail = nil)
    raise "FAIL #{message}#{detail ? ": #{detail.to_json}" : ''}" unless ok
  end

  # Commit a file in a directory (a K's work in its worktree). Example: commit(wt, 'a.txt', "a\n").
  def commit(dir, file, text, message = "work #{file}")
    FileUtils.mkdir_p(File.dirname(File.join(dir, file)))
    File.write(File.join(dir, file), text)
    git('add', '--', file, dir: dir)
    git('commit', '-qm', message, dir: dir)
  end

  # Stop the TUI and remove the scene unless NMK_KEEP=1 (then print where it is).
  def cleanup
    stop
    if ENV['NMK_KEEP'] == '1'
      warn "kept: socket #{@socket}, dir #{@run_dir}"
    else
      FileUtils.rm_rf(@tmp)
    end
  end
end
