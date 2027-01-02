#!/bin/sh
# The TUI NMK view of docs/nmk-v2.md §7 through the real TUI, socket, loads and store writer,
# with the fake provider v2 (tests/e2e/fixtures/nmk_provider_v2.rb). Behaviour is asserted on the
# ledger, the journal and the fake agents' `.inputs`; the screen only proves that the view renders
# (docs/nmk-v2.md §10.14):
#   1. the NS as tabs on one line with their counts under the names, the shown NS's tabs N / M /
#      Documents / Machines and their rows;
#   2. a click on an NS tab shows its main dialogue in the center, Enter starts it;
#   3. the Documents tab's tree shows only unfinished nodes, folded until unfolded; a click on a
#      node shows its document in a panel, whose Edit opens the editor in the center;
#   4. with the document's editor focused, opening N `>_` and typing reaches the N's input, not
#      the hidden editor (§10.13);
#      a step and a project edited there are saved on the spec branch, only their text; a step changed underneath is not overwritten and leaving the
#      draft asks; a case added to a finished step makes it to do again (`todo`); a case ID
#      gsdv writes during an edit is no conflict and stays;
#   5. `halt` of an M shows the pause; 「Confirm resume」 lifts it (ledger, journal `resume`);
#   6. 「New NS」 of the menu creates an NS with its main dialogue;
#   7. an N's spec write is one 文档变更 row (ledger and list); a click on it shows the tracked
#      revision of its commit in the center (inserted text green), marks the row read, scrolls,
#      and F7 closes it (journal `center`);
#   8. the overview page (second run): opening it starts no process and leaves the ledger as it is;
#      tab counts; next steps in the order of their prerequisites; zoom brings back what landed
#      before the window, pan leaves and returns to now; a change whose test failed once, that
#      was asked about and landed, on the page while it happens: the click on 「For you」 is the
#      待确认 click, the strip tells its story, Enter opens its document; the story is still there
#      after a restart.
#   9. tab N with 60 tasks (third run) starts folded: carets, Left / Right and PageDown walk it, a
#      project's row opens the project's own N, a click on a task its N; the N of a step's task is
#      the only one; a short list has no carets; a single NS.
#  10. 12 NS (fourth run): two lines of tabs, the chosen NS always one of them, the rest counted
#      and reached with the wheel; Left / Right / Home / End choose an NS without starting anything,
#      Down enters its rows, Enter opens. The menu: on empty space, a list row, the overview and with
#      `m` the workspace's actions; on an agent's row and over its terminal, also when its program
#      asked for the mouse, the agent's first; pause and resume through it.
# Example: tests/e2e/third_party/tui_nmk.sh [path/to/gsdv]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')
require File.expand_path('tests/e2e/fixtures/sgr_cells.rb')

TASK = <<~MD
  # work

  任务说明。

  ## [x]aaaaa1 已完成步骤

  已完成的说明。

  ## [ ]bbbbb2 未完成步骤

  未完成的说明。
MD
DONE = <<~MD
  # finished

  全部做完的任务。

  ## [x]ccccc3 全部完成

  做完了。
MD
LEDGER = {ns: {search: {label: 'Search'}},
          agents: {'c-search' => {ns: 'search', role: 'main', label: 'Search'},
                   'n1' => {ns: 'main', role: 'n', label: 'ui'},
                   'm1' => {ns: 'main', role: 'm', label: 'alpha'}},
          # (With two NS a document is its M's; only what is active is to do.)
          doc_owner: {'workspace' => 'm1'}, doc_active: {'workspace' => true},
          branches: {repos: {'' => 'main'}}, serials: {n: 1, m: 1}}

