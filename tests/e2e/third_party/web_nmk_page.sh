#!/bin/sh
# The NMK v2 page of the remote Web API (docs/nmk-v2.md §6, §7) against the real TUI, socket,
# ledger and store writer with the fake provider v2 (tests/e2e/fixtures/nmk_provider_v2.rb) and
# the remote server on a free local port. Behaviour is asserted on the ledger, the journal and
# the fake agents' `.inputs`; the page itself is only checked to be in the served bundle (no
# browser tooling in the repo).
#
# Rows (each prints ok):
# snapshot  /api/nmk is the shared view model: NS Main and Shop with their main dialogues, tab N
#           (every document of Main, the step to do under its task, marked as the one of the joint acceptance, then n1 parked), tab M (m1, m2, K counted only), 文档's tree with the unfinished step and
#           without the finished ones; /api/nmk/ws sends it once.
# overview  /api/nmk/overview starts no process and writes no ledger: c1 of the past (journal) with
#           each phase, the failed case on its verification and its landing; the step nobody started
#           in the first column; once m1 and m2 ask, the overview socket pushes their rows first,
#           with the question a click answers, and each tab's count.
# machines  /api/nmk/machines/ws: the workspace's own `make lease-list` runs about each second while the
#           socket is open, not before nor after; a frame only when something changed.
# input     /api/nmk/agent/input to the stopped m1 (agent page) starts it; the text plus Enter
#           reach its terminal; m2 likewise.
# pending   m1 and m2 ask; the socket pushes the 待确认 list grouped by NS (Main d1, Shop d2).
# click     POST /api/nmk/action pending d2: c-shop starts and gets d2 with its
#           closing prompt exactly once (a second click sends nothing); the journal's pending
#           rows say web, and the desktop's center stays as it was (no `center`
#           journal row, c-shop not on screen).
# open_ns   POST open_ns main starts nothing; text from the page of c-main (Claude) starts it by resuming
#           its recorded session (`--resume <id>`, one launch, no new session) and reaches it once; the
#           desktop's center still unchanged; its session socket streams (the page's conversation). A
#           desktop click then journals `center`.
# open_node POST open_node of a task without an N creates its N (n3), starts it with its first prompt
#           and names it in the reply; again the same N; a step gets its own.
# refused   Refused actions come back with the runtime's reason: an unknown item, an unknown NS,
#           an invalid NS ID (409 `nmk_action_refused`).
# waits     After a restart, before gsdv's lease check answered: open_node of the task gets no answer until
#           the check passes, then n3 runs; not settled -> 409 with the reason.
# halt      m1 `halt` shows the pause in the snapshot; resume_pause (确认恢复) lifts it.
# new_ns    POST new_ns billing creates the NS and starts its main dialogue c-billing; an empty ID is
#           refused with 400; K IDs are not agents of the page (404). An NS and an M renamed by the main
#           dialogue show their new names, a removed NS is gone from the page.
# panel     m1's Live Panel comes over the panel socket with its chart, G6 and Mermaid fences and its
#           chart and image blocks as figures the page draws, each with its source; another agent sees
#           none; the image route gives that image, to that agent, and no other file. A drawing board
#           (```svg) comes as its normalized document, without the script, handler, javascript: link and
#           outside picture its source has; its next version brings the way there from the one before.
# session   n1 (stopped) says `agent_not_running` and viewing does not start it; the running m1
#           starts with session_reset.
# notes     n2 (Claude) held by a dialog is marked 没连上 in the snapshot's notes until it registers.
# agents    gsdv restarted on the Agents view, without open work: the workspace still offers its NMK page,
#           which loads; the desktop keeps its view.
# bundle    The served bundle contains the NMK page: its action route, the overview page, the
#           确认恢复 and figure strings.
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

  ### 需要验证如下
  #### 联合验收：未完成 case
  可用。
MD
# Main dialogues and N run on Claude; c-main with a session recorded before: every start must resume it.
CMAIN_SESSION = '33333333-3333-4333-a333-333333333333'
# c1 landed 20 min ago: failed once on 「重名」, asked about, delivered again.
NOW = (Time.now.to_f * 1000).to_i
PAST = [[80, 'dev'], [60, 'verify'], [55, 'dev', {case: '重名'}], [50, 'you', {question: '覆盖还是改名？'}], [30, 'dev', {case: '重名'}],
        [25, 'verify'], [21, 'land'], [20, nil]].map { |ago, phase, why| {at: NOW - ago * 60_000, ev: 'phase', of: 'c1', phase: phase, why: why}.reject { |key, value| key == :why && value.nil? } }
