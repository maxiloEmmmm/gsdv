#!/bin/sh
# A plain gsdv Codex Agent learns its session while the user's Codex background server runs, and
# "Restart agent -> Resume session" continues that session.
# Codex 0.174+ runs an interactive session inside its shared background server unless started with
# --no-daemon; that server runs hooks with its own environment (no GSDV_AGENT_ID), so gsdv never
# heard of the session and Resume started a new one. Real Codex CLI, loopback Responses API,
# private HOME / CODEX_HOME (gsdv installs its hooks there, as for a user), private tmux server.
# Steps: start the background server first; start gsdv; send a prompt; the hook must carry this
# Agent's id and the store must get the session id; restart with resume; the new launch resumes it.
# Example: sh tests/e2e/third_party/codex_daemon_hooks.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec "${RUBY:-/usr/bin/ruby}" - "$@" <<'RUBY'
require 'webrick'
require 'json'
require 'tmpdir'
require 'fileutils'
require 'open3'
require 'shellwords'
require 'timeout'

# Print the screen, keep nothing and stop. Example: fail('no reply').
def fail(message)
  screen = (Open3.capture2('tmux', '-L', @socket, 'capture-pane', '-p', '-t', 'cd:0.0').first rescue '')
  abort "FAIL: #{message}\nscreen:\n#{screen}"
end

# Poll until the block returns a truthy value. Example: until_true('x') { File.exist?(path) }.
def until_true(label, seconds = 60)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.2 } }
rescue Timeout::Error
  fail("timed out: #{label}")
end

# Run tmux against the private server. Example: tmux('send-keys', '-t', 'cd:0.0', 'Enter').
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# The visible TUI. Example: screen.include?('ReplyFromFixture').
def screen
  tmux('capture-pane', '-p', '-t', 'cd:0.0')
end

# Minimal Responses API stream with one assistant message. Example: reply_stream('hi').
def reply_stream(text)
  response = {id: "resp_#{rand(1 << 30)}", object: 'response', status: 'completed', output: []}
  item = {id: "msg_#{rand(1 << 30)}", type: 'message', role: 'assistant', status: 'completed',
          content: [{type: 'output_text', text: text}]}
  [['response.created', {response: response.merge(status: 'in_progress')}],
   ['response.output_item.added', {output_index: 0, item: item.merge(status: 'in_progress', content: [])}],
   ['response.output_text.delta', {item_id: item[:id], output_index: 0, content_index: 0, delta: text}],
   ['response.output_item.done', {output_index: 0, item: item}],
   ['response.completed', {response: response.merge(output: [item])}]]
    .map { |name, data| "event: #{name}\ndata: #{JSON.generate(data.merge(type: name))}\n\n" }.join
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
real_codex = IO.popen(%w[sh -c command\ -v\ codex], &:read).strip
fail('codex CLI not found') if real_codex.empty?
server = WEBrick::HTTPServer.new(BindAddress: '127.0.0.1', Port: 0, AccessLog: [],
                                  Logger: WEBrick::Log.new(File::NULL))
server.mount_proc('/') do |req, res|
  next res.status = 404 unless req.path == '/v1/responses'
  res['Content-Type'] = 'text/event-stream'
  res.body = reply_stream('ReplyFromFixture')
end
Thread.new { server.start }
# Short /tmp root: gsdv's hook socket path must fit the Unix socket limit.
@tmp = File.realpath(Dir.mktmpdir('gcd', '/tmp'))
@socket = "gsdv-codex-daemon-#{Process.pid}"
home = File.join(@tmp, 'h')
codex_home = File.join(home, '.codex')
workspace = File.join(@tmp, 'ws')
bin = File.join(@tmp, 'bin')
launches = File.join(@tmp, 'launches')
store = File.join(home, '.gsdv', 'store')
FileUtils.mkdir_p([codex_home, workspace, bin, File.dirname(store)], mode: 0o700)
base_env = {'HOME' => home, 'CODEX_HOME' => codex_home, 'PATH' => "#{bin}:#{ENV.fetch('PATH')}",
            'TMPDIR' => @tmp, 'LANG' => 'en_US.UTF-8', 'TERM' => 'xterm-256color'}
