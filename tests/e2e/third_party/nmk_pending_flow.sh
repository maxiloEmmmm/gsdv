#!/bin/sh
# 待确认 items go to the agent that answers them (docs/nmk-v2.md §6), through the real TUI, socket,
# ledger and store writer with the fake provider v2 (tests/e2e/fixtures/nmk_provider_v2.rb).
# Asserted on the ledger, the journal and the fake agents' `.inputs`:
#   1. a click on d1, the items of one step of task 导出 without any N, creates that step's N and
#      opens it; it gets both of the step (d1, d2) in one line, not d3 (about no document) nor d5 (of
#      another task); the main dialogue is not started; the file says how to work through them;
#   2. another click on them, or on the N, brings nothing again; of a new item d4 only that one;
#      after a restart of gsdv the same session gets nothing again, and a click before the lease check answered waits for it;
#   3. the N answers its own, not d3 and not d5; the asker gets the mail;
#   4. d6 on another step of the task: a click creates the task's N, which gets all of the task, those
#      in talk at the step's N too, marked with where; they are in talk with it alone; the step's N
#      still answers its own, not d6; with one step left they stay where they are in talk;
#   5. a click on the NS gives its main dialogue d3; it may answer the items of its N;
#   6. d5, alone in its task, is not the repository's N's: a click gives it to its step's N.
# Example: tests/e2e/third_party/nmk_pending_flow.sh [path/to/gsdv]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')

STEP = ->(id, title) { "## [ ]#{id} #{title}\n\n#{title}。\n\n### 需要验证如下\n#### #{title} case\n可用。\n" }
LEDGER = {agents: {'m1' => {ns: 'main', role: 'm', label: 'alpha'}}, serials: {m: 1},
          branches: {repos: {'' => 'main'}}, doc_owner: {'workspace#p001' => 'm1'}}

