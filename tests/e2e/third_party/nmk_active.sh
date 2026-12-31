#!/bin/sh
# A document is worked on once the user begins it (docs/nmk-workflow.md 「一份文档激活没有」), through
# the real TUI, socket, ledger and loads with the fake provider v2:
#   1. an inactive step: its M gets no mail, sees it in `docs` as 未激活, `start` is refused;
#   2. a step without an acceptance case cannot be begun: `activate` on it, and on a task with no other
#      step, is refused and changes nothing; `activate` on a task: one mail with the steps that have
#      one, the reply names the other, which stays inactive as "No acceptance case" (`start` refused, no
#      mail) and goes to the M by itself once its case is written; a step added later goes to the M at
#      once, one without a case does not;
#   3. `deactivate`: the open change stops, its question is withdrawn, `ask`, `result` and `declare` are
#      refused; `activate` on the one step goes on with it, the other stays inactive;
#   4. the menu of the task's row begins and stops it; a 待确认 item given to its agent reads "in talk";
#   5. a row taken off tab N by its menu: its N stops, only the ticked box shows it, the menu there puts it
#      back and its N goes on in the same session; `unlist` / `relist` in a dialogue; refused with an open
#      change or for a document that is not the N's; a direct commit leaves it off, `activate` brings it
#      back;
#   6. the ledger of an older gsdv: nothing is active, the open change stops, its question goes, its M
#      is not started.
# Example: tests/e2e/third_party/nmk_active.sh [path/to/gsdv]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')
require File.expand_path('tests/e2e/fixtures/sgr_cells.rb')

TASK = 'workspace#p001/t001'
LEDGER = {doc_active: {workspace: false}, doc_owner: {'workspace#p001' => 'm1'},
          agents: {'m1' => {ns: 'main', role: 'm', label: 'alpha'}}, branches: {repos: {'' => 'main'}}, serials: {m: 1}}

