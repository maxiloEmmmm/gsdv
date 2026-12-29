#!/bin/sh
# What the user agrees to in an agent's conversation takes effect at once, and where documents go,
# through the real TUI, socket and loads, with the fake provider v2 (docs/nmk-v2.md §1, §6, §11;
# docs/nmk-v2-pitfalls.md K, R, 33, 36):
#   1. the main dialogue creates an M, an N and an NS and binds N and M by direct commands, nothing
#      in 待确认; so does another NS's; an N binds only itself and creates nothing but the M of
#      `assign --new`; `propose` is no command any more; an NS and an M get other names, their IDs
#      stay, and a name stands for its NS; an NS is removed by another one's main dialogue and comes
#      back by its name; one with an open change is not removed; a document no NS claimed is in
#      `docs --all` alone until an agent of an NS writes it;
#   2. assign and document routing: a step inherits its task's M, a step-level assign overrides
#      it; steps without an M: the write's reply tells the main dialogue or N what to ask, no item;
#      an N bound to one M sends a step there and it stays that M's; `assign` mails the M one list of
#      the unfinished steps it takes over;
#   3. `m stop` of an M with open changes is refused naming them, `--force` stops its process; an
#      idle M stops at once; `m start` brings it back;
#   4. a plain agent (the workspace's Agents view, not an NMK role): its `gsdv spec add-step` under a
#      task without an M raises an item; `gsdv spec submit` while the workspace has several M is
#      refused, the reply tells it to ask the user which M; with `--m m2` the step goes to m2 (owner
#      and request mail) and the item goes.
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')

SHOP = <<~MD
  # shop

  订单相关。

  ## [ ]aaaaa1 导出订单

  导出 CSV。

  ### 需要验证如下
  #### 导出 case
  可用。

  ## [ ]bbbbb2 退款

  退款流程。

  ### 需要验证如下
  #### 退款 case
  可用。
MD
MISC = <<~MD
  # misc

  杂项。

  ## [ ]ccccc3 日志

  记录日志。

  ### 需要验证如下
  #### 日志 case
  可用。

  ## [ ]ddddd4 统计

  统计。

  ### 需要验证如下
  #### 统计 case
  可用。

  ## [ ]eeeee5 告警

  告警规则。

  ### 需要验证如下
  #### 告警 case
  可用。
MD

LEDGER = {agents: {'n1' => {ns: 'main', role: 'n', label: 'ui'}, 'n2' => {ns: 'main', role: 'n', label: 'multi'},
                   'm1' => {ns: 'main', role: 'm', label: 'alpha'}, 'm2' => {ns: 'main', role: 'm', label: 'beta'}},
          bindings: [{n: 'n2', m: 'm1'}, {n: 'n2', m: 'm2'}], branches: {repos: {'' => 'main'}},
          serials: {n: 2, m: 2}}

