#!/bin/sh
# 待确认 items go to the agent that answers them (docs/nmk-v2.md §6), through the real TUI, socket,
# ledger and store writer with the fake provider v2 (tests/e2e/fixtures/nmk_provider_v2.rb).
# Asserted on the ledger, the journal and the fake agents' `.inputs`:
#   1. a click on d1, about a step of task 导出 without any N, creates that task's N and opens it;
#      it gets every item of the task (d1, d2) in one line, not d3 (about no document) nor d5 (of
#      another task); the main dialogue is not started; the file says how to work through them;
#   2. another click on them, or on the N, brings nothing again; of a new item d4 only that one;
#      after a restart of gsdv the same session gets nothing again, and a click before the lease check answered waits for it;
#   3. the N answers its own, not d3 and not d5; the asker gets the mail; the NS's main dialogue may
#      answer them too; `questions --mine` lists what is each one's;
#   4. a click on the NS gives its main dialogue d3;
#   5. d5, whose task has no N, goes to the N of its repository once there is one.
# Example: tests/e2e/third_party/nmk_pending_flow.sh [path/to/gsdv]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')

STEP = ->(id, title) { "## [ ]#{id} #{title}\n\n#{title}。\n\n### 需要验证如下\n#### #{title} case\n可用。\n" }
LEDGER = {agents: {'m1' => {ns: 'main', role: 'm', label: 'alpha'}}, serials: {m: 1},
          branches: {repos: {'' => 'main'}}, doc_owner: {'workspace#p001' => 'm1'}}

NmkV2Tui.run('pending-flow', LEDGER) do |t|
  t.add_files('gsdv-spec/ps/p001.shop/t001.task-export.md' => "# 导出\n\n导出订单。\n\n#{STEP.('aaaaa1', '导出CSV')}",
              'gsdv-spec/ps/p001.shop/t002.task-import.md' => "# 导入\n\n导入订单。\n\n#{STEP.('bbbbb1', '导入CSV')}")
  t.start
  t.baseline
  t.open('m1')
  changes = %w[aaaaa1 bbbbb1].map do |step|
    row = t.run('m1', ['start', "workspace#p001/#{step == 'aaaaa1' ? 't001' : 't002'}/#{step}"])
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
  ledger = t.saved('the task\'s N') { |l| l['agents'].any? { |_, agent| agent['node'] == 'workspace#p001/t001' } }
  n = ledger['agents'].find { |_, agent| agent['node'] == 'workspace#p001/t001' }.first
  t.wait_for('its items', 60) { given.(n).any? }
  text = given.(n).first['text']
  ['待确认里有 2 项', '### d1 要不要支持 Excel？', "提问者：m1；变更 #{changes[0]}；文档 workspace#p001/t001/aaaaa1（", '选项：只要 CSV / CSV 和 Excel',
   '提问者的推荐：只要 CSV', '说明：用户上次说过只要 CSV。', '提交：`gsdv nmk answer d1 <结论>`', '### d2 列名用中文还是英文？',
   '按 gsdv-ask-me 技能', '不等用户说 done', '`questions --mine`'].each { |part| t.check(text.include?(part), "the file has #{part}", text) }
  t.check(!text.include?('d3'), 'd3 is about no document', text)
  t.find_text(/N export \(#{n}\)/)
  t.saved('told') { |l| l.dig('agents', n, 'told') == %w[d1 d2] }
  t.check(t.pids('c-main').empty?, 'the main dialogue has nothing to do with it')
  row = t.events('pending').last
  t.check(row.values_at('agent', 'questions', 'origin') == [n, %w[d1 d2], 'desktop'], 'journal', row)
  puts 'ok a click on an item opens its document\'s N, new here, with every item of the document'

  # 2.
  t.keys('F7')
  t.click_text(/d2 (in talk )?m1 /)
  t.find_text(/N export \(#{n}\)/)
  sleep 1.5
  t.check(given.(n).size == 1, 'nothing twice', given.(n))
  ask.('分隔符用什么？', '--change', changes[0])
  ask.('导入要不要去重？', '--change', changes[1])
  t.saved('d4 d5 pending') { |l| l.dig('questions', 'd5', 'state', 'state') == 'pending' }
  t.keys('F7')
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
  t.open('c-main')
  t.wait_for('d3 for the main dialogue', 60) { given.('c-main').any? }
  text = given.('c-main').first['text']
  t.check(text.include?('待确认里有 1 项') && text.include?('### d3 要不要再加一个 M？'), 'd3 alone', text)
  t.check(t.run('c-main', ['questions', '--mine'])['out'].scan(/^d\d+/) == %w[d3], 'its own')
  t.check(t.run('c-main', ['answer', 'd2', '中文'])['status'].zero?, 'the main dialogue may answer an item of its NS')
  t.saved('d2 answered') { answered.('d2') }
  puts 'ok an item about no document goes to the main dialogue'

  # 5.
  t.keys('F7')
  # The row of a repository with one project is the repository's.
  t.open_doc_n('main', 'workspace')
  ledger = t.saved('the repository\'s N') { |l| l['agents'].any? { |_, agent| agent['node'] == 'workspace' } }
  project = ledger['agents'].find { |_, agent| agent['node'] == 'workspace' }.first
  t.wait_for('d5 for it', 60) { given.(project).any? }
  text = given.(project).first['text']
  t.check(text.include?('待确认里有 1 项') && text.include?('### d5 导入要不要去重？'), 'd5 alone, d4 is the task\'s', text)
  t.check(t.run('c-main', ['question', 'd5'])['out'].include?("归 #{project}"), 'question D names it')
  puts 'ok an item goes to the nearest N above its document'
  puts 'PASS nmk_pending_flow'
end
RUBY
