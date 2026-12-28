#!/bin/sh
# 待确认 items go to the agent that answers them (docs/nmk-v2.md §6), through the real TUI, socket,
# ledger and store writer with the fake provider v2 (tests/e2e/fixtures/nmk_provider_v2.rb).
# Asserted on the ledger, the journal and the fake agents' `.inputs`:
#   1. begun without an agent (a menu, an older ledger with plain words) and no N at all: a click on d1
#      creates the task's N and opens it; it gets every item of the task (d1, d2) in one line, not d3
#      (about no document) nor d5 (of another task); the main dialogue is not started; the file says
#      how to work through them;
#   2. another click on them, or on the N, brings nothing again; of a new item d4 only that one;
#      after a restart of gsdv the same session gets nothing again, and a click before the lease check answered waits for it;
#   3. the N answers its own, not d3 and not d5; the asker gets the mail;
#   4. d6 on another step, which has an N of its own: it goes to the task's N all the same;
#   5. a click on the NS gives its main dialogue d3; it may answer the items of its N;
#   6. d5 of a task without an N goes to the repository's N, the nearest there is;
#   7. the repository's N activates a task: what is asked about its steps comes to it, item after item,
#      also about the step with an N of its own, and no N appears; another N edits one step: what is
#      asked about that step from then on is its, the rest and the earlier item stay; it activates the
#      task again (no mail to the M): the new items of both steps are its;
#   8. an N that is not running and resumes slowly (it reads keys seconds before its prompt): the click
#      starts it with the items in its first prompt, nobody presses Enter; an item clicked while it is
#      still starting is typed and submitted once it is at its prompt; of a running one that loses an
#      Enter the line is submitted all the same, and when it stays there a toast says so.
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
              'gsdv-spec/ps/p001.shop/t002.task-import.md' => "# 导入\n\n导入订单。\n\n#{STEP.('bbbbb1', '导入CSV')}",
              'gsdv-spec/ps/p001.shop/t003.task-report.md' => "# 报表\n\n报表。\n\n#{STEP.('ccccc1', '日报')}\n#{STEP.('ccccc2', '周报')}")
  t.start
  t.baseline
  t.open('m1')
  changes = %w[aaaaa1 bbbbb1 aaaaa2 ccccc1 ccccc2].map do |step|
    row = t.run('m1', ['start', "workspace#p001/#{{'a' => 't001', 'b' => 't002', 'c' => 't003'}[step[0]]}/#{step}"])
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
  given = ->(id) { t.rows(id, '.inputs').select { |row| %w[argv terminal].include?(row['via']) && row['text'].include?('待确认里有') } }
  answered = ->(id) { t.ledger.dig('questions', id, 'state', 'state') == 'answered' }

  # 1.
  t.keys('F7')
  t.click_text(/d1 (in talk )?m1 /)
  # The N of a document, once the ledger has it. Example: n_of.('workspace#p001/t001') -> "n2".
  n_of = lambda do |node|
    t.saved("the N of #{node}") { |l| l['agents'].any? { |_, agent| agent['node'] == node } }['agents'].find { |_, agent| agent['node'] == node }.first
  end
  n = n_of.('workspace#p001/t001')
  t.wait_for('its items', 60) { given.(n).any? }
  text = given.(n).first['text']
  ['待确认里有 2 项', '### d1 要不要支持 Excel？', "提问者：m1；变更 #{changes[0]}；文档 workspace#p001/t001/aaaaa1（", '选项：只要 CSV / CSV 和 Excel',
   '提问者的推荐：只要 CSV', '说明：用户上次说过只要 CSV。', '提交：`gsdv nmk answer d1 <结论>`', '### d2 列名用中文还是英文？',
   '按 gsdv-ask-me 技能', '不等用户说 done', '`questions --mine`'].each { |part| t.check(text.include?(part), "the file has #{part}", text) }
  t.check(!text.include?('d3') && !text.include?('几个 step') && !text.include?('这一项刚才在'), 'd3 is about no document; one step', text)
  t.find_text(/task · export \(#{n}\)/)
  t.saved('told') { |l| l.dig('agents', n, 'told') == %w[d1 d2] }
  t.check(t.pids('c-main').empty?, 'the main dialogue has nothing to do with it')
  row = t.events('pending').last
  t.check(row.values_at('agent', 'questions', 'origin') == [n, %w[d1 d2], 'desktop'], 'journal', row)
  puts 'ok dispatched by nobody, no N: a click creates the task\'s N, with every item of the task'

  # 2.
  t.keys('F7')
  t.click_text(/d2 (in talk )?m1 /)
  t.find_text(/task · export \(#{n}\)/)
  sleep 1.5
  t.check(given.(n).size == 1, 'nothing twice', given.(n))
  ask.('分隔符用什么？', '--change', changes[0])
  ask.('导入要不要去重？', '--change', changes[1])
  t.saved('d4 d5 pending') { |l| l.dig('questions', 'd5', 'state', 'state') == 'pending' }
  t.keys('F7')
  t.tab('main', 'N')
  t.open_doc_n('main', 'export')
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
  t.keys('F7')
  t.tab('main', 'N')
  t.unfold('export')
  t.open_doc_n('main', '导出重试')
  step = n_of.('workspace#p001/t001/aaaaa2')
  t.wait_for('it runs', 60) { t.pids(step).any? }
  ask.('重试几次？', '--change', changes[2])
  t.saved('d6 pending') { |l| l.dig('questions', 'd6', 'state', 'state') == 'pending' }
  t.keys('F7')
  t.click_text(/d6 m1 /)
  t.wait_for('d6 for the task', 60) { given.(n).size == 3 }
  text = given.(n).last['text']
  t.check(text.include?('待确认里有 1 项') && text.include?('文档 workspace#p001/t001/aaaaa2（') && given.(step).empty?, 'd6 alone, not for its step\'s N', text)
  t.check(t.run(step, ['questions', '--mine'])['out'].scan(/^d\d+/).empty? && t.run(n, ['questions', '--mine'])['out'].scan(/^d\d+/) == %w[d2 d4 d6], 'whose they are')
  row = t.run(step, ['answer', 'd4', '逗号'])
  t.check(row['status'] == 1 && row['err'].include?("d4 is answered by #{n}"), 'not that of another step', row)
  t.check(t.run(step, ['answer', 'd6', '三次'])['status'].zero?, 'the step\'s N may answer what is about its step')
  t.check(t.run(n, ['answer', 'd4', '逗号'])['status'].zero?, 'd4 answered')
  t.saved('d4 d6 answered') { %w[d4 d6].all?(&answered) }
  puts 'ok several steps of a task: one N, also when a step has its own'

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
  t.wait_for('d5 for it', 60) { given.(repository).any? }
  t.check(given.(repository).first['text'].include?('待确认里有 1 项') && given.(repository).first['text'].include?('### d5 '), 'd5 alone', given.(repository))
  t.check(t.run('c-main', ['question', 'd5'])['out'].include?("归 #{repository}"), 'question D names it')
  puts 'ok a task without an N: the nearest N above it'

  # 7.
  report = 'workspace#p001/t003'
  ns = -> { t.ledger['agents'].count { |_, agent| agent['role'] == 'n' } }
  # Ask on a change, click the new item; the agent that has it then. Example: clicked.('日报？', c4) -> "n3".
  clicked = lambda do |text, change|
    ask.(text, '--change', change)
    id = t.saved(text) { |l| l['questions'].any? { |_, one| one['text'] == text } }['questions'].find { |_, one| one['text'] == text }.first
    t.keys('F7')
    t.click_text(/#{id} m1 /)
    [id, t.saved("#{id} in talk") { |l| l['agents'].any? { |_, agent| agent['told'].to_a.include?(id) } }['agents'].find { |_, agent| agent['told'].to_a.include?(id) }.first]
  end
  t.unfold('report')
  t.open_doc_n('main', '日报')
  own = n_of.("#{report}/ccccc1")
  t.wait_for('it runs', 60) { t.pids(own).any? }
  mails = t.ledger['mail'].to_a.size
  row = t.run(repository, ['activate', report])
  t.check(row['status'].zero? && row['out'].include?('本来就在做') && !row['out'].include?('收到'), 'activate', row)
  ledger = t.saved('dispatched') { |l| l.dig('dispatched', report, 'all', 'by') == repository }
  t.check(ledger['mail'].to_a.size == mails, 'its M has the steps already', ledger['mail'].last)
  count = ns.()
  daily, who = clicked.('日报几点发？', changes[3])
  t.check(who == repository, 'the first', who)
  _, who = clicked.('周报哪天发？', changes[4])
  t.check(who == repository && ns.() == count && given.(own).empty?, 'the second, no new N', [who, ns.(), count])
  puts 'ok the N that activated the task gets what is asked about its steps, one after the other'

  old = File.join(t.run_dir, 'old.md')
  new = File.join(t.run_dir, 'new.md')
  File.write(old, "周报。\n")
  File.write(new, "周报，按周汇总。\n")
  row = t.run(n, ['spec', 'edit', "#{report}/ccccc2", '--old-file', old, '--new-file', new, '--why', 'E2E'])
  t.check(row['status'].zero?, 'spec edit', row)
  t.saved('the step sent out') { |l| l.dig('dispatched', "#{report}/ccccc2", 'own', 'by') == n }
  _, who = clicked.('周报要图吗？', changes[4])
  t.check(who == n, 'asked after the edit', who)
  _, who = clicked.('日报要图吗？', changes[3])
  t.check(who == repository && t.ledger['agents'][repository]['told'].include?(daily), 'the other step and the earlier item stay', who)
  row = t.run(n, ['activate', report])
  t.check(row['status'].zero?, 'activate again', row)
  [['日报给谁？', 3], ['周报给谁？', 4]].each do |text, change|
    _, who = clicked.(text, changes[change])
    t.check(who == n, "#{text} after it", who)
  end
  t.check(t.run(repository, ['answer', daily, '九点'])['status'].zero? && ns.() == count, 'the earlier one is still its', ns.())
  puts 'ok another N sends a step, then the task out again: what is asked from then on is its'

  # 8.
  asked = lambda do |text|
    ask.(text, '--change', changes[4])
    t.saved(text) { |l| l['questions'].any? { |_, one| one['text'] == text } }['questions'].find { |_, one| one['text'] == text }.first
  end
  cold = asked.('冷启动吗？')
  t.trigger(n, '.slow', '6')
  t.restart
  sizes = given.(n).size
  turns = t.events('busy').count { |event| event['agent'] == n }
  t.keys('F7')
  t.click_text(/#{cold} m1 /)
  t.wait_for('it starts', 60) { t.pids(n).size.positive? && File.exist?(t.peer(n, '.json')) && t.alive?(t.pids(n).last) }
  early = asked.('还在启动吗？')
  t.keys('F7')
  t.click_text(/#{early} m1 /)
  t.check(given.(n).size == sizes, 'not at its prompt yet', given.(n).last)
  first = t.wait_for('the first item', 60) { given.(n)[sizes] }
  t.check(first['via'] == 'argv' && first['shown'].match?(%r{\ARead this first: /\S+/say/#{n}-#{cold}\.md\z}), 'in the prompt it was started with', first)
  second = t.wait_for('the second item', 60) { given.(n)[sizes + 1] }
  t.check(second['via'] == 'terminal' && second['shown'].match?(%r{\ARead this first: /\S+/say/#{n}-#{early}\.md\z}), 'typed alone and submitted', second)
  t.saved('both told') { |l| [cold, early].all? { |id| l.dig('agents', n, 'told').include?(id) } }
  t.wait_for('a turn for each', 30) { t.events('busy').count { |event| event['agent'] == n } >= turns + 2 }
  t.wait_for('idle', 30) { !t.busy?(n) }
  puts 'ok a slow start: the item it is started for is its first prompt, one clicked meanwhile follows by itself'

  t.trigger(n, '.deaf', '1')
  lost = asked.('丢了一次回车？')
  t.click_text(/#{lost} m1 /)
  t.wait_for('the item after a lost Enter', 30) { given.(n).size == sizes + 3 }
  t.saved('it is told') { |l| l.dig('agents', n, 'told').include?(lost) }
  t.wait_for('idle', 30) { !t.busy?(n) }
  t.trigger(n, '.deaf', '9')
  deaf = asked.('一直没有反应？')
  t.click_text(/#{deaf} m1 /)
  t.find_text(/#{n}：发给它的/)
  t.check(given.(n).size == sizes + 3 && !t.ledger.dig('agents', n, 'told').include?(deaf), 'not told', given.(n).last)
  t.trigger(n, '.deaf', '0')
  t.keys('Enter')
  t.wait_for('the user submits it', 30) { given.(n).size == sizes + 4 }
  puts 'ok a lost Enter goes again; a line that starts no turn is named in a toast'
  puts 'PASS nmk_pending_flow'
end
RUBY
