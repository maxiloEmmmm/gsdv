#!/bin/sh
# NMK v2 main dialogue and document routing through the real TUI, socket and loads, with the
# fake provider v2 (docs/nmk-v2.md §1, §6, §11; docs/nmk-v2-pitfalls.md K, R, 33, 36):
#   1. proposals (new M, new N, bind, new NS) wait in 待确认; only the NS's focus (the item the
#      user clicked, set here in ledger.json across a restart) is answered, only by the main
#      dialogue: --yes runs it, --no changes nothing, a text answer is refused;
#   2. assign and document routing: a step inherits its task's M, a step-level assign overrides
#      it, an unowned node edited by the main dialogue becomes a "which M" 待确认 (an N bound to
#      several M adds to the same one), an N bound to one M sends it there; answering the
#      待确认 with an M assigns the node and mails the parked change;
#   3. `m stop` of an M with open changes goes through a ConfirmStopM 待确认 and --yes stops its
#      process; an idle M stops at once; `m start` brings it back.
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'json'
require 'tmpdir'
require File.expand_path('tests/e2e/fixtures/nmk_v2_session.rb')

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
MD

source = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
Dir.mktmpdir('gsdv-nmk-proposals-', '/tmp') do |run|
  run = File.realpath(run)
  s = NmkV2Session.new(run, source, 'proposals')
  s.workspace_files('gsdv-spec/r001.root.md' => "# ws\n",
                    'gsdv-spec/ps/p001.app/root.md' => "# app\n\n项目说明。\n",
                    'gsdv-spec/ps/p001.app/t001.task-shop.md' => SHOP,
                    'gsdv-spec/ps/p001.app/t002.task-misc.md' => MISC)
  s.write_ledger('agents' => {'n1' => {ns: 'main', role: 'n', label: 'ui'},
                              'n2' => {ns: 'main', role: 'n', label: 'multi'},
                              'm1' => {ns: 'main', role: 'm', label: 'alpha'},
                              'm2' => {ns: 'main', role: 'm', label: 'beta'}},
                 'bindings' => [{n: 'n2', m: 'm1'}, {n: 'n2', m: 'm2'}],
                 'branches' => {'repos' => {'' => 'main'}},
                 'serials' => {'n' => 2, 'm' => 2})
  files = File.join(run, 'files')
  FileUtils.mkdir_p(files)
  # A spec edit by `id` of `node`, e.g. edit('n2', 'aaaaa1', '导出 CSV。', '导出 CSV 和 PDF。').
  edit = lambda do |id, node, old, new|
    old_path = File.join(files, "#{node}-old.md")
    new_path = File.join(files, "#{node}-new.md")
    File.write(old_path, old)
    File.write(new_path, new)
    s.run(id, ['spec', 'edit', node, '--old-file', old_path, '--new-file', new_path])
  end
  # Restart with NS `ns`'s focus on question `id` (the user clicked it), and open its main dialogue.
  focus = lambda do |id, ns = 'main'|
    s.restart { |l| l['ns'][ns]['focus'] = id }
    s.open(0, 'c-main')
  end
  question = ->(ledger, id) { ledger.dig('questions', id) }
  begin
    s.start
    s.baseline
    s.open(0, 'c-main')

    # 1. Proposals wait in 待确认; only the focus is answered, only by the main dialogue.
    row = s.run('c-main', ['propose', 'm', 'gamma', '导出单独一个 M'])
    s.check(row['status'].zero? && row['out'].include?('已提议 d1') && row['out'].include?('新建 M「gamma」'), 'propose m', row)
    s.check(s.run('c-main', ['propose', 'n', 'spare', '备用'])['out'].include?('d2'), 'propose n')
    s.check(s.run('c-main', ['propose', 'bind', 'n1', 'm1', 'n1 的文档归 m1'])['out'].include?('d3'), 'propose bind')
    s.check(s.run('c-main', ['propose', 'ns', 'search', '搜索单独一块'])['out'].include?('d4'), 'propose ns')
    row = s.run('c-main', ['answer', 'd1', '--yes'])
    s.check(row['status'] == 1 && row['err'].include?('not the focus'), 'no focus: nothing is answerable', row)
    s.open(1, 'n1')
    row = s.run('n1', ['answer', 'd1', '--yes'])
    s.check(row['status'] == 1 && row['err'].include?('not a command of n1'), 'an N does not answer', row)
    row = s.run('n1', ['propose', 'm', 'x', 'y'])
    s.check(row['status'] == 1 && row['err'].include?('not a command of n1'), 'an N does not propose', row)
    ledger = s.saved('four proposals pending') { |l| question(l, 'd4') }
    s.check(ledger['agents'].keys.sort == %w[c-main m1 m2 n1 n2], 'nothing created before a confirmation', ledger['agents'])

    focus.call('d1')
    row = s.run('c-main', ['answer', 'd2', '--yes'])
    s.check(row['status'] == 1 && row['err'].include?('d2 is not the focus; the user is on d1'), 'only the focus', row)
    row = s.run('c-main', ['answer', 'd1', '好'])
    s.check(row['status'] == 1 && row['err'].include?('takes --yes or --no'), 'a proposal takes a verdict', row)
    row = s.run('c-main', ['answer', 'd1', '--yes'])
    s.check(row['status'].zero? && row['out'].include?('新建了 m3'), 'confirm new M', row)
    s.saved('m3 created') { |l| l.dig('agents', 'm3', 'label') == 'gamma' && l.dig('questions', 'd1', 'state', 'state') == 'confirmed' }

    focus.call('d2')
    row = s.run('c-main', ['answer', 'd2', '--no', '先不要'])
    s.check(row['status'].zero? && row['out'].include?('已否决'), 'reject new N', row)
    ledger = s.saved('d2 rejected') { |l| l.dig('questions', 'd2', 'state', 'state') == 'rejected' }
    s.check(!ledger['agents'].key?('n3'), 'a rejected proposal creates nothing', ledger['agents'])

    focus.call('d3')
    row = s.run('c-main', ['answer', 'd3', '--yes'])
    s.check(row['status'].zero?, 'confirm bind', row)
    s.saved('n1 bound to m1') { |l| l.fetch('bindings', []).include?({'n' => 'n1', 'm' => 'm1'}) }

    focus.call('d4')
    row = s.run('c-main', ['answer', 'd4', '--yes'])
    s.check(row['status'].zero? && row['out'].include?('新建了 search'), 'confirm new NS', row)
    s.saved('NS search with its main dialogue') { |l| l.dig('ns', 'search') && l.dig('agents', 'c-search', 'role') == 'main' }
    puts 'ok proposals: confirm / reject / bind / new NS, only the focus, only the main dialogue'

    # 2. assign and document routing.
    row = s.run('c-main', ['assign', 'workspace#p001/t001', 'm1'])
    s.check(row['status'].zero? && row['out'].include?('归 m1'), 'assign a task', row)
    row = s.run('c-main', ['assign', 'workspace#p001/t001/bbbbb2', 'm2'])
    s.check(row['status'].zero?, 'assign a step of it to another M', row)
    s.open(2, 'n2')
    row = edit.call('n2', 'aaaaa1', '导出 CSV。', '导出 CSV 和 PDF。')
    s.check(row['status'].zero? && row['out'].include?('文档变更 workspace#p001/t001/aaaaa1 → m1'), 'a step inherits its task\'s M', row)
    row = edit.call('n2', 'bbbbb2', '退款流程。', '退款流程，含部分退款。')
    s.check(row['status'].zero? && row['out'].include?('文档变更 workspace#p001/t001/bbbbb2 → m2'), 'a step-level assign overrides', row)
    row = edit.call('c-main', 'ccccc3', '记录日志。', '记录访问日志。')
    s.check(row['status'].zero? && row['out'].include?('已进待确认 d5'), 'unowned node from the main dialogue -> 待确认', row)
    ledger = s.saved('d5 asks which M') { |l| l.dig('questions', 'd5', 'kind', 'kind') == 'route' }
    s.check(question(ledger, 'd5')['ns'] == 'main' && question(ledger, 'd5')['text'].include?('交给哪个 M'), 'd5', question(ledger, 'd5'))
    s.open(1, 'n1')
    row = edit.call('n1', 'ddddd4', '统计。', '统计 PV。')
    s.check(row['status'].zero? && row['out'].include?('文档变更 workspace#p001/t002/ddddd4 → m1'), 'an N bound to one M sends there', row)
    row = edit.call('n2', 'ccccc3', '记录访问日志。', '记录访问和错误日志。')
    s.check(row['status'].zero? && row['out'].include?('已进待确认 d5'), 'an N bound to several M adds to the same 待确认', row)
    ledger = s.saved('d5 holds both changes') { |l| question(l, 'd5')['detail'].to_s.lines.size >= 2 }
    s.check(!ledger['questions'].key?('d6'), 'no second question for the node', ledger['questions'].keys)
    mail = ledger.fetch('mail', [])
    s.check(mail.any? { |m| m['m'] == 'm1' && m['text'].start_with?('n2 changed workspace#p001/t001/aaaaa1') }, 'm1 mailed', mail)
    s.check(mail.any? { |m| m['m'] == 'm2' && m['text'].start_with?('n2 changed workspace#p001/t001/bbbbb2') }, 'm2 mailed', mail)

    focus.call('d5')
    row = s.run('c-main', ['answer', 'd5', 'm2'])
    s.check(row['status'].zero? && row['out'].include?('交给 m2'), 'answer which M', row)
    ledger = s.saved('ccccc3 belongs to m2') { |l| l.dig('doc_owner', 'workspace#p001/t002/ccccc3') == 'm2' }
    parked = ledger['mail'].find { |m| m['m'] == 'm2' && m['text'].include?('workspace#p001/t002/ccccc3') }
    s.check(parked && parked['text'].include?('日志') && question(ledger, 'd5')['state']['state'] == 'answered', 'the parked change mailed to m2', ledger['mail'])
    puts 'ok routing: inherited, step override, unowned -> 待确认 (one per node), N with one M, answer assigns'

    # 3. m stop / m start.
    s.open(3, 'm1')
    s.open(1, 'n1')
    row = s.run('n1', ['submit', 'smoke', 'aaaaa1', '跑一遍导出'])
    s.check(row['status'].zero? && row['out'].include?('m1'), 'an open change for m1', row)
    row = s.run('c-main', ['m', 'stop', 'm1'])
    s.check(row['status'].zero? && row['out'].include?('已进待确认 d6'), 'm stop with open changes asks first', row)
    row = s.run('c-main', ['m', 'stop', 'm2'])
    s.check(row['status'].zero? && row['out'].include?('m2 已停'), 'an idle M stops at once', row)
    s.saved('m2 stopped, d6 pending') { |l| l.dig('agents', 'm2', 'stopped_by_main') && question(l, 'd6') }
    focus.call('d6')
    s.open(3, 'm1')
    pid = File.readlines(s.peer('m1', '.pids')).last.to_i
    row = s.run('c-main', ['answer', 'd6', '--yes'])
    s.check(row['status'].zero? && row['out'].include?('m1 已强行停下'), 'confirm the stop', row)
    s.wait_for('m1 process gone', 20) do
      Process.kill(0, pid)
      false
    rescue Errno::ESRCH
      true
    end
    s.saved('m1 stopped by main') { |l| l.dig('agents', 'm1', 'stopped_by_main') }
    before = File.readlines(s.peer('m2', '.pids')).size rescue 0
    row = s.run('c-main', ['m', 'start', 'm2'])
    s.check(row['status'].zero? && row['out'].include?('m2 已启动'), 'm start', row)
    s.wait_for('m2 started') { (File.readlines(s.peer('m2', '.pids')).size rescue 0) > before }
    s.saved('m2 no longer stopped') { |l| !l.dig('agents', 'm2', 'stopped_by_main') }
    puts 'PASS nmk_proposals'
  rescue
    puts(s.screen) rescue nil
    raise
  ensure
    s.stop
  end
end
RUBY
