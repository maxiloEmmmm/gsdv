#!/bin/sh
# The 待确认 click flow of docs/nmk-v2.md §6 through the real TUI, socket, ledger and store writer
# with the fake provider v2 (tests/e2e/fixtures/nmk_provider_v2.rb); regression of §10.1 and
# pitfall 33. Behaviour is asserted on the ledger, the journal and the fake agents' `.inputs`;
# the screen only proves the detail panel renders (§10.14):
#   1. a click on d1 makes it NS Main's focus, starts the main dialogue, pastes d1 with its
#      context and the closing prompt exactly once (a second click on d1 sends nothing), shows
#      the main dialogue and d1's detail panel;
#   2. a click on d2 moves the focus; the main dialogue gets d2 once; answering the older d1 is
#      refused and d1 stays pending;
#   3. the main dialogue answers d2 when the user types "done": d2 leaves the list and its
#      asker m1 gets the answer by mail;
#   4. "done" typed into an N reaches the N and changes nothing in the ledger;
#   5. two items clicked while the main dialogue still starts: only the last one is pasted, what
#      the user typed meanwhile arrives too; the first stays pending.
# Example: tests/e2e/third_party/nmk_pending_flow.sh [path/to/gsdv]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')

LEDGER = {agents: {'n1' => {ns: 'main', role: 'n', label: 'ui'}, 'm1' => {ns: 'main', role: 'm', label: 'alpha'}},
          serials: {n: 1, m: 1}}

