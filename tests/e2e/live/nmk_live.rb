#!/usr/bin/env ruby
# Drives gsdv's real TUI for the live NMK checks L1-L3 (docs/nmk-v2.md §9), one short command at a
# time, so whoever runs the check watches the models and speaks to them only as the user would.
# The run lives in DIR: workspace/ (made by the caller, a git repository), store.json, nmk/…,
# tmp/, bin/gsdv (a copy) and tmux.sock-name. Agents are the real CLIs: Codex through
# tests/e2e/live/codex_live.sh (CODEX_HOME = DIR/codex-home), Claude only inside
# `claude_session.sh run` (its guard on PATH, its GSDV_STORE_PATH and workspace).
# NMK_LIVE_M=claude makes the M a Claude. NMK_LIVE_GATEWAY=1 (L3 only) lets Claude use the caller's
# ANTHROPIC_BASE_URL and ANTHROPIC_AUTH_TOKEN; without it both are stripped like every other
# variable of the caller's session. Their values are never printed or written.
# Usage: ruby tests/e2e/live/nmk_live.rb DIR COMMAND [ARG…]
#   up [ENV=VALUE…]      start the TUI in the NMK view (extra gsdv environment, e.g.
#                        GSDV_NMK_QUIET_NUDGE_SECS=120); the store is created when missing
#   down                 stop the TUI and everything under its tmux server, drop Codex's shell snapshots
#   screen               print the finished frame
#   show ID              open an agent as the user does, e.g. show m1
#   click TEXT [OFFSET]  left click where TEXT shows
#   type TEXT            type TEXT into the focused terminal, then Enter (Codex panes; text for a
#                        Claude pane goes through claude_keys.sh)
#   keys NAME…           tmux key names, e.g. keys Escape
#   socket               the tmux socket name, for claude_keys.sh -L
#   events [N]           the last N journal rows, one per line (default 40)
#   rounds               per Codex thread: model, turns, source, first and last activity (from the rollouts)
# Example: ruby tests/e2e/live/nmk_live.rb /tmp/l1 up && ruby … /tmp/l1 show c-main &&
#          ruby … /tmp/l1 type '给导出加一个 --json' -> the main dialogue works on it.
require 'fileutils'
require 'json'
require File.expand_path('../fixtures/e2e_cleanup.rb', __dir__)
require File.expand_path('../fixtures/nmk_v2_nav.rb', __dir__)
require File.expand_path('../fixtures/tmux_capture.rb', __dir__)
require File.expand_path('../fixtures/xxh3.rb', __dir__)