NmkV2Tui.run('tui-nmk', LEDGER) do |t|
  t.add_files('gsdv-spec/ps/p002.app/root.md' => "# app\n\n项目说明。\n",
              'gsdv-spec/ps/p002.app/t001.task-work.md' => TASK,
              'gsdv-spec/ps/p002.app/t002.task-finished.md' => DONE)
  t.start
  t.baseline

  # 1. The NS tabs and the three tabs of the shown one.
  t.check(%w[main search].map { |ns| t.ns_counts(ns) } == ['?0 ↻0', '?0 ↻0'], 'counts under the names', t.screen)
  t.check(t.ns_at('main')[1] == t.ns_at('search')[1] && t.shown_ns == 'Main', 'one line of NS, Main shown', t.screen)
  t.find_text(/^ N +│/)
  t.find_text(/^ M +│/)
  t.find_text(/^ Documents +│/)
  t.check(!t.screen.match?(/Overview|Role settings|New NS$|Pause workspace/), 'the workspace actions are in the menu only', t.screen)
  t.tab('main', 'N')
  t.find_text(/n1 · ui +○ >_/)
  t.tab('main', 'M')
  t.find_text(/○ m1 · alpha  >_ Not running/)
  t.find_text('K 0 · Unread 0')
  puts 'ok NS tabs with counts, tabs N / M / Documents'

  # 2. A click on the NS shows its main dialogue, Enter starts it.
  before = t.pids('c-main').size
  t.open_ns('main')
  t.find_text('Enter starts it')
  t.check(t.pids('c-main').size == before, 'a click starts nothing')
  t.keys('Enter')
  t.wait_for('c-main started') { t.pids('c-main').size > before }
  t.check(t.events('start').any? { |row| row['agent'] == 'c-main' }, 'journal: c-main started', t.events('start'))
  t.find_text('Main dialogue (c-main)')
  t.check(t.pids('c-search').empty?, 'the other NS main dialogue stays down')
  puts 'ok a click on an NS opens its main dialogue'

  # 3. Documents: unfinished nodes only, folded until unfolded; a node opens its document.
  t.keys('F7')
  t.tab('main', 'Documents')
  t.find_text(/▸ workspace/)
  t.check(!t.screen.include?('未完成步骤'), 'the tree starts folded', t.screen)
  8.times do
    break if t.screen.include?('未完成步骤')
    x, y, = t.find_text(/▸ /)
    t.click(x, y)
    t.wait_for('a fold opened') { !t.screen.lines[y - 1].to_s.include?('▸') }
  end
  t.find_text('未完成步骤')
  text = t.screen
  t.check(!text.include?('已完成步骤') && !text.include?('全部完成'), 'finished nodes are not in the tree', text)
  t.click_text('未完成步骤')
  t.find_text('未完成的说明。')
  t.find_text(%r{Root / app / work / 未完成步骤 .*\[×\]})
  puts 'ok document tree: unfinished only, folded, a node opens its document'

  # 4. The document's editor focused, then N opens: typing reaches the N (§10.13).
  t.click_text('[Edit]', offset: 1)
  t.find_text(/未完成步骤 +\[F7 Back\]/)
  x, y, = t.find_text('未完成的说明。')
  t.click(x + 1, y)
  t.open('n1')
  t.keys('hello n1', 'Enter')
  t.wait_for('n1 got the typed line') { t.rows('n1', '.inputs').any? { |row| row['via'] == 'terminal' && row['text'] == 'hello n1' } }
  t.keys('F7')
  t.tab('main', 'Documents')
  t.click_text('未完成步骤')
  t.find_text('未完成的说明。')
  t.check(!t.screen.include?('hello n1'), 'the hidden editor got no keys', t.screen)
  t.check(t.on_main('gsdv-spec/ps/p002.app/t001.task-work.md') == TASK, 'the document is unchanged')
  puts 'ok typing after opening an N reaches the N, not the hidden editor'

  # 4b. The same editor saves a step and a project on the spec branch, and only their text.
  file = 'gsdv-spec/ps/p002.app/t001.task-work.md'
  # From the document's panel, or in the center once it is there.
  edit = lambda do |after, typed|
    t.click_text(t.screen.include?('[Edit] [Agent]') ? '[Edit] [Agent]' : '[Edit]', offset: 1)
    t.find_text('[Exit Markdown]')
    # The preview shows the same text on another line until the editor is painted.
    x, y, = t.wait_for('the editor in place') do
      at = t.find_text(after)
      sleep 0.3
      at if t.find_text(after) == at
    end
    t.click(x + 1, y)
    t.keys('End')
    next if typed.empty?
    t.keys(typed)
    t.find_text(typed)
  end
  edit.call('未完成的说明。', 'more')
  t.click_text('[Save]', offset: 1)
  t.wait_for('the step on main') { t.on_main(file) == TASK.sub('未完成的说明。', '未完成的说明。more') }
  t.wait_for('the draft clean') { !t.screen.include?('*') }
  t.keys('F7')
  t.click_text('▾ app', offset: 2)
  t.find_text('项目说明。')
  edit.call('项目说明。', 'extra')
  t.click_text('[Save]', offset: 1)
  t.wait_for('the project on main') { t.on_main('gsdv-spec/ps/p002.app/root.md') == "# app\n\n项目说明。extra\n" }
  t.wait_for('the project draft clean') { !t.screen.include?('*') }
  puts 'ok a step and a project are saved from the document editor'

  # 4c. Changed underneath: refused, the draft stays; leaving it asks, Discard shows the new text.
  t.keys('F7')
  t.click_text('未完成步骤')
  t.find_text('未完成的说明。more')
  edit.call('未完成的说明。more', 'draft')
  t.add_files(file => t.on_main(file).sub('未完成的说明。more', '别人改过的说明。'))
  theirs = t.on_main(file)
  t.click_text('[Save]', offset: 1)
  t.find_text('The document changed since editing began')
  t.find_text('未完成的说明。moredraft')
  t.check(t.on_main(file) == theirs, 'the new version is not overwritten')
  t.keys('F7')
  t.find_text('Discard')
  t.keys('d')
  t.find_text('Click an NS to open its main dialogue')
  t.click_text('未完成步骤')
  t.find_text('别人改过的说明。')

  # 4d. A case added to a finished step: it gets its ID, the step is unticked and to do again.
  edit.call('别人改过的说明。', '')
  t.add_files(file => t.on_main(file).sub('## [ ]bbbbb2', '## [x]bbbbb2'))
  t.click_text('[Preview]', offset: 1)
  # Asked every 2 s: an agent may read only 20 times a minute, and a refused read lists nothing.
  todo = lambda do
    sleep 2
    row = t.run('c-main', ['todo'])
    t.check(row['status'].zero?, 'todo answers', row)
    row['out']
  end
  t.wait_for('the finished step off the list') { !todo.call.include?('bbbbb2') }
  edit.call('别人改过的说明。', '')
  t.keys('Enter', 'Enter', '### 需要验证如下', 'Enter', '#### 空文件 case', 'Enter', '报错并退出。')
  t.click_text('[Save]', offset: 1)
  t.wait_for('the case on main, unticked') do
    t.on_main(file).match?(/## \[ \]bbbbb2 .*#### 空文件 case \{#[0-9a-z]{4}\}/m)
  end
  t.wait_for('the draft clean') { !t.screen.include?('*') }
  t.check(!t.screen.include?('The document changed'), 'the case ID is not a conflict', t.screen)
  t.wait_for('the step to do again') { todo.call.include?('bbbbb2') }
  puts 'ok a case added to a finished step makes it to do again'

  # 4e. gsdv writes the ID of a hand-written case while its step is edited: no conflict, the save
  # keeps the ID.
  handmade = t.on_main(file).sub(/ \{#[0-9a-z]{4}\}/, '').sub('空文件 case', '手写 case')
  t.add_files(file => handmade)
  t.click_text('[Preview]', offset: 1)
  t.find_text('手写 case')
  edit.call('报错并退出。', 'mine')
  # The step added with it shows that the new version is loaded.
  t.add_files(file => "#{handmade.sub('手写 case', '手写 case {#zz09}').rstrip}\n\n## [ ]ccccc9 后来的步骤\n\n以后。\n")
  t.find_text('后来的步骤')
  t.check(t.screen.include?('报错并退出。mine') && !t.screen.include?('The document changed'), 'a case ID shows as a conflict', t.screen)
  t.click_text('[Save]', offset: 1)
  t.wait_for('the edit on main, the ID kept') { t.on_main(file).include?("#### 手写 case {#zz09}\n报错并退出。mine\n") }
  t.wait_for('the draft clean') { !t.screen.include?('*') }
  t.check(!t.screen.include?('The document changed'), 'the save was refused', t.screen)
  puts 'ok a case ID gsdv writes during an edit is no conflict and stays'
  t.add_files(file => TASK)
  t.keys('F7')
  t.click_text('未完成步骤')
  t.find_text('未完成的说明。')
  t.click_text('[×]', offset: 1)
  puts 'ok a step changed underneath keeps the draft and the new version'

  # 5. halt shows the pause; Confirm resume lifts it.
  # The document changes above already started its M; otherwise it is opened here.
  t.open('m1') unless t.pids('m1').last && t.alive?(t.pids('m1').last)
  # It stops every M, the one that called it too, so no reply is waited for.
  pid = t.pids('m1').last
  t.trigger('m1', '.run', ['halt', '磁盘满'].to_json)
  t.saved('the pause') { |l| l['environment_pause'] }
  t.wait_for('m1 itself is stopped') { !t.alive?(pid) }
  t.find_text('NMK paused by m1: 磁盘满')
  t.click_text('[Confirm resume]', offset: 1)
  t.saved('no pause') { |l| l['environment_pause'].nil? }
  t.wait_for('journal resume') { t.events('resume').any? { |r| r['reported_by'] == 'm1' && r['reason'] == '磁盘满' } }
  t.wait_for('the banner goes') { !t.screen.include?('NMK paused by') }
  puts 'ok halt, then Confirm resume lifts the pause'

  # 6. New NS creates an NS with its main dialogue.
  t.keys('F7')
  t.nmk_menu('New NS')
  t.find_text('NS ID (a-z')
  t.keys('billing', 'Enter')
  t.saved('NS billing') { |l| l.dig('ns', 'billing') && l.dig('agents', 'c-billing', 'role') == 'main' }
  t.check(t.ns_counts('billing') == '?0 ↻0', 'the tab of billing', t.screen)
  t.check(%w[main billing search].map { |ns| t.ns_at(ns)[1] }.uniq.size == 1, '3 NS on one line', t.screen)
  puts 'ok New NS creates an NS and its main dialogue'

  # 7. The document change feed: an N's spec write is one row (who, what, --why, growth) in the
  # ledger and in the lower list's 「Document changes」.
  files = File.join(t.run_dir, 'files')
  FileUtils.mkdir_p(files)
  File.write(File.join(files, 'old.md'), '未完成的说明。')
  File.write(File.join(files, 'new.md'), '未完成的说明，补上导出格式。')
  t.open('n1') unless t.pids('n1').last && t.alive?(t.pids('n1').last)
  row = t.run('n1', ['spec', 'edit', 'bbbbb2', '--old-file', File.join(files, 'old.md'),
                     '--new-file', File.join(files, 'new.md'), '--why', '补导出格式'])
  t.check(row['status'].zero?, 'n1 spec edit', row)
  ledger = t.saved('a feed row') { |l| (l['doc_changes'] || []).any? { |c| c['why'] == '补导出格式' } }
  feed = ledger['doc_changes'].find { |c| c['why'] == '补导出格式' }
  t.check(feed['n'] == 'n1' && feed['commit'].to_s.size >= 7 && feed['growth'].is_a?(Hash) && !feed['read'],
          'feed row: n1, the commit, growth, unread', feed)
  t.keys('F7')
  _, list_y, = t.find_text('Document changes')
  _, row_y, = t.find_text(/n1 .*: 补导出格式/)
  t.check(row_y > list_y, 'the row sits under Document changes', t.screen)
  puts 'ok document change feed: the spec write is a row in the ledger and the list'

  # 8. A click on the row opens its commit's revision in the center.
  t.find_text('Document changes · Unread 1')
  t.click_text(/n1 .*: 补导出格式/)
  t.find_text(/Document changes · 未完成步骤 +\[F7 Back\]/)
  t.find_text(/you typed \d+ chars → \+7 chars/)
  t.find_text('未完成的说明，补上导出格式。')
  t.saved('the row read') { |l| l['doc_changes'].find { |c| c['id'] == feed['id'] }['read'] }
  t.check(t.events('center').last['revision'] == feed['id'], 'journal: the revision is in the center', t.events('center').last)
  raw = t.screen_inks
  line = raw.lines.find { |l| SgrCells.cells(l).map(&:char).join.include?('未完成的说明，补上导出格式。') }
  inks = SgrCells.word_inks(line, '，补上导出格式')
  kept = SgrCells.word_inks(line, '未完成的说明')
  t.check(inks[:word].uniq.size == 1 && inks[:word][0] != kept[:word][0], 'the inserted text has its own ink', [inks, kept])
  t.find_text(/Document changes$|Document changes +│/)
  puts 'ok a click opens the tracked revision and marks the row read'

  # 9. The keyboard cannot write into it; F7 closes it.
  t.keys('Tab', 'x', 'End', 'Home')
  t.find_text('未完成的说明，补上导出格式。')
  t.keys('F7')
  t.wait_for('the center empty') { t.events('center').last['revision'].nil? }
  t.find_text('Click an NS to open its main dialogue')
  puts 'ok the revision is read-only and F7 closes it'
end

# 10. The overview page. c9 landed 29 h ago, m2 of Search is stopped with c8 open.
STEPS = <<~MD
  # work

  任务说明。

  ## [ ]sa0001 Alpha
  Alpha 的说明。

  ### 需要验证如下
  #### 重名 case {#c001}
  可用。

  ## [ ]sb0002 Beta
  Beta 的说明。

  ### 需要验证如下
  #### Beta case {#c002}
  可用。

  ## [ ]sc0003 Gamma
  Gamma 的说明。

  ### 需要验证如下
  #### Gamma case {#c003}
  可用。

  ## [ ]sd0004 Delta
  Delta 的说明。

  ### 需要验证如下
  #### Delta case {#c004}
  可用。

  ## [x]se0005 Epsilon
  Epsilon 的说明。

  ## [ ]sf0006 Zeta
  Zeta 的说明。

  ## References
  [1] workspace#sb0002
  [2] workspace#sc0003（前置：[1]）
  [3] workspace#sd0004（前置：[2]）
MD
HOUR = 3_600_000
now = (Time.now.to_f * 1000).to_i
step = ->(id) { "workspace#p002/t001/#{id}" }
PAST = {ns: {search: {label: 'Search'}},
        agents: {'c-search' => {ns: 'search', role: 'main', label: 'Search'},
                 'm1' => {ns: 'main', role: 'm', label: 'alpha'},
                 'm2' => {ns: 'search', role: 'm', label: 'beta', stopped_by_main: true}},
        doc_owner: {'workspace#p002/t001' => 'm1', step.('sf0006') => 'm2'},
        changes: {c8: {ns: 'search', m: 'm2', node: step.('sf0006'), text: 'Zeta', at: now - HOUR, branch: 'nmk/search/c8'},
                  c9: {ns: 'main', m: 'm1', node: step.('se0005'), text: 'Epsilon', at: now - 30 * HOUR,
                       branch: 'nmk/main/c9', landed_at: now - 29 * HOUR}},
        branches: {repos: {'' => 'main'}}, serials: {m: 2, change: 9}}
NmkV2Tui.run('tui-overview', PAST) do |t|
  t.add_files('gsdv-spec/ps/p002.app/root.md' => "# app\n\n项目说明。\n",
              'gsdv-spec/ps/p002.app/t001.task-work.md' => STEPS)
  rows = [{of: 'c9', phase: 'dev', at: now - 30 * HOUR}, {of: 'c9', phase: 'land', at: now - 29 * HOUR - 60_000},
          {of: 'c9', phase: nil, at: now - 29 * HOUR}]
  File.write(t.events_path, rows.map { |row| "#{{ev: 'phase', **row}.to_json}\n" }.join)
  t.start
  t.baseline
  open_page = lambda do
    t.nmk_menu('Overview')
    t.find_text('[-] 2h [+]')
    t.find_text(/│ Overview   Main /)
  end
  # The line of the row titled `title` right of the lists. Example: line.('Beta') -> "Beta  │ …".
  line = ->(title) { t.screen.lines.map { |text| text.chomp[66..] || '' }.find { |text| text.start_with?(" #{title}", "│ #{title}") } }
  sleep 1
  before = t.ledger
  open_page.call
  t.check(%w[c-main c-search m1 m2].all? { |id| t.pids(id).empty? }, 'the page started a process')
  t.find_text(/ Main +Search ●1 +\S*1\/5 +\[F7 Back\]/)
  t.find_text('m1 is idle')
  beta, gamma, delta = ['m1 is idle', 'Waits for Beta', 'Waits for Gamma'].map { |text| t.find_text(text) }
  t.check(beta[0] < gamma[0] && gamma[0] < delta[0] && beta[1] < gamma[1] && gamma[1] < delta[1],
          'next steps: free first, then what waits for them', t.screen)
  sleep 1
  t.check(t.ledger == before, 'the page wrote to the ledger')
  t.check(t.events('center').last == t.events('center').last.merge('overview' => true), 'journal: the page is in the center')
  puts 'ok overview opens without a process; tab counts; next steps in order'

  # Zoom out to a week and back; pan back and 「now」.
  t.find_text('1 finished earlier')
  t.check(!t.screen.include?('c9 Epsilon'), 'c9 landed before the window', t.screen)
  t.keys('-', '-', '-')
  t.find_text('[-] 7d [+]')
  t.find_text('c9 Epsilon')
  t.keys('+', '+', '+')
  t.find_text('[-] 2h [+]')
  t.check(!t.screen.include?('[0 now]'), 'the page follows now', t.screen)
  t.keys('-', '-', 'Left')
  t.find_text('[0 now]')
  t.keys('0', '+', '+')
  t.wait_for('back at now') { !t.screen.include?('[0 now]') && t.screen.include?('[-] 2h [+]') }
  t.keys(']')
  t.find_text('Stuck: start m2 (stopped)')
  t.keys('[')
  t.find_text('Waits for Beta')
  puts 'ok zoom, pan, tabs'

  # Alpha: failed once, asked about, landed. m1 and its K k1 work; the page stays open between.
  t.open('m1')
  k1 = lambda do |*argv|
    row = t.run('m1', {argv: argv, as: 'k1'})
    t.check(row['status'].zero?, "k1 #{argv.join(' ')}", row)
    row
  end
  t.check(t.run('m1', ['start', step.('sa0001')])['status'].zero?, 'm1 start')
  t.check(t.run('m1', ['declare', 'k1', 'c10'])['status'].zero?, 'm1 declare')
  tree = t.saved('the worktree of c10') { |l| l.dig('worktrees', 'c10') } && File.join(File.dirname(t.ledger_path), 'worktrees', 'c10')
  FileUtils.mkdir_p(File.join(tree, 'src'))
  File.write(File.join(tree, 'src', 'alpha.txt'), "alpha\n")
  t.check(system(t.git_env, 'git', '-C', tree, 'add', '-A') && system(t.git_env, 'git', '-C', tree, 'commit', '-qm', 'alpha'), 'k1 commit')
  t.keys('F7')
  open_page.call
  t.check(!line.('c10 Alpha').to_s.empty?, 'c10 has a row', t.screen)
  t.check(!t.screen.include?('m1 is idle'), 'm1 has work in hand', t.screen)
  phases = -> { t.events('phase').select { |row| row['of'] == 'c10' }.map { |row| row['phase'] } }
  k1.call('result', 'done', '--case', 'c001', '--run', 'false')
  t.wait_for('back in development') { t.events('phase').last.then { |row| row['of'] == 'c10' && row['phase'] == 'dev' && row['why'] == {'case' => '重名'} } }
  k1.call('ask', '覆盖还是改名？', '--option', '覆盖', '--option', '改名')
  asked = t.find_text('For you: 覆盖还是改名？')
  t.check(line.('c10 Alpha').include?('For you: 覆盖还是改名？'), 'the question stands on its row', t.screen)
  t.check(asked[1] < t.find_text('Waits for Beta')[1], 'what waits for the user comes first', t.screen)
  t.find_text(/ Main ●1 +Search ●1/)
  puts 'ok the open page follows: develop, failed, asked'

  # The click on it is the 待确认 click: the N of its document talks it over.
  t.click(asked[0] + 2, asked[1])
  t.find_text('task · work (n1)')
  t.wait_for('journal: d1 sent') { t.events('pending').last&.values_at('questions', 'agent') == [['d1'], 'n1'] }
  t.check(t.run('n1', ['answer', 'd1', '改名'])['status'].zero?, 'n1 answers d1')
  t.keys('F7')
  open_page.call
  t.wait_for('no question on the page') { !t.screen.include?('For you:') }
  k1.call('result', 'done', '--case', 'c001', '--run', 'test -f src/alpha.txt')
  t.saved('c10 delivered to m1') { |l| l.dig('changes', 'c10', 'reviews').to_a.last.to_h['status'] == 'pending' }
  t.check(t.run('m1', ['accept', 'c10', '1'])['status'].zero?, 'm1 accepts c10')
  t.saved('c10 landed') { |l| l.dig('changes', 'c10', 'landed_at') }
  t.find_text('2/5')
  seen = phases.call
  t.check(seen.each_cons(5).include?([*%w[dev verify dev you dev]]) && seen.last.nil? && seen.include?('land'), 'phases of c10', seen)
  # Its story in the strip, on the tab last chosen.
  told = lambda do
    t.click(*t.find_text('c10 Alpha')[0, 2])
    t.find_text(/c10 Alpha · m1 · \d+/)
    t.wait_for('the story') do
      t.screen.lines.map { |text| text.chomp.sub(/\A.*│ */, '') }.join(' ').squeeze(' ')
       .match?(/Develop \d+s → Verify \d+s failed: case "重名" → Develop \d+s → For you \d+s → Develop \d+s → Verify \d+s → Land \d+s/)
    end
  end
  told.call
  t.keys('Enter')
  t.find_text('Alpha 的说明。')
  t.keys('F7')
  puts 'ok the click on For you, the story of a change that failed, was asked about and landed'

  # Quit: the journal's last row says so; the next run goes on from it.
  t.keys('C-q')
  t.wait_for('the close row') { t.events.last['ev'] == 'close' }
  t.restart
  open_page.call
  told.call
  t.check(t.events('open').size == 2, 'one open row per run', t.events('open'))
  puts 'ok the history is there after a restart'
end

# 11. Tab N with many documents: 60 tasks in two projects, Chinese titles.
MANY = {agents: {'n1' => {ns: 'main', role: 'n', label: 'ui'}, 'm1' => {ns: 'main', role: 'm', label: 'alpha'}},
        doc_owner: {'workspace' => 'm1'}, branches: {repos: {'' => 'main'}}, serials: {n: 1, m: 1}}
NmkV2Tui.run('tui-many', MANY) do |t|
  files = {'gsdv-spec/ps/p002.导出/root.md' => "# 导出\n\n导出相关。\n", 'gsdv-spec/ps/p003.导入/root.md' => "# 导入\n\n导入相关。\n"}
  60.times do |at|
    project = at < 40 ? 'p002.导出' : 'p003.导入'
    files["gsdv-spec/ps/#{project}/t#{format('%03d', at)}.task-任务#{at}.md"] = "# 任务#{at}\n\n说明。\n\n## [ ]#{format('s%05d', at)} 第一步\n\n做。\n"
  end
  t.add_files(files)
  t.start
  t.baseline
  upper = -> { t.screen.split('Pending (').first }
  t.keys('F7')
  t.tab('main', 'N')
  t.find_text(/▾ workspace .*>_/)
  # 导入 stands first and fills the list, 导出 is below its end.
  t.find_text(/▸ 任务40 +1 .*>_/)
  t.check(!upper.().include?('第一步'), 'tasks start closed', t.screen)
  # The caret folds a row, the row itself opens its document.
  t.click_text(/▾ 导入 /)
  t.click_text(/▾ 导出 /)
  t.find_text(/▸ 导出 +40 .*>_/)
  t.find_text(/n1 · ui +○ >_/)
  t.check(t.ledger['agents'].size == 3, 'a caret creates nothing', t.ledger['agents'].keys)
  t.open_doc_n('main', '导出')
  ledger = t.saved('the project\'s N') { |l| l['agents'].values.any? { |a| a['node'] == 'workspace#p002' } }
  t.check(ledger['agents']['n2'].values_at('label', 'node') == ['导出', 'workspace#p002'], 'the N of the project itself', ledger['agents']['n2'])
  t.find_text('project · 导出 (n2)')
  t.wait_for('its role prompt') { File.size?(t.peer('n2', '.json')) && t.role('n2')[1].include?('你是这份 project 文档的 N：workspace#p002「导出」') }
  # The keyboard: Right enters the rows (two filters, workspace, shop, 导入) and unfolds the one under the cursor,
  # also one with an N; Left folds, then goes back to the tabs; PageDown goes through the tasks.
  t.keys('F7')
  t.tab('main', 'N')
  t.keys('Right', *['Down'] * 4, 'Right')
  t.find_text(/ 任务40 .*>_/)
  t.keys('Left', 'Left', 'Down')
  t.wait_for('tab M by keys') { t.highlighted.any?(/\A›M +\z/) && t.screen.include?('m1 · alpha') }
  t.keys('Up', 'Up', 'Left', 'Right')
  t.wait_for('the only NS under the cursor') { t.highlighted.first.start_with?('›○ Main') && t.shown_ns == 'Main' }
  t.keys(*['Down'] * 5)
  t.wait_for('folded again') { !upper.().include?('任务40') }
  t.keys('Down', 'Right')
  t.find_text(/ 任务0 .*>_/)
  t.keys('PageDown', 'PageDown', 'Up') # n1 is the last row
  t.wait_for('scrolled') { !upper.().match?(/ 任务0 /) }
  t.keys('o')
  ledger = t.saved('a task\'s N') { |l| l['agents'].key?('n3') }
  t.check(ledger['agents']['n3']['node'].start_with?('workspace#p002/t0'), 'o opens the N of the row', ledger['agents']['n3'])
  t.find_text(/task · 任务\d+ \(n3\)/)
  puts 'ok tab N with 60 tasks: folded, carets and keys, a project and a task each open their own N'
end

# 12. Twelve NS, and the menu.
NAMES = {'a1' => '导出与归档', 'a2' => '搜索', 'a3' => 'billing-reports', 'b1' => '权限与登录改造', 'b2' => 'mobile',
         'b3' => '同步备份', 'c1' => 'notifications', 'c2' => '数据迁移', 'c3' => 'admin', 'd1' => '多语言支持', 'd2' => 'release'}
TWELVE = {ns: NAMES.transform_values { |label| {label: label} },
          agents: NAMES.to_h { |id, label| ["c-#{id}", {ns: id, role: 'main', label: label}] }
                       .merge('n1' => {ns: 'main', role: 'n', label: 'ui'}, 'n2' => {ns: 'd2', role: 'n', label: 'notes'},
                              'm1' => {ns: 'b1', role: 'm', label: 'auth', stopped_by_main: true}),
          changes: {c1: {ns: 'b1', m: 'm1', node: 'workspace#p001', text: 'look', at: 1, branch: 'nmk/b1/c1'}},
          questions: {d1: {ns: 'b1', asker: {role: 'm', id: 'm1'}, kind: {kind: 'ask'}, text: '先做哪个？', at: 1, state: {state: 'pending'}}},
          branches: {repos: {'' => 'main'}}, serials: {n: 2, m: 1, change: 1, question: 1}}
NmkV2Tui.run('tui-ns', TWELVE) do |t|
  t.start
  t.baseline
  labels = ['Main', *NAMES.values]
  # The NS whose tabs are on screen, and how many the arrows say are not.
  shown = -> { (upper = t.screen.split('───').first) && labels.select { |label| upper.match?(/[◐●○] #{label} /) } }
  hidden = -> { t.screen.split('───').first.scan(/[▴▾](\d+)/).flatten.sum(&:to_i) }
  whole = -> { shown.call.size + hidden.call == 12 }
  t.check(shown.call.include?('Main') && hidden.call.positive? && whole.call, '12 NS: two lines, the rest counted', t.screen)
  x, y = t.ns_at('main')
  seen = shown.call
  8.times do
    t.wheel(x, y)
    sleep 0.2
    seen |= shown.call
    t.check(shown.call.include?('Main') && whole.call, 'the chosen NS stays in sight', t.screen)
  end
  t.check(seen.sort == labels.sort, 'the wheel reaches every NS', seen)
  8.times { t.wheel(x, y, up: true) }
  t.wait_for('back at the top') { !t.screen.include?('▴') }
  t.click_text(/▾\d/)
  t.wait_for('the arrow scrolls too') { t.screen.include?('▴') }
  # Keys: choosing an NS starts nothing.
  t.keys('Right', 'Right')
  t.wait_for('two NS on') { t.shown_ns == '搜索' }
  t.keys('End')
  t.wait_for('the last NS') { t.shown_ns == 'release' && whole.call }
  t.find_text('n2 · notes')
  t.keys('Left', 'Home', 'Right', 'Right', 'Right', 'Right')
  t.wait_for('NS b1') { t.shown_ns == '权限与登录改造' }
  t.check(t.ns_counts('b1') == '?1 ↻1 !', 'its counts and its mark', t.screen)
  t.check(t.events('start').empty?, 'choosing an NS starts nothing', t.events('start'))
  # Down enters its rows, Up returns, Enter goes to its main dialogue, Enter there starts it.
  t.keys('Down')
  t.wait_for('the first row under the cursor') { t.highlighted.none?(/›/) && t.highlighted.size > 3 }
  t.keys('Up', 'Enter')
  sleep 0.3
  t.check(t.pids('c-b1').empty?, 'the first Enter starts nothing')
  t.keys('Enter')
  t.wait_for('c-b1 started') { t.pids('c-b1').size == 1 }
  t.find_text('Main dialogue (c-b1)')
  puts 'ok 12 NS: two lines, the chosen one in sight, wheel, arrows, keys, counts'

  # The quick actions panel every page has, with the view's entries first; Escape closes it.
  own = ['Overview', 'Role settings', 'New NS', 'Pause workspace', 'Back']
  known = own + ['Confirm resume', 'Restart', 'Start', 'New session…', 'Stop']
  menu = lambda do |place, want, &open|
    open.call
    t.find_text('Quick actions')
    panel = t.screen.lines.filter_map { |line| line[/│( .* )│/, 1] }.join("\n")
    # The entries' names stand in a grid, far apart.
    got = known & panel.split(/\s{2,}|\n/)
    t.check(got.sort == want.sort, "the menu #{place}", [got, t.screen])
    t.keys('Escape')
    t.wait_for('the menu closed') { !t.screen.include?('Quick actions') }
  end
  agent = ['Restart', 'New session…', 'Stop']
  menu.call('over an open terminal', agent + own) { t.right_click(110, 20) }
  t.trigger('c-b1', '.print', "\e[?1000h\e[?1006hmouse is mine")
  t.find_text('mouse is mine')
  menu.call('over a terminal whose program has the mouse', agent + own) { t.right_click(110, 20) }
  menu.call('of the title button', agent + own) { t.click_text('[Actions]', offset: 1) }
  menu.call('on an NS with its main dialogue running', agent + own) { t.right_click(*t.ns_at('b1')) }
  t.keys('F7')
  menu.call('on empty center', own) { t.right_click(110, 20) }
  menu.call('on a pending row', own) { t.right_click(*t.find_text(/d1 in talk m1/)[0, 2]) }
  t.keys('Home', 'Enter')
  t.find_text('Main dialogue (c-main)')
  t.keys('F7')
  t.tab('main', 'N')
  menu.call("on n1's row", ['Start', 'New session…'] + own) { t.right_click(*t.find_text(/n1 · ui/)[0, 2]) }
  sleep 0.3
  menu.call('with m on the tab column', own) { t.keys('m') }
  menu.call('with m on an NS whose main dialogue is down', ['Start', 'New session…'] + own) { t.keys('Up', 'm') }
  t.nmk_menu('Overview')
  t.find_text(/│ Overview   Main /)
  menu.call('on the overview', own) { t.right_click(110, 20) }
  t.keys('F7')
  t.find_text('Click an NS to open its main dialogue')
  puts 'ok the menu: the same everywhere, the agent first on its row and terminal'

  # Pause and resume through it.
  t.nmk_menu('Pause workspace')
  t.find_text('Pause this workspace?')
  t.keys('Enter')
  t.saved('paused by the user') { |l| l.dig('environment_pause', 'reported_by') == 'user' }
  t.find_text('[Confirm resume]')
  menu.call('while paused', own.map { |entry| entry == 'Pause workspace' ? 'Confirm resume' : entry }) { t.right_click(110, 20) }
  t.right_click(110, 20)
  t.click_text(/(?<!\[)Confirm resume/, offset: 1)
  t.saved('resumed') { |l| l['environment_pause'].nil? }
  t.wait_for('the banner goes') { !t.screen.include?('Confirm resume') }
  puts 'ok pause and resume through the menu'
  puts 'PASS tui_nmk'
end
RUBY