NmkV2Tui.run('pending-flow', LEDGER) do |t|
  t.start
  # The asker: m1 puts two questions on the pending list.
  t.open('m1')
  detail = File.join(t.run_dir, 'detail.md')
  File.write(detail, "用户上次说过只要 CSV。\n")
  row = t.run('m1', ['ask', '导出要不要支持 Excel？', '--option', '只要 CSV', '--option', 'CSV 和 Excel',
                     '--recommend', '只要 CSV', '--detail-file', detail])
  t.check(row['status'].zero?, 'm1 asks d1', row)
  t.check(t.run('m1', ['ask', '列名用中文还是英文？'])['status'].zero?, 'm1 asks d2')
  t.saved('d1 and d2 pending') { |l| %w[d1 d2].all? { |id| l.dig('questions', id, 'state', 'state') == 'pending' } }
  # The main dialogue's typed lines (pastes submitted with Enter) that carry `text`.
  got = ->(text) { t.rows('c-main', '.inputs').count { |r| r['via'] == 'terminal' && r['text'].include?(text) } }

  # 1. Click d1: focus, the main dialogue resumes and gets d1 once, the detail panel opens.
  t.keys('F7')
  t.click_text(/d1 m1 /)
  t.saved('focus d1') { |l| l.dig('ns', 'main', 'focus') == 'd1' }
  t.wait_for('c-main got d1', 60) { got.('这是待确认 d1：导出要不要支持 Excel？').positive? }
  text = t.rows('c-main', '.inputs').find { |r| r['text'].include?('这是待确认 d1') }['text']
  ['提问者：m1', '选项：只要 CSV / CSV 和 Excel', '推荐：只要 CSV', '说明：用户上次说过只要 CSV。',
   '用户回复 done 时执行 `gsdv nmk answer d1 <结论>`，只处理这一项'].each do |part|
    t.check(text.include?(part), "d1 text has #{part}", text)
  end
  t.find_text('Awaiting reply d1')
  t.find_text('导出要不要支持 Excel？')
  t.find_text('Main · Main dialogue (c-main)')
  t.wait_for('journal: d1 sent') { t.events('pending').any? { |r| r['question'] == 'd1' && r['sent'] } }
  t.click_text(/d1 m1 /)
  t.wait_for('journal: second click') { t.events('pending').count { |r| r['question'] == 'd1' } == 2 }
  sleep 2
  t.check(got.('这是待确认 d1') == 1, 'd1 pasted exactly once', t.rows('c-main', '.inputs'))
  t.check(t.events('pending').last['sent'] == false, 'the second click sends nothing', t.events('pending'))
  puts 'ok a click focuses d1, resumes the main dialogue, pastes d1 once, opens its detail'

  # 2. Click d2: the focus moves; answering the older d1 is refused.
  t.click_text(/d2 m1 /)
  t.saved('focus d2') { |l| l.dig('ns', 'main', 'focus') == 'd2' }
  t.wait_for('c-main got d2', 60) { got.('这是待确认 d2：列名用中文还是英文？').positive? }
  t.find_text('Awaiting reply d2')
  row = t.run('c-main', ['answer', 'd1', '只要 CSV'])
  t.check(!row['status'].zero?, 'answering the older d1 is refused', row)
  t.check(t.ledger.dig('questions', 'd1', 'state', 'state') == 'pending', 'd1 stays pending')
  sleep 1
  t.check(got.('这是待确认 d2') == 1 && got.('这是待确认 d1') == 1, 'each item pasted once', t.rows('c-main', '.inputs'))
  puts 'ok the last click wins; the older item cannot be answered'

  # 3. The user says done: the main dialogue answers d2, d2 leaves the list, m1 gets the answer.
  File.write(t.peer('c-main', '.on-line.new'), ['answer', 'd2', '列名用中文'].to_json)
  File.rename(t.peer('c-main', '.on-line.new'), t.peer('c-main', '.on-line'))
  t.keys('done', 'Enter')
  t.wait_for('c-main got done') { t.rows('c-main', '.inputs').any? { |r| r['via'] == 'terminal' && r['text'] == 'done' } }
  t.saved('d2 answered') { |l| l.dig('questions', 'd2', 'state', 'state') == 'answered' }
  t.check(t.rows('c-main', '.runs').last['status'].zero?, 'answer d2 accepted', t.rows('c-main', '.runs').last)
  ledger = t.saved('mail to m1') { |l| (l['mail'] || []).any? { |m| m['m'] == 'm1' && m['text'].include?('d2 answered: 列名用中文') } }
  t.check(ledger.dig('ns', 'main', 'focus').nil?, 'the focus is cleared', ledger['ns'])
  t.check(ledger.dig('questions', 'd1', 'state', 'state') == 'pending', 'd1 still pending')
  t.wait_for('d2 leaves the list') { !t.screen.include?('d2 m1 ') }
  File.delete(t.peer('c-main', '.on-line'))
  puts 'ok done: the main dialogue answers, the item leaves, the asker gets mail'

  # 4. "done" typed into an N changes nothing.
  questions = t.ledger['questions']
  mail = t.ledger['mail']
  t.open('n1')
  t.keys('done', 'Enter')
  t.wait_for('n1 got done') { t.rows('n1', '.inputs').any? { |r| r['via'] == 'terminal' && r['text'] == 'done' } }
  sleep 2
  t.check(t.ledger['questions'] == questions && t.ledger['mail'] == mail, 'an N "done" changes no question or mail')
  t.check(t.rows('c-main', '.inputs').count { |r| r['text'] == 'done' } == 1, 'the main dialogue got no second done')
  puts 'ok done typed into an N changes nothing in the ledger'

  # 5. Two clicks before the main dialogue reads keys: only the second item is pasted.
  # The fake CLI waits for <peer>.hold to go before it leaves canonical mode.
  t.restart
  t.wait_for('m1 idle again') { t.pids('m1').any? }
  t.open('m1') unless t.alive?(t.pids('m1').last)
  t.check(t.run('m1', ['ask', '要不要分页？'])['status'].zero?, 'm1 asks d3')
  t.saved('d3 pending') { |l| l.dig('questions', 'd3', 'state', 'state') == 'pending' }
  File.write(t.peer('c-main', '.hold'), '')
  launches = t.pids('c-main').size
  seen = t.rows('c-main', '.inputs').size
  t.keys('F7')
  t.click_text(/d1 m1 /)
  t.wait_for('c-main starting') { t.pids('c-main').size > launches }
  t.saved('focus d1') { |l| l.dig('ns', 'main', 'focus') == 'd1' }
  t.keys('-l', 'hi ')
  t.click_text(/d3 m1 /)
  t.saved('focus d3') { |l| l.dig('ns', 'main', 'focus') == 'd3' }
  t.check(t.rows('c-main', '.inputs').size == seen, 'nothing written while the CLI starts')
  File.delete(t.peer('c-main', '.hold'))
  t.wait_for('c-main got d3', 60) { got.('这是待确认 d3：要不要分页？').positive? }
  sleep 2
  fresh = t.rows('c-main', '.inputs').drop(seen).map { |r| r['text'] }
  t.check(fresh.size == 1 && fresh.first.start_with?('hi 这是待确认 d3') && !fresh.first.include?('d1'), 'only d3 pasted, after what the user typed', fresh)
  t.check(t.ledger.dig('questions', 'd1', 'state', 'state') == 'pending', 'd1 stays pending')
  puts 'ok two clicks while the main dialogue starts: only the last is pasted'
  puts 'PASS nmk_pending_flow'
end
RUBY
