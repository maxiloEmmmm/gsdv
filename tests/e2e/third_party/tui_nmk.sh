#!/bin/sh
# The TUI NMK view of docs/nmk-v2.md §7 through the real TUI, socket, loads and store writer,
# with the fake provider v2 (tests/e2e/fixtures/nmk_provider_v2.rb). Behaviour is asserted on the
# ledger, the journal and the fake agents' `.inputs`; the screen only proves that the view renders
# (docs/nmk-v2.md §10.14):
#   1. the NS list (Main, Search) with each NS's tabs N / M / Overview and their rows;
#   2. a click on an NS row starts its main dialogue and shows it in the center;
#   3. Overview's document tree shows only unfinished nodes, folded until unfolded; a click on a
#      node shows its document in the center;
#   4. with the document's editor focused, opening N `>_` and typing reaches the N's input, not
#      the hidden editor (§10.13);
#      a step and a project edited there are saved on the spec branch, only their text; a step changed underneath is not overwritten and leaving the
#      draft asks; a case added to a finished step makes it to do again (`todo`); a case ID
#      gsdv writes during an edit is no conflict and stays;
#   5. `halt` of an M shows the pause; 「Confirm resume」 lifts it (ledger, journal `resume`);
#   6. 「+ NS」 creates an NS with its main dialogue;
#   7. an N's spec write is one 文档变更 row (ledger and list); a click on it shows the tracked
#      revision of its commit in the center (inserted text green), marks the row read, scrolls,
#      and F7 closes it (journal `center`).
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
          branches: {repos: {'' => 'main'}}, serials: {n: 1, m: 1}}

NmkV2Tui.run('tui-nmk', LEDGER) do |t|
  t.add_files('gsdv-spec/ps/p002.app/root.md' => "# app\n\n项目说明。\n",
              'gsdv-spec/ps/p002.app/t001.task-work.md' => TASK,
              'gsdv-spec/ps/p002.app/t002.task-finished.md' => DONE)
  t.start
  t.baseline

  # 1. The NS list and the three tabs.
  t.find_text(/[◐●○] Main +\?0 ↻0/)
  t.find_text(/[◐●○] Search +\?0 ↻0/)
  t.find_text('│ N ')
  t.find_text('│ M ')
  t.find_text('│ Overview')
  t.tab('main', 'N')
  t.find_text(/○ n1 · ui  >_ Parked/)
  t.tab('main', 'M')
  t.find_text(/○ m1 · alpha  >_ Not running/)
  t.find_text('K 0 · Unread 0')
  puts 'ok NS list with tabs N / M / Overview'

  # 2. A click on the NS row starts its main dialogue and shows it.
  before = t.pids('c-main').size
  t.open_ns('main')
  t.wait_for('c-main started') { t.pids('c-main').size > before }
  t.check(t.events('start').any? { |row| row['agent'] == 'c-main' }, 'journal: c-main started', t.events('start'))
  t.find_text('Main · Main dialogue (c-main)')
  t.check(t.pids('c-search').empty?, 'the other NS main dialogue stays down')
  puts 'ok NS row opens its main dialogue'

  # 3. Overview: unfinished nodes only, folded until unfolded; a node opens its document.
  t.keys('F7')
  t.tab('main', 'Overview')
  t.find_text('Documents')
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
  t.find_text(/未完成步骤 +\[F7 Back\]/)
  puts 'ok Overview tree: unfinished only, folded, a node opens its document'

  # 4. The document's editor focused, then N opens: typing reaches the N (§10.13).
  t.click_text('[Edit]', offset: 1)
  x, y, = t.find_text('未完成的说明。')
  t.click(x + 1, y)
  t.open('n1')
  t.keys('hello n1', 'Enter')
  t.wait_for('n1 got the typed line') { t.rows('n1', '.inputs').any? { |row| row['via'] == 'terminal' && row['text'] == 'hello n1' } }
  t.keys('F7')
  t.tab('main', 'Overview')
  t.click_text('未完成步骤')
  t.find_text('未完成的说明。')
  t.check(!t.screen.include?('hello n1'), 'the hidden editor got no keys', t.screen)
  t.check(t.on_main('gsdv-spec/ps/p002.app/t001.task-work.md') == TASK, 'the document is unchanged')
  puts 'ok typing after opening an N reaches the N, not the hidden editor'

  # 4b. The same editor saves a step and a project on the spec branch, and only their text.
  file = 'gsdv-spec/ps/p002.app/t001.task-work.md'
  edit = lambda do |after, typed|
    t.click_text('[Edit]', offset: 1)
    x, y, = t.find_text(after)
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
  t.click_text('[Preview]', offset: 1)
  t.click_text('▾ app', offset: 2)
  t.find_text('项目说明。')
  edit.call('项目说明。', 'extra')
  t.click_text('[Save]', offset: 1)
  t.wait_for('the project on main') { t.on_main('gsdv-spec/ps/p002.app/root.md') == "# app\n\n项目说明。extra\n" }
  t.wait_for('the project draft clean') { !t.screen.include?('*') }
  puts 'ok a step and a project are saved from the document editor'

  # 4c. Changed underneath: refused, the draft stays; leaving it asks, Discard shows the new text.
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
  t.add_files(file => t.on_main(file).sub('## [ ]bbbbb2', '## [x]bbbbb2'))
  t.click_text('[Preview]', offset: 1)
  todo = -> { t.run('c-main', ['todo'])['out'] }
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
  t.click_text('[Preview]', offset: 1)
  puts 'ok a step changed underneath keeps the draft and the new version'

  # 5. halt shows the pause; Confirm resume lifts it.
  t.open('m1')
  row = t.run('m1', ['halt', '磁盘满'])
  t.check(row['status'].zero?, 'm1 halt', row)
  t.saved('the pause') { |l| l['environment_pause'] }
  t.find_text('NMK paused by m1: 磁盘满')
  t.click_text('[Confirm resume]', offset: 1)
  t.saved('no pause') { |l| l['environment_pause'].nil? }
  t.wait_for('journal resume') { t.events('resume').any? { |r| r['reported_by'] == 'm1' && r['reason'] == '磁盘满' } }
  t.wait_for('the banner goes') { !t.screen.include?('NMK paused by') }
  puts 'ok halt, then Confirm resume lifts the pause'

  # 6. + NS creates an NS with its main dialogue.
  t.keys('F7')
  t.click_text('+ NS', offset: 1)
  t.find_text('New NS')
  t.keys('billing', 'Enter')
  t.saved('NS billing') { |l| l.dig('ns', 'billing') && l.dig('agents', 'c-billing', 'role') == 'main' }
  t.find_text(/[◐●○] billing +\?0/)
  puts 'ok + NS creates an NS and its main dialogue'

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
  puts 'PASS tui_nmk'
end
RUBY