NmkV2Tui.run('commands', LEDGER, 'NMK_FIXTURE_PLAIN_TURNS' => '1') do |t|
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
  t.start
  t.baseline
  t.open('c-main')

  # 1. Direct commands; nothing waits in 待确认.
  ok = lambda do |id, argv, text|
    row = t.run(id, argv)
    t.check(row['status'].zero? && row['out'].include?(text), "#{id} #{argv.join(' ')}", row)
  end
  no = lambda do |id, argv, text|
    row = t.run(id, argv)
    t.check(row['status'] == 1 && row['err'].include?(text), "#{id} #{argv.join(' ')} is refused", row)
  end
  ok.('c-main', %w[m new gamma], '新建了 m3「gamma」')
  ok.('c-main', %w[n new spare], '新建了 n3「spare」')
  ok.('c-main', %w[bind n1 m1], 'n1 绑定到 m1')
  ok.('c-main', %w[bind n3 m3], 'n3 绑定到 m3')
  ok.('c-main', %w[unbind n3 m3], 'n3 与 m3 的绑定解除了')
  ok.('c-main', %w[ns new search], '新建了 NS search，主对话 c-search')
  no.('c-main', ['propose', 'm', 'x', 'y'], 'unknown command')
  no.('c-main', %w[answer d1 --yes], 'no question d1')
  ledger = t.saved('all of it') { |l| l.dig('agents', 'c-search', 'role') == 'main' }
  t.check(ledger['agents'].slice('m3', 'n3').transform_values { |a| a.values_at('ns', 'label') } == {'m3' => %w[main gamma], 'n3' => %w[main spare]}, 'm3 and n3', ledger['agents'])
  t.check(ledger['bindings'].include?({'n' => 'n1', 'm' => 'm1'}) && ledger['bindings'].none? { |b| b['n'] == 'n3' }, 'bindings', ledger['bindings'])
  t.check(ledger.fetch('questions', {}).empty?, 'nothing in 待确认', ledger['questions'])
  t.open('c-search')
  ok.('c-search', %w[ns new other], '新建了 NS other，主对话 c-other')
  no.('c-search', %w[bind n1 m1], 'belongs to NS main')
  t.open('n1')
  no.('n1', %w[m new x], 'not a command of n1')
  no.('n1', %w[m stop m1], 'not a command of n1')
  no.('n1', %w[bind n2 m1], 'an N binds only itself')
  ok.('n1', %w[bind n1 m2], 'n1 绑定到 m2')
  ok.('n1', %w[unbind n1 m2], '绑定解除了')
  puts 'ok direct commands: m / n / ns new, bind, unbind take effect at once; each role its own'

  # Names: only what is shown changes.
  ok.('c-main', ['ns', 'rename', 'Main', ' Shop '], 'NS main 改名为「Shop」，ID 还是 main')
  ok.('c-search', %w[ns rename search 找], 'NS search 改名为「找」')
  no.('c-search', %w[ns rename main x], 'its own main dialogue (c-main)')
  no.('c-search', %w[ns rename search shop], 'already exists')
  ok.('c-main', %w[m rename m3 delta], 'm3 改名为「delta」')
  no.('c-search', %w[m rename m3 x], 'not an M of NS search')
  no.('n1', %w[m rename m3 x], 'not a command of n1')
  row = t.run('c-main', ['status', '--ns', '找'])
  t.check(row['out'].include?('NS 找（search）'), 'a name stands for its NS', row)
  ledger = t.saved('the names') { |l| l.dig('agents', 'm3', 'label') == 'delta' }
  t.check(ledger['ns'].values_at('main', 'search').map { |ns| ns['label'] } == %w[Shop 找] &&
          !ledger['agents']['c-main'].key?('label'), 'one copy of each name', ledger['ns'])
  t.wait_for('the names on the tabs', 20) { t.screen_text.include?('Shop') && t.screen_text.include?('找') }

  # Removing an NS and bringing it back.
  no.('c-search', %w[ns remove search], '你自己的 NS')
  ok.('c-search', %w[ns remove other], 'NS「other」移除了')
  ledger = t.saved('other is gone') { |l| l.dig('removed_ns', 'other') }
  t.check(!ledger['ns'].key?('other') && !ledger['agents'].key?('c-other'), 'out of the ledger\'s maps', ledger['ns'])
  t.check(!t.run('c-main', ['status', '--all'])['out'].include?('other'), 'nobody lists it')
  ok.('c-main', %w[ns new other], 'NS other 之前移除过')
  ok.('c-main', %w[ns remove other], 'NS「other」移除了')
  puts 'ok names and removal: IDs stay, a name stands for its NS, a removed NS comes back by its name'

  # With two NS a document nobody claimed is in no list but `docs --all`.
  row = t.run('c-main', ['docs'])
  t.check(!row['out'].include?('misc'), 'docs without it', row)
  row = t.run('c-main', ['docs', '--all'])
  t.check(row['out'][/^.*「misc」.*$/].to_s.include?('没人认领'), 'docs --all says so', row)
  t.check(!t.run('c-main', ['todo', '--all'])['out'].include?('ccccc3'), 'nor in todo')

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
  t.check(row['status'].zero? && row['out'].include?('misc 有 3 个 step 还没有 M。现在就问用户：交给 m1「alpha」、m2「beta」、m3「delta」 中的哪个，还是新建一个 M？') &&
          row['out'].include?('`assign workspace#p001/t002 <M 的 ID>` 或 `assign workspace#p001/t002 --new 名字`'), 'the reply tells it what to ask', row)
  row = edit.call('n1', 'ddddd4', '统计。', '统计 PV。')
  t.check(row['status'].zero? && row['out'].include?('文档变更 workspace#p001/t002/ddddd4 → m1'), 'an N bound to one M sends there', row)
  t.saved('that step is m1\'s from now on') { |l| l.dig('doc_owner', 'workspace#p001/t002/ddddd4') == 'm1' }
  row = edit.call('n2', 'ccccc3', '记录访问日志。', '记录访问和错误日志。')
  t.check(row['status'].zero? && row['out'].include?('misc 有 2 个 step 还没有 M'), 'an N bound to several M asks too', row)
  ledger = t.ledger
  t.check(ledger.fetch('questions', {}).empty?, 'nothing in 待确认: they ask the user themselves', ledger['questions'])
  mail = ledger.fetch('mail', [])
  t.check(mail.any? { |m| m['m'] == 'm1' && m['text'].start_with?('n2 changed workspace#p001/t001/aaaaa1') }, 'm1 mailed', mail)
  t.check(mail.any? { |m| m['m'] == 'm2' && m['text'].start_with?('n2 changed workspace#p001/t001/bbbbb2') }, 'm2 mailed', mail)
  t.check(t.run('c-main', ['todo'])['out'].include?('没有 M 2'), 'todo lists them')
  t.check(t.run('c-search', ['docs', '--all'])['out'][/^.*「misc」.*$/].to_s !~ /没人认领/, 'written by c-main, misc is its NS\'s')
  t.check(t.run('n2', ['assign', 'workspace#p001/t001', 'm2'])['err'].include?('already belongs to m1'), 'an N hands over only what has no M')
  row = t.run('n2', ['assign', 'workspace#p001/t002/ccccc3', 'm2'])
  t.check(row['status'].zero? && row['out'].include?('归 m2') && row['out'].include?('1 个没完成的 step 已发信给它'), 'n2 hands its step over', row)
  ledger = t.saved('ccccc3 belongs to m2') { |l| l.dig('doc_owner', 'workspace#p001/t002/ccccc3') == 'm2' }
  t.check(ledger['mail'].count { |m| m['text'].include?('ccccc3') } == 1, 'mailed once', ledger['mail'])
  puts 'ok routing: inherited, step override, N with one M; steps without an M are asked about in the reply'

  # 3. m stop / m start.
  t.wait_for('m1 runs') { File.size?(t.peer('m1', '.json')) && t.alive?(t.pids('m1').last) }
  row = t.run('m1', ['start', 'workspace#p001/t001/aaaaa1'])
  t.check(row['status'].zero?, 'an open change for m1', row)
  row = t.run('c-main', ['m', 'stop', 'm1'])
  t.check(row['status'] == 1 && row['err'].include?('m1 还有在途变更 c1') && row['err'].include?('`m stop m1 --force`'), 'm stop with open changes: ask first', row)
  row = t.run('c-main', ['m', 'stop', 'm2'])
  t.check(row['status'].zero? && row['out'].include?('m2 已停'), 'an idle M stops at once', row)
  ledger = t.saved('m2 stopped') { |l| l.dig('agents', 'm2', 'stopped_by_main') }
  t.check(!ledger['agents']['m1']['stopped_by_main'] && ledger.fetch('questions', {}).empty?, 'm1 untouched, nothing in 待确认', ledger['agents']['m1'])
  no.('c-search', %w[ns remove Shop], '还有在途变更 c1')
  pid = t.pids('m1').last
  row = t.run('c-main', ['m', 'stop', 'm1', '--force'])
  t.check(row['status'].zero? && row['out'].include?('m1 已停'), 'the user agreed', row)
  t.wait_for('m1 process gone', 20) { !t.alive?(pid) }
  t.saved('m1 stopped by main') { |l| l.dig('agents', 'm1', 'stopped_by_main') }
  before = t.pids('m2').size
  row = t.run('c-main', ['m', 'start', 'm2'])
  t.check(row['status'].zero? && row['out'].include?('m2 已启动'), 'm start', row)
  t.wait_for('m2 started') { t.pids('m2').size > before }
  t.saved('m2 no longer stopped') { |l| !l.dig('agents', 'm2', 'stopped_by_main') }
  puts 'ok m stop / m start: --force with open changes, idle M stops at once, start brings it back'

  # 4. A plain agent's `spec submit`: several M and no owner -> ask the user; --m picks one.
  plain = File.join(t.peers, 'plain.json')
  t.keys('F1')
  scope = JSON.parse(t.wait_for('the plain agent terminal', 60) { File.size?(plain) && File.read(plain) })
  # `gsdv spec submit …` as the plain agent runs it in its shell: its environment, gsdv's binary.
  plain_submit = lambda do |*argv|
    out, err, status = Open3.capture3(scope, File.join(t.run_dir, 'gsdv'), 'spec', 'submit', *argv)
    {'status' => status.exitstatus, 'out' => out, 'err' => err}
  end
  body = File.join(files, 'plain.md')
  File.write(body, "告警静默。\n\n### 需要验证如下\n#### 静默 case\n可用。\n")
  out, err, status = Open3.capture3(scope, File.join(t.run_dir, 'gsdv'), 'spec', 'add-step', 'workspace#p001/t002', '--title', '静默', '--file', body)
  t.check(status.success? && out.include?('没有 M 负责') && out.include?('已进待确认 d1'), 'a plain agent\'s step asks in 待确认', [out, err])
  added = out[%r{workspace#p001/t002/[0-9a-z]{6}}]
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
  t.check(ledger.dig('questions', 'd1', 'state', 'state') == 'pending' && ledger['questions']['d1']['text'].include?('misc 有 1 个 step'), 'the item asks for the one left', ledger['questions'])
  t.check(plain_submit.call(added, '静默', '--m', 'm2')['status'].zero?, 'the added step goes too')
  t.saved('nothing left to ask') { |l| l.dig('questions', 'd1', 'state', 'state') != 'pending' }
  puts 'ok plain agent: add-step raises one item; submit with several M -> ask the user; --m m2 hands the step to m2'
  puts 'PASS nmk_commands'
end
RUBY
