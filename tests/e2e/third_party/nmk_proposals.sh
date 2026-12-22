#!/bin/sh
# NMK v2 main dialogue and document routing through the real TUI, socket and loads, with the
# fake provider v2 (docs/nmk-v2.md §1, §6, §11; docs/nmk-v2-pitfalls.md K, R, 33, 36):
#   1. proposals (new M, new N, bind, new NS) wait in 待确认; only the NS's focus (the item the
#      user clicked, set here in ledger.json across a restart) is answered, only by the main
#      dialogue: --yes runs it, --no changes nothing, a text answer is refused;
#   2. assign and document routing: a step inherits its task's M, a step-level assign overrides
#      it, an unowned node edited by the main dialogue becomes a "which M" 待确认 (an N bound to
#      several M adds to the same one), an N bound to one M sends it there; answering the
#      待确认 with an M assigns the node and mails the parked change; `assign` also mails the M
#      one list of the unfinished steps it takes over;
#   3. `m stop` of an M with open changes goes through a ConfirmStopM 待确认 and --yes stops its
#      process; an idle M stops at once; `m start` brings it back.
#   4. a plain agent (the workspace's Agents view, not an NMK role) runs `gsdv spec submit` on a
#      step no M owns while the workspace has several M: refused, the reply tells it to ask the
#      user which M; with `--m m2` the step goes to m2 (owner and request mail).
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')

SHOP = <<~MD
  # shop

  订单相关。

  ## [ ]aaaaa1 导出订单

  导出 CSV。

  ## [ ]bbbbb2 退款

  退款流程。
MD
MISC = <<~MD
  # misc

  杂项。

  ## [ ]ccccc3 日志

  记录日志。

  ## [ ]ddddd4 统计

  统计。

  ## [ ]eeeee5 告警

  告警规则。
MD

LEDGER = {agents: {'n1' => {ns: 'main', role: 'n', label: 'ui'}, 'n2' => {ns: 'main', role: 'n', label: 'multi'},
                   'm1' => {ns: 'main', role: 'm', label: 'alpha'}, 'm2' => {ns: 'main', role: 'm', label: 'beta'}},
          bindings: [{n: 'n2', m: 'm1'}, {n: 'n2', m: 'm2'}], branches: {repos: {'' => 'main'}},
          serials: {n: 2, m: 2}}

