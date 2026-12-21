#!/bin/sh
# The NMK v2 page of the remote Web API (docs/nmk-v2.md §6, §7) against the real TUI, socket,
# ledger and store writer with the fake provider v2 (tests/e2e/fixtures/nmk_provider_v2.rb) and
# the remote server on a free local port. Behaviour is asserted on the ledger, the journal and
# the fake agents' `.inputs`; the page itself is only checked to be in the served bundle (no
# browser tooling in the repo).
#
# Rows (each prints ok):
# snapshot  /api/nmk is the shared view model: NS Main and Shop with their main dialogues, tab N
#           (n1 parked), tab M (m1, m2, K counted only), 概览's tree with the unfinished step and
#           without the finished ones; /api/nmk/ws sends it once.
# input     /api/nmk/agent/input to the stopped m1 (agent page) starts it; the text plus Enter
#           reach its terminal; m2 likewise.
# pending   m1 and m2 ask; the socket pushes the 待确认 list grouped by NS (Main d1, Shop d2).
# click     POST /api/nmk/action pending d2: Shop's focus, c-shop starts and gets d2 with its
#           closing prompt exactly once (a second click sends nothing), the snapshot's detail
#           is d2.
# open_ns   POST open_ns main starts c-main.
# halt      m1 `halt` shows the pause in the snapshot; resume_pause (确认恢复) lifts it.
# new_ns    POST new_ns billing creates the NS with its main dialogue c-billing; an empty ID is
#           refused with 400; K IDs are not agents of the page (404).
# panel     m1's Live Panel comes over the panel socket with its chart, G6 and Mermaid fences
#           cut out as figure placeholders; another agent sees none.
# session   n1 (stopped) says `agent_not_running`; the running m1 starts with session_reset.
# bundle    The served bundle contains the NMK page: its action route, the 确认恢复 and figure
#           placeholder strings.
# Example: sh tests/e2e/third_party/web_nmk_page.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'net/http'
require 'socket'
require 'timeout'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')

TASK = <<~MD
  # work

  任务说明。

  ## [x]aaaaa1 已完成步骤

  已完成的说明。

  ## [ ]bbbbb2 未完成步骤

  未完成的说明。
MD
LEDGER = {ns: {shop: {label: 'Shop'}},
          agents: {'c-shop' => {ns: 'shop', role: 'main', label: 'Shop'},
                   'n1' => {ns: 'main', role: 'n', label: 'ui'},
                   'm1' => {ns: 'main', role: 'm', label: 'alpha'},
                   'm2' => {ns: 'shop', role: 'm', label: 'beta'}},
          branches: {repos: {'' => 'main'}}, serials: {n: 1, m: 2}}

@sockets = []

# GET a remote API path; parsed JSON on 200, nil otherwise. Example: get('/api/workspace').
def get(path)
  response = Net::HTTP.get_response(URI("http://127.0.0.1:#{@port}#{path}"))
  response.code == '200' ? JSON.parse(response.body) : nil
rescue SystemCallError, EOFError
  nil
end

# GET a served file as text. Example: fetch('/') -> the index page.
def fetch(path)
  Net::HTTP.get_response(URI("http://127.0.0.1:#{@port}#{path}")).body.to_s.dup.force_encoding('UTF-8')
end

# POST JSON; returns [status code, parsed body]. Example: post('/api/nmk/action', {...}).
def post(path, body)
  uri = URI("http://127.0.0.1:#{@port}#{path}")
  response = Net::HTTP.post(uri, body.to_json, 'content-type' => 'application/json')
  [response.code.to_i, (JSON.parse(response.body) rescue response.body)]
end

# POST one NMK page action; returns the status code. Example: action(type: 'resume_pause') -> 200.
def action(kind)
  post('/api/nmk/action', {workspace_id: @id, action: kind}).first
end

# Open a WebSocket through websocat; each text message arrives as one line.
# Example: ws = socket('/api/nmk/ws?workspace_id=…'); message(ws).
def socket(path)
  io = IO.popen(['websocat', '-t', "ws://127.0.0.1:#{@port}#{path}"], 'r+')
  @sockets << io
  io
end