LEDGER = {ns: {shop: {label: 'Shop'}},
          agents: {'c-main' => {sessions: {claude: CMAIN_SESSION}, session_providers: {claude: ''}},
                   'c-shop' => {ns: 'shop', role: 'main', label: 'Shop'},
                   'n1' => {ns: 'main', role: 'n', label: 'ui'},
                   'n2' => {ns: 'shop', role: 'n', label: 'api'},
                   'm1' => {ns: 'main', role: 'm', label: 'alpha'},
                   'm2' => {ns: 'shop', role: 'm', label: 'beta'}},
          doc_owner: {'workspace#p002/t001' => 'm1'}, joint: {'workspace#p002/t001/bbbbb2' => ['workspace#p002/t001/aaaaa1']},
          changes: {c1: {ns: 'main', m: 'm1', node: 'workspace#p002/t001/aaaaa1', text: '已完成步骤', at: NOW - 80 * 60_000,
                         branch: 'nmk/main/c1', landed_at: NOW - 20 * 60_000}},
          branches: {repos: {'' => 'main'}}, serials: {n: 2, m: 2, change: 1}}

@sockets = []
# The password the run sets, for HTTP Basic.
@login = {'Authorization' => "Basic #{[':0000'].pack('m0')}"}

# GET a remote API path; parsed JSON on 200, nil otherwise. Example: get('/api/workspace').
def get(path)
  response = Net::HTTP.get_response(URI("http://127.0.0.1:#{@port}#{path}"), @login)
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
  response = Net::HTTP.post(uri, body.to_json, @login.merge('content-type' => 'application/json'))
  [response.code.to_i, (JSON.parse(response.body) rescue response.body)]
end

# POST one NMK page action; returns the status code. Example: action(type: 'resume_pause') -> 200.
def action(kind)
  post('/api/nmk/action', {workspace_id: @id, action: kind}).first
end

# POST one NMK page action; returns [status code, error message or nil].
# Example: refusal(type: 'pending', id: 'd99') -> [409, "d99: no question d99"].
def refusal(kind)
  code, body = post('/api/nmk/action', {workspace_id: @id, action: kind})
  [code, body.is_a?(Hash) ? body.dig('error', 'message') : nil]
end

# Open a WebSocket through websocat; each text message arrives as one line.
# Example: ws = socket('/api/nmk/ws?workspace_id=…'); message(ws).
def socket(path)
  io = IO.popen(['websocat', '-t', "-H=Authorization: #{@login['Authorization']}", "ws://127.0.0.1:#{@port}#{path}"], 'r+')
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

# Lines typed into agent `id`'s terminal, or its first prompt, that contain `text`. Example:
# typed(t, 'm1', 'hi') -> 1.
def typed(t, id, text)
  t.rows(id, '.inputs').count { |row| %w[argv terminal].include?(row['via']) && row['text'].include?(text) }
end