NmkV2Tui.run('proposals', LEDGER, 'NMK_FIXTURE_PLAIN_TURNS' => '1') do |t|
  t.add_files('gsdv-spec/ps/p001.shop/root.md' => "# app\n\n项目说明。\n",
              'gsdv-spec/ps/p001.shop/t001.task-shop.md' => SHOP,
              'gsdv-spec/ps/p001.shop/t002.task-misc.md' => MISC,
              'gsdv-spec/ps/p001.shop/t003.task-done.md' => "# done\n\n做完了。\n\n## [x]fffff6 旧的\n\n旧的。\n")
  files = File.join(t.run_dir, 'files')
  FileUtils.mkdir_p(files)
  # A spec edit by `id` of `node`, e.g. edit.call('n2', 'aaaaa1', '导出 CSV。', '导出 CSV 和 PDF。').
  edit = lambda do |id, node, old, new|
    old_path = File.join(files, "#{node}-old.md")
    new_path = File.join(files, "#{node}-new.md")
    File.write(old_path, old)
    File.write(new_path, new)
    t.run(id, ['spec', 'edit', node, '--old-file', old_path, '--new-file', new_path])
  end
  # Restart with NS `ns`'s focus on question `id` (the user clicked it); open its main dialogue.
  focus = lambda do |id, ns = 'main'|
    t.restart { |l| l['ns'][ns]['focus'] = id }
    t.open('c-main')
  end
  question = ->(ledger, id) { ledger.dig('questions', id) }

  t.start
  t.baseline
  t.open('c-main')

  # 1. Proposals wait in 待确认; only the focus is answered, only by the main dialogue.
  row = t.run('c-main', ['propose', 'm', 'gamma', '导出单独一个 M'])
  t.check(row['status'].zero? && row['out'].include?('已提议 d1') && row['out'].include?('新建 M「gamma」'), 'propose m', row)
  t.check(t.run('c-main', ['propose', 'n', 'spare', '备用'])['out'].include?('d2'), 'propose n')
  t.check(t.run('c-main', ['propose', 'bind', 'n1', 'm1', 'n1 的文档归 m1'])['out'].include?('d3'), 'propose bind')
  t.check(t.run('c-main', ['propose', 'ns', 'search', '搜索单独一块'])['out'].include?('d4'), 'propose ns')
  row = t.run('c-main', ['answer', 'd1', '--yes'])
  t.check(row['status'] == 1 && row['err'].include?('not the focus'), 'no focus: nothing is answerable', row)
  t.open('n1')
  row = t.run('n1', ['answer', 'd1', '--yes'])
  t.check(row['status'] == 1 && row['err'].include?('not a command of n1'), 'an N does not answer', row)
  row = t.run('n1', ['propose', 'm', 'x', 'y'])
  t.check(row['status'] == 1 && row['err'].include?('not a command of n1'), 'an N does not propose', row)
  ledger = t.saved('four proposals pending') { |l| question.(l, 'd4') }
  t.check(ledger['agents'].keys.sort == %w[c-main m1 m2 n1 n2], 'nothing created before a confirmation', ledger['agents'])

  focus.call('d1')
  row = t.run('c-main', ['answer', 'd2', '--yes'])
  t.check(row['status'] == 1 && row['err'].include?('d2 is not the focus; the user is on d1'), 'only the focus', row)
  row = t.run('c-main', ['answer', 'd1', '好'])
  t.check(row['status'] == 1 && row['err'].include?('takes --yes or --no'), 'a proposal takes a verdict', row)
  row = t.run('c-main', ['answer', 'd1', '--yes'])
  t.check(row['status'].zero? && row['out'].include?('新建了 m3'), 'confirm new M', row)
  t.saved('m3 created') { |l| l.dig('agents', 'm3', 'label') == 'gamma' && l.dig('questions', 'd1', 'state', 'state') == 'confirmed' }

  focus.call('d2')
  row = t.run('c-main', ['answer', 'd2', '--no', '先不要'])
  t.check(row['status'].zero? && row['out'].include?('已否决'), 'reject new N', row)
  ledger = t.saved('d2 rejected') { |l| l.dig('questions', 'd2', 'state', 'state') == 'rejected' }
  t.check(!ledger['agents'].key?('n3'), 'a rejected proposal creates nothing', ledger['agents'])

  focus.call('d3')
  row = t.run('c-main', ['answer', 'd3', '--yes'])
  t.check(row['status'].zero?, 'confirm bind', row)
  t.saved('n1 bound to m1') { |l| l.fetch('bindings', []).include?({'n' => 'n1', 'm' => 'm1'}) }

  focus.call('d4')
  row = t.run('c-main', ['answer', 'd4', '--yes'])
  t.check(row['status'].zero? && row['out'].include?('新建了 search'), 'confirm new NS', row)
  t.saved('NS search with its main dialogue') { |l| l.dig('ns', 'search') && l.dig('agents', 'c-search', 'role') == 'main' }
  puts 'ok proposals: confirm / reject / bind / new NS, only the focus, only the main dialogue'

  # 2. assign and document routing.
  row = t.run('c-main', ['assign', 'workspace#p001/t001', 'm1'])
  t.check(row['status'].zero? && row['out'].include?('归 m1') && row['out'].include?('2 个没完成的 step 已发信给它'), 'assign a task', row)
  row = t.run('c-main', ['assign', 'workspace#p001/t001/bbbbb2', 'm2'])
  t.check(row['status'].zero? && row['out'].include?('1 个没完成的 step'), 'assign a step of it to another M', row)
  # Again: bbbbb2 has its own owner now, so only aaaaa1 is listed; a finished task lists nothing.
  row = t.run('c-main', ['assign', 'workspace#p001/t001', 'm1'])
  t.check(row['out'].include?('1 个没完成的 step'), 'a more specific owner is respected', row)
  row = t.run('c-main', ['assign', 'workspace#p001/t003', 'm1'])
  t.check(row['status'].zero? && !row['out'].include?('没完成'), 'nothing unfinished: nothing listed', row)
  ledger = t.saved('the hand-over mails') { |l| l['mail'].to_a.count { |m| m['kind'] == 'assigned' } == 3 }
  first, second, third = ledger['mail'].select { |m| m['kind'] == 'assigned' }
  t.check(first['m'] == 'm1' && first['text'].include?('aaaaa1「导出订单」') && first['text'].include?('bbbbb2'), 'one mail lists both steps', first)
  t.check(second['m'] == 'm2' && second['text'].include?('bbbbb2') && !second['text'].include?('aaaaa1'), 'm2 gets its step', second)
  t.check(third['m'] == 'm1' && !third['text'].include?('bbbbb2'), 'm1 without bbbbb2', third)
  t.wait_for('m1 and m2 started for their mail', 60) { t.pids('m1').any? && t.pids('m2').any? }
  t.open('n2')
  row = edit.call('n2', 'aaaaa1', '导出 CSV。', '导出 CSV 和 PDF。')
  t.check(row['status'].zero? && row['out'].include?('文档变更 workspace#p001/t001/aaaaa1 → m1'), 'a step inherits its task\'s M', row)
  row = edit.call('n2', 'bbbbb2', '退款流程。', '退款流程，含部分退款。')
  t.check(row['status'].zero? && row['out'].include?('文档变更 workspace#p001/t001/bbbbb2 → m2'), 'a step-level assign overrides', row)
  row = edit.call('c-main', 'ccccc3', '记录日志。', '记录访问日志。')
  t.check(row['status'].zero? && row['out'].include?('已进待确认 d5'), 'unowned node from the main dialogue -> 待确认', row)
  ledger = t.saved('d5 asks which M') { |l| l.dig('questions', 'd5', 'kind', 'kind') == 'route' }
  t.check(question.(ledger, 'd5')['ns'] == 'main' && question.(ledger, 'd5')['text'].include?('交给哪个 M'), 'd5', question.(ledger, 'd5'))
  t.open('n1')
  row = edit.call('n1', 'ddddd4', '统计。', '统计 PV。')
  t.check(row['status'].zero? && row['out'].include?('文档变更 workspace#p001/t002/ddddd4 → m1'), 'an N bound to one M sends there', row)
  row = edit.call('n2', 'ccccc3', '记录访问日志。', '记录访问和错误日志。')
  t.check(row['status'].zero? && row['out'].include?('已进待确认 d5'), 'an N bound to several M adds to the same 待确认', row)
  ledger = t.saved('d5 holds both changes') { |l| question.(l, 'd5')['detail'].to_s.lines.size >= 2 }
  t.check(!ledger['questions'].key?('d6'), 'no second question for the node', ledger['questions'].keys)
  mail = ledger.fetch('mail', [])
  t.check(mail.any? { |m| m['m'] == 'm1' && m['text'].start_with?('n2 changed workspace#p001/t001/aaaaa1') }, 'm1 mailed', mail)
  t.check(mail.any? { |m| m['m'] == 'm2' && m['text'].start_with?('n2 changed workspace#p001/t001/bbbbb2') }, 'm2 mailed', mail)

  focus.call('d5')
  row = t.run('c-main', ['answer', 'd5', 'm2'])
  t.check(row['status'].zero? && row['out'].include?('交给 m2'), 'answer which M', row)
  ledger = t.saved('ccccc3 belongs to m2') { |l| l.dig('doc_owner', 'workspace#p001/t002/ccccc3') == 'm2' }
  parked = ledger['mail'].find { |m| m['m'] == 'm2' && m['text'].include?('workspace#p001/t002/ccccc3') }
  t.check(parked && parked['text'].include?('日志') && question.(ledger, 'd5')['state']['state'] == 'answered', 'the parked change mailed to m2', ledger['mail'])
  t.check(ledger['mail'].count { |m| m['text'].include?('ccccc3') } == 1, 'the answered step is mailed once, not listed again', ledger['mail'])
  puts 'ok routing: inherited, step override, unowned -> 待确认 (one per node), N with one M, answer assigns'

  # 3. m stop / m start.
  t.open('n1')
  t.wait_for('m1 runs') { File.size?(t.peer('m1', '.json')) && t.alive?(t.pids('m1').last) }
  row = t.run('m1', ['start', 'workspace#p001/t001/aaaaa1'])
  t.check(row['status'].zero?, 'an open change for m1', row)
  row = t.run('c-main', ['m', 'stop', 'm1'])
  t.check(row['status'].zero? && row['out'].include?('已进待确认 d6'), 'm stop with open changes asks first', row)
  row = t.run('c-main', ['m', 'stop', 'm2'])
  t.check(row['status'].zero? && row['out'].include?('m2 已停'), 'an idle M stops at once', row)
  t.saved('m2 stopped, d6 pending') { |l| l.dig('agents', 'm2', 'stopped_by_main') && question.(l, 'd6') }
  before = t.pids('m1').size
  focus.call('d6')
  # m1 has an open change and is not stopped: gsdv brings it back on start.
  t.wait_for('m1 running after the restart', 60) { t.pids('m1').size > before && t.alive?(t.pids('m1').last) }
  pid = t.pids('m1').last
  row = t.run('c-main', ['answer', 'd6', '--yes'])
  t.check(row['status'].zero? && row['out'].include?('m1 已强行停下'), 'confirm the stop', row)
  t.wait_for('m1 process gone', 20) { !t.alive?(pid) }
  t.saved('m1 stopped by main') { |l| l.dig('agents', 'm1', 'stopped_by_main') }
  before = t.pids('m2').size
  row = t.run('c-main', ['m', 'start', 'm2'])
  t.check(row['status'].zero? && row['out'].include?('m2 已启动'), 'm start', row)
  t.wait_for('m2 started') { t.pids('m2').size > before }
  t.saved('m2 no longer stopped') { |l| !l.dig('agents', 'm2', 'stopped_by_main') }
  puts 'ok m stop / m start: asks first with open changes, idle M stops at once, start brings it back'

  # 4. A plain agent's `spec submit`: several M and no owner -> ask the user; --m picks one.
  plain = File.join(t.peers, 'plain.json')
  t.keys('F8')
  scope = JSON.parse(t.wait_for('the plain agent terminal', 60) { File.size?(plain) && File.read(plain) })
  # `gsdv spec submit …` as the plain agent runs it in its shell: its environment, gsdv's binary.
  plain_submit = lambda do |*argv|
    out, err, status = Open3.capture3(scope, File.join(t.run_dir, 'gsdv'), 'spec', 'submit', *argv)
    {'status' => status.exitstatus, 'out' => out, 'err' => err}
  end
  row = plain_submit.call('workspace#p001/t002/eeeee5', '加告警')
  t.check(row['status'] == 1 && row['err'].include?('workspace#p001/t002/eeeee5 没有归哪个 M，工作区有多个 M（m1、m2、m3）') &&
          row['err'].include?('在对话里问用户交给哪个 M，再带 `--m M` 重试'), 'ambiguous M: the plain agent is told to ask the user', row)
  ledger = t.ledger
  t.check(!ledger.fetch('doc_owner', {}).key?('workspace#p001/t002/eeeee5') &&
          ledger.fetch('mail', []).none? { |m| m['text'].include?('eeeee5') }, 'the refusal hands nothing over', ledger['doc_owner'])
  row = plain_submit.call('workspace#p001/t002/eeeee5', '加告警', '--m', 'm2')
  t.check(row['status'].zero? && row['out'].include?('已交给 m2'), 'with --m the step goes to that M', row)
  ledger = t.saved('eeeee5 belongs to m2') { |l| l.dig('doc_owner', 'workspace#p001/t002/eeeee5') == 'm2' }
  t.check(ledger['mail'].any? { |m| m['m'] == 'm2' && m['kind'] == 'request' && m['text'].include?('普通 agent') && m['text'].include?('加告警') },
          'm2 gets the request mail', ledger['mail'])
  puts 'ok plain agent spec submit: several M -> ask the user; --m m2 hands the step to m2'
  puts 'PASS nmk_proposals'
end
RUBY
