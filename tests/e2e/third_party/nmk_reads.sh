#!/bin/sh
# NMK v2 read commands (docs/nmk-v2-plan.md §5, docs/nmk-v2.md §11) through the real TUI, socket
# and journal with the fake provider v2: a seeded ledger (NS Main and Search, N, M, changes, a K
# declaration, questions, mail) read by every role. Asserts `status` / `changes` (M rows with
# open changes and states, 停摆 on an M not running with an unclaimed change, 有在途变更没人做 on an
# idle M, 疑似空转 after empty turns and cleared by a new command), `change C` (node, document,
# branch, holds, questions; mail bodies only for its M and its declared K), `docs` (owner by
# ancestor inheritance, unfinished only, --ns, NODE), `todo` (documents against the ledger),
# `questions` / `question D`, `log`,
# `overview --markdown`, `--json`, and the read limit (per caller and K name: 20 K reading in
# parallel pass, the 21st read of one K is refused with when to retry); a target branch behind its
# remote is marked on the M of its open changes and nothing moves it.
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'digest'
require 'fileutils'
require 'json'
require 'open3'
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

# Make agent `id` run COMMAND (nmk_provider_v2.rb's form) and return the result row(s).
# Example: run('m1', ['status']) -> {"status" => 0, "out" => "工作区 …"}.
def run(id, command)
  File.delete(peer(id, '.ran')) if File.exist?(peer(id, '.ran'))
  publish_trigger(peer(id, '.run'), command.to_json)
  wait_for("#{id} ran #{command.to_json[0, 80]}", 60) { File.size?(peer(id, '.ran')) && JSON.parse(File.read(peer(id, '.ran'))) }
end

# Run COMMAND as `id`, require exit 0, return its stdout (also printed with NMK_READS_ECHO=1).
# Example: out('c-main', ['status']) -> "工作区 …".
def out(id, command)
  row = run(id, command)
  check(row['status'].zero?, "#{id} #{command.to_json} exits 0", row)
  puts "--- #{id} #{command.to_json}\n#{row['out']}" if ENV['NMK_READS_ECHO']
  row['out']
end

# Fail with `message` and the row unless `ok`. Example: check(text.include?('x'), 'x shown', text).
def check(ok, message, row = nil)
  raise "FAIL #{message}#{row ? ": #{row.is_a?(String) ? row : row.to_json}" : ''}" unless ok
end

# The lines of M `id`'s row in `status` text: its head line and the indented lines under it.
# Example: m_block(text, 'm1') -> "  M m1「billing」在跑·空闲 …\n    ⚠ 疑似空转：…\n".
def m_block(text, id)
  lines = text.lines
  start = lines.index { |line| line.start_with?("  M #{id}「") } or return ''
  rest = lines[(start + 1)..].take_while { |line| line.start_with?('    ') }
  ([lines[start]] + rest).join
end

# The journal rows. Example: events.last['ev'] -> "cmd".
def events
  path = File.join(@nmk_dir, 'events.jsonl')
  File.file?(path) ? File.readlines(path).filter_map { |line| JSON.parse(line) rescue nil } : []
end

# Start the TUI in a fresh tmux server. Example: start_tui -> the NMK list is on screen.
def start_tui
  system(@env, 'tmux', '-L', @socket, '-f', '/dev/null', 'new-session', '-d', '-s', 'reads', '-x', '160',
         '-y', '44', '-c', @workspace, @binary, 'tui', '--fps', '30') || raise('cannot start the TUI')
  wait_for('the NMK NS list') { screen.include?('Overview') && screen.include?('+ NS') }
end

source = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider_v2.rb')
Dir.mktmpdir('gsdv-nmk-reads-', '/tmp') do |run_dir|
  run_dir = File.realpath(run_dir)
  @workspace = File.join(run_dir, 'shop')
  @peers = File.join(run_dir, 'peers')
  bin = File.join(run_dir, 'bin')
  store = File.join(run_dir, 'store.json')
  @binary = File.join(run_dir, 'gsdv')
  spec = File.join(@workspace, 'gsdv-spec')
  FileUtils.mkdir_p([File.join(spec, 'ps', 'p001.shop'), File.join(spec, 'ps', 'p002.search'), @peers, bin,
                     File.join(run_dir, 'home')])
  FileUtils.cp(source, @binary)
  system('codesign', '--force', '--sign', '-', @binary, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  File.symlink(fixture, File.join(bin, 'codex'))
  File.write(File.join(spec, 'r001.root.md'), "# Shop\n")
  File.write(File.join(spec, 'ps', 'p001.shop', 'root.md'), "# shop\n")
  File.write(File.join(spec, 'ps', 'p001.shop', 't001.task-export.md'),
             "# Export\n\n## [ ]aaaaaa CSV export\nCSV.\n\n## [ ]bbbbbb Excel export\nExcel.\n")
  File.write(File.join(spec, 'ps', 'p001.shop', 't002.task-done.md'), "# Done\n\n## [x]cccccc Old step\nDone.\n")
  File.write(File.join(spec, 'ps', 'p002.search', 'root.md'), "# search\n")
  File.write(File.join(spec, 'ps', 'p002.search', 't003.task-find.md'), "# Find\n\n## [ ]dddddd Fuzzy find\nFind.\n")
  File.write(File.join(spec, 'ps', 'p001.shop', 't004.task-todo.md'), <<~MD)
    # Todo

    [1] then [2].

    ## [ ]eeeeee First
    First.

    ## [ ]ffffff Second
    Second.

    ## [ ]gggggg Dropped once
    Dropped.

    ## References
    [1] shop#eeeeee
    [2] shop#ffffff（前置：[1]）
  MD
  git = ['git', '-C', @workspace]
  raise 'cannot create the trunk' unless system(*git, 'init', '-q', '-b', 'main') &&
    system(*git, 'config', 'user.name', 'NMK Fixture') &&
    system(*git, 'config', 'user.email', 'nmk@example.test') &&
    system(*git, 'add', '--', 'gsdv-spec') && system(*git, 'commit', '-qm', 'trunk')
  LeaseGate.local(@workspace)
  File.write(store, JSON.generate(active: 0, runtime_settings: {remote_server_enabled: false},
                                 workspaces: [{path: @workspace, agent_kind: 'codex', nmk_settings: {mode: 'nmk'}}]))
  @nmk_dir = File.join(run_dir, 'nmk', Xxh3.hex(@workspace))
  ledger_path = File.join(@nmk_dir, 'ledger.json')
  @ledger_path = ledger_path
  @socket = "gsdv-nmk-reads-#{Process.pid}"
  @pane = 'reads:0.0'
  @env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'NMK_FIXTURE_DIR' => @peers,
          'GSDV_STORE_PATH' => store, 'TMPDIR' => run_dir, 'HOME' => File.join(run_dir, 'home'),
          'GSDV_BIN' => nil, 'GSDV_HOOK_ENDPOINT' => nil, 'GSDV_AGENT_ID' => nil, 'GSDV_NMK_PROC' => nil,
          'CODEX_THREAD_ID' => nil}
  begin
    # 1. Learn the spec IDs from `docs --all --json` on a fresh ledger.
    start_tui
    wait_for('ledger.json') { File.size?(ledger_path) }
    open('c-main')
    rows = wait_for('the document tree') do
      row = run('c-main', ['--json', 'docs', '--all'])
      row['status'].zero? && JSON.parse(row['out'])['rows']
    end
    node = ->(suffix) { rows.map { |r| r['node'] }.find { |id| id.end_with?(suffix) } || raise("no node #{suffix}: #{rows.to_json}") }
    repo = rows.find { |r| r['level'] == 'repo' }.fetch('node')
    a, b, c, d = node.('/aaaaaa'), node.('/bbbbbb'), node.('/cccccc'), node.('/dddddd')
    t001, p001, p002 = a.delete_suffix('/aaaaaa'), node.('#p001'), node.('#p002')
    t002 = c.delete_suffix('/cccccc')
    title = ->(id) { rows.find { |r| r['node'] == id }.fetch('title') }
    check(rows.find { |r| r['node'] == c }['completed'], 'the ticked step is completed', rows)
    check(rows.all? { |r| r['owner'].nil? }, 'nothing owned before assignment', rows)
    puts "ok spec IDs: #{repo}, #{a}, #{d}"

    # Nothing owned yet: every unticked step is listed as without an M.
    text = out('c-main', ['todo'])
    check(text.start_with?('待办 · NS Main · 没开工 0 · 等前置 0 · 没人做的变更 0 · 在做 0 · 没有 M 6') && text.include?("#{a}「CSV export」") &&
          text.include?("#{node.('/ffffff')}「Second」 · 等 #{node.('/eeeeee')}") && !text.include?('cccccc'), 'todo: steps without an M', text)

    # 2. Seed the ledger: NS Main (n1 -> m1, m1, m2 with k13 on c1) and NS Search (m3), owners on
    # the repository, a task and a project; c1 developing, c2 unclaimed (m2 runs), c3 unclaimed
    # in Search (m3 stopped by its Main, so gsdv does not start it), c4 landed; questions of k13, m1 and the Main; mail on c1.
    E2eCleanup.stop_tmux(@socket)
    now = (Time.now.to_f * 1000).to_i
    ledger = JSON.parse(File.read(ledger_path))
    ledger['ns']['search'] = {label: 'Search'}
    ledger['ns']['main']['focus'] = 'd1'
    ledger['agents'].merge!(
      'n1' => {ns: 'main', role: 'n', label: 'ui'}, 'n2' => {ns: 'main', role: 'n', label: 'spare'},
      'm1' => {ns: 'main', role: 'm', label: 'billing'}, 'm2' => {ns: 'main', role: 'm', label: 'export'},
      'c-search' => {ns: 'search', role: 'main', label: 'Search'}, 'm3' => {ns: 'search', role: 'm', label: 'finder', stopped_by_main: true}
    )
    ledger['bindings'] = [{n: 'n1', m: 'm1'}]
    ledger['doc_owner'] = {repo => 'm1', t001 => 'm2', p002 => 'm3'}
    change = lambda do |m, ns, node_id, text, extra = {}|
      {ns: ns, m: m, node: node_id, text: text, at: now - 5 * 60_000, branch: "nmk/#{ns}/x"}.merge(extra)
    end
    ledger['changes'] = {
      'c1' => change.('m2', 'main', a, 'CSV 导出', amendments: ['只要 UTF-8'],
                      blocks: [{id: 7, action: {work: {agent: 'k13'}}, reason: '', since: now - 60_000,
                                waits_for: [{question: 'd1'}]}]),
      'c2' => change.('m2', 'main', b, 'Excel 导出'),
      'c3' => change.('m3', 'search', d, '模糊查找'),
      'c4' => change.('m1', 'main', p001, '商店说明', landed_at: now - 60_000),
      'c5' => change.('m1', 'main', node.('/gggggg'), 'Dropped once', cancelled: {reason: '先不做', by: 'c-main', at: now - 60_000})
    }
    ledger['changes'].each { |id, record| record[:branch] = "nmk/#{record[:ns]}/#{id}" }
    ledger['declarations'] = {'m2' => {'k13' => ['c1']}}
    ledger['questions'] = {
      'd1' => {ns: 'main', asker: {role: 'k', m: 'm2', label: 'k13'}, kind: {kind: 'ask'}, change: 'c1',
               text: '只要 CSV 吗？', options: ['只要 CSV', 'CSV 和 Excel'], recommend: '只要 CSV',
               detail: "## 取舍\nExcel 要新依赖。", at: now - 2 * 60_000, state: {state: 'pending'}},
      'd2' => {ns: 'main', asker: {role: 'm', id: 'm1'}, kind: {kind: 'ask'}, text: '先做哪个？',
               at: now - 60_000, state: {state: 'pending'}},
      'd3' => {ns: 'main', asker: {role: 'main', id: 'c-main'},
               kind: {kind: 'proposal', proposal: {type: 'new_m', label: 'report'}}, text: '报表单独一个 M',
               at: now - 60_000, state: {state: 'pending'}},
      'd4' => {ns: 'main', asker: {role: 'gsdv'}, kind: {kind: 'route', node: t002, editor: 'n1'},
               text: "#{t002} 改了，交给哪个 M？", at: now - 60_000, state: {state: 'pending'}}
    }
    ledger['mail'] = [{seq: 1, m: 'm2', change: 'c1', kind: 'doc_change', text: 'n1 changed aaaaaa: SECRET-BODY-7',
                       at: now - 3 * 60_000, read_m: true}]
    ledger['serials'] = {change: 5, question: 4, mail: 1, n: 2, m: 3}
    File.write(ledger_path, JSON.pretty_generate(ledger))
    start_tui
    # Rows: c-main, n1, n2, m1, m2 (NS Main), c-search, m3 (NS Search).
    open('c-main')
    open('n1')
    open('m1')
    # m2 has open changes: gsdv starts it by itself, with a Resume mail for k13's c1; it reads
    # its inbox, so nothing is unread for m2 (c1's mail stays unread for k13).
    wait_for('m2 started by gsdv', 60) { File.size?(peer('m2', '.json')) }
    row = run('m2', ['inbox'])
    check(row['status'].zero? && row['out'].include?('k13') && row['out'].rstrip.end_with?('未读 0 条（`gsdv nmk inbox`）'), 'm2 reads its Resume mail', row)

    # 3. status: N with its M, M rows with K, unread, open changes and states; the stall of m3
    # (unclaimed c3, nothing unread, not running) and the idle m2 with unclaimed c2.
    text = out('c-main', ['status'])
    check(text.include?('NS Main（main）· 主对话 c-main 在跑 · 待确认 4（焦点 d1） · 在途 2'), 'status NS line', text)
    check(text.include?("  ⚠ 待指定 M：#{t002}（n1 改的）没有 M → 待确认 d4"), 'status shows the route question', text)
    check(text.include?('N n1「ui」在跑 → m1') && text.include?('N n2「spare」休眠 → 未绑定 M'), 'status N rows', text)
    check(text.match?(/M m2「export」在跑·空闲 · K k13\(c1\) · 未读 0 · 在途 2/), 'status m2 row', text)
    check(text.match?(%r{c1 m2/k13 等 d1 (?:\d+ 分钟|刚刚) · #{Regexp.escape(a)}「CSV export」 · 未读 1}), 'status c1 waiting for d1, 1 unread for k13', text)
    check(text.match?(%r{c2 m2/— 等派工 \d+ 分钟 · #{Regexp.escape(b)}「Excel export」 · ⚠无人认领}), 'status c2 unclaimed', text)
    check(text.include?('⚠ 有在途变更没人做：c2（m2 空闲、没有未读'), 'idle m2 with unclaimed c2 marked', text)
    check(!text.include?('停摆') && text.include?('其他 NS：`status --all`'), 'no stall in NS Main; other NS hinted', text)
    text = out('c-main', ['status', '--ns', 'Search'])
    check(text.include?('M m3「finder」未运行（主对话停的） · K 0 · 未读 0 · 在途 1'), 'status m3 row', text)
    check(text.include?('c3 m3/— 等派工') && text.include?('⚠停摆'), 'c3 marked stalled', text)
    check(text.include?('⚠ 停摆：c3 在途，m3 不在跑（它的 K 随它停）→ 主对话 `m start m3`'), 'm3 stall mark', text)
    status = JSON.parse(out('c-main', ['--json', 'status', '--all']))
    m3 = status['ns'].find { |ns| ns['id'] == 'search' }['m'].first
    check(m3['stall'] && !m3['live']['running'] && m3['flights'].first['unclaimed'], 'status --json m3 stall', m3)
    m2 = status['ns'].find { |ns| ns['id'] == 'main' }['m'].find { |m| m['id'] == 'm2' }
    check(m2['idle_unclaimed'] && !m2['stall'] && m2['ks'] == {'k13' => ['c1']}, 'status --json m2', m2)
    puts 'ok status: N and M rows, open changes with states, 停摆 and 有在途变更没人做'

    # 4. changes: filters by NS, M, N and state; marks on the lines and the M marks after them.
    text = out('n1', ['changes'])
    check(text.start_with?('变更 · NS Main · 在途 2') && text.include?('c1 m2') && text.include?('c2 m2') &&
          !text.include?('c3 ') && !text.include?('c4 '), 'changes of the caller NS', text)
    check(text.include?('m2：⚠ 有在途变更没人做'), 'changes lists the M mark', text)
    text = out('n1', ['changes', '--m', 'm3'])
    check(text.include?('c3 m3/— 等派工') && text.include?('⚠停摆') && text.include?('m3：⚠ 停摆'), 'changes --m m3 stalled', text)
    text = out('n1', ['changes', '--state', 'landed'])
    check(text.include?('c4 m1/— 已合入') && !text.include?('c1 '), 'changes --state landed', text)
    text = out('n1', ['changes', '--n', 'n1', '--state', 'all'])
    check(text.start_with?('变更 · n1 绑定的 m1') && text.include?('c4 m1/—') && !text.include?('c1 '), 'changes --n n1: those of its m1', text)
    row = run('n1', ['changes', '--state', 'x'])
    check(row['status'] == 1 && row['err'].include?('--state takes open, landed or all'), 'bad --state refused', row)
    puts 'ok changes: NS, --m, --n, --state, marks'

    # todo: the documents against the ledger, per scope.
    e, f, g = node.('/eeeeee'), node.('/ffffff'), node.('/gggggg')
    text = out('m1', ['todo'])
    check(text.start_with?('待办 · m1 的 · 没开工 2 · 等前置 1 · 没人做的变更 0 · 在做 0 · 没有 M 0'), 'todo of m1', text)
    todo = JSON.parse(out('m1', ['--json', 'todo']))['todo']
    check(todo['not_started'].map { |s| s['node'] }.sort == [e, g], 'not started, the cancelled c5 step again', todo)
    check(todo['waiting'].map { |s| [s['node'], s['waits']] } == [[f, [e]]], 'a step waiting for its prerequisite', todo)
    text = out('m2', {argv: ['todo'], as: 'k13'})
    check(text.start_with?('待办 · m2 的 · 没开工 0 · 等前置 0 · 没人做的变更 1 · 在做 1 · 没有 M 0') && text.include?('c1 m2/k13 等 d1') &&
          text.include?('c2 m2/— 等派工'), 'a K sees its M: c2 unclaimed, c1 in work', text)
    text = out('n1', ['todo', '--ns', 'search'])
    check(text.start_with?('待办 · NS Search · 没开工 0 · 等前置 0 · 没人做的变更 1') && text.include?('c3 m3/—'), 'todo --ns', text)
    text = out('n1', ['todo', '--all'])
    check(text.start_with?('待办 · 全部 NS · 没开工 2 · 等前置 1 · 没人做的变更 2 · 在做 1 · 没有 M 0'), 'todo --all', text)
    puts 'ok todo: groups, prerequisite, a cancelled change, no M, scopes'

    # 5. change C: everything; mail bodies only for m2 and its K k13.
    text = out('m2', ['change', 'c1'])
    check(text.start_with?('c1 · NS Main · m2「export」· K k13 · 等 d1'), 'change header', text)
    check(text.include?("节点 #{a}「CSV export」") && text.include?('文档 ') && text.include?('t001.task-export.md'), 'change node and document', text)
    check(text.include?("文档归属 m2（指定在 #{t001}）") && text.include?('内容：CSV 导出') && text.include?('补充 1：只要 UTF-8'), 'change owner, text, amendment', text)
    check(text.include?('分支 nmk/main/c1') && text.include?('worktree 还没建'), 'change branch and worktree', text)
    check(text.include?('阻塞 k13 的工作') && text.include?('d1 等'), 'change hold', text)
    check(text.include?('问题 d1（m2:k13）只要 CSV 吗？ · 待确认'), 'change question', text)
    check(text.include?('信件 1（k13 未读 1）') && text.include?('SECRET-BODY-7'), 'm2 reads the mail body', text)
    text = out('m2', {argv: ['change', 'c1'], as: 'k13'})
    check(text.include?('SECRET-BODY-7') && text.rstrip.end_with?('未读 1 条（`gsdv nmk --as k13 inbox`）'), 'k13 reads the mail body', text)
    text = out('m2', {argv: ['change', 'c1'], as: 'k14'})
    check(!text.include?('SECRET-BODY-7') && text.include?('（正文只给 m2 和 m2:k13）'), 'another K of m2 sees no body', text)
    %w[n1 m1 c-main].each do |id|
      text = out(id, ['change', 'c1'])
      check(!text.include?('SECRET-BODY-7') && text.include?('#1 doc_change 未读'), "#{id} sees the header, not the body", text)
    end
    json = JSON.parse(out('n1', ['--json', 'change', 'c1']))
    check(json['mail'].first['text'].nil? && !json['mail_bodies'] && json['flight']['k'] == 'k13', 'change --json hides the body', json)
    row = run('n1', ['change', 'c9'])
    check(row['status'] == 1 && row['err'].include?('no change "c9"'), 'unknown change refused', row)
    puts 'ok change C: node, document, owner, branch, hold, question; mail bodies only for m2 and k13'

    # 6. docs: owner by ancestor inheritance, unfinished only, --all, --ns, NODE.
    text = out('n1', ['docs'])
    lines = text.lines.map(&:rstrip)
    check(lines.include?("#{repo} · 归 m1 · 下有在途 3"), 'repository owned by m1', text)
    check(lines.include?("  #{p001}「#{title.(p001)}」 · 归 m1（继承自 #{repo}） · 下有在途 2"), 'project inherits from the repository', text)
    check(lines.include?("    #{t001}「#{title.(t001)}」 · 归 m2 · 下有在途 2"), 'task assigned to m2', text)
    check(lines.include?("      #{a}「CSV export」 · 归 m2（继承自 #{t001}） · 待确认 1"), 'step inherits the nearest owner', text)
    check(lines.any? { |line| line.start_with?('        c1 m2/k13') }, 'open change under its step', text)
    check(lines.include?("  #{p002}「#{title.(p002)}」 · 归 m3 · 下有在途 1"), 'project of NS Search owned by m3', text)
    check(lines.include?("      #{d}「Fuzzy find」 · 归 m3（继承自 #{p002}）"), 'Search step inherits m3', text)
    check(lines.any? { |line| line.start_with?('        c3 m3/— 等派工') && line.end_with?('⚠停摆') }, 'stalled change under its step', text)
    check(!text.include?('cccccc'), 'finished step hidden', text)
    text = out('n1', ['docs', '--all'])
    check(text.include?("#{c}「Old step」 · 归 m1（继承自 #{repo}） · ✓"), 'docs --all shows the ticked step', text)
    check(text.include?("#{t002}「#{title.(t002)}」 · 归 m1（继承自 #{repo}） · 待指定 M（d4） · ✓"), 'docs --all shows the route question on its node', text)
    text = out('n1', ['docs', '--ns', 'search'])
    check(text.include?(d) && text.include?(repo) && !text.include?(a), 'docs --ns search keeps m3 nodes and their ancestors', text)
    text = out('n1', ['docs', 'aaaaaa'])
    check(text.lines[1].rstrip == "#{a}「CSV export」 · 归 m2（继承自 #{t001}） · 待确认 1" && !text.include?(b), 'docs NODE: its subtree', text)
    puts 'ok docs: ownership inheritance (repo > project, task > step), unfinished, --all, --ns, NODE'

    # 7. questions and question D.
    text = out('c-main', ['questions'])
    check(text.start_with?('待确认 · NS Main · 4 项') && text.include?('d1 [焦点] m2:k13 · c1 · 只要 CSV 吗？ · 选项 只要 CSV / CSV 和 Excel · 推荐 只要 CSV'), 'questions', text)
    check(text.include?('d3 c-main · 提议：新建 M「report」 · 报表单独一个 M'), 'proposal listed', text)
    text = out('m2', ['questions', '--mine'])
    check(text.include?('m2 及其 K 的 · 1 项') && text.include?('d1 '), 'm2 --mine includes its K', text)
    text = out('m1', ['questions', '--mine'])
    check(text.include?('· 1 项') && text.include?('d2 m1') && !text.include?('d1 '), 'm1 --mine', text)
    text = out('c-main', ['question', 'd1'])
    check(text.start_with?('d1 · NS Main · 待确认（焦点）') && text.include?('提问 m2:k13 · 变更 c1 ') &&
          text.include?("选项：1. 只要 CSV  2. CSV 和 Excel") && text.include?("说明：\n## 取舍"), 'question D in full', text)
    puts 'ok questions: NS list with focus, --mine (M with its K), question D'

    # 8. log: the journal tail by change and by agent (an M with its K).
    text = out('m2', ['log', 'c1', '-n', '50'])
    check(text.start_with?('日志 · c1') && text.include?('cmd m2:k13 change ✓') && text.include?('cmd m2 change ✓'), 'log c1', text)
    text = out('m2', ['log', '--agent', 'm2', '-n', '3'])
    check(text.start_with?('日志 · m2 · 最近 3 条') && text.lines.count { |l| l.match?(/\A\d\d-\d\d /) } == 3, 'log --agent -n 3', text)
    json = JSON.parse(out('m2', ['--json', 'log', '--agent', 'm2:k14']))
    check(json['rows'].all? { |r| r['agent'] == 'm2:k14' } && json['rows'].any?, 'log --json for one K', json)
    puts 'ok log: by change, by agent, -n'

    # 9. overview --markdown.
    text = out('c-main', ['overview', '--markdown'])
    check(text.start_with?('# NMK 概览 · shop') && text.include?('## NS Search（search）') &&
          text.include?('| m3「finder」 | 未运行（主对话停的） | 0 | 0 | 1 | ⚠ 停摆 |') && text.include?('## 文档（未完成）'), 'overview markdown', text)
    # Its figures (if any) are valid chart blocks.
    md = File.join(run_dir, 'overview.md')
    File.write(md, text)
    checked, status = Open3.capture2e({'HOME' => File.join(run_dir, 'home')}, @binary, 'chart-check', '--strict', md, '--render')
    check(status.success?, 'overview --markdown passes chart-check --strict --render', checked)
    puts 'ok overview --markdown (chart-check --strict --render)'

    # 10. Spin: m1 takes empty turns (no input, no new command) -> 疑似空转 on its row; a turn with
    # a new write command clears it.
    publish_trigger(peer('m1', '.storm'), '4')
    wait_for('the spin journal row of m1', 60) { events.any? { |e| e['ev'] == 'spin' && e['agent'] == 'm1' } }
    sleep 0.5
    text = out('c-main', ['status'])
    check(m_block(text, 'm1').match?(/^    ⚠ 疑似空转：连续几轮没有新输入也没有新动作（只标记，不停进程）$/), 'm1 marked 疑似空转', text)
    check(m_block(text, 'm1').include?('M m1「billing」在跑'), 'the spinning M keeps running', text)
    run('m1', ['inbox'])
    text = wait_for('spin mark cleared') do
      sleep 1
      status = out('c-main', ['status'])
      status unless m_block(status, 'm1').include?('疑似空转')
    end
    check(m_block(text, 'm1').include?('M m1「billing」'), 'spin cleared by a new command', text)
    puts 'ok spin: 疑似空转 after empty turns, cleared by a new write command'

    # 11. The read limit: 20 K reading in parallel pass; one K's 21st read in a minute is refused
    # with when to retry; another K and the M itself still read.
    batch = (20..39).map { |n| {argv: ['questions'], as: "k#{n}"} }
    3.times do
      rows = run('m1', batch)
      check(rows.all? { |r| r['status'].zero? }, '20 K reading in parallel', rows.reject { |r| r['status'].zero? })
    end
    rows = run('m1', Array.new(21) { {argv: ['questions'], as: 'k50'} })
    refused = rows.reject { |r| r['status'].zero? }
    check(refused.size == 1, 'the 21st read of k50 refused', rows.map { |r| r['status'] })
    check(refused.first['err'].match?(/读命令太频繁：m1:k50 在 60 秒内已读 20 次（每个调用者、每个 K 名各自计数），约 \d+ 秒后再读。别轮询/), 'refusal says when to retry and what to do', refused.first)
    check(run('m1', {argv: ['questions'], as: 'k51'})['status'].zero?, 'another K reads')
    check(run('m1', ['questions'])['status'].zero?, 'the M itself reads')
    row = run('m1', {argv: ['--json', 'questions'], as: 'k50'})
    error = JSON.parse(row['err'])
    check(error['error'] == 'read limit' && error['caller'] == 'm1:k50' && error['retry_after_secs'].positive?, 'refusal --json', row)
    puts 'ok read limit: per caller and K name, actionable refusal'

    # 12. Once m3 runs, its stall turns into 有在途变更没人做.
    open('m3')
    text = wait_for('m3 running') do
      sleep 1
      status = out('m2', ['status', '--ns', 'search'])
      status if status.include?('M m3「finder」在跑·空闲')
    end
    check(!text.include?('⚠ 停摆') && text.include?('⚠ 有在途变更没人做：c3'), 'running m3: no stall, idle with unclaimed c3', text)
    puts 'ok stall clears when the M runs'
  rescue
    puts(screen(@pane, '-S', '-40')) rescue nil
    raise
  ensure
    E2eCleanup.stop_tmux(@socket)
  end
end

# 13. A target branch behind its remote (a local bare repository): marked with the changes on it;
# gsdv moves no branch; the user's pull clears it; no remote and an unreachable one stay silent.
require File.expand_path('tests/e2e/fixtures/nmk_v2_tui.rb')
one = {ns: 'main', m: 'm1', node: 'workspace#p001', text: 'look', at: 1}
remote_ledger = {agents: {'m1' => {ns: 'main', role: 'm', label: 'dev'}}, serials: {change: 2, m: 1},
                 branches: {repos: {'' => 'main'}},
                 changes: {'c1' => one.merge(branch: 'nmk/main/c1'), 'c2' => one.merge(branch: 'nmk/main/c2', landed_at: 2)}}
NmkV2Tui.run('remote', remote_ledger, 'GSDV_NMK_FETCH_SECS' => '1') do |t|
  bare, mate = File.join(t.run_dir, 'remote.git'), File.join(t.run_dir, 'mate')
  git = lambda do |dir, *args|
    out, err, status = Open3.capture3({'HOME' => File.join(t.run_dir, 'home'), 'GIT_CONFIG_NOSYSTEM' => '1'}, 'git', '-C', dir, *args)
    raise "git #{args.join(' ')}: #{err}" unless status.success?
    out.strip
  end
  mark = '目标分支落后远端'
  t.start
  t.open('c-main')
  t.wait_for('m1 runs') { t.pids('m1').size == 1 }
  sleep 2
  t.check(!t.status.include?(mark), 'no remote: no mark')

  git.call(t.run_dir, 'init', '-q', '--bare', '-b', 'main', bare)
  git.call(t.workspace, 'remote', 'add', 'origin', bare)
  git.call(t.workspace, 'push', '-q', 'origin', 'main')
  sleep 2
  t.check(!t.status.include?(mark), 'level with the remote: no mark')

  git.call(t.run_dir, 'clone', '-q', bare, mate)
  %w[user.name user.email].each { |key| git.call(mate, 'config', key, 'mate@example.test') }
  2.times { |i| git.call(mate, 'commit', '-q', '--allow-empty', '-m', "mate #{i}") }
  git.call(mate, 'push', '-q', 'origin', 'main')
  local, ahead = git.call(t.workspace, 'rev-parse', 'main'), git.call(mate, 'rev-parse', 'main')
  text = t.wait_for('main marked behind') { (out = t.status).include?(mark) && out }
  t.check(text.include?('本地 main 落后 origin/main 2 个提交') && text.include?('（c1）') && !text.include?('c2'), 'the branch, how far and the open change', text)
  t.check(git.call(t.workspace, 'rev-parse', 'main') == local && git.call(bare, 'rev-parse', 'main') == ahead, 'no branch moved')
  git.call(t.workspace, 'pull', '-q', '--ff-only', 'origin', 'main')
  t.wait_for('the mark gone after the pull') { !t.status.include?(mark) }

  File.rename(bare, bare + '.away')
  sleep 3
  t.check(!t.status.include?(mark) && !t.screen.include?('git fetch'), 'an unreachable remote shows nothing', t.screen)
end
puts 'ok remote ahead: the open change on main is marked, no branch moves, the pull clears it; no or unreachable remote is silent'
puts 'PASS nmk_reads'
RUBY