begin
  File.write(File.join(codex_home, 'config.toml'), <<~TOML)
    check_for_update_on_startup = false
    model = "gpt-5.4"
    model_provider = "fixture"
    [projects.#{workspace.to_json}]
    trust_level = "trusted"
    [model_providers.fixture]
    name = "fixture"
    base_url = "http://127.0.0.1:#{server.config[:Port]}/v1"
    wire_api = "responses"
    supports_websockets = false
  TOML
  # Every launch gsdv makes, then the real CLI.
  File.write(File.join(bin, 'codex'), <<~SH)
    #!/bin/sh
    printf '%s\\n' "$*" >> #{launches.shellescape}
    exec #{real_codex.shellescape} "$@"
  SH
  File.chmod(0o755, File.join(bin, 'codex'))
  # The user's background server, started outside gsdv: it has no GSDV_* environment.
  _, err, status = Open3.capture3(base_env, real_codex, 'app-server', 'daemon', 'start', unsetenv_others: true)
  fail("codex daemon did not start: #{err}") unless status.success?
  # Without GSDV_STORE_PATH gsdv installs its hooks into this private HOME, as for a real user.
  File.write(store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                     workspaces: [{path: workspace, agent_kind: 'codex', agent_id: 'daemon-agent'}]}.to_json)
  command = Shellwords.join(['env', '-i', *base_env.map { |k, v| "#{k}=#{v}" }, binary, 'tui', '--fps', '30'])
  tmux('-f', '/dev/null', 'new-session', '-d', '-x', '200', '-y', '50', '-c', workspace, '-s', 'cd', "exec #{command}")
  first = until_true('gsdv did not start Codex') { File.file?(launches) && File.readlines(launches).first }
  fail("launch lacks --no-daemon: #{first}") unless first.split.include?('--no-daemon')
  # Codex fires SessionStart with the first turn: send one.
  until_true('Codex prompt') { screen.include?('gpt-5.4') }
  sleep 1
  tmux('send-keys', '-t', 'cd:0.0', '-l', 'hello from gsdv')
  sleep 0.5
  tmux('send-keys', '-t', 'cd:0.0', 'Enter')
  until_true('the fixture reply is not shown') { screen.include?('ReplyFromFixture') }
  session = until_true('gsdv did not record the session (hook lacked the Agent id?)') do
    JSON.parse(File.read(store)).fetch('workspaces').first['session_id'] rescue nil
  end
  rollouts = Dir.glob(File.join(codex_home, 'sessions', '**', "rollout-*-#{session}.jsonl"))
  fail("recorded session #{session} has no rollout in CODEX_HOME") if rollouts.empty?
  # Restart -> Resume session: the next launch resumes exactly that thread.
  # Click (button 0) or right-click (2) the first painted `label`. Example: click.(screen, 'Dir').
  click = lambda do |text, label, button = 0|
    row = text.lines.index { |line| line.include?(label) } || fail("no #{label}")
    col = text.lines[row][0, text.lines[row].index(label)].each_char.sum { |c| c.ord > 0x2E80 ? 2 : 1 } + 2
    tmux('send-keys', '-t', 'cd:0.0', '-l', "\e[<#{button};#{col};#{row + 1}M\e[<#{button};#{col};#{row + 1}m")
  end
  # Right-clicking the Agent's output opens its own palette.
  click.(screen, 'ReplyFromFixture', 2)
  grid = until_true('agent quick actions') { text = screen; text if text.include?('Restart agent') }
  click.(grid, 'Restart agent')
  click.(until_true('restart choices') { text = screen; text if text.include?('Resume session') }, 'Resume session')
  until_true('resume confirm') { screen.include?('resume its session?') }
  tmux('send-keys', '-t', 'cd:0.0', 'Enter')
  second = until_true('no second launch') { File.readlines(launches)[1] }
  fail("restart did not resume #{session}: #{second}") unless second.split.include?('resume') && second.include?(session)
  fail("resume launch lacks --no-daemon: #{second}") unless second.split.include?('--no-daemon')
  puts "PASS: with the Codex background server running, the plain Agent (--no-daemon) reported session " \
       "#{session} to gsdv and Resume relaunched `codex #{second.strip}`"
ensure
  system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL)
  Open3.capture3(base_env, real_codex, 'app-server', 'daemon', 'stop', unsetenv_others: true) rescue nil
  # The daemon's helper processes live under the private CODEX_HOME only.
  system('pkill', '-f', codex_home, out: File::NULL, err: File::NULL)
  server.shutdown
  FileUtils.rm_rf(@tmp)
end
RUBY
