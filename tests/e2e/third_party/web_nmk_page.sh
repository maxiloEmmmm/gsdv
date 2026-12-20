#!/bin/sh
# The NMK page of the remote Web API against a real TUI on a private tmux server: stub providers
# (nmk_provider.rb), an isolated HOME and GSDV_STORE_PATH, the remote server on a free local port.
# The ledger holds d1, n-i-e2e's question to the user asked 5 minutes ago.
#
# Rows (each prints PASS):
# list      /api/workspace marks the workspace `nmk`; /api/nmk lists d1 for n-i-e2e (N · e2e) with
#           its choices, pick and waited minutes, and no stall rows.
# tree      The tree rows come from the shared model (nmk_tree): task t001, step Alpha under it,
#           owned by n-i-e2e, with its repo#id.
# tell      POST /api/nmk/tell (the tree's 「改」) on Alpha reaches n-i-e2e as 「用户对 … 说：…」;
#           empty text is refused.
# stopped   The session socket of the workspace N (not running) says `agent_not_running`.
# input     POST /api/nmk/agent/input to that N starts it through NMK and the text plus Enter
#           reach its terminal (the fixture's stdin record).
# push      /api/nmk/ws sent the snapshot once, and again after the N asked the user a second
#           question.
# panel     The N's Live Panel (opened from its terminal scope) comes over the panel socket as
#           Markdown with the chart fence cut out as a figure placeholder; another agent sees none.
# session   The running N's session socket starts with session_reset for its registered session.
# bundle    The served page's bundle contains the NMK page (no browser tooling in the repo, so
#           the pages are not driven in a browser).
# Example: sh tests/e2e/third_party/web_nmk_page.sh [gsdv binary]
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
require 'socket'
require 'net/http'
require File.expand_path('tests/e2e/fixtures/lease_gate.rb')
require File.expand_path('tests/e2e/fixtures/nmk_why.rb')
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')

# Poll until the block returns a value. Example: until_true('server up') { get('/api/workspace') }.
def until_true(label, seconds = 40)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  abort "FAIL timed out: #{label}\nscreen:\n#{(screen rescue '')}"
end

# Run against the private tmux server only. Example: tmux('send-keys', '-t', 'wn:0.0', 'C-q').
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# The visible TUI. Example: screen.include?('Ctrl+Q').
def screen
  TmuxCapture.capture(@socket, @pane)
end

# Fixture file prefix of an agent. Example: prefix('n-ws') + '.stdin'.
def prefix(id)
  File.join(@log, Digest::SHA256.hexdigest(id))
end

# Fixture-recorded environment of a running agent. Example: identity('n-ws')['GSDV_NMK_TOKEN'].
def identity(id)
  path = prefix(id) + '.json'
  until_true("provider #{id} did not start") { JSON.parse(File.read(path)) if File.size?(path) }
end

# GET a remote API path; parsed JSON on 200, nil otherwise. Example: get('/api/workspace').
def get(path)
  response = Net::HTTP.get_response(URI("http://127.0.0.1:#{@port}#{path}"))
  response.code == '200' ? JSON.parse(response.body) : nil
rescue SystemCallError, EOFError
  nil
end

# GET a served file as text. Example: fetch('/') -> the index page.
def fetch(path)
  Net::HTTP.get_response(URI("http://127.0.0.1:#{@port}#{path}")).body.to_s
end

# POST JSON; returns [status code, parsed body]. Example: post('/api/nmk/agent/input', {...}).
def post(path, body)
  uri = URI("http://127.0.0.1:#{@port}#{path}")
  response = Net::HTTP.post(uri, body.to_json, 'content-type' => 'application/json')
  [response.code.to_i, (JSON.parse(response.body) rescue response.body)]
end

# Open a WebSocket through websocat; each text message arrives as one line.
# Example: ws = socket('/api/nmk/ws?workspace_id=…'); message(ws).
def socket(path)
  io = IO.popen(['websocat', '-t', "ws://127.0.0.1:#{@port}#{path}"], 'r+')
  @sockets << io
  io