NmkV2Tui.run('active', LEDGER) do |t|
  t.add_files('gsdv-spec/ps/p001.shop/t001.task-export.md' => "# export\n\n导出。\n\n## [ ]aaaaa1 导出 CSV\n\n导出。\n\n### 需要验证如下\n#### 导出 case\n可用。\n")
  mail = ->(ledger = t.ledger) { ledger.fetch('mail', []).select { |row| row['m'] == 'm1' } }
  state = -> { JSON.parse(t.run('c-main', ['--json', 'changes'])['out'])['changes'].to_a.to_json }
  t.add_files('gsdv-spec/ps/p001.shop/t002.task-draft.md' => "# draft\n\n草稿。\n\n## [ ]bbbbb1 只有想法\n\n想法。\n")
  t.start
  t.baseline
  t.open('c-main')
  file = File.join(t.run_dir, 'step.md')
  File.write(file, "重试。\n\n### 需要验证如下\n#### 重试 case\n可用。\n")
  add = ->(title) { t.run('c-main', ['spec', 'add-step', TASK, '--title', title, '--file', file, '--why', 'E2E']) }

  row = add.('失败重试')
  step = row['out'][%r{#{TASK}/[0-9a-z]{6}}]
  t.check(row['status'].zero? && step && row['out'].include?("#{step} 未激活：M 看得到，不会开工") && !row['out'].include?('→ m1'), 'the reply', row)
  sleep 1
  t.check(mail.().empty?, 'no mail', mail.())
  t.open('m1')
  docs = t.run('m1', ['docs'])['out']
  t.check(docs.include?("#{step}「失败重试」 · 归 m1（继承自 workspace#p001） · 未激活"), 'm1 sees it', docs)
  row = t.run('m1', ['start', step])
  t.check(row['status'] == 1 && row['err'].include?("#{step} 未激活"), 'start is refused', row)
  t.check(t.run('m1', ['todo'])['out'].include?('没开工 0') && t.run('c-main', ['todo'])['out'].include?('未激活 3'), 'no work of m1')
  puts 'ok inactive: no mail, m1 sees it, start refused'

  # Without an acceptance case nothing begins.
  said = t.ledger['doc_active']
  plain = File.join(t.run_dir, 'plain.md')
  File.write(plain, "先写说明。\n")
  bare = t.run('c-main', ['spec', 'add-step', TASK, '--title', '还没想好', '--file', plain, '--why', 'E2E'])['out'][%r{#{TASK}/[0-9a-z]{6}}]
  {bare => '「还没想好」', 'workspace#p001/t002' => '「只有想法」'}.each do |node, title|
    row = t.run('c-main', ['activate', node])
    t.check(row['status'] == 1 && row['err'].include?("#{title}还没有验收 case，不能激活；先写上再激活"), "activate #{node}", row)
  end
  sleep 1
  t.check(t.ledger['doc_active'] == said && mail.().empty?, 'nothing changed', t.ledger['doc_active'])
  puts 'ok no acceptance case: a step and a task with only such steps are not begun'

  row = t.run('c-main', ['activate', TASK])
  t.check(row['status'].zero? && row['out'].include?('m1 收到 2 个 step') && row['out'].include?('「还没想好」还没有验收 case，先不开工'), 'activate', row)
  ledger = t.saved('the mail') { |l| mail.(l).size == 1 }
  t.check(ledger['doc_active'].except('shop') == {'workspace' => false, TASK => true} && mail.(ledger)[0]['text'].include?("用户说 #{TASK} 开始做"), 'what is kept', ledger['doc_active'])
  row = t.run('m1', ['start', step])
  t.check(row['status'].zero? && row['out'].include?('c1'), 'start', row)
  row = add.('后来加的')
  later = row['out'][%r{#{TASK}/[0-9a-z]{6}}]
  t.check(row['out'].include?("文档变更 #{later} → m1"), 'a later step goes to m1 at once', row)
  row = t.run('m1', ['start', bare])
  t.check(row['status'] == 1 && row['err'].include?('还没有验收 case'), 'no start without a case', row)
  t.check(t.run('c-main', ['docs'])['out'].include?("#{bare}「还没想好」 · 归 m1（继承自 workspace#p001） · 未激活（缺验收 case）"), 'docs say why')
  t.check(mail.().none? { |one| one['text'].include?('还没想好') }, 'm1 is not told', mail.())
  t.keys('F7')
  t.tab('main', 'N')
  t.unfold('export')
  t.find_text(/还没想好 +No acceptance case/)
  t.click_text(/▾ export/)
  t.find_text(/▸ export/)
  t.keys('F7')
  written = File.join(t.run_dir, 'written.md')
  File.write(written, "先写说明。\n\n### 需要验证如下\n#### 想好 case\n可用。\n")
  row = t.run('c-main', ['spec', 'edit', bare, '--old-file', plain, '--new-file', written, '--why', 'E2E'])
  t.check(row['status'].zero? && row['out'].include?("文档变更 #{bare} → m1"), 'its first case begins it', row)
  t.saved('told now') { |l| mail.(l).any? { |one| one['text'].include?('还没想好') } }
  File.write(plain, "又一个说明。\n")
  row = t.run('c-main', ['spec', 'add-step', TASK, '--title', '又一个', '--file', plain, '--why', 'E2E'])
  t.check(row['out'].include?('还没有验收 case：不会开工') && !row['out'].include?('→ m1'), 'one added without a case waits', row)
  puts 'ok activate on the task: one mail, what comes later too'

  row = t.run('m1', ['declare', 'k1', 'c1'])
  t.check(row['status'].zero?, 'declare', row)
  shown = t.run('m1', ['--as', 'k1', 'change', 'c1'])['out']
  t.check(shown.match?(%r{快照 plan 0：gsdv-spec/ps/p001\.shop/t001\.task-export\.md @ (\h{7})\S*\n  先读上面的：gsdv-spec/r001\.root\.md @ \1 → gsdv-spec/ps/p001\.shop/root\.md @ \1$}), 'k1 sees what stands above its step', shown)
  row = t.run('m1', ['--as', 'k1', 'ask', '要 CSV 吗？', '--change', 'c1'])
  t.check(row['status'].zero?, 'ask', row)
  t.saved('d1 pending') { |l| l.dig('questions', 'd1', 'state', 'state') == 'pending' }
  row = t.run('c-main', ['deactivate', TASK])
  t.check(row['status'].zero? && row['out'].include?('c1 停手'), 'deactivate', row)
  ledger = t.saved('c1 stopped') { |l| l.dig('changes', 'c1', 'paused_at') }
  t.check(ledger.dig('questions', 'd1', 'state', 'state') == 'withdrawn' && mail.(ledger).last.values_at('kind', 'change') == ['paused', 'c1'], 'question and mail', [ledger['questions'], mail.(ledger)])
  t.check(t.run('m1', ['inbox'])['out'].include?('叫醒 k1') && t.run('m1', ['--as', 'k1', 'inbox'])['out'].include?('[停手]'), 'm1 stops k1')
  [['--as', 'k1', 'ask', '还要吗？', '--change', 'c1'], ['--as', 'k1', 'result', '好了', '--change', 'c1'], ['declare', 'k1', 'c1']].each do |argv|
    row = t.run('m1', argv)
    t.check(row['status'] == 1 && row['err'].include?('未激活'), "#{argv[-3..].join(' ')} is refused", row)
  end
  t.check(t.run('c-main', ['changes'])['out'].include?('未激活'), 'its state', t.run('c-main', ['changes']))
  row = t.run('c-main', ['activate', step])
  t.check(row['out'].include?('m1 收到 1 个 step'), 'one step', row)
  ledger = t.saved('c1 goes on') { |l| !l.dig('changes', 'c1').key?('paused_at') }
  t.check(mail.(ledger).last['text'].include?('（c1 停着，接着做）'), 'the mail says so', mail.(ledger).last)
  t.check(t.run('m1', ['declare', 'k1', 'c1'])['status'].zero? && t.run('m1', ['start', later])['err'].include?('未激活'), 'only that step')
  puts 'ok deactivate stops the change, activate on one step goes on with it'

  t.keys('F7')
  t.tab('main', 'N')
  # The closed task says nothing of its inactive step.
  t.check(t.find_text(/▸ export .*>_/)[2] !~ /Inactive/, 'closed', t.screen)
  t.unfold('export')
  t.find_text(/后来加的 +Inactive/)

  # Where work is has a color of its own; 「仅未激活」 leaves the steps not begun under their documents.
  ink = lambda do |title, word|
    row = t.find_text(/#{title} .*#{word}/)[1]
    SgrCells.word_inks(t.screen_inks.lines[row - 1], word)[:word].first
  end
  inks = [ink.('后来加的', 'Inactive'), ink.('失败重试', 'Developing')]
  t.check(inks == [[196, 181, 253], [96, 165, 250]], 'violet before it is begun, blue while a K works on it', inks)
  upper = -> { t.screen.split('Pending (').first }
  box = /\[ \] Inactive only \((\d+)\)/
  count = t.find_text(box)[2][box, 1].to_i
  t.click_text(box, offset: 1)
  t.find_text('[✓] Inactive only')
  t.unfold('draft')
  t.find_text(/只有想法 +Inactive/)
  t.check(upper.().scan(/ Inactive +>_/).size == count, 'it counts them', [count, t.screen])
  t.check(%w[失败重试 docs/].none? { |text| upper.().include?(text) }, 'what is begun does not show', t.screen)
  t.click_text('[✓] Inactive only', offset: 1)
  t.find_text(/失败重试 +Developing/)
  t.find_text(/▾ draft/)
  t.click_text(/▾ draft/)
  puts 'ok 「仅未激活」 leaves the steps not begun; the states have their colors'

  x, y, = t.find_text(/ export +([●○◐] )?>_/)
  t.right_click(x + 2, y)
  t.click_text('Begin')
  t.saved('begun by the menu') { |l| l['doc_active'][TASK] == true && !l['doc_active'].key?(step) }
  t.find_text(/ export +Active +([●○◐] )?>_/)
  x, y, = t.find_text(/ export +Active +([●○◐] )?>_/)
  t.right_click(x + 2, y)
  t.click_text('Not now')
  t.saved('left alone by the menu') { |l| !l['doc_active'].key?(TASK) && l.dig('changes', 'c1', 'paused_at') }
  t.run('c-main', ['activate', TASK])
  t.saved('active again') { |l| l['doc_active'][TASK] == true }
  t.run('m1', ['--as', 'k1', 'ask', '第一件？', '--change', 'c1'])
  t.run('m1', ['--as', 'k1', 'ask', '第二件？', '--change', 'c1'])
  t.click_text(/d2 m1:k1 第一件？/)
  t.find_text(/d2 in talk m1:k1 第一件？/)
  t.find_text(/d3 in talk m1:k1 第二件？/)
  puts 'ok the menu of the row; both items in talk after one click'

  # What the user no longer cares about.
  draft = 'workspace#p001/t002'
  menu = lambda do |pattern, entry|
    x, y, = t.find_text(pattern)
    t.right_click(x + 2, y)
    t.click_text(entry)
  end
  menu.(/ export .*>_/, 'Remove from the N list')
  t.find_text('还有在途变更 c1')
  t.check(!t.ledger.key?('unlisted'), 'refused', t.ledger['unlisted'])
  t.open_doc_n('main', 'draft')
  n = t.saved('the N of draft') { |l| l['agents'].any? { |_, a| a['node'] == draft } }['agents'].find { |_, a| a['node'] == draft }.first
  t.wait_for('its session') { t.ledger.dig('agents', n, 'sessions') }
  session = t.ledger.dig('agents', n, 'sessions')
  row = t.run(n, ['unlist', TASK])
  t.check(row['status'] == 1 && row['err'].include?('不在你这份文档下面'), 'an N removes only its own', row)
  t.keys('F7')
  menu.(/ draft .*>_/, 'Remove from the N list')
  t.saved('off the list') { |l| l['unlisted'] == {'main' => [draft]} }
  t.wait_for('its N stopped') { t.events('stop').any? { |one| one['agent'] == n && one['reason'] == 'taken off the list' } }
  t.find_text('[ ] Show finished and removed (1)')
  t.check(!t.screen.split('Pending (').first.match?(/ draft .*>_/), 'its row is gone', t.screen)
  t.click_text('[ ] Show finished and removed', offset: 1)
  menu.(/ Root \/ draft .*Removed.*>_/, 'Put back in the list')
  t.saved('back') { |l| !l.key?('unlisted') }
  t.open_doc_n('main', 'draft')
  t.wait_for('the N goes on') { t.events('start').count { |one| one['agent'] == n } == 2 }
  t.check(t.ledger.dig('agents', n, 'sessions') == session, 'the same session', t.ledger.dig('agents', n))
  t.keys('F7')
  puts 'ok the menu takes a row off tab N and puts it back, its N in the same session'

  # 「仅活跃」 and 「仅未激活」 take each other's place.
  t.click_text(/\[ \] Inactive only/, offset: 1)
  t.find_text('[✓] Inactive only')
  t.click_text(/\[ \] Running N only \(1\)/, offset: 1)
  t.find_text('[✓] Running N only (1)')
  t.find_text(/\[ \] Inactive only/)
  t.check(upper.().match?(/ draft +● >_/) && !upper.().include?('export'), 'only the running N', t.screen)
  t.click_text(/\[ \] Inactive only/, offset: 1)
  t.find_text('[✓] Inactive only')
  t.find_text('[ ] Running N only (1)')
  t.click_text('[✓] Inactive only', offset: 1)
  t.find_text(/ export .*>_/)
  puts 'ok one of the two boxes at a time'

  row = t.run('c-main', ['unlist', draft, TASK])
  t.check(row['status'].zero? && row['out'].include?("移除了 #{draft}「draft」") && row['out'].match?(/没移除 #{TASK}：.*c1：先说不做/), 'one of two', row)
  t.check(t.run('c-main', ['unlist', TASK])['status'] == 1, 'all refused')
  docs = t.run('c-main', ['docs'])['out']
  t.check(!docs.match?(/^ *#{draft}/) && docs.include?("已从 N 列表移除：#{draft}"), 'docs', docs)
  t.check(t.run('c-main', ['docs', '--all'])['out'].match?(/#{draft}「draft」.* · 已从 N 列表移除/), 'docs --all marks it')
  t.check(!t.run('c-main', ['todo'])['out'].include?('只有想法'), 'todo')
  t.check(t.run('c-main', ['relist', draft])['status'].zero?, 'relist')
  t.saved('listed again') { |l| !l.key?('unlisted') }
  t.run('c-main', ['unlist', draft])
  t.saved('off again') { |l| l['unlisted'] == {'main' => [draft]} }
  t.add_files('gsdv-spec/ps/p001.shop/t002.task-draft.md' => "# draft\n\n草稿。\n\n## [ ]bbbbb1 只有想法\n\n想法。\n\n### 需要验证如下\n#### 想法 case\n可用。\n")
  t.keys('-l', "\e[I")
  t.wait_for('the commit is seen') { !t.run('c-main', ['docs', '--all'])['out'].match?(/只有想法.*缺验收/) }
  t.check(t.ledger['unlisted'] == {'main' => [draft]}, 'a direct commit leaves it off', t.ledger['unlisted'])
  row = t.run('c-main', ['activate', draft])
  t.check(row['status'].zero?, 'begun', row)
  t.saved('it is back') { |l| !l.key?('unlisted') && l['doc_active'][draft] }
  puts 'ok unlist, relist and what brings a row back'

  # (Unread mail would start m1.)
  t.run('m1', ['inbox'])
  t.run('m1', ['--as', 'k1', 'inbox'])
  t.saved('read') { |l| mail.(l).all? { |one| one['read_m'] } }
  value = t.ledger
  value.delete('doc_active')
  t.stop
  runs = t.rows('m1', '.sessions').size
  File.write(t.ledger_path, JSON.pretty_generate(value))
  t.start
  ledger = t.saved('an older ledger') { |l| l.dig('changes', 'c1', 'paused_at') }
  t.check(%w[d2 d3].all? { |id| ledger.dig('questions', id, 'state', 'state') == 'withdrawn' }, 'its questions are gone', ledger['questions'])
  sleep 2
  t.check(t.rows('m1', '.sessions').size == runs, 'm1 is not started', t.rows('m1', '.sessions'))
  puts 'ok an older ledger: nothing is active, the open change stopped, its questions gone, no M started'
  puts 'PASS nmk_active'
end
RUBY
