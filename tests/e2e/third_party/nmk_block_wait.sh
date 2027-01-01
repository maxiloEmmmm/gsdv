#!/bin/sh
# NMK v2 holds through the real TUI, socket, ledger and land queue with the fake provider v2
# (docs/nmk-v2.md §11 「去掉 block --hold ready」, pitfalls D and 25): M's `block` and `continue`.
#   1. `block C REASON --wait c --wait d` holds the K's work: its `result` is refused naming
#      both; one done -> still held; both done -> one DependencyMet mail, the K delivers;
#   2. a second `block` replaces the targets; refused: the change itself, a landed change, a
#      change of another M, an unknown ID; `continue` ends waits not needed any more; refused too: a wait that would close a circle through other holds
#      (`depend` as well) or through a step's 前置, naming the circle;
#   3. `block C --hold land --wait c`: accepted but not landed until c lands, then it lands;
#   4. a hold survives a gsdv restart and is released by a landing after it;
#   6. an accepted change whose delivery is missing in the ledger: its landing is refused and held
#      naming that, M is mailed, nothing goes in and the step is not checked off;
#   5. the trunk checked out in another worktree of the user with an uncommitted edit of the
#      same file: the landing pauses naming that worktree and the path, M is mailed, nothing retracted; the
#      user clears it, M `continue` lands it, `continue` with nothing held is refused.
# Example: sh tests/e2e/third_party/nmk_block_wait.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_scene.rb')

steps = {'sa0001' => 'Alpha', 'sb0002' => 'Beta', 'sc0003' => 'Gamma', 'sd0004' => 'Delta',
         'se0005' => 'Epsilon', 'sf0006' => 'Zeta', 'sg0007' => 'Eta', 'sh0008' => 'Theta', 'si0009' => 'Iota',
         'sj0010' => 'Kappa', 'sk0011' => 'Lambda', 'sl0012' => 'Mu', 'sm0013' => 'Nu', 'sn0014' => 'Xi'}
scene = NmkScene.new('block', ms: %w[m1 m2], steps: steps, files: {'src/x.txt' => "x\n"})
check = scene.method(:check)
tree = ->(change) { File.join(scene.nmk_dir, 'worktrees', change) }
landed = ->(c) { scene.landed(c) }
met = ->(c) { scene.ledger['mail'].to_a.count { |m| m['kind'] == 'dependency_met' && m['change'] == c } }
blocks = ->(c) { scene.ledger.dig('changes', c, 'blocks').to_a }
deliver = lambda do |k, c, step, file|
  scene.commit(tree.(c), file, "#{c}\n") unless file.nil?
  probe = file ? "test -f #{file}" : 'true'
  scene.run('m1', {argv: ['--json', 'result', 'done', '--case', scene.case_of(step), '--run', probe, '--change', c], as: k})