end

# The next text message of a socket, parsed. Example: message(ws)['questions'].
def message(io, seconds = 20)
  line = Timeout.timeout(seconds) { io.gets }
  abort 'FAIL socket closed without a message' unless line
  JSON.parse(line)
rescue Timeout::Error
  abort "FAIL no socket message within #{seconds} s"
end

# Run `gsdv nmk` as an agent. Example: cli(n, 'ask-user', 'Which?').
def cli(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkWhy.args(args))
  abort "FAIL nmk #{args.join(' ')} as #{env['GSDV_AGENT_ID']}: #{err}" unless status.success?
  JSON.parse(out)
end

# Run git in a directory as the user would. Example: git(@workspace, 'status').
def git(dir, *args)
  out, err, status = Open3.capture3({ 'HOME' => @home }, 'git', *args, chdir: dir)
  abort "FAIL git #{args.join(' ')}: #{err}" unless status.success?
  out
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@socket = "gsdv-web-nmk-#{Process.pid}"
@pane = 'wn:0.0'
@sockets = []
dir = Dir.mktmpdir('web-nmk', '/tmp')
begin
  root = File.realpath(dir)
  @workspace = File.join(root, 'workspace')
  @log = File.join(root, 'providers')
  @store = File.join(root, 'store', 'store.json')
  @home = File.join(root, 'home')
  @binary = File.join(root, 'gsdv')
  bin = File.join(root, 'bin')
  project = File.join(@workspace, 'gsdv-spec', 'ps', 'p001.desktop')
  FileUtils.mkdir_p([project, @log, File.dirname(@store), @home, bin], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(@workspace + '/gsdv-spec/r001.root.md', "# Requirements\n\n目标分支：main\n意图：e2e\n")
  File.write(project + '/root.md', "# Desktop\n")
  File.write(project + '/t001.task-flow.md', "# Flow\n\n流程任务。\n\n## [ ]aaaaaa Alpha\n\nAlpha 的行为。\n\n### 需要验证如下\n#### Alpha case {#ca01}\n")
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'config', 'user.name', 'NMK Fixture')
  git(@workspace, 'config', 'user.email', 'nmk@example.test')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  asked = (Time.now.to_f * 1000).to_i - 5 * 60_000
  decisions = {d1: {answerer: 'n-i-e2e', manager: '', worker: nil, change_id: '', kind: 'user',
                    question: 'Which timeout?', options: %w[30s 60s], recommend: '30s', answer: nil, at: asked}}
  nmk = {enabled: true, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}, changes: {}, decisions: decisions}
  LeaseGate.local(@workspace)
  @port = TCPServer.open('127.0.0.1', 0) { |server| server.addr[1] }
  File.write(@store, {active: 0, language: 'english',
                      runtime_settings: {remote_server_enabled: true, remote_server_host: '127.0.0.1', remote_server_port: @port},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
  host_path = ENV.fetch('PATH').split(':').reject { |path| %w[codex claude].any? { |name| File.executable?(File.join(path, name)) } }
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{[bin, *host_path].join(':')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600',
         'GSDV_NMK_CONNECT_TIMEOUT_SECS=30']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '200', '-y', '60', '-c', @workspace, '-s', 'wn', "exec #{command}")
  until_true('gsdv did not start') { screen.include?('Ctrl+Q') }

  # list: the workspace is marked NMK; /api/nmk lists d1 for its asker.
  workspace = until_true('no NMK workspace in /api/workspace') do
    get('/api/workspace')&.fetch('workspaces')&.find { |item| item['nmk'] == true }
  end
  id = workspace.fetch('workspace_id')
  query = URI.encode_www_form(workspace_id: id)
  # The tree loads in the background; the asker's caption comes from it.
  snapshot = until_true('/api/nmk did not name d1 by its intent') do
    current = get("/api/nmk?#{query}")
    current if current&.fetch('questions')&.any? { |q| q['agent_label'] == 'N · e2e' }
  end
  questions = snapshot.fetch('questions')
  d1 = questions.find { |question| question['id'] == 'd1' }
  abort "FAIL d1 missing: #{snapshot}" unless d1 && questions.size == 1
  abort "FAIL d1 agent: #{d1}" unless d1['agent'] == 'n-i-e2e' && d1['agent_label'] == 'N · e2e'
  abort "FAIL d1 fields: #{d1}" unless d1['options'] == %w[30s 60s] && d1['recommend'] == '30s' && d1['waited_minutes'].to_i >= 5
  puts "PASS list: #{d1.slice('id', 'agent', 'agent_label', 'waited_minutes')}"

  # tree: the shared tree model's rows, Alpha owned by the intent's N.
  tree = until_true('the tree lacks step Alpha') do
    rows = get("/api/nmk?#{query}")&.fetch('tree')
    rows if rows&.any? { |row| row['title'] == 'Alpha' }
  end
  alpha = tree.find { |row| row['title'] == 'Alpha' }
  task = tree.find { |row| row['node_id'].end_with?('-t001') }
  abort "FAIL tree rows: #{tree}" unless task && alpha['level'] > task['level'] && alpha['owner'] == 'n-i-e2e' && alpha['ref'].nil?
  abort "FAIL tree ids: #{alpha}" unless alpha['id'].end_with?('aaaaaa') && alpha['node_id'].end_with?('aaaaaa')
  puts "PASS tree: #{tree.size} rows; #{alpha.slice('level', 'id', 'owner')}"

  snapshots = socket("/api/nmk/ws?#{query}")
  first = message(snapshots)
  abort "FAIL first pushed snapshot: #{first}" unless first['questions'].map { |q| q['id'] } == ['d1']

  # stopped: the workspace N has nothing to do, so gsdv did not start it.
  n = 'n-ws'
  abort 'FAIL the workspace N already ran' if File.exist?(prefix(n) + '.json')
  stopped = socket("/api/nmk/agent/session/ws?#{URI.encode_www_form(workspace_id: id, agent: n)}")
  notice = message(stopped)
  abort "FAIL stopped notice: #{notice}" unless notice['type'] == 'agent_not_running'
  puts 'PASS stopped: the session socket of the stopped workspace N says agent_not_running'

  # input: the text starts the N and reaches its terminal with Enter.
  code, body = post('/api/nmk/agent/input', {workspace_id: id, agent: n, text: 'hello from web'})
  abort "FAIL input: #{code} #{body}" unless code == 200 && body['ok'] == true
  scope = identity(n)
  stdin = prefix(n) + '.stdin'
  typed = until_true('the text never reached the terminal') do
    text = File.binread(stdin) if File.exist?(stdin)
    text if text&.include?('hello from web') && text.match?(/hello from web.*(\r|\e\[13u)/m)
  end
  puts "PASS input: started #{n}; its terminal read #{typed.inspect}"

  # push: a second question for the user arrives on the snapshot socket.
  asked2 = cli(scope, 'ask-user', 'Which retry?', '--option', 'one', '--option', 'two', '--recommend', 'two')
  pushed = until_true('no pushed snapshot with the new question') do
    update = message(snapshots)
    update if update['questions'].any? { |q| q['agent'] == n && q['question'] == 'Which retry?' }
  end
  abort "FAIL pushed questions: #{pushed['questions']}" unless pushed['questions'].size == 2
  puts "PASS push: the socket sent the snapshot again with #{asked2.slice('decision_id', 'id').values.first || 'the new question'} from #{n}"

  # tell: 「改」 on Alpha reaches its owner N as the user's words about the node.
  code, body = post('/api/nmk/agent/input', {workspace_id: id, agent: 'n-i-e2e', text: 'ready'})
  abort "FAIL owner input: #{code} #{body}" unless code == 200
  identity('n-i-e2e')
  code, body = post('/api/nmk/tell', {workspace_id: id, node_id: alpha['node_id'], text: 'tighten the timeout'})
  abort "FAIL tell: #{code} #{body}" unless code == 200 && body['ok'] == true
  told = until_true('the owner N never read the tell') do
    path = prefix('n-i-e2e') + '.messages'
    File.file?(path) && File.readlines(path).map { |line| JSON.parse(line) }.find { |m| m.include?('说：tighten the timeout') }
  end
  abort "FAIL tell names no node: #{told}" unless told.include?('Alpha')
  code, = post('/api/nmk/tell', {workspace_id: id, node_id: alpha['node_id'], text: '  '})
  abort "FAIL empty tell accepted: #{code}" unless code == 400
  puts "PASS tell: n-i-e2e read #{told.lines.grep(/tighten/).first.to_s.strip.inspect}"

  # panel: the N's panel, opened from its terminal scope, with the chart cut out.
  panel_scope = {workspace: scope.fetch('GSDV_WORKSPACE_DIR'), terminal: "agent:#{n}"}.to_json
  markdown = "## Result\n\nAll green.\n\n```chart\n{\"type\":\"interval\",\"data\":[{\"a\":\"x\",\"b\":1}],\"encode\":{\"x\":\"a\",\"y\":\"b\"}}\n```\n\nAfter the chart.\n"
  out, err, status = Open3.capture3({'HOME' => @home, 'GSDV_HOOK_ENDPOINT' => scope.fetch('GSDV_HOOK_ENDPOINT'),
                                     'GSDV_PANEL_SCOPE' => panel_scope},
                                    @binary, 'panel', 'open', '--id', 'report', '--title', 'Report', '--md', markdown)
  abort "FAIL panel open: #{out} #{err}" unless status.success?
  panels = socket("/api/nmk/agent/panel/ws?#{URI.encode_www_form(workspace_id: id, agent: n)}")
  shown = until_true('the panel did not reach the socket') do
    update = message(panels)
    update if update['panels'].any?
  end
  report = shown['panels'].first
  blocks = report.fetch('blocks')
  kinds = blocks.map { |block| block['type'] == 'figure' ? "figure:#{block['kind']}" : block['type'] }
  abort "FAIL panel blocks: #{blocks}" unless report['title'] == 'Report' && kinds == ['md', 'figure:chart', 'md']
  abort "FAIL panel markdown: #{blocks}" unless blocks[0]['text'].include?('All green.') && blocks[2]['text'].include?('After the chart.')
  abort "FAIL the chart source leaked: #{blocks}" if blocks.any? { |block| block['text'].to_s.include?('interval') }
  other = socket("/api/nmk/agent/panel/ws?#{URI.encode_www_form(workspace_id: id, agent: 'n-i-e2e')}")
  abort 'FAIL another agent sees the panel' unless message(other)['panels'] == []
  puts "PASS panel: #{kinds.join(', ')} for #{n}; n-i-e2e sees no panel"

  # session: the running N's conversation stream starts with its session.
  session = socket("/api/nmk/agent/session/ws?#{URI.encode_www_form(workspace_id: id, agent: n)}")
  reset = until_true('no session_reset') do
    update = message(session)
    update if update['type'] == 'session_reset' && !update['session_id'].to_s.empty?
  end
  puts "PASS session: session_reset #{reset.slice('session_id', 'agent_kind')}"

  # bundle: the served page carries the NMK page.
  page = fetch('/')
  scripts = page.scan(%r{src="(/assets/[^"]+\.js)"}).flatten
  bundle = scripts.map { |path| fetch(path) }.join
  abort "FAIL the served bundle lacks the NMK page (#{scripts})" unless bundle.include?('/api/nmk/ws') && bundle.include?('View this figure on the desktop')
  puts "PASS bundle: #{scripts.join(', ')} contains the NMK page"
ensure
  @sockets&.each do |io|
    Process.kill('TERM', io.pid) rescue nil
    io.close rescue nil
  end
  E2eCleanup.stop_tmux(@socket)
  E2eCleanup.remove_dir(dir)
end
RUBY