# The next text message of a socket, parsed. Example: message(ws)['ns'].
def message(io, seconds = 20)
  line = Timeout.timeout(seconds) { io.gets }
  raise 'FAIL socket closed without a message' unless line
  JSON.parse(line)
rescue Timeout::Error
  raise "FAIL no socket message within #{seconds} s"
end

# The current page snapshot. Example: snapshot['ns'].map { |ns| ns['id'] } -> ["main", "shop"].
def snapshot
  get("/api/nmk?#{URI.encode_www_form(workspace_id: @id)}")
end

# Lines typed into agent `id`'s terminal that contain `text`. Example: typed(t, 'm1', 'hi') -> 1.
def typed(t, id, text)
  t.rows(id, '.inputs').count { |row| row['via'] == 'terminal' && row['text'].include?(text) }
end

begin
  NmkV2Tui.run('web-nmk', LEDGER) do |t|
    t.add_files('gsdv-spec/ps/p002.app/root.md' => "# app\n\n项目说明。\n",
                'gsdv-spec/ps/p002.app/t001.task-work.md' => TASK)
    @port = TCPServer.open('127.0.0.1', 0) { |server| server.addr[1] }
    store = File.join(t.run_dir, 'store.json')
    File.write(store, JSON.generate(active: 0,
                                    runtime_settings: {remote_server_enabled: true, remote_server_host: '127.0.0.1',
                                                       remote_server_port: @port},
                                    workspaces: [{path: t.workspace, agent_kind: 'codex', nmk_settings: {mode: 'nmk'}}]))
    t.start
    t.baseline

    # snapshot: the shared view model, NS by NS.
    workspace = t.wait_for('an NMK workspace in /api/workspace') do
      get('/api/workspace')&.fetch('workspaces')&.find { |item| item['nmk'] == true }
    end
    @id = workspace.fetch('workspace_id')
    query = URI.encode_www_form(workspace_id: @id)
    page = t.wait_for('the snapshot with the loaded tree') do
      current = snapshot
      current if current && !current['loading'] && current['ns'].any? { |ns| ns['tree'].any? { |row| row['title'] == '未完成步骤' } }
    end
    main, shop = page['ns']
    t.check(page['ns'].map { |ns| ns['id'] } == %w[main shop], 'NS rows Main, Shop', page['ns'])
    t.check(main['main'] == 'c-main' && shop['main'] == 'c-shop' && shop['label'] == 'Shop', 'main dialogues', page['ns'])
    t.check(main['n'] == [{'id' => 'n1', 'label' => 'ui', 'live' => {'running' => false, 'busy' => false, 'spinning' => false}}],
            'tab N', main['n'])
    t.check(main['m'].map { |m| [m['id'], m['ks'], m['live']['running']] } == [['m1', 0, false]], 'tab M of Main', main['m'])
    t.check(shop['m'].map { |m| m['id'] } == ['m2'] && shop['n'].empty?, 'tabs of Shop', shop)
    titles = main['tree'].map { |row| row['title'] }
    t.check(!titles.include?('已完成步骤') && main['tree'].all? { |row| row.key?('depth') }, 'unfinished tree only', main['tree'])
    t.check(page['pending'].empty? && page['pause'].nil? && page['detail'].nil?, 'nothing pending yet', page)
    pushes = socket("/api/nmk/ws?#{query}")
    first = message(pushes)
    t.check(first['ns'].map { |ns| ns['id'] } == %w[main shop], 'the socket sends the snapshot', first)
    puts "ok snapshot: NS #{first['ns'].map { |ns| ns['label'] }.join(', ')}; tree #{titles.join(' / ')}"

    # input: the agent page's text starts the stopped M and reaches its terminal.
    %w[m1 m2].each do |m|
      t.wait_for("#{m} accepted input", 60) do
        code, = post('/api/nmk/agent/input', {workspace_id: @id, agent: m, text: "hello #{m}"})
        code == 200 || (sleep(1) && false)
      end
      t.wait_for("#{m} typed line") { typed(t, m, "hello #{m}").positive? }
    end
    t.check(typed(t, 'm1', 'hello m1') == 1, 'one typed line', t.rows('m1', '.inputs'))
    puts 'ok input: the agent page started m1 and m2; each read its line once'

    # pending: the list arrives on the socket grouped by NS.
    t.check(t.run('m1', ['ask', '导出要不要支持 Excel？', '--option', '只要 CSV', '--option', 'CSV 和 Excel',
                         '--recommend', '只要 CSV'])['status'].zero?, 'm1 asks d1')
    t.check(t.run('m2', ['ask', '列名用中文还是英文？'])['status'].zero?, 'm2 asks d2')
    pushed = t.wait_for('a pushed snapshot with both groups', 40) do
      update = message(pushes)
      update if update['pending'].size == 2
    end
    groups = pushed['pending'].map { |group| [group['ns'], group['main'], group['items'].map { |q| q['id'] }] }
    t.check(groups == [['main', 'c-main', ['d1']], ['shop', 'c-shop', ['d2']]], 'pending grouped by NS', groups)
    d1 = pushed['pending'][0]['items'][0]
    t.check(d1['asker'] == 'm1' && d1['options'] == ['只要 CSV', 'CSV 和 Excel'] && d1['recommend'] == '只要 CSV', 'd1 fields', d1)
    t.check(pushed['ns'].map { |ns| ns['pending'].size } == [1, 1], 'each NS counts its own', pushed['ns'])
    puts "ok pending: #{groups.inspect}"

    # click: the §6 flow through the API.
    t.check(action(type: 'pending', id: 'd2') == 200, 'pending d2 accepted')
    t.saved('focus d2') { |l| l.dig('ns', 'shop', 'focus') == 'd2' }
    t.wait_for('c-shop got d2', 60) { typed(t, 'c-shop', '这是待确认 d2：列名用中文还是英文？').positive? }
    text = t.rows('c-shop', '.inputs').find { |row| row['text'].include?('这是待确认 d2') }['text']
    t.check(text.include?('用户回复 done 时执行 `gsdv nmk answer d2 <结论>`'), 'd2 closing prompt', text)
    detail = t.wait_for('the snapshot detail d2') { (current = snapshot) && current['detail'] && current['detail']['id'] == 'd2' && current }
    t.check(detail['pending'][1]['items'][0]['focus'] == true, 'd2 is Shop\'s focus', detail['pending'])
    t.check(action(type: 'pending', id: 'd2') == 200, 'second click accepted')
    t.wait_for('journal: second click') { t.events('pending').count { |row| row['question'] == 'd2' } == 2 }
    sleep 2
    t.check(typed(t, 'c-shop', '这是待确认 d2') == 1, 'd2 pasted exactly once', t.rows('c-shop', '.inputs'))
    t.check(t.pids('c-main').empty?, 'the other NS main dialogue stays down')
    puts 'ok click: focus d2, c-shop started and got d2 once, detail d2'

    # open_ns: a click on an NS row starts its main dialogue.
    t.check(action(type: 'open_ns', ns: 'main') == 200, 'open_ns accepted')
    t.wait_for('c-main started', 60) { t.pids('c-main').any? }
    t.wait_for('c-main runs in the snapshot') { snapshot['ns'][0]['main_live']['running'] }
    puts 'ok open_ns: c-main started'

    # halt and 确认恢复.
    t.check(t.run('m1', ['halt', '磁盘满'])['status'].zero?, 'm1 halt')
    pause = t.wait_for('the pause in the snapshot') { snapshot['pause'] }
    t.check(pause['reported_by'] == 'm1' && pause['reason'] == '磁盘满', 'pause fields', pause)
    t.check(action(type: 'resume_pause') == 200, 'resume accepted')
    t.saved('no pause') { |l| l['environment_pause'].nil? }
    t.wait_for('journal resume') { t.events('resume').any? { |row| row['reported_by'] == 'm1' && row['by'] == 'user' } }
    t.wait_for('the snapshot without the pause') { snapshot['pause'].nil? }
    puts 'ok halt: the pause showed; resume_pause lifted it'

    # new_ns: + NS.
    t.check(action(type: 'new_ns', id: 'billing', label: 'Billing') == 200, 'new_ns accepted')
    t.saved('NS billing') { |l| l.dig('ns', 'billing', 'label') == 'Billing' && l.dig('agents', 'c-billing', 'role') == 'main' }
    t.wait_for('billing in the snapshot') { snapshot['ns'].any? { |ns| ns['id'] == 'billing' && ns['main'] == 'c-billing' } }
    t.check(action(type: 'new_ns', id: '  ') == 400, 'an empty NS ID is refused')
    code, = post('/api/nmk/agent/input', {workspace_id: @id, agent: 'k13', text: 'hi'})
    t.check(code == 404, 'a K is not an agent of the page', code)
    puts 'ok new_ns: billing with c-billing; empty ID 400; K 404'

    # panel: m1's Live Panel with its figures as placeholders.
    scope = JSON.parse(File.read(t.peer('m1', '.json')))
    panel_scope = {workspace: scope.fetch('GSDV_WORKSPACE_DIR'), terminal: 'agent:m1'}.to_json
    markdown = "## Result\n\nAll green.\n\n```chart\n{\"type\":\"interval\",\"data\":[{\"a\":\"x\",\"b\":1}],\"encode\":{\"x\":\"a\",\"y\":\"b\"}}\n```\n\n" \
               "Between.\n\n```g6\n{\"data\":{\"nodes\":[{\"id\":\"a\"}]}}\n```\n\n```mermaid\ngraph LR\n  A --> B\n```\n\nAfter.\n"
    out, err, status = Open3.capture3({'HOME' => File.join(t.run_dir, 'home'), 'GSDV_HOOK_ENDPOINT' => scope.fetch('GSDV_HOOK_ENDPOINT'),
                                       'GSDV_PANEL_SCOPE' => panel_scope},
                                      File.join(t.run_dir, 'gsdv'), 'panel', 'open', '--id', 'report', '--title', 'Report', '--md', markdown)
    t.check(status.success?, 'panel open', "#{out} #{err}")
    panels = socket("/api/nmk/agent/panel/ws?#{URI.encode_www_form(workspace_id: @id, agent: 'm1')}")
    shown = t.wait_for('the panel on the socket') do
      update = message(panels)
      update if update['panels'].any?
    end
    blocks = shown['panels'].first.fetch('blocks')
    kinds = blocks.map { |block| block['type'] == 'figure' ? "figure:#{block['kind']}" : block['type'] }
    t.check(kinds == %w[md figure:chart md figure:g6 figure:mermaid md], 'panel blocks', kinds)
    t.check(blocks.none? { |block| block['text'].to_s.match?(/interval|graph LR|nodes/) }, 'figure sources cut out', blocks)
    other = socket("/api/nmk/agent/panel/ws?#{URI.encode_www_form(workspace_id: @id, agent: 'c-main')}")
    t.check(message(other)['panels'] == [], 'c-main sees no panel')
    puts "ok panel: #{kinds.join(', ')}"

    # session: a stopped N says so; the running M streams its session.
    stopped = socket("/api/nmk/agent/session/ws?#{URI.encode_www_form(workspace_id: @id, agent: 'n1')}")
    t.check(message(stopped)['type'] == 'agent_not_running', 'n1 not running')
    session = socket("/api/nmk/agent/session/ws?#{URI.encode_www_form(workspace_id: @id, agent: 'm1')}")
    reset = t.wait_for('session_reset of m1') do
      update = message(session)
      update if update['type'] == 'session_reset'
    end
    puts "ok session: n1 agent_not_running; m1 #{reset['type']}"

    # bundle: the served page carries the NMK v2 page.
    index = fetch('/')
    scripts = index.scan(%r{src="(/assets/[^"]+\.js)"}).flatten
    bundle = scripts.map { |path| fetch(path) }.join
    %w[/api/nmk/action /api/nmk/ws 确认恢复 此图请在桌面端查看 resume_pause new_ns].each do |part|
      t.check(bundle.include?(part), "the bundle has #{part}", scripts)
    end
    puts "ok bundle: #{scripts.join(', ')}"
    puts 'PASS web_nmk_page'
  end
ensure
  @sockets.each do |io|
    Process.kill('TERM', io.pid) rescue nil
    io.close rescue nil
  end
end
RUBY