end
begin
  # Xi comes after Nu.
  scene.commit(scene.workspace, "gsdv-spec/ps/#{NmkScene::PROJECT}/#{NmkScene::TASK}",
               scene.task_text + "## References\n[1] workspace#sm0013\n[2] workspace#sn0014（前置：[1]）\n")
  scene.start
  scene.open('m1')
  scene.open('m2')
  c = steps.keys.first(8).to_h { |step| [step, scene.json('m1', ['start', scene.node(step)])['change']] }
  a, b, g, d, e, f, h, t = c.values
  other = scene.json('m2', ['start', scene.node('si0009')])['change']
  { 'k1' => a, 'k2' => b, 'k3' => g, 'k4' => d, 'k5' => e, 'k6' => f, 'k7' => h }.each { |k, ch| scene.json('m1', ['declare', k, ch]) }

  # 1. Work held for a change and a question.
  question = scene.json('m1', ['ask', '接口用 v2 吗？'])['question']
  row = scene.run('m1', ['block', b, '等接口', '--wait', a, '--wait', question])
  check.(row['status'].zero? && row['out'].include?("k2 的工作等 #{a}、#{question}"), 'block reply', row)
  row = deliver.('k2', b, 'sb0002', 'src/b.txt')
  check.(row['status'] == 1 && row['err'].include?("在等 #{a}、#{question}"), 'held K result refused', row)
  scene.json('m1', ['withdraw', question, '用 v2'])
  sleep 1
  check.(met.(b).zero? && !blocks.(b).empty?, 'one of two done: still held', blocks.(b))
  deliver.('k1', a, 'sa0001', 'src/a.txt')
  scene.land(a)
  scene.wait_for('b released') { met.(b) == 1 }
  check.(blocks.(b).empty?, 'hold gone', blocks.(b))
  read = scene.json('m1', ['inbox'], as: 'k2')
  check.(read['mail'].count { |m| m['kind'] == 'dependency_met' } == 1, 'k2 reads one DependencyMet', read)
  row = deliver.('k2', b, 'sb0002', nil)
  check.(row['status'].zero?, 'k2 delivers after the release', row)
  scene.land(b)
  puts 'ok block --wait: result refused naming both; one done keeps it; both -> one mail, then delivered'

  # 2. Re-block replaces; refusals.
  scene.json('m1', ['block', g, '先等 Delta', '--wait', d])
  scene.json('m1', ['block', g, '改等 Epsilon', '--wait', e])
  # ledger.json is saved debounced: wait for the second block to show.
  scene.wait_for('second block replaced the targets') { blocks.(g).first.to_h['waits_for'].to_a.map { |w| w.values.first } == [e] }
  check.(blocks.(g).size == 1, 'one hold', blocks.(g))
  [[['block', g, 'x', '--wait', g], g], [['block', g, 'x', '--wait', a], 'already done'],
   [['block', g, 'x', '--wait', 'c999'], 'c999']].each do |argv, word|
    row = scene.run('m1', argv)
    check.(row['status'] == 1 && row['err'].include?(word), "refused: #{argv.join(' ')}", row)
  end
  row = scene.run('m1', ['block', other, 'x', '--wait', e])
  check.(row['status'] == 1 && row['err'].include?('m2'), 'another M\'s change refused', row)
  # Not needed any more: M ends the waits of a `depend` and of a `block` at once, the K delivers.
  scene.json('m1', ['depend', e, '--change', h], as: 'k7')
  scene.json('m1', ['block', h, '--hold', 'land', '--wait', d])
  scene.wait_for('both waits saved') { blocks.(h).size == 2 }
  row = scene.run('m1', ['continue', h])
  check.(row['status'].zero? && row['out'].include?("不再等 #{e}") && row['out'].include?("不再等 #{d}"), 'continue ends the waits', row)
  scene.wait_for('nothing held') { blocks.(h).empty? }
  puts 'ok block: a second block replaces the targets; itself, landed, unknown, other M refused'
  ring = %w[sj0010 sk0011 sl0012 sm0013 sn0014].map { |step| scene.json('m1', ['start', scene.node(step)])['change'] }
  r1, r2, r3, nu, xi = ring
  { 'k10' => r1, 'k11' => r2, 'k12' => r3, 'k13' => nu }.each { |k, ch| scene.json('m1', ['declare', k, ch]) }
  scene.json('m1', ['depend', r2, '--change', r1], as: 'k10')
  scene.json('m1', ['block', r2, '等它', '--wait', r3])
  row = scene.run('m1', {argv: ['depend', r1, '--change', r3], as: 'k12'})
  check.(row['status'] == 1 && row['err'].include?("#{r3} → #{r1} → #{r2} → #{r3}"), 'depend that closes a circle refused, naming it', row)
  row = scene.run('m1', ['block', r3, '--hold', 'land', '--wait', r1])
  check.(row['status'] == 1 && row['err'].include?("#{r3} → #{r1} → #{r2} → #{r3}"), 'block as well', row)
  check.(blocks.(r3).empty?, 'nothing held', blocks.(r3))
  row = scene.run('m1', {argv: ['depend', xi, '--change', nu], as: 'k13'})
  check.(row['status'] == 1 && row['err'].include?("#{nu} → #{xi} → #{nu}"), 'a circle through 前置 refused', row)
  puts 'ok waits in a circle refused, naming it: through holds and through 前置'

  # 3. Landing held for another change.
  scene.json('m1', ['block', d, '--hold', 'land', '--wait', e])
  deliver.('k4', d, 'sd0004', 'src/d.txt')
  scene.accept(d)
  sleep 2
  check.(!scene.ledger.dig('changes', d, 'landed_at'), 'held landing waits', blocks.(d))
  deliver.('k5', e, 'se0005', 'src/e.txt')
  scene.land(e)
  landed.(d)
  puts 'ok block --hold land: accepted, landed only after its target landed'

  # 4. A hold across a restart.
  scene.json('m1', ['block', f, '等 Eta', '--wait', h])
  scene.wait_for('hold saved') { blocks.(f).any? }
  scene.stop
  scene.start
  scene.open('m1')
  check.(blocks.(f).first['waits_for'].map { |w| w.values.first } == [h], 'the hold survived', blocks.(f))
  deliver.('k7', h, 'sg0007', 'src/h.txt')
  scene.land(h)
  scene.wait_for('f released after the restart') { met.(f) == 1 && blocks.(f).empty? }
  puts 'ok restart: hold kept, released by a landing after the restart'

  # 6. The delivery an accepted round was given for is not in the ledger any more.
  question = scene.json('m1', ['ask', 'Zeta 现在合吗？'])['question']
  scene.json('m1', ['block', f, '--hold', 'land', '--wait', question])
  row = deliver.('k6', f, 'sf0006', 'src/f.txt')
  check.(row['status'].zero?, 'k6 delivers', row)
  scene.accept(f)
  scene.wait_for('f accepted, waiting to land') { scene.ledger['land_queue'].to_a.include?(f) }
  scene.stop
  saved = scene.ledger
  check.(saved['changes'][f].delete('delivery') && saved['changes'][f].delete('blocks'), 'the ledger had both', saved['changes'][f])
  File.write(scene.ledger_path, JSON.pretty_generate(saved))
  scene.start
  held = scene.wait_for('the landing refused') { blocks.(f).find { |bl| bl['action'] == 'land' } }
  check.(held['reason'].include?('the ledger holds no such delivery'), 'the hold says why', held)
  told = scene.wait_for('m1 is mailed') { scene.ledger['mail'].to_a.find { |m| m['kind'] == 'land_held' && m['text'].include?(f) } }
  check.(told['text'].include?('the ledger holds no such delivery'), 'the mail says why', told)
  sleep 3
  check.(!scene.ledger.dig('changes', f, 'landed_at') && scene.journal.none? { |r| r['ev'] == 'trunk_advance' && r['change'] == f } &&
         scene.git('ls-tree', '--name-only', 'main', 'src/f.txt').empty?, 'nothing went in', scene.ledger.dig('changes', f))
  check.(scene.git('show', "main:gsdv-spec/ps/#{NmkScene::PROJECT}/#{NmkScene::TASK}").include?('## [ ]sf0006'), 'the step is not checked off')
  puts 'ok a landing without its delivery in the ledger: refused and held, M mailed, the step stays open'

  # 5. The trunk in another worktree of the user with an overlapping edit.
  scene.git('switch', '-q', '-c', 'userdev')
  user_tree = File.join(scene.run_dir, 'user-main')
  scene.git('worktree', 'add', '-q', user_tree, 'main')
  File.write(File.join(user_tree, 'src', 'x.txt'), "user edit\n")
  scene.json('m1', ['declare', 'k8', t])
  File.write(File.join(tree.(t), 'src', 'x.txt'), "k8\n")
  scene.git('commit', '-qam', 'x by k8', dir: tree.(t))
  row = deliver.('k8', t, 'sh0008', nil)
  check.(row['status'].zero?, 'k8 delivers', row)
  scene.accept(t)
  held = scene.wait_for('landing paused', 90) { blocks.(t).find { |bl| bl['action'] == 'land' || bl.dig('action', 'land') } }
  check.(held['reason'].include?('user-main') && held['reason'].include?('src/x.txt'), 'pause names the worktree and path', held)
  mine = scene.json('m1', ['inbox'])
  told = mine['mail'].select { |m| m['kind'] == 'land_held' && m['text'].start_with?("#{t} ") }
  check.(told.size == 1 && told.first['text'].include?(t) && told.first['text'].include?('src/x.txt'), 'm1 is mailed once that the landing is held', mine)
  check.(scene.ledger.dig('changes', t, 'reviews').to_a.last.to_s.include?('accepted'), 'delivery not retracted', scene.ledger.dig('changes', t, 'reviews'))
  File.write(File.join(user_tree, 'src', 'x.txt'), "x\n")
  row = scene.run('m1', ['continue', t])
  check.(row['status'].zero? && row['out'].include?('合入'), 'continue the landing', row)
  landed.(t)
  check.(scene.git('show', 'main:src/x.txt') == 'k8', 'k8 landed')
  row = scene.run('m1', ['continue', t])
  check.(row['status'] == 1, 'continue with nothing held refused', row)
  puts 'ok pitfall 25: landing paused naming the user worktree and path, not retracted; cleared + continue lands'
  puts 'PASS nmk_block_wait'
rescue
  puts(scene.screen) rescue nil
  raise
ensure
  scene.cleanup
end
RUBY