begin
  NmkV2Tui.run('web-nmk', LEDGER, 'GSDV_NMK_CONNECT_TIMEOUT_SECS' => '5', 'GSDV_WEB_LOCK_SECS' => '4') do |t|
    t.add_files('gsdv-spec/ps/p002.app/root.md' => "# app\n\n项目说明。\n",
                'gsdv-spec/ps/p002.app/t001.task-work.md' => TASK)
    File.write(t.events_path, PAST.map { |row| "#{row.to_json}\n" }.join)
    @port = TCPServer.open('127.0.0.1', 0) { |server| server.addr[1] }
    store = File.join(t.run_dir, 'store.json')
    settings = NmkV2Tui.settings({talk: 'claude'})
    settings[:ns][:shop] = settings[:ns][:main]
    File.write(store, JSON.generate(active: 0,
                                    runtime_settings: {remote_server_enabled: true, remote_server_host: '127.0.0.1',
                                                       remote_server_port: @port, remote_server_password: '0000'},
                                    workspaces: [{path: t.workspace, agent_kind: 'codex', nmk_settings: settings}]))
    t.start
    t.baseline

    # snapshot: the shared view model, NS by NS.
    workspace = t.wait_for('an NMK workspace in /api/workspace') do
      get('/api/workspace')&.fetch('workspaces')&.find { |item| item['nmk'] == true }
    end
    @id = workspace.fetch('workspace_id')
    query = URI.encode_www_form(workspace_id: @id)
    # Without the login only the page itself and the reads under /nmk; with it as Basic or as the
    # page's cookie everything.
    code = ->(path, headers = {}) { Net::HTTP.get_response(URI("http://127.0.0.1:#{@port}#{path}"), headers).code }
    cookie = ->(user) { {'Cookie' => "x=1; gsdv_auth=#{[user].pack('m0')}"} }
    paths = ["/api/workspace", "/api/nmk?workspace_id=#{@id}", '/api/workspace/ws']
    t.check(paths.map(&code) == %w[401] * 3, 'the API asks for the login', paths.map(&code))
    t.check(code.('/api/workspace', cookie.(':0000')) == '200' && code.('/api/workspace', cookie.(':0001')) == '401' &&
            code.('/api/workspace', {'Authorization' => "Basic #{['any:0000'].pack('m0')}"}) == '200', 'the cookie; a wrong password; any name')
    t.check([code.('/'), code.('/nmk'), code.('/nmk/status')] == %w[200] * 3, 'open: the page, the reads', [code.('/'), code.('/nmk'), code.('/nmk/status')])
    denied = post('/api/agent/input', {}).first
    t.check(Net::HTTP.post(URI("http://127.0.0.1:#{@port}/api/agent/input"), '{}').code == '401' && denied != 401, 'nothing to be done without it', denied)
    puts 'ok login: 401 without it, Basic or cookie; the page and /nmk stay open'

    # Guessing: the 4th different wrong one within 3 s locks the address (4 s here), the right one too.
    sleep 3.2
    t.check(Array.new(6) { code.('/api/workspace', cookie.(':0001')) } == ['401'] * 6, 'the same wrong one again and again is no guessing')
    sleep 3.2
    guesses = (1..5).map { |i| code.('/api/workspace', cookie.(":1#{i}")) }
    t.check(guesses == %w[401 401 401 429 429], 'the 4th guess locks', guesses)
    locked = Net::HTTP.get_response(URI("http://127.0.0.1:#{@port}/api/workspace"), @login)
    t.check(locked.code == '429' && (1..4).cover?(locked['retry-after'].to_i) && code.('/api/workspace') == '429' && code.('/nmk') == '200',
            'the right one neither; /nmk stays open', [locked.code, locked['retry-after']])
    t.wait_for('let in again') { code.('/api/workspace', @login) == '200' }
    slow = (1..5).map { |i| sleep 1.1; code.('/api/workspace', cookie.(":2#{i}")) }
    t.check(slow == ['401'] * 5, 'slower than that is not locked', slow)
    puts 'ok lockout: 4 guesses within 3 s, nothing gets in, then again'
    page = t.wait_for('the snapshot with the loaded tree') do
      current = snapshot
      current if current && !current['loading'] && current['ns'].any? { |ns| ns['tree'].any? { |row| row['title'] == '未完成步骤' } }
    end
    main, shop = page['ns']
    t.check(page['ns'].map { |ns| ns['id'] } == %w[main shop], 'NS Main, Shop', page['ns'])
    t.check(main['main'] == 'c-main' && shop['main'] == 'c-shop' && shop['label'] == 'Shop', 'main dialogues', page['ns'])
    n_lines = ->(ns) { ns['n'].reject { |line| line['done'] || !line['check'].nil? }.map { |line| [line['text'], line['depth'], line['node'], line['n']&.fetch('id') || line['state']] } }
    t.check(n_lines.(main) == [['workspace', 0, true, nil], ['app', 1, true, nil], ['work', 2, true, nil], ['未完成步骤', 3, true, 'Joint acceptance'], ['n1 · ui', 0, false, 'n1']],
            'tab N: every document of Main, the step to do under its task, then n1', main['n'])
    unclaimed = [main, shop].map { |ns| ns['n'].find { |line| line['text'] == 'shop' }&.values_at('done', 'state') }
    t.check(unclaimed == [[true, 'Unclaimed']] * 2, 'the project nobody claimed is behind the box of both NS', unclaimed)
    finished = main['n'].select { |line| line['done'] }.map { |line| line['text'] }
    t.check(finished.include?('✓ 已完成步骤') && main['n'].select { |line| line.key?('check') && !line['check'].nil? }.map { |line| line.values_at('key', 'check') }.last(2) == [['active only', false], ['done documents', false]], 'the boxes first; the finished ones are marked', main['n'])
    starts = main['n'].select { |line| line['node'] && !line['done'] }.map { |line| line.values_at('text', 'fold', 'title') }
    t.check(starts.first(4) == [['workspace', true, 'repository · workspace'], ['app', true, 'project · app'], ['work', false, 'task · work'], ['未完成步骤', nil, 'step · 未完成步骤']] &&
            main['n'].find { |line| line['text'] == 'work' }['below'] == {'steps' => 1, 'moving' => 0, 'state' => nil, 'tint' => nil, 'live' => nil}, 'how the rows start, their titles, what a closed task says', main['n'])
    n1 = main['n'].last['n']
    t.check(n1['live'] == {'running' => false, 'activity' => 'unknown', 'spinning' => false, 'unconnected' => false}, 'n1 parked', n1)
    t.check(main['m'].map { |m| [m['id'], m['ks'], m['live']['running']] } == [['m1', 0, false]], 'tab M of Main', main['m'])
    t.check(shop['m'].map { |m| m['id'] } == ['m2'] && n_lines.(shop) == [['n2 · api', 0, false, 'n2']], 'tabs of Shop', shop)
    titles = main['tree'].map { |row| row['title'] }
    t.check(!titles.include?('已完成步骤') && main['tree'].all? { |row| row.key?('depth') }, 'unfinished tree only', main['tree'])
    t.check(page['pending'].empty? && page['pause'].nil?, 'nothing pending yet', page)
    pushes = socket("/api/nmk/ws?#{query}")
    first = message(pushes)
    t.check(first['ns'].map { |ns| ns['id'] } == %w[main shop], 'the socket sends the snapshot', first)
    puts "ok snapshot: NS #{first['ns'].map { |ns| ns['label'] }.join(', ')}; tree #{titles.join(' / ')}"

    # overview: the past from the journal, the next step; nothing starts, the ledger stays.
    ledger = t.ledger
    overview = t.wait_for('c1 with its past') do
      (current = get("/api/nmk/overview?#{query}")) && current['ns'][0]['rows'].any? { |row| row['key'] == 'c1' && row['bars'].size == 7 } && current
    end
    past = overview['ns'][0]['rows'].find { |row| row['key'] == 'c1' }
    t.check(past['bars'].map { |bar| [bar['phase'], (bar['to'] - bar['from']) / 60_000] } ==
            [['dev', 20], ['verify', 5], ['dev', 5], ['you', 20], ['dev', 5], ['verify', 4], ['land', 1]], 'phases of c1', past)
    t.check(past['bars'].map { |bar| bar['note'] } == [nil, 'failed: case "重名"', nil, '覆盖还是改名？', nil, nil, nil], 'notes of c1', past)
    t.check(overview['ns'][0]['rows'].map { |row| [row['title'], row['group'], row['column'], row['text']] } ==
            [['未完成步骤', 'next', 0, 'm1 is idle'], ['c1 已完成步骤', 'done', nil, '']], 'rows of Main', overview['ns'][0])
    t.check(overview['ns'].map { |ns| ns.values_at('id', 'you', 'stuck', 'done', 'steps') } == [['main', 0, 0, 1, 2], ['shop', 0, 0, 0, 0]],
            'tabs', overview['ns'])
    looks = socket("/api/nmk/overview/ws?#{query}")
    t.check(message(looks) == overview, 'the socket sends the same page')
    t.check(%w[c-main c-shop n1 n2 m1 m2].all? { |id| t.pids(id).empty? } && t.ledger == ledger, 'the overview started or wrote something')
    puts 'ok overview: c1 dev, verify (failed), dev, you, dev, verify, land; the next step; nothing started'

    # machines: read only while a socket asks.
    local = socket("/api/nmk/machines/ws?#{query}")
    t.check(message(local)['state'] == 'waiting' && message(local) == {'state' => 'local'}, 'a workspace without machines')
    local.close
    lab = ->(name, *leases) { {name: name, address: '10.0.0.5', description: '', disabled: false, leases: leases} }
    held = {holder: 'workspace/m1/k1', info: {purpose: 'upload'}, resources: {'svc-a' => {mode: 'shared', since: '2020-01-01T00:00:00Z'}}}
    list = ->(*rows) { File.write("#{t.run_dir}/next.json", {machines: rows}.to_json); File.rename("#{t.run_dir}/next.json", "#{t.run_dir}/list.json") }
    runs = -> { (File.readlines("#{t.run_dir}/runs") rescue []).size }
    agents = File.join(t.workspace, 'AGENTS.md')
    before = [agents, File.join(t.workspace, 'Makefile')].to_h { |path| [path, (File.read(path) rescue nil)] }
    File.write(agents, "## gsdv\n\n测试机租约：工作区 Makefile（自带）\n#{LeaseGate::VERIFY_LINE}\n")
    File.write(before.keys.last, "lease-acquire lease-release lease-take:\n\t@true\nlease-list:\n\t@echo x >> #{t.run_dir}/runs\n\t@cat #{t.run_dir}/list.json\n")
    list.call(lab.call('lab1'), lab.call('lab2', held))
    labs = socket("/api/nmk/machines/ws?#{query}")
    seen = message(labs)
    seen = message(labs) until seen['state'] == 'listed'
    t.check(seen['machines'].map { |one| one.values_at('name', 'taken') } == [%w[lab1 free], %w[lab2 partly]], 'the machines', seen)
    t.check(seen['machines'][1]['holders'] == [{'who' => 'm1 / k1', 'what' => 'upload', 'since' => 1_577_836_800_000, 'exclusive' => [], 'shared' => ['svc-a'], 'late' => false}],
            'who holds lab2', seen)
    from = runs.call
    sleep 3
    t.check((2..4).cover?(runs.call - from), 'about one look a second', runs.call - from)
    list.call(lab.call('lab1'), lab.call('lab2'))
    t.check(message(labs)['machines'].all? { |one| one['taken'] == 'free' }, 'lab2 let go')
    Process.kill('TERM', labs.pid)
    sleep 1.5
    from = runs.call
    sleep 2.5
    t.check(runs.call == from, 'read after the page left', runs.call - from)
    before.each { |path, text| text ? File.write(path, text) : File.delete(path) }
    puts 'ok machines: read each second while the page shows them, then no more'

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
    t.check(d1.values_at('asker', 'text') == ['m1', '导出要不要支持 Excel？'], 'd1 fields', d1)
    t.check(pushed['ns'].map { |ns| ns['pending'].size } == [1, 1], 'each NS counts its own', pushed['ns'])
    first = t.wait_for('both questions on the overview socket', 40) do
      update = message(looks)
      rows = update['ns'].map { |ns| ns['rows'][0] }
      rows if update['ns'].map { |ns| ns['you'] } == [1, 1]
    end
    t.check(first.map { |row| row.values_at('question', 'group', 'text') } ==
            [['d1', 'you', 'For you: 导出要不要支持 Excel？'], ['d2', 'you', 'For you: 列名用中文还是英文？']], 'the questions come first', first)
    puts "ok pending: #{groups.inspect}"

    # click: the §6 flow through the API; the desktop's center is not the page's.
    centers = t.events('center').size
    t.check(action(type: 'pending', id: 'd2') == 200, 'pending d2 accepted')
    t.wait_for('c-shop got d2', 60) { typed(t, 'c-shop', '### d2 列名用中文还是英文？').positive? }
    text = t.rows('c-shop', '.inputs').find { |row| row['text'].include?('### d2 ') }['text']
    t.check(text.include?('提交：`gsdv nmk answer d2 <结论>`'), 'd2 closing prompt', text)
    t.check(action(type: 'pending', id: 'd2') == 200, 'second click accepted')
    sleep 2
    t.check(typed(t, 'c-shop', '### d2 ') == 1, 'd2 pasted exactly once', t.rows('c-shop', '.inputs'))
    t.check(t.pids('c-main').empty?, 'the other NS main dialogue stays down')
    t.check(t.events('pending').map { |row| row.values_at('questions', 'origin') } == [[['d2'], 'web']], 'pending rows from the web',
            t.events('pending'))
    t.check(t.events('center').size == centers, 'the desktop center unchanged by the web click', t.events('center'))
    t.check(!t.screen.include?('native session c-shop'), 'c-shop not in the desktop center', t.screen)
    puts 'ok click: c-shop started and got d2 once; the desktop center unchanged'

    # open_ns: looking at a main dialogue starts nothing; the first text from its page does, resuming
    # its recorded Claude session.
    t.check(action(type: 'open_ns', ns: 'main') == 200, 'open_ns accepted')
    sleep 2
    t.check(t.pids('c-main').empty? && t.events('start').none? { |row| row['agent'] == 'c-main' }, 'open_ns starts nothing', t.events('start'))
    # Claude resumes slowly: it reads keys 4 s before its prompt, and the text still gets submitted.
    t.trigger('c-main', '.slow', '4')
    code, = post('/api/nmk/agent/input', {workspace_id: @id, agent: 'c-main', text: 'hello c-main'})
    t.check(code == 200, 'c-main input accepted', code)
    t.wait_for('c-main started', 60) { t.pids('c-main').any? }
    t.wait_for('c-main runs in the snapshot') { snapshot['ns'][0]['main_live']['running'] }
    started = t.wait_for('c-main session row') { t.rows('c-main', '.sessions').last }
    t.check(started['resumed'] && started['thread'] == CMAIN_SESSION, 'c-main resumed its recorded session', started)
    argv = t.argv('c-main')
    t.check(argv.each_cons(2).include?(['--resume', CMAIN_SESSION]), 'claude --resume <recorded id>', argv)
    t.check((argv & %w[-p --print --continue -c --fork-session --session-id]).empty?, 'no fresh or forked session flags', argv)
    t.check(t.events('center').size == centers, 'the desktop center unchanged by open_ns', t.events('center'))
    t.check(!t.screen.include?('native session c-main'), 'c-main not in the desktop center', t.screen)
    # The main dialogue's page: its session stream.
    conversation = socket("/api/nmk/agent/session/ws?#{URI.encode_www_form(workspace_id: @id, agent: 'c-main')}")
    streamed = t.wait_for('session_reset of c-main') do
      update = message(conversation)
      update if update['type'] == 'session_reset'
    end
    t.wait_for('c-main typed line', 60) { typed(t, 'c-main', 'hello c-main').positive? }
    t.check(t.rows('c-main', '.inputs').last['text'] == 'hello c-main', 'that line alone', t.rows('c-main', '.inputs').last)
    File.delete(t.peer('c-main', '.slow'))
    sleep 1
    t.check(typed(t, 'c-main', 'hello c-main') == 1, 'one typed line in c-main', t.rows('c-main', '.inputs'))
    t.check(t.pids('c-main').size == 1 && t.rows('c-main', '.sessions').size == 1, 'no second c-main launch', t.rows('c-main', '.sessions'))
    t.check(t.ledger.dig('agents', 'c-main', 'sessions', 'claude') == CMAIN_SESSION, 'the recorded session kept', t.ledger['agents']['c-main'])
    t.check(t.events('center').size == centers, 'the desktop center unchanged by the page input', t.events('center'))
    # A desktop click is what moves the desktop center (and the journal shows it).
    t.show('c-main')
    t.wait_for('journal: desktop center c-main') { t.events('center').last&.dig('agent') == 'c-main' }
    t.wait_for('c-main on the desktop screen') { t.screen.include?('native session c-main') }
    puts "ok open_ns: nothing started; by its first text c-main resumed #{CMAIN_SESSION} (#{streamed['type']}, page input once); desktop center only by the desktop"

    # open_node: a click on a document of tab N creates its N and starts it; the reply names it.
    post_node = ->(node) { post('/api/nmk/action', {workspace_id: @id, action: {type: 'open_node', ns: 'main', node: node}}) }
    code, body = post_node.('workspace#p002/t001')
    t.check(code == 200 && body == {'ok' => true, 'agent' => 'n3'}, 'open_node names the new N', [code, body])
    ledger = t.saved('n3 of the task') { |l| l.dig('agents', 'n3', 'node') == 'workspace#p002/t001' }
    t.check(ledger['agents']['n3'].values_at('ns', 'label') == %w[main work], 'its NS and name', ledger['agents']['n3'])
    t.wait_for('n3 got its first prompt', 60) { t.rows('n3', '.inputs').any? { |row| row['via'] == 'argv' && row['text'].include?('用户刚点开你负责的那份文档') } }
    t.check(post_node.('workspace#p002/t001') == [200, {'ok' => true, 'agent' => 'n3'}] && t.pids('n3').size == 1, 'again: the same N, no second start')
    line = t.wait_for('n3 in tab N') { snapshot['ns'][0]['n'].find { |one| one['n']&.fetch('id') == 'n3' } }
    t.check(line['text'] == 'work' && line['n']['live']['running'], 'the document shows its running N', line)
    code, body = post_node.('workspace#p002/t001/bbbbb2')
    t.check(code == 200 && body == {'ok' => true, 'agent' => 'n4'}, 'a step has its own N', [code, body])
    t.check(t.events('center').none? { |row| row['agent'] == 'n3' }, 'the desktop center unchanged', t.events('center'))
    puts 'ok open_node: the task\'s N created, started once with its first prompt, named in the reply; a step has its own'

    # refused: the runtime's reason comes back to the page.
    [[{type: 'pending', id: 'd99'}, /\Ad99: no question d99\z/],
     [{type: 'open_ns', ns: 'nope'}, /\Ac-nope: no agent c-nope/],
     [{type: 'new_ns', id: 'a b'}, /\Aa b: .+/]].each do |kind, reason|
      code, message = refusal(kind)
      t.check(code == 409 && message.to_s.match?(reason), "refused #{kind.to_json}", [code, message])
    end
    puts "ok refused: #{refusal(type: 'pending', id: 'd99').last}"

    # halt and 确认恢复.
    # It stops m1 itself, so no reply is waited for.
    publish_trigger(t.peer('m1', '.run'), ['halt', '磁盘满'].to_json)
    pause = t.wait_for('the pause in the snapshot') { snapshot['pause'] }
    t.check(pause['reported_by'] == 'm1' && pause['reason'] == '磁盘满', 'pause fields', pause)
    t.check(action(type: 'resume_pause') == 200, 'resume accepted')
    t.saved('no pause') { |l| l['environment_pause'].nil? }
    t.wait_for('journal resume') { t.events('resume').any? { |row| row['reported_by'] == 'm1' && row['by'] == 'user' } }
    t.wait_for('the snapshot without the pause') { snapshot['pause'].nil? }
    # The pause ended m1; it has nothing to do, so it comes back when the user writes to it.
    t.wait_for('m1 ended') { !t.alive?(t.pids('m1').last) }
    code, body = post('/api/nmk/agent/input', {workspace_id: @id, agent: 'm1', text: 'hello again'})
    t.check([200, 204].include?(code), 'input after the resume accepted', [code, body])
    t.wait_for('m1 back with the line') { typed(t, 'm1', 'hello again') == 1 }
    t.check(t.run('m1', ['whoami'])['status'].zero?, 'm1 works on after the resume')
    puts 'ok halt: the pause showed; resume_pause lifted it'

    # new_ns: + NS.
    t.check(action(type: 'new_ns', id: 'billing', label: 'Billing') == 200, 'new_ns accepted')
    t.saved('NS billing') { |l| l.dig('ns', 'billing', 'label') == 'Billing' && l.dig('agents', 'c-billing', 'role') == 'main' }
    t.wait_for('billing in the snapshot') { snapshot['ns'].any? { |ns| ns['id'] == 'billing' && ns['main'] == 'c-billing' } }
    t.check(action(type: 'new_ns', id: '  ') == 400, 'an empty NS ID is refused')
    code, = post('/api/nmk/agent/input', {workspace_id: @id, agent: 'k13', text: 'hi'})
    t.check(code == 404, 'a K is not an agent of the page', code)
    puts 'ok new_ns: billing with c-billing; empty ID 400; K 404'

    # Names and a removal said to the main dialogue show on the page.
    [%w[ns rename main Store], %w[m rename m1 engine], %w[ns remove Billing]].each do |argv|
      row = t.run('c-main', argv)
      t.check(row['status'].zero?, argv.join(' '), row)
    end
    named = t.wait_for('the page follows') { (ns = snapshot['ns']).map { |one| one['label'] } == %w[Store Shop] && ns }
    t.check(named[0].values_at('id', 'main') == %w[main c-main] && named[0]['m'][0].values_at('id', 'label') == %w[m1 engine], 'IDs stay', named[0])
    t.check(refusal(type: 'open_ns', ns: 'billing').first == 409, 'the removed NS opens no more')
    puts 'ok names and removal: the page shows the new names and no removed NS'

    # panel: m1's Live Panel with the sources of its figures.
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
    figures = ->(all) { all.select { |block| block['type'] == 'figure' }.to_h { |block| [block['kind'], block['source']] } }
    drawn = figures.(blocks)
    t.check(JSON.parse(drawn['chart'])['type'] == 'interval' && JSON.parse(drawn['g6']).key?('data') && drawn['mermaid'].start_with?('graph LR'), 'each with its source', drawn)
    t.check(blocks.none? { |block| block['text'].to_s.match?(/interval|graph LR|nodes/) }, 'the Markdown without them', blocks)
    picture = File.join(t.run_dir, 'picture.png')
    FileUtils.cp('assets/gsdv-icon.png', picture)
    rows = [{day: '2026-11-03', n: 3}, {day: '2026-11-04', n: 5}, {day: '2026-11-05', n: 4}]
    event = {op: 'layout', title: 'Report', blocks: [{type: 'md', text: markdown}, {type: 'image', path: picture},
                                                     {id: 'live', type: 'chart', spec: {type: 'line', encode: {x: 'day', y: 'n'}}, data: rows}]}
    out, err, status = Open3.capture3({'HOME' => File.join(t.run_dir, 'home'), 'GSDV_HOOK_ENDPOINT' => scope.fetch('GSDV_HOOK_ENDPOINT'),
                                       'GSDV_PANEL_SCOPE' => panel_scope},
                                      File.join(t.run_dir, 'gsdv'), 'panel', 'send', '--id', 'report', event.to_json)
    t.check(status.success?, 'panel send', "#{out} #{err}")
    shown = t.wait_for('the image and the chart block') do
      update = message(panels)
      update if update['panels'].first&.fetch('blocks')&.any? { |block| block['kind'] == 'image' && block['source'] != '' }
    end
    all = shown['panels'].first['blocks']
    t.check(JSON.parse(all.last['source']).values_at('type', 'data') == ['line', JSON.parse(rows.to_json)], 'a chart block with its rows', all.last)
    image = ->(agent, path) { Net::HTTP.get_response(URI("http://127.0.0.1:#{@port}/api/nmk/agent/panel/image?#{URI.encode_www_form(workspace_id: @id, agent: agent, path: path)}"), @login) }
    got = image.('m1', all.find { |block| block['kind'] == 'image' }['source'])
    t.check(got.code == '200' && got['content-type'] == 'image/png' && got.body.b == File.binread(picture), 'the image itself', got.code)
    t.check([image.('c-main', picture), image.('m1', '/etc/hosts'), image.('m1', File.join(t.workspace, 'AGENTS.md'))].all? { |reply| reply.code == '404' }, 'no other file, no other agent')

    # The drawing board: nothing active reaches the page, and a new version brings its steps.
    send = lambda do |blocks|
      out, err, status = Open3.capture3({'HOME' => File.join(t.run_dir, 'home'), 'GSDV_HOOK_ENDPOINT' => scope.fetch('GSDV_HOOK_ENDPOINT'),
                                         'GSDV_PANEL_SCOPE' => panel_scope},
                                        File.join(t.run_dir, 'gsdv'), 'panel', 'send', '--id', 'report', {op: 'layout', title: 'Report', blocks: blocks}.to_json)
      t.check(status.success?, 'panel send a board', "#{out} #{err}")
    end
    board = lambda do |x, after = nil|
      send.([{type: 'md', text: <<~BOARD}])
        ```svg
        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 60" onload="stolen()">
          <script>stolen()</script>
          <a href="javascript:stolen()"><rect width="20" height="20" fill="#c00" onclick="stolen()"/></a>
          <image href="https://outside.example/spy.png" width="10" height="10"/>
          <circle id="ball" cx="#{x}" cy="30" r="10" fill="#07c"><title>The ball</title></circle>
        </svg>
        ```
      BOARD
      t.wait_for("the board with the ball at #{x}") do
        update = message(panels)
        found = update['panels'].first&.fetch('blocks')&.find { |block| block['type'] == 'board' }
        found if found && found['svg'] && found['version'] != after
      end
    end
    first = board.(20)
    t.check(first['svg'].include?('data-id="ball"') && first['svg'].include?('The ball') && first['change'].nil?, 'the board drawn', first)
    t.check(!first['svg'].match?(/stolen|<script|onload|onclick|javascript:|outside\.example/), 'nothing active in it', first)
    second = board.(180, first['version'])
    ball = second.dig('change', 'steps')&.find { |step| step['frames'].first.drop(1) != step['frames'].last.drop(1) }
    t.check(second.dig('change', 'from') == first['version'] && ball, 'the way of the ball', second)
    puts "ok board: versions #{first['version']} -> #{second['version']}, #{ball['frames'].size} frames"
    other = socket("/api/nmk/agent/panel/ws?#{URI.encode_www_form(workspace_id: @id, agent: 'c-main')}")
    t.check(message(other)['panels'] == [], 'c-main sees no panel')
    puts "ok panel: #{kinds.join(', ')}"

    # session: a stopped N says so; the running M streams its session.
    stopped = socket("/api/nmk/agent/session/ws?#{URI.encode_www_form(workspace_id: @id, agent: 'n1')}")
    t.check(message(stopped)['type'] == 'agent_not_running', 'n1 not running')
    sleep 1
    t.check(t.pids('n1').empty?, 'viewing n1 does not start it')
    session = socket("/api/nmk/agent/session/ws?#{URI.encode_www_form(workspace_id: @id, agent: 'm1')}")
    reset = t.wait_for('session_reset of m1') do
      update = message(session)
      update if update['type'] == 'session_reset'
    end
    puts "ok session: n1 agent_not_running; m1 #{reset['type']}"

    # notes: what the user has to see to on an agent comes with the snapshot, in status's words.
    dialog = File.join(t.peers, 'dialog-n2')
    File.write(dialog, "Do you trust the files in this folder?\n")
    t.wait_for('n2 at its dialog', 60) do
      post('/api/nmk/agent/input', {workspace_id: @id, agent: 'n2', text: 'hello n2'})
      sleep 1
      File.exist?(t.peer('n2', '.dialog'))
    end
    notes = -> { snapshot['ns'].find { |ns| ns['id'] == 'shop' }['notes'] }
    note = t.wait_for('n2 marked in the snapshot') { notes.call['n2'] }
    t.check(note.size == 1 && note[0].include?('没连上') && note[0].include?('打开 n2 的终端处理'), 'the note in words', note)
    File.delete(dialog)
    t.wait_for('the note goes') { notes.call.empty? }
    puts "ok notes: #{note[0]}"

    # agents view: the page does not depend on what the desktop shows.
    t.stop
    value = t.ledger
    value['changes'] = {}
    value['mail'] = []
    File.write(t.ledger_path, JSON.pretty_generate(value))
    t.start('agents')
    listed = t.wait_for('the workspace on the page') { get('/api/workspace')&.fetch('workspaces')&.find { |item| item['workspace_id'] == @id } }
    t.check(listed['nmk'] == true, 'NMK is offered while the desktop shows Agents', listed)
    t.wait_for('the snapshot with its documents') { (current = snapshot) && !current['loading'] && current['ns'].any? { |ns| ns['tree'].any? } }
    t.check(!t.nmk_shown?, 'the desktop keeps the Agents view', t.screen)
    puts 'ok agents view: the page keeps NMK, gsdv restarted without open work'

    # bundle: the served page carries the NMK v2 page.
    index = fetch('/')
    scripts = index.scan(%r{src="(/assets/[^"]+\.js)"}).flatten
    bundle = scripts.map { |path| fetch(path) }.join
    %w[/api/nmk/action nmk-page__ns-line nmk-page__note /api/nmk/overview/ws /api/nmk/machines/ws nmk-overview__now-lane /api/nmk/ws 确认恢复 这张图画不出来 没画出来 resume_pause new_ns open_node].each do |part|
      t.check(bundle.include?(part), "the bundle has #{part}", scripts)
    end
    puts "ok bundle: #{scripts.join(', ')}"

    # waits: a click before the lease check answered is answered with its outcome.
    [["## gsdv\n\n#{LeaseGate::LINE}\n", 200, nil], ['', 409, 'lease is not settled yet']].each do |text, status, reason|
      t.stop
      LeaseGate.hold(t.workspace)
      before = t.pids('n3').size
      t.start
      t.wait_for('the page serves the NMK view') { snapshot&.dig('ns') }
      asked = Thread.new { refusal(type: 'open_node', ns: 'main', node: 'workspace#p002/t001') }
      t.check(asked.join(2).nil? && t.pids('n3').size == before, 'open_node waits for the check')
      LeaseGate.answer(t.workspace, text)
      code, message = asked.value
      t.check(code == status && message.to_s.include?(reason.to_s), "open_node once the check answered: #{status}", [code, message])
      started = -> { t.pids('n3').size - before }
      status == 200 ? t.wait_for('n3 started') { started.call == 1 } : t.check(started.call.zero?, 'n3 not started')
    end
    puts 'ok waits: open_node before the lease check: 200 and n3 once it passed, 409 when not settled'
    puts 'PASS web_nmk_page'
  end
ensure
  @sockets.each do |io|
    Process.kill('TERM', io.pid) rescue nil
    io.close rescue nil
  end
end
RUBY
