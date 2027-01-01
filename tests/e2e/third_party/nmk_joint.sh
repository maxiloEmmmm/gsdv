#!/bin/sh
# Joint acceptance (docs/nmk-workflow.md 「谁做联合验收」) through the real TUI, socket, spec branch,
# worktrees and land queue with the fake provider v2. Step Page tries API and Device together:
#   1. `joint` by a main dialogue: refused for a task, itself, a circle, and from an M; the step without a
#      case of the joint acceptance cannot start until it is written; two steps begun together without one
#      -> one reminder, none once it is said;
#   2. Page is developed at once, its `result` refused naming both steps and its K shown as waiting, also on
#      the step's row; one lands -> still refused for the other; both -> one [等待结束]; the wait survives a
#      restart; `--note` for a case of the joint acceptance refused;
#   3. a step taken up again holds Page once more, and when it landed Page delivers and lands;
#   4. a step with only the joint acceptance and no commit lands and is checked off;
#   5. a third step added while work goes on counts at once and is mailed; dropping it from the documents
#      lets the K go on; `--off` as well;
#   6. between its delivery and its landing: a part taken up again holds the landing, cancelled it lands as
#      delivered, an unrelated landing changes nothing; a part that landed again sends the delivery back
#      naming both changes, so does a step added since; a delivery of an older gsdv, without the record,
#      lands.
# Example: sh tests/e2e/third_party/nmk_joint.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_scene.rb')

steps = {'sa0001' => 'Page', 'sb0002' => 'API', 'sc0003' => 'Device', 'sd0004' => 'Together', 'se0005' => 'Extra', 'sf0006' => 'Later',
         'sg0007' => 'Calm', 'sh0008' => 'Other', 'si0009' => 'Moved', 'sj0010' => 'Old'}
scene = NmkScene.new('joint', ms: %w[m1], steps: steps)
check = scene.method(:check)
page, api, device, together, extra, later, calm, other, moved, old = steps.keys.map { |step| scene.node(step) }
tree = ->(change) { File.join(scene.nmk_dir, 'worktrees', change) }
change_of = ->(c) { scene.ledger.dig('changes', c) || {} }
landed = ->(c) { scene.landed(c) }
mails = ->(c, kind) { scene.ledger['mail'].to_a.select { |m| m['kind'] == kind && m['change'] == c } }
# `start`, once the case just committed is read.
start = lambda do |node, k|
  row = scene.wait_for("#{node} starts") { scene.run('m1', {argv: ['--json', 'start', node]}).then { |one| one if one['status'].zero? } }
  JSON.parse(row['out'])['change'].tap { |c| scene.json('m1', ['declare', k, c]) }
end
# `result` of K `k` on `c`: each case with a command, or as `proofs` says.
deliver = lambda do |k, c, cases, proofs = {}|
  args = cases.flat_map { |id| ['--case', id, *(proofs[id] || ['--run', 'true'])] }
  scene.run('m1', {argv: ['result', 'done', *args, '--change', c], as: k})
end
task_file = "gsdv-spec/ps/#{NmkScene::PROJECT}/#{NmkScene::TASK}"
edit = lambda do |from, to|
  text = scene.git('show', "main:#{task_file}") + "\n"
  check.(text.include?(from), "the task has #{from}", text)
  scene.commit(scene.workspace, task_file, text.sub(from, to))
