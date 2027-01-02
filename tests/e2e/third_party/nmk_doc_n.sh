#!/bin/sh
# From a new repository to work under way without one click on 待确认, and who asks which M when
# nobody is talking (docs/nmk-v2.md §1, §6, §7), through the real TUI, socket, ledger and loads with
# the fake provider v2:
#   1. story: Search's main dialogue writes a new repository's root, a project and an empty task:
#      no 待确认, tab N of Search lists them (NS Main does not); the repository nobody claimed is in
#      neither list, only behind the box, dim and marked Unclaimed, and its N opened from Main makes it
#      Main's; the only project of a repository as one
#      row with it; the `>_` of the task creates its
#      N (the title over it names level and document, not the NS; its row, or the closed one above, is
#      marked), bound to no document but that one, which starts with one prompt and a role prompt naming
#      the document and its file; the N adds two steps: its reply tells it to ask the user, still no
#      待确认; both stand under the task, which starts closed with their number, opens by its arrow and stays as left over a restart, the text of a row shows only the document and starts nothing, its `>_` (or `o`) opens only its N, told its step; what already shows beside the center follows the opened agent: document for document, panel for panel; coming back to tab N or M, or to the NS, shows the agent last opened of it; `assign TASK --new NAME` by that N creates the M, which gets one mail with both steps
#      and starts them; the N opened again is the same with its conversation, bound to that M;
#      then the display of one project: the repository's row opens an N that is told of its project,
#      its document and the project's lead to each other, paths and the 文档 tab leave the project
#      out, `docs` does not; the project's own N keeps its row; a second project brings the level
#      back;
#   2. a direct commit of a project with two tasks (steps in both) in NS Main raises one item, for
#      the project, recommending the only M; a later step under it adds none, the item counts it; the
#      click pastes how to settle it; `answer --yes` hands the project over in one mail;
#   3. a direct commit without a step asks nothing; its first step does (two M, none fits: --yes is
#      refused, `--yes NAME` creates one); ticked by a direct commit the item goes; `--no` leaves the
#      node alone; `assign` settles the item of its node; a project changed above a pending item
#      takes it in;
#   4. finished projects, tasks and steps show only while the box of tab N is ticked, also with an
#      N; `>_` of one opens its N; a renamed document renames its N, whose role
#      file follows while it runs;
#   5. a ledger of an older gsdv: items for repository, project and task become one, items with
#      nothing to do and proposals go.
# Example: tests/e2e/third_party/nmk_doc_n.sh [path/to/gsdv]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')
require File.expand_path('tests/e2e/fixtures/sgr_cells.rb')

LEDGER = {ns: {search: {label: 'Search'}},
          agents: {'c-search' => {ns: 'search', role: 'main', label: 'Search'},
                   'm1' => {ns: 'main', role: 'm', label: 'alpha'}},
          branches: {repos: {'' => 'main', 'libs/index' => 'main'}}, serials: {m: 1}}