class NmkLive
  include NmkV2Nav

  # The run in `dir`. Example: new('/tmp/l1') -> its paths, nothing started.
  def initialize(dir)
    @dir = File.realpath(dir)
    @workspace = File.realpath(ENV['NMK_LIVE_WS'] || File.join(@dir, 'workspace'))
    @store = ENV['NMK_LIVE_SESSION'] ? ENV.fetch('GSDV_STORE_PATH') : File.join(@dir, 'store.json')
    @nmk_dir = File.join(File.dirname(@store), 'nmk', Xxh3.hex(@workspace))
    @socket = "nmk-live-#{File.basename(@dir)}"
    @pane = 'live:0.0'
  end

  # The ledger as saved. Example: ledger.dig('agents', 'm1', 'ns') -> "main".
  def ledger
    JSON.parse(File.read(File.join(@nmk_dir, 'ledger.json')))
  end

  # The TUI's finished frame. Example: screen.include?('NS:').
  def screen
    TmuxCapture.capture(@socket, @pane)
  end

  # Wait until the block returns a truthy value, else exit. Example: wait_for('x') { true } -> true.
  def wait_for(what, seconds = 30)
    deadline = Time.now + seconds
    loop do
      value = yield
      return value if value
      abort "timed out waiting for #{what}\n#{screen}" if Time.now > deadline
      sleep 0.2
    end
  end

  # Send tmux key names. Example: keys('Enter').
  def keys(*names)
    system('tmux', '-L', @socket, 'send-keys', '-t', @pane, *names) || abort('tmux send-keys failed')
  end

  # Where Claude signs in when it uses the caller's address and token instead of a login.
  GATEWAY = %w[ANTHROPIC_BASE_URL ANTHROPIC_AUTH_TOKEN].freeze

  # Whether this run may keep GATEWAY: asked for with NMK_LIVE_GATEWAY=1, a Claude M, and inside
  # `claude_session.sh run`. Example: a Codex run -> false, both are stripped.
  def gateway?
    return false unless ENV['NMK_LIVE_GATEWAY'] == '1'
    ENV['NMK_LIVE_M'] == 'claude' && ENV['CLAUDE_GUARD_STATE'] || abort('NMK_LIVE_GATEWAY is for L3 inside claude_session.sh run')
  end

  # Variables of the caller's own agent session that must not reach gsdv's agents, set to nil.
  # Example: {"CLAUDECODE" => "1"} in ENV -> {"CLAUDECODE" => nil}; the harness's guard stays, and
  # with `gateway?` the two GATEWAY variables.
  def scrubbed
    kept = gateway? ? GATEWAY : []
    ENV.keys.grep(/\A(CLAUDE|CODEX|GSDV|ANTHROPIC|AI_AGENT|CARGO_BUILD)/)
       .reject { |key| key.start_with?('CLAUDE_GUARD_') || kept.include?(key) }.to_h { |key| [key, nil] }
  end

  # Keep GATEWAY out of the commands the Codex agents of the run execute. Example: a config.toml
  # without the table -> `exclude = ["ANTHROPIC_*"]` appended.
  def hide_gateway(home)
    config = File.join(home, 'config.toml')
    File.write(config, "\n[shell_environment_policy]\nexclude = [\"ANTHROPIC_*\"]\n", mode: 'a')
  end

  # Write the store when missing and pin what every role launches with: gsdv's built-in Codex model
  # goes before CODEX_HOME's config.toml, so the provider's model (docs/nmk-v2.md §9) must be a role
  # default (CODEX_LIVE_MODEL names another). NMK_LIVE_M=claude makes the M a Claude (L3). Example: pin_models -> a store whose N, M
  # and main dialogue launch `--model gpt-6.2-sol`, effort high, the provider codex_live.sh wrote.
  def pin_models
    store = File.file?(@store) ? JSON.parse(File.read(@store)) : {'active' => 0, 'workspaces' => [{'path' => @workspace, 'agent_kind' => 'codex'}]}
    (store['runtime_settings'] ||= {})['remote_server_enabled'] = false
    config = File.read(File.join(@dir, 'codex-home', 'config.toml'))
    provider = config[/^model_provider = "(.+)"/, 1]
    role = {'codex' => {'model' => config[/^model = "(.+)"/, 1], 'effort' => 'high'}}
    (store['nmk_defaults'] ||= {}).merge!('agent' => 'codex', 'provider' => provider, 'role_models' => [role, role, role])
    settings = store['workspaces'].find { |row| row['path'] == @workspace }.then { |row| row['nmk_settings'] ||= {} }
    settings['mode'] = 'nmk'
    settings['models'] = {'roles' => [{}, {}, {'agent' => ENV.fetch('NMK_LIVE_M', 'codex')}]}
    File.write(@store, JSON.generate(store))
  end

  # Start the TUI. Example: up(['GSDV_NMK_QUIET_NUDGE_SECS=120']) -> the NS tabs are on screen.
  def up(extra)
    gateway? # refuses a wrong use before anything is written
    FileUtils.mkdir_p([File.join(@dir, 'tmp'), File.join(@dir, 'bin')])
    binary = File.join(@dir, 'bin', 'gsdv')
    source = IO.popen([File.expand_path('../fixtures/gsdv_binary.sh', __dir__)], &:read).strip
    FileUtils.rm_f(binary)
    FileUtils.cp(source, binary)
    system('codesign', '--force', '--sign', '-', binary, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
    home = File.join(@dir, 'codex-home')
    system(File.expand_path('codex_live.sh', __dir__), 'env', home, out: File::NULL) || abort('codex_live.sh failed')
    hide_gateway(home) if gateway?
    # An isolated store skips installing gsdv's skills; a user's Codex has them.
    FileUtils.mkdir_p(File.join(home, 'skills'))
    FileUtils.cp_r(Dir.glob(File.expand_path('../../../assets/skills/gsdv-*', __dir__)), File.join(home, 'skills'))
    pin_models
    env = scrubbed.merge('GSDV_STORE_PATH' => @store, 'CODEX_HOME' => home, 'TMPDIR' => File.join(@dir, 'tmp'),
                         'GSDV_NMK_PENDING_CLICK_SECS' => '9999999999')
                  .merge(extra.to_h { |pair| pair.split('=', 2) })
    system(env, 'tmux', '-L', @socket, '-f', '/dev/null', 'new-session', '-d', '-s', 'live', '-x', '200', '-y', '55',
           '-c', @workspace, binary, 'tui', '--fps', '10') || abort('cannot start the TUI')
    wait_for('the NMK view', 60) { nmk_shown? }
  end

  # Stop the TUI and drop Codex's shell snapshots: each holds the environment of the user's login
  # shell in clear text, credentials included. Example: down -> no codex-home/shell_snapshots.
  def down
    E2eCleanup.stop_tmux(@socket)
    FileUtils.rm_rf(File.join(@dir, 'codex-home', 'shell_snapshots'))
  end

  # The last `count` journal rows. Example: events(2) -> two "13:05:01 cmd {…}" lines.
  def events(count)
    path = File.join(@nmk_dir, 'events.jsonl')
    return [] unless File.file?(path)
    File.readlines(path).last(count).map do |line|
      row = JSON.parse(line)
      "#{row.delete('time').to_s[11, 8]} #{row.delete('ev')} #{row.reject { |key, _| key == 'at' }.to_json[0, 400]}"
    end
  end

  # One line per Codex thread of this run. Example: rounds -> ["0199… sub turns=3 13:01:02..13:04:10", …].
  def rounds
    Dir.glob(File.join(@dir, 'codex-home', 'sessions', '**', '*.jsonl')).sort.map do |path|
      rows = File.readlines(path).filter_map { |line| JSON.parse(line) rescue nil }
      source = rows.dig(0, 'payload', 'source')
      name = source.is_a?(Hash) ? JSON.generate(source)[0, 160] : source
      turns = rows.count { |row| row.dig('payload', 'type') == 'task_started' }
      models = rows.filter_map { |row| row.dig('payload', 'model') if row['type'] == 'turn_context' }.uniq.join(',')
      "#{File.basename(path)[-42..-7]} #{models} turns=#{turns} #{rows.first['timestamp'][11, 8]}..#{rows.last['timestamp'][11, 8]}Z #{name}"
    end
  end

  # Run one command line. Example: run(['type', 'done']) -> typed, then Enter.
  def run(argv)
    command, *args = argv
    case command
    when 'up' then up(args)
    when 'down' then down
    when 'screen' then puts screen
    when 'show' then show(args.fetch(0))
    when 'click' then click_text(args.fetch(0), offset: args.fetch(1, 0).to_i)
    when 'type'
      system('tmux', '-L', @socket, 'send-keys', '-t', @pane, '-l', '--', args.fetch(0)) || abort('tmux send-keys failed')
      sleep 0.5 # Codex takes a burst as a paste; Enter after a pause submits it.
      keys('Enter')
    when 'keys' then keys(*args)
    when 'socket' then puts @socket
    when 'events' then puts events(args.fetch(0, 40).to_i)
    when 'rounds' then puts rounds
    else abort "unknown command #{command.inspect}; see the header"
    end
  end
end

dir, *argv = ARGV
abort 'usage: nmk_live.rb DIR COMMAND [ARG…]' unless dir && !argv.empty?
NmkLive.new(dir).run(argv)