NmkV2Tui.run('pending-flow', LEDGER) do |t|
  t.add_files('gsdv-spec/ps/p001.shop/t001.task-export.md' => "# 导出\n\n导出订单。\n\n#{STEP.('aaaaa1', '导出CSV')}\n#{STEP.('aaaaa2', '导出重试')}",
              'gsdv-spec/ps/p001.shop/t002.task-import.md' => "# 导入\n\n导入订单。\n\n#{STEP.('bbbbb1', '导入CSV')}")
  t.start
  t.baseline
  t.open('m1')
  changes = %w[aaaaa1 bbbbb1 aaaaa2].map do |step|
    row = t.run('m1', ['start', "workspace#p001/#{step.start_with?('a') ? 't001' : 't002'}/#{step}"])
    t.check(row['status'].zero?, "m1 starts #{step}", row)
    row['out'][/\bc\d+\b/]
  end
  detail = File.join(t.run_dir, 'detail.md')
  File.write(detail, "用户上次说过只要 CSV。\n")
  ask = ->(*argv) { t.check(t.run('m1', ['ask', *argv])['status'].zero?, "ask #{argv.first}") }
  ask.('要不要支持 Excel？', '--option', '只要 CSV', '--option', 'CSV 和 Excel', '--recommend', '只要 CSV', '--detail-file', detail, '--change', changes[0])
  ask.('列名用中文还是英文？', '--change', changes[0])
  ask.('要不要再加一个 M？')
  t.saved('d1 d2 d3 pending') { |l| %w[d1 d2 d3].all? { |id| l.dig('questions', id, 'state', 'state') == 'pending' } }
  given = ->(id) { t.rows(id, '.inputs').select { |row| row['via'] == 'terminal' && row['text'].include?('待确认里有') } }
  answered = ->(id) { t.ledger.dig('questions', id, 'state', 'state') == 'answered' }

  # 1.
  t.keys('F7')
  t.click_text(/d1 (in talk )?m1 /)
  # The N of a document, once the ledger has it. Example: n_of.('workspace#p001/t001') -> "n2".
  n_of = lambda do |node|
    t.saved("the N of #{node}") { |l| l['agents'].any? { |_, agent| agent['node'] == node } }['agents'].find { |_, agent| agent['node'] == node }.first
  end
  n = n_of.('workspace#p001/t001/aaaaa1')
  t.wait_for('its items', 60) { given.(n).any? }
  text = given.(n).first['text']
  ['待确认里有 2 项', '### d1 要不要支持 Excel？', "提问者：m1；变更 #{changes[0]}；文档 workspace#p001/t001/aaaaa1（", '选项：只要 CSV / CSV 和 Excel',
   '提问者的推荐：只要 CSV', '说明：用户上次说过只要 CSV。', '提交：`gsdv nmk answer d1 <结论>`', '### d2 列名用中文还是英文？',
   '按 gsdv-ask-me 技能', '不等用户说 done', '`questions --mine`'].each { |part| t.check(text.include?(part), "the file has #{part}", text) }
  t.check(!text.include?('d3') && !text.include?('几个 step') && !text.include?('这一项刚才在'), 'd3 is about no document; one step', text)
  t.find_text(/step · 导出CSV .*\(#{n}\)/)
  t.saved('told') { |l| l.dig('agents', n, 'told') == %w[d1 d2] }
  t.check(t.pids('c-main').empty?, 'the main dialogue has nothing to do with it')
  row = t.events('pending').last
  t.check(row.values_at('agent', 'questions', 'origin') == [n, %w[d1 d2], 'desktop'], 'journal', row)
  puts 'ok a click on an item opens its step\'s N, new here, with every item of the step'

  # 2.
  t.keys('F7')
  t.click_text(/d2 (in talk )?m1 /)
  t.find_text(/step · 导出CSV .*\(#{n}\)/)
  sleep 1.5
  t.check(given.(n).size == 1, 'nothing twice', given.(n))
  ask.('分隔符用什么？', '--change', changes[0])
  ask.('导入要不要去重？', '--change', changes[1])
  t.saved('d4 d5 pending') { |l| l.dig('questions', 'd5', 'state', 'state') == 'pending' }
  t.keys('F7')
  t.tab('main', 'N')
  t.unfold('export')
  t.open_doc_n('main', '导出CSV')
  t.wait_for('the new item', 60) { given.(n).size == 2 }
  text = given.(n).last['text']
  t.check(text.include?('待确认里有 1 项') && text.include?('### d4 分隔符用什么？'), 'only the new one', text)
  t.saved('told') { |l| l.dig('agents', n, 'told') == %w[d1 d2 d4] }
  # Clicked before the lease check answered: the click waits.
  LeaseGate.hold(t.workspace)
  t.restart
  t.keys('F7')
  t.click_text(/d1 (in talk )?m1 /)
  sleep 1
  t.check(t.pids(n).size == 1, 'nothing starts before the check')
  LeaseGate.answer(t.workspace, "## gsdv\n\n#{LeaseGate::LINE}\n")
  t.wait_for('the N again', 60) { t.pids(n).size == 2 }
  sleep 3
  t.check(given.(n).size == 2, 'its session has them', given.(n))
  puts 'ok each item once per session: opened again nothing, a new item alone, nothing after a restart'

  # 3.
  t.check(t.run(n, ['questions', '--mine'])['out'].scan(/^d\d+/) == %w[d1 d2 d4], 'its own')
  %w[d3 d5].each do |id|
    row = t.run(n, ['answer', id, '好'])
    t.check(row['status'] == 1 && row['err'].include?("#{id} is answered by c-main"), "#{id} is not its", row)
  end
  row = t.run(n, ['answer', 'd1', '只要 CSV'])
  t.check(row['status'].zero? && row['out'].include?('m1 会在信箱里读到'), 'd1 answered', row)
  ledger = t.saved('mail to m1') { |l| (l['mail'] || []).any? { |m| m['m'] == 'm1' && m['text'].include?('d1 answered: 只要 CSV') } }
  t.check(ledger.dig('agents', n, 'told') == %w[d2 d4], 'a closed item is told to no one', ledger['agents'][n])
  t.wait_for('d1 leaves the list') { !t.screen.match?(/d1 (in talk )?m1 /) }
  puts 'ok the N answers its own items only'

  # 4.
  ask.('重试几次？', '--change', changes[2])
  t.saved('d6 pending') { |l| l.dig('questions', 'd6', 'state', 'state') == 'pending' }
  t.keys('F7')
  t.click_text(/d6 m1 /)
  task = n_of.('workspace#p001/t001')
  t.wait_for('all of the task', 60) { given.(task).any? }
  text = given.(task).first['text']
  blocks = text.split(/^### /).drop(1)
  t.check(blocks.map { |block| block[/\Ad\d+/] } == %w[d2 d4 d6] && text.include?('它们是几个 step 的'), 'the whole task', text)
  t.check(blocks.map { |block| block.include?("这一项刚才在 #{n} 那里谈") } == [true, true, false], 'where they were in talk', text)
  t.check(blocks[0].include?('文档 workspace#p001/t001/aaaaa1（') && blocks[2].include?('文档 workspace#p001/t001/aaaaa2（'), 'which step each is about', text)
  ledger = t.saved('told') { |l| l.dig('agents', task, 'told') == %w[d2 d4 d6] }
  t.check(ledger.dig('agents', n, 'told').to_a.empty?, 'one agent talks an item over', ledger['agents'][n])
  t.find_text(/d6 in talk m1 /)
  t.check(t.run(n, ['questions', '--mine'])['out'].scan(/^d\d+/).empty? && t.run(task, ['questions', '--mine'])['out'].scan(/^d\d+/) == %w[d2 d4 d6], 'whose they are')
  t.check(t.run(n, ['answer', 'd4', '逗号'])['status'].zero?, 'the step\'s N still answers its own')
  row = t.run(n, ['answer', 'd6', '三次'])
  t.check(row['status'] == 1 && row['err'].include?("d6 is answered by #{task}"), 'not that of another step', row)
  t.check(t.run(task, ['answer', 'd6', '三次'])['status'].zero?, 'd6 answered')
  t.saved('d4 d6 answered') { %w[d4 d6].all?(&answered) }
  t.keys('F7')
  t.click_text(/d2 in talk m1 /)
  t.find_text(/task · export \(#{task}\)/)
  sleep 1.5
  t.check([given.(task).size, given.(n).size] == [1, 2], 'one step left: it stays with the task\'s N, nothing again', [given.(task), given.(n)])
  puts 'ok several steps of a task: all go to the task\'s N at once, also those in talk; the step\'s N answers its own'

  # 5.
  t.open('c-main')
  t.wait_for('d3 for the main dialogue', 60) { given.('c-main').any? }
  text = given.('c-main').first['text']
  t.check(text.include?('待确认里有 1 项') && text.include?('### d3 要不要再加一个 M？'), 'd3 alone', text)
  t.check(t.run('c-main', ['questions', '--mine'])['out'].scan(/^d\d+/) == %w[d3], 'its own')
  t.check(t.run('c-main', ['answer', 'd2', '中文'])['status'].zero?, 'the main dialogue may answer an item of its NS')
  t.saved('d2 answered') { answered.('d2') }
  puts 'ok an item about no document goes to the main dialogue'

  # 6.
  t.keys('F7')
  # The row of a repository with one project is the repository's.
  t.open_doc_n('main', 'workspace')
  repository = n_of.('workspace')
  t.wait_for('it runs', 60) { t.pids(repository).any? }
  t.check(t.run('c-main', ['question', 'd5'])['out'].include?('归 workspace#p001/t002/bbbbb1 的 N（还没有）'), 'question D names it')
  t.keys('F7')
  t.click_text(/d5 m1 /)
  own = n_of.('workspace#p001/t002/bbbbb1')
  t.wait_for('d5 for it', 60) { given.(own).any? }
  t.check(given.(own).first['text'].include?('待确认里有 1 项') && given.(repository).empty?, 'd5 alone, nothing for the repository\'s N', given.(own))
  puts 'ok an item alone in its task goes to its step\'s N'
  puts 'PASS nmk_pending_flow'
end
RUBY