NmkV2Tui.run('doc-n', LEDGER) do |t|
  t.add_files('gsdv-spec/ps/p001.shop/root.md' => "# shop\n\n商店。\n")
  repo = File.join(t.workspace, 'libs', 'index')
  FileUtils.mkdir_p(repo)
  File.write(File.join(repo, 'README.md'), "# index\n")
  [%w[init -q -b main], ['config', 'user.name', 'NMK Fixture'], ['config', 'user.email', 'nmk@example.test'],
   %w[add -A], %w[commit -qm first]].each { |args| system(t.git_env, 'git', '-C', repo, *args) || raise('nested repository') }
  File.open(File.join(t.workspace, '.git', 'info', 'exclude'), 'a') { |file| file.puts '/libs/' }
  files = File.join(t.run_dir, 'files')
  FileUtils.mkdir_p(files)
  file = lambda do |name, text|
    path = File.join(files, name)
    File.write(path, text)
    path
  end
  # `gsdv nmk --json …` of agent `id`, refused never. Example: json.('n1', 'spec', 'init', …)['spec_id'].
  json = lambda do |id, *argv|
    row = t.run(id, ['--json', *argv, *(argv.first == 'spec' ? ['--why', 'E2E'] : [])])
    t.check(row['status'].zero?, "#{id} #{argv.first(3).join(' ')}", row)
    JSON.parse(row['out'])
  end
  asked = ->(ledger = t.ledger) { ledger.fetch('questions', {}).select { |_, q| q.dig('state', 'state') == 'pending' } }
  mail_to = ->(m, ledger = t.ledger) { ledger.fetch('mail', []).select { |row| row['m'] == m } }
  # The upper lists of the left part (the feed below names documents too).
  upper = -> { t.screen.split('Pending (').first }
  # A direct commit on the spec branch; the terminal regains the focus, so gsdv looks at once.
  direct = lambda do |what, files, &block|
    t.add_files(files)
    t.keys('-l', "\e[I")
    t.saved(what, 50, &block)
  end

  t.start
  t.baseline

  # 1. The story.
  t.open('c-search')
  json.('c-search', 'spec', 'init', 'index', '--file', file.('root.md', "# index\n\n搜索索引库。\n"))
  project = json.('c-search', 'spec', 'add-project', 'index', '--name', 'core', '--file', file.('core.md', "# core\n\n核心。\n"))['spec_id']
  row = t.run('c-search', ['spec', 'add-task', project, '--name', '增量更新', '--file', file.('task.md', "# 增量更新\n\n只写改动的部分。\n")])
  task = row['out'][%r{已写入 (index#\S+/[0-9a-z]+)}, 1]
  t.check(row['status'].zero? && task && !row['out'].include?('待确认') && !row['out'].include?('没有 M'), 'an empty task needs no M', row)
  ledger = t.saved('the three documents belong to Search') { |l| ['index', project, task].all? { |id| l.dig('doc_seen', id, 'ns') == 'search' } }
  t.check(asked.(ledger).empty?, 'nothing in 待确认 for documents without a step', ledger['questions'])
  t.keys('F7')
  t.tab('search', 'N')
  # The repository's only project is one with it: the task stands right under it.
  lines = ['index', '增量更新'].map { |title| t.find_text(/ #{title} +(Active +)?([●○◐] )?>_/)[1] }
  t.check(lines[1] == lines[0] + 1 && !upper.().include?('core'), 'repository, then its task', t.screen)
  t.tab('main', 'N')
  t.find_text(/\[ \] Show finished and unclaimed \(1\)/)
  t.check(!upper.().include?('增量更新'), 'NS Main does not list them', t.screen)
  puts 'ok repository, project, empty task: no 待确认; listed in the tab N of the NS that wrote them'

  # The repository there was before: nobody's, for both NS, until one opens its N.
  t.check(!upper.().match?(/ workspace /), 'nobody claimed it: not listed', t.screen)
  t.click_text(/\[ \] Show finished and unclaimed/, offset: 1)
  y = t.find_text(/ workspace +Unclaimed +>_/)[1]
  t.check(SgrCells.word_inks(t.screen_inks.lines[y - 1], 'workspace')[:word].first == [151, 166, 184], 'dim', t.screen_inks.lines[y - 1])
  t.tab('search', 'N')
  t.find_text(/\[✓\] Show finished and unclaimed \(1\)/)
  t.find_text(/ workspace +Unclaimed +>_/)
  t.open_doc_n('main', 'workspace')
  t.saved('it is Main\'s') { |l| l.dig('doc_seen', 'workspace', 'ns') == 'main' }
  t.keys('F7')
  t.find_text(/ workspace +(Active +)?● >_/)
  t.check(!upper.().include?('Show finished'), 'nothing is behind the box any more', t.screen)
  t.tab('search', 'N')
  t.check(!upper.().match?(/ workspace /), 'nor does Search see it', t.screen)
  puts 'ok a document nobody claimed: behind the box of every NS, marked; its N opened makes it that NS\'s'

  # Its text shows the document and nothing else: no agent, no process, the center stays.
  t.tab('search', 'N')
  t.show('c-search')
  t.keys('F7')
  sleep 1
  before = [t.ledger['agents'].keys, t.events('start').size, t.events('center').size]
  t.click_text(/ 增量更新 +(Active +)?([●○◐] )?>_/, offset: 1)
  t.find_text('index / 增量更新')
  t.find_text('只写改动的部分。')
  sleep 1
  t.check([t.ledger['agents'].keys, t.events('start').size, t.events('center').size] == before, 'the text starts no agent', [t.ledger['agents'].keys, t.events('start')])
  t.click_text('[×]', offset: 1)
  # The same by keyboard: Enter shows the document, `o` opens the N.
  t.keys('Enter')
  t.find_text('只写改动的部分。')
  t.check([t.ledger['agents'].keys, t.events('start').size] == before[..1], 'nor does Enter')
  t.click_text('[×]', offset: 1)
  t.keys('o')
  n = t.saved('the task\'s N') { |l| l['agents'].find { |_, agent| agent['node'] == task } }['agents'].find { |_, agent| agent['node'] == task }.first
  agent = t.ledger['agents'][n]
  t.check(agent.values_at('ns', 'role', 'label') == ['search', 'n', '增量更新'], 'its NS, role and name', agent)
  t.wait_for('the N started') { File.size?(t.peer(n, '.json')) && t.rows(n, '.inputs').any? }
  line, prompt = t.role(n)
  t.check(line.lines.size == 1 && !line.include?('nmk rules') && !line.include?(task), 'one line, the rest is in the file', line)
  document = prompt[/文件 (\S+?)（只读/, 1]
  t.check(prompt.include?("你是这份 task 文档的 N：#{task}「增量更新」") && document && File.read(document).include?('只写改动的部分。'), 'the role prompt names the document and its file', prompt)
  first = t.rows(n, '.inputs')
  t.check(first.size == 1 && first[0]['via'] == 'argv' && first[0]['text'].include?('用户刚点开你负责的那份文档') && first[0]['text'].include?('只用一句话'), 'one first prompt', first)
  t.find_text(/│ ?task · 增量更新 \(#{n}\)/)
  puts 'ok the text of the task shows it and starts nothing; o creates and opens its N, which is told its document'

  step = ->(title) { file.("#{title}.md", "#{title}的说明。\n\n### 需要验证如下\n#### #{title} case\n可用。\n") }
  row = t.run(n, ['spec', 'add-step', task, '--title', '记录水位', '--file', step.('记录水位')])
  t.check(row['status'].zero? && row['out'].include?('增量更新 有 1 个 step 还没有 M。现在就问用户：这个 NS 还没有 M，要不要新建一个来做？') &&
          row['out'].include?("`assign #{task} --new 名字`"), 'the reply tells it to ask', row)
  row = t.run(n, ['spec', 'add-step', task, '--title', '只写改动', '--file', step.('只写改动')])
  t.check(row['out'].include?('有 2 个 step 还没有 M'), 'both steps counted', row)
  t.check(asked.().empty? && !t.ledger['agents'].key?('m2'), 'asked in the conversation, not in 待确认', t.ledger['questions'])
  t.keys('F7')
  t.tab('search', 'N')
  # A task starts closed and says how many steps are in it; opening its N left it closed. The arrow
  # alone opens it, for good.
  t.find_text(/▸ 增量更新 +2 No M +([●○◐] )?>_/)
  t.check(!upper.().match?(/ (只写改动|记录水位) /), 'a task starts closed', t.screen)
  t.check(upper.().include?('▾ index'), 'a repository starts open', t.screen)
  # Its steps stand under it, each with its own N.
  t.show('c-search')
  t.keys('F7')
  t.wait_for('the center closed') { !t.screen.include?('(c-search)') && !t.events('center').last.key?('agent') }
  before = [t.ledger['agents'].keys, t.events('center').size]
  t.unfold('增量更新')
  t.check([t.ledger['agents'].keys, t.events('center').size] == before, 'the arrow only folds')
  rows = [/ 增量更新 +No M +([●○◐] )?>_/, / 只写改动 +No M/, / 记录水位 +No M/].map { |text| t.find_text(text)[1] }
  t.check(rows[1..].sort == [rows[0] + 1, rows[0] + 2], 'the steps under their task', t.screen)
  agents = t.ledger['agents'].keys
  t.click_text(/ 只写改动 +No M/, offset: 2)
  t.find_text('只写改动的说明。')
  sleep 1
  t.check(t.ledger['agents'].keys == agents, 'the text of a step starts no agent', t.ledger['agents'].keys)
  t.click_text('[×]', offset: 1)
  t.open_doc_n('search', '只写改动')
  ledger = t.saved('the N of the step') { |l| l['agents'].values.any? { |a| a['label'] == '只写改动' } }
  own = ledger['agents'].find { |_, a| a['label'] == '只写改动' }.first
  t.find_text(/│ ?step · 只写改动  ?‹ 增量更新 \(#{own}\)/)
  t.check(!t.screen.include?('Search · '), 'the title names no NS', t.screen)
  t.check(!t.screen.include?('只写改动的说明。'), 'its >_ opens no document', t.screen)
  # The row of the agent in the center has the background of a chosen tab; closed over, its task has
  # a weaker one with a bar.
  ground = ->(word) { SgrCells.background(t.screen_inks.lines[t.find_text(/ #{word} +(\d+ )?No M/)[1] - 1], word) }
  t.check(ground.('只写改动') == [30, 58, 138] && ground.('增量更新') != [30, 58, 138], 'the row of the open agent', t.screen_inks)
  t.click_text(/▾ 增量更新/)
  t.find_text(/▎ +▸ 增量更新 +2 No M/)
  t.check(ground.('增量更新') == [20, 34, 66], 'its closed task', t.screen_inks)
  t.unfold('增量更新')
  t.wait_for('its role prompt') { File.size?(t.peer(own, '.json')) }
  step_id = ledger['agents'][own]['node']
  told = t.role(own)[1]
  t.check(told.include?("你是这个 step 的 N：#{step_id}「只写改动」"), 'told its step', told)
  above = told[/先从上到下读它上面的文档，再读它自己：\n(.*?)\n\n/m, 1].to_s.lines.map(&:chomp)
  t.check(above.size == 3 && above.zip(['1. 仓库：', '2. project：', '3. task 的说明（第一个 step 之前那段）：']).all? { |line, level| line.start_with?(level) }, 'the documents above it, from the top', above)
  t.check(above.map { |line| File.read(line[%r{/.*}]) }.zip(['搜索索引库。', '核心。', '只写改动的部分。']).all? { |file, words| file.include?(words) }, 'as files it can open', above)
  # A row with an N already: its text is still only the document, the center stays.
  t.keys('F7')
  t.show('c-search')
  t.keys('F7')
  sleep 1
  center = t.events('center').last
  t.click_text(/ 增量更新 +No M/, offset: 2)
  t.find_text('只写改动的部分。')
  t.check(!t.screen.include?('只写改动的说明。') && t.events('center').last == center, 'the head of the task alone, the center as it was', t.screen)
  t.click_text('[×]', offset: 1)
  t.open_doc_n('search', '增量更新')
  t.find_text(/│ ?task · 增量更新 \(#{n}\)/)
  sleep 1
  t.check(!t.screen.include?('只写改动的部分。') && !t.screen.include?('[Edit]'), '>_ opens no document', t.screen)
  t.check(ground.('增量更新') == [30, 58, 138] && ground.('只写改动') != [30, 58, 138], 'the marked row follows the center', t.screen_inks)
  # What shows beside the center follows the opened agent: a document becomes its document, a panel
  # its panel (without one its document, until an agent with a panel comes); nothing opens by itself.
  panel = lambda do |id, *argv|
    env = t.instance_variable_get(:@env).merge(
      'GSDV_PANEL_SCOPE' => JSON.generate(workspace: t.workspace, terminal: "agent:#{id}"), 'GSDV_WORKSPACE_DIR' => t.workspace,
      'GSDV_HOOK_ENDPOINT' => Dir[File.join(t.run_dir, "gsdv-#{Process.uid}", '*.sock')].max_by { |path| File.mtime(path) })
    system(env, t.instance_variable_get(:@binary), 'panel', *argv, chdir: t.workspace, out: File::NULL) || raise("panel #{argv}")
  end
  only = lambda do |shown, *gone|
    t.find_text(shown)
    t.wait_for("#{shown} alone") { t.screen.include?(shown) && gone.none? { |text| t.screen.include?(text) } }
  end
  t.keys('F7')
  t.click_text(/ 增量更新 +No M/, offset: 2)
  t.find_text('只写改动的部分。')
  t.open_doc_n('search', '只写改动')
  only.('只写改动的说明。', '只写改动的部分。')
  t.open_doc_n('search', '增量更新')
  only.('只写改动的部分。', '只写改动的说明。')
  t.click_text('[×]', offset: 1)
  panel.(own, 'open', '--id', 'of-step', '--title', 'Of the step', '--layout', 'right', '--md', 'question of the step')
  panel.(n, 'open', '--id', 'old', '--title', 'Old one', '--layout', 'right', '--md', 'older of the task')
  panel.(n, 'open', '--id', 'of-task', '--title', 'Of the task', '--layout', 'right', '--md', 'question of the task')
  t.find_text('question of the task')
  t.open_doc_n('search', '只写改动')
  only.('question of the step', 'question of the task', '只写改动的说明。')
  t.open_doc_n('search', '增量更新')
  only.('question of the task', 'question of the step', 'older of the task')
  t.open_doc_n('search', '记录水位')
  only.('记录水位的说明。', 'question of the task')
  t.show('c-search')
  sleep 1
  t.check(t.screen.include?('记录水位的说明。'), 'an agent without a document and a panel changes nothing', t.screen)
  t.open_doc_n('search', '增量更新')
  only.('question of the task', '记录水位的说明。', '只写改动的部分。')
  %w[of-step old of-task].each { |id| panel.(n, 'close', '--id', id) }
  t.wait_for('no panel') { !t.screen.include?('question of') && !t.screen.include?('older of') }
  t.open_doc_n('search', '只写改动')
  sleep 1
  t.check(!t.screen.include?('只写改动的说明。'), 'nothing opens by itself', t.screen)
  t.open_doc_n('search', '增量更新')
  puts 'ok beside the center: the document or the latest panel of the agent just opened'
  t.keys('F7')
  row = t.run(n, ['assign', task, '--new', 'indexer'])
  t.check(row['status'].zero? && row['out'].include?('新建了 m2「indexer」') && row['out'].include?('2 个没完成的 step 已发信给它'), 'assign --new', row)
  ledger = t.saved('m2 owns the task') { |l| l.dig('doc_owner', task) == 'm2' && !mail_to.('m2', l).empty? }
  t.check(ledger.dig('agents', 'm2').values_at('ns', 'label') == %w[search indexer], 'm2 of Search', ledger['agents']['m2'])
  mails = mail_to.('m2', ledger)
  t.check(mails.size == 1 && mails[0]['kind'] == 'assigned' && mails[0]['text'].include?('「记录水位」') && mails[0]['text'].include?('「只写改动」'), 'one mail with both steps', mails)
  t.check(ledger['doc_seen'][task]['ns'].nil?, 'the M\'s NS is the document\'s: nothing else recorded', ledger['doc_seen'][task])
  t.wait_for('m2 started for its mail', 60) { File.size?(t.peer('m2', '.json')) }
  t.check(t.run('m2', ['inbox'])['out'].include?('[接手]'), 'm2 reads it')
  mails[0]['text'].scan(%r{#{Regexp.escape(task)}/[0-9a-z]{6}}).uniq.each { |node| t.check(t.run('m2', ['start', node])['status'].zero?, "m2 starts #{node}") }
  ledger = t.saved('two changes of m2') { |l| l.fetch('changes', {}).values.count { |c| c['m'] == 'm2' && c['ns'] == 'search' } == 2 }
  t.check(t.events('pending').empty? && ledger.fetch('questions', {}).empty?, 'not one click on 待确认', t.events('pending'))
  row = t.run(n, ['spec', 'add-step', task, '--title', '回收旧段', '--file', step.('回收旧段')])
  t.check(row['out'].include?('→ m2') && !row['out'].include?('没有 M'), 'with an M: the document mail as ever', row)
  t.check(t.run('c-search', ['status'])['out'].include?("N #{n}「增量更新」（文档 #{task}）在跑 → m2"), 'the N is bound to the task\'s M')
  t.check(t.run(n, ['assign', task, 'm1'])['err'].include?('already belongs to m2'), 'an N does not take a document from its M')

  # Coming back to tab N or M shows the agent last opened of it, its row in view, its document beside it.
  row_of = ->(title) { t.find_text(/ #{title} .*>_/) }
  t.open_doc_n('search', '只写改动')
  t.find_text(/│ ?step · 只写改动 .*\(#{own}\)/)
  x, y, = row_of.('只写改动')
  t.click(x + 2, y)
  t.find_text('只写改动的说明。')
  t.click_text(/▾ 增量更新/)
  t.find_text(/▸ 增量/)
  t.tab('search', 'M')
  t.find_text(/│ ?step · 只写改动 .*\(#{own}\)/)
  t.show('m2')
  t.find_text(/│ ?M · indexer \(m2\)/)
  t.check(t.screen.include?('只写改动的说明。'), 'an M has no document: the right side stays', t.screen)
  t.tab('search', 'N')
  t.find_text(/│ ?step · 只写改动 .*\(#{own}\)/)
  t.find_text(/▾ 增量更新/)
  # (Its long state is cut beside the panel, not its title.)
  marked = t.screen_inks.lines[t.find_text(/ 只写改动 +Wait\S*… +[●○◐?!] >_/)[1] - 1]
  t.check(SgrCells.background(marked, '只写改动') == [30, 58, 138], 'its row is marked', t.screen_inks)
  t.check(t.screen.include?('只写改动的说明。'), 'its document', t.screen)
  t.tab('search', 'M')
  t.find_text(/│ ?M · indexer \(m2\)/)
  t.tab('search', 'Documents')
  sleep 1
  t.check(t.screen.include?('(m2)'), '文档 leaves the center', t.screen)
  # The document of another row, and its N by the button on it.
  t.tab('search', 'N')
  t.find_text(/\(#{own}\)/)
  x, y, = row_of.('增量更新')
  t.click(x + 2, y)
  t.find_text('只写改动的部分。')
  sleep 0.5
  t.check(t.screen.include?("(#{own})"), 'the text opens no agent', t.screen)
  known = t.ledger['agents'].keys
  t.click_text('[Agent]', offset: 2)
  t.find_text(/│ ?task · 增量更新 \(#{n}\)/)
  t.check(t.screen.include?('只写改动的部分。') && t.ledger['agents'].keys == known, 'the button opens its N', t.screen)
  t.click_text('[×]', offset: 1)
  puts 'ok back to a tab: its agent, row and document again; [Agent] on a document opens its N'
  t.open_doc_n('search', '增量更新')
  t.wait_for('it is in the center') { t.events('center').last['agent'] == n }
  # Another NS and back: its N, its tab, its document beside it; the NS clicked again: its main dialogue.
  x, y, = row_of.('增量更新')
  t.click(x + 2, y)
  t.find_text('只写改动的部分。')
  t.show('c-main')
  t.tab('main', 'N')
  x, y, = row_of.('workspace')
  t.click(x + 2, y)
  t.wait_for('another document beside it') { !t.screen.include?('只写改动的部分。') }
  t.tab('main', 'M')
  t.click_ns('search')
  t.find_text(/│ ?task · 增量更新 \(#{n}\)/)
  t.find_text('只写改动的部分。')
  row_of.('增量更新')
  t.click_ns('search')
  t.find_text('(c-search)')
  # The main dialogue was opened after that N: it is what tab N comes back to.
  t.tab('search', 'M')
  t.find_text(/│ ?M · indexer \(m2\)/)
  t.tab('search', 'N')
  t.find_text('(c-search)')
  t.click_text('[×]', offset: 1)
  puts 'ok back to an NS: its N, tab and document again; a second click shows its main dialogue'
  t.open_doc_n('search', '增量更新')
  t.wait_for('it is in the center again') { t.events('center').last['agent'] == n }
  sleep 2 # (`restart` kills gsdv; the store is written a moment after a change.)
  runs = t.rows(n, '.sessions')
  session = runs.last['thread']
  t.restart
  # It shows as before; the user starts it.
  t.find_text(/│ ?task · 增量更新 \(#{n}\)/)
  t.find_text(NmkV2Nav::STOPPED)
  sleep 1
  t.click_ns('main')
  t.wait_for('main shows') { t.shown_ns == 'Main' }
  t.click_ns('search')
  t.find_text(/│ ?task · 增量更新 \(#{n}\)/)
  t.find_text(NmkV2Nav::STOPPED)
  sleep 1
  t.check(t.rows(n, '.sessions').size == runs.size, 'a restart starts no N, nor does a look at it', t.rows(n, '.sessions'))
  t.keys('Enter')
  t.wait_for('open again as before', 60) { t.rows(n, '.sessions').size > runs.size }
  t.find_text(/▾ 增量更新 /)
  t.find_text(/ 只写改动 /)
  t.check(t.rows(n, '.sessions').last.values_at('thread', 'resumed') == [session, true] && t.ledger['agents'].count { |_, a| a['node'] == task } == 1, 'the same N with its conversation', t.rows(n, '.sessions'))
  sleep 1
  t.check(t.rows(n, '.inputs').count { |input| input['via'] == 'argv' } == 1, 'no first prompt on a resumed session', t.rows(n, '.inputs'))
  puts 'ok the N\'s steps: asked in its reply, assign --new creates the M, one mail, both started, no click on 待确认'

  # The `docs/` folder stands among the tasks: its mark under theirs, its name under their titles, a file one level deeper. `cells` are the columns of a pattern's text.
  cells = ->(pattern, part) { line = t.find_text(pattern)[2]; t.cells(line[0, line.index(part)]) }
  lined_up = lambda do |task, file, moment|
    folder = cells.(/ ▸ docs\//, 'docs/')
    t.check(folder == cells.(/ #{task} .*>_/, task) && folder == cells.(/ ▸ docs\//, '▸') + 2, "docs/ among the tasks, #{moment}", t.screen)
    t.click_text(/▸ docs\//)
    t.check(cells.(/ #{file}/, file) == folder + 2 && cells.(/ ▾ docs\//, 'docs/') == folder, "its file one level deeper, #{moment}", t.screen)
    t.click_text(/▾ docs\//)
    t.find_text(/▸ docs\//)
  end
  FileUtils.mkdir_p(File.join(repo, 'gsdv-spec', 'docs'))
  File.write(File.join(repo, 'gsdv-spec', 'docs', 'layout.md'), "# layout\n")
  t.keys('F7')
  t.tab('search', 'N')
  lined_up.('增量更新', 'layout.md', 'in a short list')
  FileUtils.rm_r(File.join(repo, 'gsdv-spec', 'docs'))
  t.wait_for('the folder gone') { !t.screen.include?('docs/') }

  # 1b. One project shown as one with its repository; two as ever.
  at = ->(title) { t.find_text(/ #{title} .*>_/) }
  indent = ->(title) { at.(title)[2][/│(.*?)#{title}/, 1].length }
  t.keys('F7')
  t.tab('search', 'N')
  t.check(indent.('增量更新') == indent.('index') + 2, 'the task one level under its repository', t.screen)
  t.open_doc_n('search', 'index')
  whole = t.saved('the N of the repository') { |l| l['agents'].find { |_, a| a['node'] == 'index' } }['agents'].find { |_, a| a['node'] == 'index' }.first
  t.wait_for('its role prompt') { File.size?(t.peer(whole, '.json')) }
  prompt = t.role(whole)[1]
  t.check(prompt.include?('你是这份仓库规格文档的 N：index') && prompt.include?("这个仓库只有一个 project：#{project}「core」") && prompt.include?('当成一份'), 'told of its only project', prompt)
  t.keys('F7')
  t.tab('search', 'Documents')
  t.check(!upper.().include?('core'), 'the 文档 tab leaves the project out', t.screen)
  t.click_text(/▸ index/)
  t.find_text(/▸ +增量更新/)
  t.click_text(/ index/, offset: 1)
  t.find_text('搜索索引库。')
  t.click_text('[Project document]', offset: 2)
  t.find_text('index / core')
  t.find_text('核心。')
  t.click_text('[Repository document]', offset: 2)
  t.find_text('搜索索引库。')
  t.click_text(/ 增量更新/, offset: 1)
  t.find_text('index / 增量更新')
  # (Search's main dialogue does not run after the restart above, this N does.)
  t.check(t.run(n, ['docs', 'index'])['out'].include?(project), '`docs` keeps the project', t.run(n, ['docs', 'index']))
  # An N the project already has: its row stays.
  value = t.ledger
  value['serials']['n'] += 1
  own = "n#{value['serials']['n']}"
  value['agents'][own] = {ns: 'search', role: 'n', label: 'core', node: project}
  t.tab('search', 'N')
  t.click_text(/▾ index/)
  t.wait_for('the repository closed') { !upper.().match?(/ 增量更新 .*>_/) }
  sleep 2 # (`stop` kills gsdv; the store is written a moment after a change.)
  t.stop
  File.write(t.ledger_path, JSON.pretty_generate(value))
  t.start
  t.tab('search', 'N')
  t.find_text(/▸ index /)
  t.check(!upper.().match?(/ 增量更新 .*>_/), 'a closed repository stays closed over a restart', t.screen)
  t.unfold('index')
  t.check(at.('core')[1] == at.('index')[1] + 1 && indent.('core') == indent.('增量更新'), 'the row of the project\'s N', t.screen)
  # A second project: the level is back everywhere.
  t.open('c-search')
  json.('c-search', 'spec', 'add-project', 'index', '--name', 'tools', '--file', file.('tools.md', "# tools\n\n工具。\n"))
  t.keys('F7')
  t.tab('search', 'N')
  t.find_text(/ tools +(Active +)?([●○◐] )?>_/)
  t.check(indent.('增量更新') == indent.('index') + 4 && indent.('core') == indent.('index') + 2, 'two projects: every level', t.screen)
  t.tab('search', 'Documents')
  t.click_text(/ index/, offset: 1)
  t.find_text('搜索索引库。')
  t.check(!t.screen.include?('[Project document]'), 'no single project document', t.screen)
  t.keys('F7')
  puts 'ok one project: one row with its repository, both documents in reach, its own N kept; two: every level'

  # 2. Nobody talks: one item, for the topmost document.
  # The N a click on item `id` gave it to (that of the repository, the nearest there is), 'none' before it.
  talker = ->(id) { t.ledger['agents'].find { |_, agent| agent['told'].to_a.include?(id) }&.first || 'none' }
  plan = 'gsdv-spec/ps/p003.plan'
  steps = ->(title, *ids) { "# #{title}\n\n#{title}。\n\n" + ids.map { |id| "## [ ]#{id} #{id}\n\n#{id}。\n\n### 需要验证如下\n#### #{id} case\n可用。\n" }.join("\n") }
  ledger = direct.('one item for the project', {"#{plan}/root.md" => "# plan\n\n计划。\n", "#{plan}/t001.task-a.md" => steps.('a', 'aaaaa1', 'aaaaa2'),
                                                 "#{plan}/t002.task-b.md" => steps.('b', 'bbbbb1')}) { |l| asked.(l).any? }
  sleep 1
  t.check(asked.().size == 1, 'one item for repository-wide work, not one per level', asked.())
  id, item = asked.().first
  t.check(item.values_at('ns', 'recommend', 'options') == ['main', 'm1', ['m1']] && item['kind'] == {'kind' => 'route', 'node' => 'workspace#p003'} &&
          item['text'] == 'plan 有 3 个 step 要做：交给 m1「alpha」？（这个 NS 只有它一个 M）', 'the item', item)
  ledger = direct.('the item counts the new step', {"#{plan}/t002.task-b.md" => steps.('b', 'bbbbb1', 'bbbbb2')}) { |l| l.dig('questions', id, 'text').include?('4 个 step') }
  t.check(asked.(ledger).keys == [id], 'a change below adds nothing', asked.(ledger))
  t.keys('F7')
  t.click_text(/#{id} gsdv /)
  t.wait_for('the item pasted', 60) { t.rows(talker.(id), '.inputs').any? { |input| input['text'].include?("### #{id} plan 有 4 个 step") } }
  text = t.rows(talker.(id), '.inputs').last['text']
  t.check(text.include?("交给 m1 用 `gsdv nmk answer #{id} --yes`") && text.include?("`gsdv nmk answer #{id} --no <原因>`"), 'how to settle it', text)
  t.open('c-main')
  t.check(t.run('c-main', ['status'])['out'].include?("⚠ 待指定 M：workspace#p003 没有 M → 待确认 #{id}"), 'status shows it')
  t.check(t.run('c-main', ['docs', 'workspace#p003'])['out'].include?("「plan」 · 未指定 M · 待指定 M（#{id}）"), 'docs shows it on its node')
  t.check(t.run('c-main', ['questions'])['out'].include?("#{id} gsdv · 指定 M：workspace#p003 还没有 M · plan 有 4 个 step"), 'questions lists it')
  row = t.run('c-main', ['answer', id, 'yes please'])
  t.check(row['status'] == 1 && row['err'].include?('no agent yes please'), 'words name no M', row)
  row = t.run('c-main', ['answer', id, '--yes'])
  t.check(row['status'].zero? && row['out'].include?('workspace#p003 交给 m1；4 个没完成的 step 已发信给它'), '--yes takes the recommendation', row)
  ledger = t.saved('the project is m1\'s') { |l| l.dig('doc_owner', 'workspace#p003') == 'm1' }
  t.check(asked.(ledger).empty? && mail_to.('m1', ledger).size == 1, 'answered, one mail', [asked.(ledger), mail_to.('m1', ledger)])
  puts 'ok a direct commit: one item for the topmost document, kept current; --yes hands it over in one mail'

  # 3. Its reason comes and goes.
  t.check(t.run('c-main', ['m', 'new', 'beta'])['out'].include?('m3「beta」'), 'a second M in Main')
  t.check(t.run('c-main', %w[assign workspace#p001 m3])['status'].zero?, 'both M own a project of the repository')
  other = 'gsdv-spec/ps/p004.other'
  t.add_files("#{other}/root.md" => "# other\n\n别的。\n", "#{other}/t001.task-x.md" => "# x\n\n还没想好。\n")
  t.keys('-l', "\e[I")
  t.saved('the empty task seen', 50) { |l| l['doc_seen'].key?('workspace#p004/t001') }
  sleep 1
  t.check(asked.().empty?, 'no step, no item', asked.())
  ledger = direct.('its first step asks', {"#{other}/t001.task-x.md" => steps.('x', 'xxxxx1')}) { |l| asked.(l).any? }
  id, item = asked.(ledger).first
  t.check(item['kind']['node'] == 'workspace#p004/t001' && item['options'] == %w[m1 m3] && item['recommend'].nil? && item['text'].include?('交给哪个 M'), 'no M fits clearly', item)
  t.keys('F7')
  t.click_text(/#{id} gsdv /)
  t.saved('given to its N') { |l| l['agents'].values.any? { |a| a['told']&.include?(id) } }
  row = t.run('c-main', ['answer', id, '--yes'])
  t.check(row['status'] == 1 && row['err'].include?("answer #{id} --yes NAME"), '--yes without a recommendation is refused', row)
  ledger = direct.('done, nothing left to ask', {"#{other}/t001.task-x.md" => steps.('x', 'xxxxx1').sub('[ ]', '[x]')}) { |l| asked.(l).empty? }
  t.check(ledger['questions'][id]['state'].values_at('state', 'by') == %w[withdrawn gsdv], 'the item went with its reason', ledger['questions'][id])
  ledger = direct.('a new step asks again', {"#{other}/t001.task-x.md" => steps.('x', 'xxxxx1', 'xxxxx2').sub('[ ]xxxxx1', '[x]xxxxx1')}) { |l| asked.(l).any? }
  id = asked.(ledger).keys.first
  t.click_text(/#{id} gsdv /)
  t.saved('given to its N') { |l| l['agents'].values.any? { |a| a['told']&.include?(id) } }
  t.check(t.run('c-main', ['answer', id, '--no', '先放着'])['status'].zero?, '--no')
  ledger = t.saved('left without an M') { |l| l.dig('questions', id, 'state', 'state') == 'rejected' }
  t.check(ledger.dig('doc_owner', 'workspace#p004/t001').nil?, 'no owner', ledger['doc_owner'])
  ledger = direct.('another step, another item', {"#{other}/t001.task-x.md" => steps.('x', 'xxxxx1', 'xxxxx2', 'xxxxx3').sub('[ ]xxxxx1', '[x]xxxxx1')}) { |l| asked.(l).any? }
  low = asked.(ledger).keys.first
  ledger = direct.('the project takes it in', {"#{other}/root.md" => "# other\n\n别的，写清楚了。\n"}) { |l| asked.(l).values.any? { |q| q['kind']['node'] == 'workspace#p004' } }
  top = asked.(ledger).keys.first
  t.check(asked.(ledger).size == 1 && ledger['questions'][low]['state']['reason'] == "并入 #{top}", 'one item, the higher one', ledger['questions'])
  row = t.run('c-main', ['assign', 'workspace#p004', 'm3'])
  t.check(row['status'].zero? && row['out'].include?("待确认 #{top} 一并结了"), 'assign settles it', row)
  puts 'ok items: none without a step, gone with their reason, --no leaves it, one per piece of work, assign settles'

  # 4. A finished task; a renamed one.
  done = 'gsdv-spec/ps/p005.old'
  t.add_files("#{done}/root.md" => "# old\n\n旧的。\n", "#{done}/t001.task-legacy.md" => steps.('legacy', 'ddddd1').sub('[ ]', '[x]'))
  t.keys('-l', "\e[I")
  t.saved('the finished project seen', 50) { |l| l['doc_seen'].key?('workspace#p005/t001') }
  t.keys('F7')
  t.tab('main', 'N')
  box = /\[ \] Show finished \(\d+\)/
  # (Ticked since the story's first documents.)
  t.click_text('[✓] Show finished', offset: 1)
  t.find_text(box)
  t.check(['old', 'legacy', 'ddddd1', 'xxxxx1'].none? { |title| upper.().match?(/ #{title} /) }, 'what is finished does not show', t.screen)
  t.click_text(box, offset: 1)
  t.find_text('[✓] Show finished')
  t.unfold('✓ legacy')
  t.unfold('x')
  ['✓ old +>_', '✓ legacy +>_', '✓ ddddd1', '✓ xxxxx1'].each { |line| t.find_text(/#{line}/) }
  t.open_doc_n('main', 'legacy')
  ledger = t.saved('the finished task\'s N') { |l| l['agents'].values.any? { |a| a['node'] == 'workspace#p005/t001' } }
  late = ledger['agents'].find { |_, a| a['node'] == 'workspace#p005/t001' }.first
  t.check(ledger['agents'][late]['ns'] == 'main', 'written by nobody here: the NS it was opened in', ledger['agents'][late])
  t.keys('F7')
  t.find_text(/✓ legacy +● >_/)
  # The glyph alone tells the state: green idle, grey not running.
  glyph = lambda do |pattern, mark|
    row = t.find_text(pattern)[1]
    SgrCells.word_inks(t.screen_inks.lines[row - 1], mark)[:word].first
  end
  t.open_doc_n('main', 'x')
  t.keys('F7')
  t.right_click(*t.find_text(/ x +Active +● >_/)[0, 2])
  t.click_text(/ Stop\b/, offset: 1)
  inks = [glyph.(/✓ legacy +● >_/, '●'), glyph.(/ x +Active +○ >_/, '○')]
  t.check(inks == [[74, 222, 128], [151, 166, 184]], 'green while it runs, grey when parked', inks)
  # (An open document followed to its N.)
  t.click_text('[×]', offset: 1) if t.screen.include?('[Edit]')

  # 「仅活跃」: only what runs, finished too, under the documents above it; nothing else, no other box.
  running = t.ledger['agents'].select { |id, agent| agent.values_at('ns', 'role') == %w[main n] && t.pids(id).any? { |pid| t.alive?(pid) } }
  only = /\[ \] Running N only \((\d+)\)/
  t.check(t.find_text(only)[2][only, 1].to_i == running.size, 'it counts the N that run', [running, t.screen])
  t.click_text(only, offset: 1)
  t.find_text('[✓] Running N only')
  legacy = t.find_text(/ ✓ legacy +● >_/)[1]
  t.check(t.find_text(/ ✓ old +>_/)[1] < legacy, 'under its project, with nothing opened by hand', t.screen)
  t.check(['ddddd1', 'xxxxx1', 'Show finished'].none? { |text| upper.().include?(text) } && upper.().scan('● >_').size == running.size,
          'no step, no other box, one row per running N', t.screen)
  t.check(!upper.().match?(/ x +(Active +)?○ >_/) || t.screen.include?('N · x'), 'x is parked: only while it is in the center', t.screen)
  t.click_text('[✓] Running N only', offset: 1)
  t.find_text('[✓] Show finished')
  t.find_text(/✓ ddddd1/)

  # Ticked anew, 「显示已完成」 lists down to the tasks, whatever was open before.
  t.click_text('[✓] Show finished', offset: 1)
  t.find_text(box)
  t.click_text(box, offset: 1)
  t.find_text(/▸ ✓ legacy/)
  t.check(['ddddd1', 'xxxxx1'].none? { |title| upper.().include?(title) }, 'every task closed', t.screen)
  t.unfold('✓ legacy')
  t.find_text(/✓ ddddd1/)
  puts 'ok 「仅活跃」 leaves the running N under their documents; 「显示已完成」 ticked closes every task'
  t.click_text('[✓] Show finished', offset: 1)
  t.find_text(box)
  t.check(!upper.().include?('legacy'), 'hidden again, also with an N', t.screen)
  t.check(system(t.git_env, 'git', '-C', t.workspace, 'mv', "#{done}/t001.task-legacy.md", "#{done}/t001.task-archive.md"), 'rename')
  ledger = direct.('the N follows its document', {"#{done}/t001.task-archive.md" => steps.('archive', 'ddddd1').sub('[ ]', '[x]')}) { |l| l.dig('agents', late, 'label') == 'archive' }
  t.wait_for('the role file of the running N follows too') { t.role(late)[1].include?('task-archive.md') && t.role(late)[1].include?('「archive」') }
  puts 'ok finished documents and steps only with the box ticked, still clickable; an N is named after its document'

  # 5. What an older gsdv left.
  side = 'gsdv-spec/ps/p006.side'
  t.stop
  t.add_files("#{side}/root.md" => "# side\n\n旁支。\n", "#{side}/t001.task-y.md" => steps.('y', 'yyyyy1'), "#{side}/t002.task-z.md" => "# z\n\n空的。\n")
  route = ->(node, n) { {ns: 'main', asker: {role: 'gsdv'}, kind: {kind: 'route', node: node, editor: 'c-main'}, text: "文档 #{node} 变了", detail: '新增', at: n, state: {state: 'pending'}} }
  own = ->(kind, state) { {ns: 'main', asker: {role: 'main', id: 'c-main'}, kind: kind, text: '提议', at: 1, state: state} }
  value = t.ledger
  value['doc_seen'].merge!('workspace#p006' => {repo: '', digest: 1}, 'workspace#p006/t001' => {repo: '', digest: 1}, 'workspace#p006/t001/yyyyy1' => {repo: '', digest: 1}, 'workspace#p006/t002' => {repo: '', digest: 1})
  value['questions'].merge!('d90' => route.('workspace#p006', 90), 'd91' => route.('workspace#p006/t001', 91), 'd92' => route.('workspace#p006/t001/yyyyy1', 92),
                            'd93' => route.('workspace#p003/t001', 93), 'd94' => route.('workspace#gone', 94),
                            'd95' => own.({kind: 'proposal', proposal: {type: 'new_m', label: 'gamma'}}, {state: 'pending'}),
                            'd96' => own.({kind: 'confirm_stop_m', m: 'm1'}, {state: 'confirmed', at: 2}))
  value['serials']['question'] = 96
  File.write(t.ledger_path, JSON.pretty_generate(value))
  t.start
  ledger = t.saved('the old items settled', 60) { |l| asked.(l).keys == ['d90'] }
  states = ->(ids) { ids.map { |one| ledger.dig('questions', one, 'state', 'state') } }
  t.check(states.(%w[d91 d92 d93 d94]) == %w[withdrawn withdrawn answered withdrawn] && (ledger['questions'].keys & %w[d95 d96]).empty?, 'old kinds', ledger['questions'].slice('d91', 'd92', 'd93', 'd94', 'd95', 'd96'))
  t.check(ledger['questions']['d90']['text'].start_with?('side 有 1 个 step 要做'), 'the one left says it in today\'s words', ledger['questions']['d90'])
  many = 'gsdv-spec/ps/p007.many'
  t.add_files({"#{many}/root.md" => "# many\n\n很多。\n", "#{many}/docs/layout.md" => "# layout\n"}
    .merge((10..31).to_h { |n| ["#{many}/t0#{n}.task-part#{n}.md", "# part#{n}\n\n第几份。\n"] }))
  t.keys('-l', "\e[I")
  t.tab('main', 'N')
  %w[plan other side].each { |title| t.click_text(/▾ #{title} /) }
  lined_up.('part10', 'layout.md', 'in a long list')
  puts 'ok an older ledger: one item left of three levels, the settled and the pointless gone, no proposals'
  puts 'PASS nmk_doc_n'
end
RUBY