end
begin
  scene.start
  scene.open('c-main')
  scene.open('m1')

  scene.json('c-main', ['assign', 'workspace#pa01/ta01', 'm1'])

  # 1. Who does it.
  refused = lambda do |id, argv, word|
    row = scene.run(id, argv)
    check.(row['status'] == 1 && row['err'].include?(word), "refused: #{argv.join(' ')}", row)
  end
  refused.('c-main', ['joint', page, '--wait', 'workspace#pa01/ta01'], '不是 step')
  refused.('c-main', ['joint', page, '--wait', page], '不能等它自己')
  refused.('c-main', ['joint', page, '--off'], '本来就不负责')
  refused.('m1', ['joint', page, '--wait', api], 'is not a command of m1')
  # Begun one after another by the same agent: one reminder for the lot.
  scene.json('c-main', ['deactivate', 'workspace#pa01/ta01'])
  said = [api, extra, later].map { |step| scene.run('c-main', ['activate', step])['out'].include?('都没说谁负责联合验收') }
  check.(said == [false, true, false], 'one reminder for steps begun together', said)
  scene.json('c-main', ['activate', page])
  row = scene.run('c-main', ['joint', page, '--wait', api, '--wait', device])
  check.(row['status'].zero? && row['out'].include?("等 #{api}「API」、#{device}「Device」 合入后才能交付") &&
         row['out'].include?('还没有「联合验收」开头的 case'), 'said', row)
  refused.('c-main', ['joint', api, '--wait', page], 'workspace#sb0002 → workspace#sa0001 → workspace#sb0002')
  scene.wait_for('in the ledger') { scene.ledger['joint'] == {page => [api, device]} }
  refused.('m1', ['start', page], '还没有「联合验收」开头的 case')
  scene.json('c-main', ['deactivate', page])
  refused.('c-main', ['activate', page], '「Page」负责联合验收，还没有「联合验收」开头的 case，不能激活')
  edit.("Page 可用。\n", "Page 可用。\n\n#### 联合验收：一起跑通 case {#j001}\n三个部分装到一起，Page 显示 Device 的数据。\n")
  scene.wait_for('the case is read') { scene.run('c-main', ['activate', page])['status'].zero? }
  docs = scene.run('m1', ['docs'])['out']
  check.(docs.include?("#{page}「Page」 · 归 m1（继承自 workspace#pa01/ta01） · 联合验收，等 #{api}「API」、#{device}「Device」"), 'docs say it', docs)
  row = scene.run('c-main', ['activate', 'workspace#pa01/ta01'])
  check.(row['status'].zero? && !row['out'].include?('谁负责联合验收'), 'no reminder once it is said', row)
  puts 'ok joint: said by the main dialogue; task, itself, circle, M refused; no start without its case'

  # 2. Developed at once, delivered last.
  a = start.(page, 'k1')
  b = start.(api, 'k2')
  c = start.(device, 'k3')
  scene.commit(tree.(a), 'page.txt', "page\n")
  early = deliver.('k1', a, %w[c001 j001])
  check.(early['status'] == 1 && early['err'].include?("#{a} 负责联合验收，还在等 #{api}「API」、#{device}「Device」"), 'the early result', early)
  scene.wait_for('waiting') { change_of.(a).dig('joint_wait', 'left') == [api, device] }
  about = scene.run('m1', ['change', a])['out']
  check.(about.include?('等 workspace#sb0002、workspace#sc0003') && about.include?("联合验收，等 #{api}「API」、#{device}「Device」"), 'change says it', about)
  scene.tab('main', 'N')
  scene.unfold('work')
  row = scene.wait_for('the row of the step') { scene.screen.lines.find { |line| line.include?('Page') && line.match?(/联合验收|Joint, after/) } }
  check.(row.match?(/API/), 'the row names what it waits for', row)
  scene.commit(tree.(b), 'api.txt', "api\n")
  check.(deliver.('k2', b, %w[c002])['status'].zero?, 'k2 delivers')
  scene.land(b)
  scene.wait_for('one left') { change_of.(a).dig('joint_wait', 'left') == [device] }
  check.(mails.(a, 'dependency_met').empty?, 'no mail yet', mails.(a, 'dependency_met'))
  row = scene.run('m1', {argv: ['depend', '--change', a], as: 'k1'})
  check.(row['status'].zero? && row['out'].include?("还在等 #{device}「Device」"), 'depend without IDs waits for the same', row)
  scene.stop
  scene.start
  scene.open('m1')
  check.(change_of.(a).dig('joint_wait', 'left') == [device], 'the wait survived the restart', change_of.(a))
  scene.commit(tree.(c), 'device.txt', "device\n")
  check.(deliver.('k3', c, %w[c003])['status'].zero?, 'k3 delivers')
  scene.land(c)
  told = scene.wait_for('the end of the wait') { mails.(a, 'dependency_met').first }
  check.(told['text'].include?('都合入了') && told['text'].include?('不许用模拟数据') && change_of.(a)['joint_wait'].nil?, 'the mail', told)
  row = deliver.('k1', a, %w[c001 j001], 'j001' => ['--note', '看过了'])
  check.(row['status'] == 1 && row['err'].include?('case j001 是联合验收，不能用 --note'), '--note refused', row)
  puts 'ok Page waits for both at its result, over a restart; one mail; --note refused'

  # 3. Taken up again.
  edit.("API的说明。\n", "API的说明，多返回一列。\n")
  scene.wait_for('the document change') { scene.journal.any? { |r| r['ev'] == 'mail' && r['text'].to_s.include?('sb0002') } || scene.ledger['mail'].to_a.any? { |m| m['kind'] == 'doc_change' && m['text'].include?('sb0002') } }
  again = start.(api, 'k2')
  row = deliver.('k1', a, %w[c001 j001])
  check.(row['status'] == 1 && row['err'].include?("还在等 #{api}「API」：") && !row['err'].include?('Device'), 'held again', row)
  scene.commit(tree.(again), 'api.txt', "api 2\n")
  check.(deliver.('k2', again, %w[c002])['status'].zero?, 'k2 delivers again')
  scene.land(again)
  scene.wait_for('the second end') { mails.(a, 'dependency_met').size == 2 }
  check.(deliver.('k1', a, %w[c001 j001])['status'].zero?, 'k1 delivers')
  scene.land(a)
  scene.wait_for('Page checked off') { scene.git('show', "main:#{task_file}").include?('## [x]sa0001') }
  refused.('c-main', ['joint', page, '--wait', extra], '已经做完合入了') if scene.open('c-main')
  puts 'ok a step taken up again holds it once more; then it delivers and lands'

  # 4. Only the joint acceptance, nothing to commit.
  edit.("Together 可用。\n", "Together 可用。\n\n#### 联合验收：都在 case {#j004}\n几个部分都在。\n")
  scene.json('c-main', ['joint', together, '--wait', page, '--wait', api])
  t = start.(together, 'k4')
  row = deliver.('k4', t, %w[c004 j004], 'j004' => ['--run', 'test -f page.txt && test -f api.txt'])
  check.(row['status'].zero?, 'k4 delivers without a commit', row)
  scene.land(t)
  scene.wait_for('Together checked off') { scene.git('show', "main:#{task_file}").include?('## [x]sd0004') }
  puts 'ok a step of only the joint acceptance lands without a commit and is checked off'

  # 5. Changed while under way.
  edit.("Later 可用。\n", "Later 可用。\n\n#### 联合验收：再来一次 case {#j006}\n再来一次。\n")
  scene.json('c-main', ['activate', later])
  l = start.(later, 'k6')
  scene.commit(tree.(l), 'later.txt', "later\n")
  row = scene.run('c-main', ['joint', later, '--wait', extra])
  check.(row['status'].zero? && row['out'].include?('已告诉 m1'), 'm1 is told', row)
  told = scene.wait_for('the mail on the change') { mails.(l, 'doc_change').find { |m| m['text'].include?('改了联合验收') } }
  check.(told['text'].include?("等 #{extra}「Extra」 合入后才能交付"), 'what it says', told)
  check.(deliver.('k6', l, %w[c006 j006])['status'] == 1, 'counts at once')
  dropped = scene.run('c-main', ['spec', 'drop', extra, '--why', 'E2E'])
  check.(dropped['status'].zero?, 'Extra dropped', dropped)
  scene.wait_for('nothing left to wait for') { !scene.ledger['joint'].to_h.key?(later) && change_of.(l)['joint_wait'].nil? }
  check.(mails.(l, 'dependency_met').size == 1, 'its K goes on', mails.(l, 'dependency_met'))
  scene.json('c-main', ['joint', later, '--wait', device])
  scene.json('c-main', ['joint', later, '--off'])
  check.(deliver.('k6', l, %w[c006 j006])['status'].zero?, 'k6 delivers')
  scene.land(l)
  puts 'ok added while under way: held at once and mailed; the step dropped or --off: it goes on'

  # 6. Delivered, not landed yet. A question holds the landing until it is withdrawn.
  [[calm, 'Calm'], [moved, 'Moved'], [old, 'Old']].each_with_index do |(_, title), n|
    edit.("#{title} 可用。\n", "#{title} 可用。\n\n#### 联合验收：#{title} 一起 case {#j1#{n}0}\n一起跑。\n")
  end
  [calm, moved, old].each { |step| scene.json('c-main', ['joint', step, '--wait', api, '--wait', device]) }
  scene.json('c-main', ['activate', 'workspace#pa01/ta01'])
  held = lambda do |c|
    scene.json('m1', ['ask', "#{c} 现在合吗？"])['question'].tap { |q| scene.json('m1', ['block', c, '--hold', 'land', '--wait', q]) }
  end
  accepted = lambda do |c|
    scene.accept(c)
    scene.wait_for("#{c} accepted") { change_of.(c)['reviews'].to_a.last.to_h['status'] == 'accepted' }
  end
  again = lambda do |k, text|
    start.(api, k).tap do |c|
      scene.commit(tree.(c), 'api.txt', "#{text}\n")
      check.(deliver.(k, c, %w[c002])['status'].zero?, "#{k} delivers #{c}")
      scene.land(c)
    end
  end
  last = ->(step) { scene.ledger['changes'].select { |_, one| one['node'] == step && one['landed_at'] }.max_by { |_, one| one['landed_at'] }.first }

  c7 = start.(calm, 'k7')
  scene.commit(tree.(c7), 'calm.txt', "calm\n")
  q = held.(c7)
  check.(deliver.('k7', c7, %w[c007 j100])['status'].zero?, 'k7 delivers')
  accepted.(c7)
  check.(change_of.(c7).dig('delivery', 'verified', 'joint') == {api => last.(api), device => last.(device)}, 'what it was tried with', change_of.(c7)['delivery'])
  rework = start.(api, 'k2')
  o = start.(other, 'k8')
  check.(deliver.('k8', o, %w[c008])['status'].zero?, 'k8 delivers')
  scene.land(o)
  scene.json('m1', ['withdraw', q, '合'])
  waits = scene.wait_for('the landing waits for the rework') { change_of.(c7)['blocks'].to_a.find { |block| block['action'] == 'land' && block['reason'].include?('联合验收') } }
  check.(waits['reason'].include?(api), 'for API', waits)
  scene.json('c-main', ['cancel', rework, '不改了'])
  landed.(c7)
  check.(change_of.(c7)['reviews'].size == 1 && mails.(c7, 'returned').empty?, 'landed as delivered', change_of.(c7)['reviews'])
  puts 'ok a part taken up again and cancelled, and an unrelated landing: it lands as delivered'

  c9 = start.(moved, 'k9')
  scene.commit(tree.(c9), 'moved.txt', "moved\n")
  q = held.(c9)
  before = last.(api)
  check.(deliver.('k9', c9, %w[c009 j110])['status'].zero?, 'k9 delivers')
  accepted.(c9)
  after = again.('k2', 'api 3')
  scene.json('m1', ['withdraw', q, '合'])
  told = scene.wait_for('sent back') { mails.(c9, 'returned').first }
  check.(told['text'].include?("#{api}「API」 从 #{before} 换成了 #{after}") && told['text'].include?('只需重跑联合验收的 case') && !told['text'].include?('Device'), 'the mail', told)
  check.(change_of.(c9)['landed_at'].nil? && scene.git('ls-tree', '--name-only', 'main', 'moved.txt').empty?, 'nothing went in')
  # Delivered again, the same commit; then a step more.
  q = held.(c9)
  check.(deliver.('k9', c9, %w[c009 j110])['status'].zero?, 'k9 delivers again')
  accepted.(c9)
  scene.json('c-main', ['joint', moved, '--wait', api, '--wait', device, '--wait', other])
  scene.json('m1', ['withdraw', q, '合'])
  told = scene.wait_for('sent back again') { mails.(c9, 'returned')[1] }
  check.(told['text'].include?("#{other}「Other」 是交付以后才加进来的（现在是 #{o}）") && !told['text'].include?('换成了'), 'the second mail', told)
  # A step less is no change.
  q = held.(c9)
  check.(deliver.('k9', c9, %w[c009 j110])['status'].zero?, 'k9 delivers a third time')
  accepted.(c9)
  scene.json('c-main', ['joint', moved, '--wait', api, '--wait', other])
  scene.json('m1', ['withdraw', q, '合'])
  landed.(c9)
  check.(change_of.(c9)['reviews'].size == 3, 'three rounds', change_of.(c9)['reviews'])
  puts 'ok a part landed again, a step added: sent back with what changed; a step less: it lands'

  c10 = start.(old, 'k10')
  scene.commit(tree.(c10), 'old.txt', "old\n")
  q = held.(c10)
  check.(deliver.('k10', c10, %w[c010 j120])['status'].zero?, 'k10 delivers')
  accepted.(c10)
  again.('k2', 'api 4')
  scene.stop
  saved = scene.ledger
  check.(saved['changes'][c10]['delivery']['verified'].delete('joint'), 'it had the record')
  File.write(scene.ledger_path, JSON.pretty_generate(saved))
  scene.start
  scene.open('m1')
  scene.json('m1', ['withdraw', q, '合'])
  landed.(c10)
  check.(change_of.(c10)['reviews'].size == 1, 'not sent back', change_of.(c10)['reviews'])
  puts 'ok delivered by an older gsdv, without the record: it lands'
  puts 'PASS nmk_joint'
rescue
  puts(scene.screen) rescue nil
  raise
ensure
  scene.cleanup
end
RUBY
