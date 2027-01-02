#!/bin/sh
# NMK v2 verification and landing line through the real TUI, socket and ledger with the fake
# provider v2 (docs/nmk-workflow.md 「交付、验收、合入」; pitfalls §10.3 and 26–29; the valuable cases
# of v1's reported_cases, env_verify, verify_guards and block_wait). What a run of tests on machines
# does is nmk_run_tests.sh, code that came in after them nmk_land_tests.sh:
# - `--run` delivery: the gate runs and passes, gsdv does not accept by itself: the M gets one
#   [看代码] mail with the result of the case; on its `accept` the change lands, the step is checked
#   off, Landed mail on the change (the M reads it as a landing, no K to wake); `result` and
#   `worktree` afterwards are refused;
# - a test-only delivery: the mail says so; `return` (Returned mail to the K), a new round, `accept`,
#   lands;
# - files of a spec's `docs/` folder: a K changing a document or a kept panel is refused, one
#   delivering new and changed docs files lands them like code, also over the same files
#   uncommitted in the user's checkout; other content there blocks the landing and stays; a document
#   that conflicts takes main's version without losing the docs files;
# - the land queue lands one change at a time; one tested before the other landed waits for its M, who
#   reads which code came in, and lands on `continue` without its tests running again;
# - a gate recorded as running when gsdv stops runs again after the restart, also before the
#   workspace's gate passes; its round waits for the M, which starts once that passed;
# - gsdv itself cannot run a gate (its runs folder is blocked): the third failure pauses NMK, the
#   run stays recorded, and 「确认恢复」 runs it again without a new `result`;
# - the M stopped by its main dialogue while a gate runs, then a restart: the gate runs and its round
#   waits; the M is not started nor nudged; started by the main dialogue, it accepts and it lands;
# - the workspace paused by hand: the M ends at once and stays down, the gate that runs finishes, an
#   accepted change does not land, also after a document load and a restart; 「确认恢复」 lets all go on;
# - an accepted change that only waits to land, its M stopped by the main dialogue, then a restart in
#   the Agents view: it lands, the M is not started nor nudged;
# - a delivery that changes nothing still lands (check-off only);
# - a delivered change declared to another K, while its gate runs or while the M reads its code,
#   keeps its delivery and lands it;
# - a second `result` while the M reads the first: round 1 is superseded, the mail names round 2 and
#   its commit, `accept C 1` is refused, `accept C 2` lands the second version; the same commit
#   delivered another way is a new round too;
# - a test the M wanted before landing (`accept … --run`) that fails does not stop the change queued
#   behind it;
# - a change whose step lost its cases since goes to the M, lands on its `accept` and is checked off;
# - a check-off that could not go in (the spec branch locked) is tried again by itself;
# - `amend` takes a pending round and running tests with it, an accepted change refuses it;
# - a trunk rewritten like `git pull --rebase` (and edited again) does not retract deliveries
#   cut before it: both deliver, land and keep the trunk's document;
# - a K's `depend` on a landing and a question: when both are done, one DependencyMet mail
#   (scenario 14), in either order.
# - the user rewrites the target branch (`pull --rebase`-like) while c13 is in development and
#   c14's delivery awaits its verdict: the next load journals `trunk_rewritten` and mails both on
#   the change (M sees one wake line per K, the K reads it in full): c13's K merges main first,
#   c14's delivery goes on and is not retracted; both land.
# - evidence of a change landed or cancelled over 7 days ago is deleted, and so are the runs K did
#   themselves on code nobody ran for 7 days; everything else stays.
# Example: sh tests/e2e/third_party/nmk_verify.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_scene.rb')

steps = {'sa0001' => 'Alpha', 'sb0002' => 'Beta', 'sc0003' => 'Gamma', 'sd0004' => 'Delta',
         'se0005' => 'Epsilon', 'sf0006' => 'Zeta', 'sg0007' => 'Eta', 'sh0008' => 'Theta',
         'si0009' => 'Iota', 'sj0010' => 'Kappa', 'sk0011' => 'Lambda', 'sl0012' => 'Mu',
         'sm0013' => 'Nu', 'sn0014' => 'Xi', 'so0015' => 'Omicron', 'sp0016' => 'Pi',
         'sq0017' => 'Rho', 'sr0018' => 'Sigma', 'st0019' => 'Tau', 'su0020' => 'Upsilon',
         'sv0021' => 'Phi', 'sw0022' => 'Chi', 'sx0023' => 'Psi', 'sy0024' => 'Omega', 'sz0025' => 'Digamma',
         'ta0026' => 'Stigma', 'tb0027' => 'Koppa', 'tc0028' => 'Sampi', 'td0029' => 'San',
         'te0030' => 'Heta', 'tf0031' => 'Sho'}
docs = "gsdv-spec/ps/#{NmkScene::PROJECT}/docs"
scene = NmkScene.new('verify', ms: %w[m1], steps: steps, files: {"#{docs}/old.md" => "# old\n\nfirst\n"})
check = scene.method(:check)
tree = ->(change) { File.join(scene.nmk_dir, 'worktrees', change) }
# The change of each step, in the order started. Example: change.('sa0001') -> "c1".
changes = {}
change = ->(step) { changes.fetch(step) }
# Deliver `step`'s change as `k` with one case. Example: deliver.('k1', 'sa0001', ['--run', 'true']).
deliver = lambda do |k, step, proof, text: 'done'|
  scene.run('m1', {argv: ['--json', 'result', text, '--case', scene.case_of(step), *proof, '--change', change.(step)], as: k})
end
landed = ->(c, seconds = 120) { scene.landed(c, seconds) }
# Accept what was delivered for a change and wait for its landing. Example: land.('c1').
land = ->(c, **how) { scene.land(c, **how) }
rows = ->(ev, c) { scene.journal.select { |row| row['ev'] == ev && row['change'] == c } }
ticked = ->(step) { scene.git('show', "main:gsdv-spec/ps/#{NmkScene::PROJECT}/#{NmkScene::TASK}").include?("## [x]#{step}") }
begin
  scene.start
  scene.open('m1')
  steps.keys.each { |step| changes[step] = scene.json('m1', ['start', scene.node(step)])['change'] }
  # The cases of one go once it is under way: a change open already is left alone.
  task = "gsdv-spec/ps/#{NmkScene::PROJECT}/#{NmkScene::TASK}"
  File.write(File.join(scene.workspace, task), scene.git('show', "main:#{task}").sub(/(## \[ \]sy0024 .*?\n\n)### 需要验证如下\n.*?\n\n/m, '\1') + "\n")
  scene.git('commit', '-qm', 'no case', '--', task)

  # A. `--run` delivery: gate, [看代码], accept, land, check-off, Landed mail; result after it refused.
  scene.json('m1', ['declare', 'k1', change.('sa0001')])
  scene.commit(tree.(change.('sa0001')), 'src/alpha.txt', "alpha\n")
  # The parts of `result` in another order, as real models write it.
  row = scene.run('m1', {argv: ['--json', 'result', '--change', change.('sa0001'), 'done', '--case', scene.case_of('sa0001'), '--run', 'test -f src/alpha.txt'], as: 'k1'})
  check.(row['status'].zero? && JSON.parse(row['out'])['verify'] == 'running', 'gate running', row)
  scene.pending_round(change.('sa0001'))
  read = scene.json('m1', ['inbox'])['mail'].select { |mail| mail['kind'] == 'review' }
  check.(read.size == 1 && read.first['text'].start_with?("[看代码] #{change.('sa0001')} 第 1 轮") && read.first['text'].include?('--run test -f src/alpha.txt：通过') &&
         !read.first['text'].include?('注意：'), 'm1 is asked to read the code, with the result', read)
  sleep 2
  check.(rows.('verdict', change.('sa0001')).empty? && rows.('land', change.('sa0001')).empty? && !scene.ledger.dig('changes', change.('sa0001'), 'landed_at'), 'nothing lands before m1 accepts')
  land.(change.('sa0001'))
  check.(rows.('verdict', change.('sa0001')).map { |one| one['accepted'] } == [true], 'accepted once, by m1')
  check.(scene.git('show', 'main:src/alpha.txt') == 'alpha' && ticked.('sa0001'), 'landed on main and checked off')
  # The M learns of the landing without waking the K; the closed change has no worktree to give.
  row = scene.run('m1', ['inbox'])
  check.(row['out'].include?("#{change.('sa0001')}（k1）已合入，不用叫醒 k1"), 'm1 reads the landing itself', row)
  inbox = scene.json('m1', ['inbox'], as: 'k1')
  check.(inbox['mail'].any? { |mail| mail['kind'] == 'landed' }, 'k1 reads the Landed mail', inbox)
  row = scene.run('m1', {argv: ['worktree', '--change', change.('sa0001')], as: 'k1'})
  check.(row['status'] == 1 && row['err'].include?('已合入') && !File.exist?(tree.(change.('sa0001'))), 'no worktree for a landed change', row)
  row = scene.run('m1', ['declarations'])
  check.(row['out'].include?("k1：#{change.('sa0001')}（已合入）"), 'declarations tell a landed change', row)
  row = deliver.('k1', 'sa0001', ['--run', 'true'], text: 'again')
  check.(row['status'] == 1 && row['err'].include?('已验收'), 'result after acceptance is refused', row)
  puts 'ok --run: gate passed, accepted by the M alone, landed with the check-off, Landed mail; a later result refused'

  # B. Test-only delivery: M is told so, returns, then accepts the next round.
  b = change.('sb0002')
  scene.json('m1', ['declare', 'k2', b])
  scene.commit(tree.(b), 'tests/e2e/beta.sh', "true\n")
  deliver.('k2', 'sb0002', ['--run', 'test -f tests/e2e/beta.sh'])
  scene.wait_for("#{b} manager review") { rows.('manager_review', b).any? }
  mine = scene.json('m1', ['inbox'])
  check.(mine['mail'].any? { |mail| mail['kind'] == 'review' && mail['text'].include?("accept #{b} 1") && mail['text'].include?('注意：改动全在测试路径（tests/e2e/beta.sh）') }, 'm1 is told that only tests changed', mine)
  scene.json('m1', ['return', b, '1', '缺少真正的实现'])
  flight = scene.json('m1', ['change', b])['flight']
  check.(flight['state']['state'] == 'developing' && flight['since'], 'a returned change is in development again, with its age', flight)
  k2 = scene.json('m1', ['inbox'], as: 'k2')
  check.(k2['mail'].any? { |mail| mail['kind'] == 'returned' && mail['text'].include?('缺少真正的实现') }, 'k2 reads the return', k2)
  scene.commit(tree.(b), 'src/beta.txt', "beta\n")
  deliver.('k2', 'sb0002', ['--run', 'test -f src/beta.txt'])
  land.(b, round: 2)
  check.(scene.ledger.dig('changes', b, 'reviews').map { |r| r['status'].is_a?(Hash) ? r['status'].keys.first : r['status'] } == %w[returned accepted],
         'round 1 returned, round 2 accepted', scene.ledger.dig('changes', b, 'reviews'))
  puts 'ok code review: a test-only round went to m1, returned with its reason to k2, the next round landed'

  # G. Research delivered in `docs/`: documents refused, docs files land like code.
  g = change.('td0029')
  scene.json('m1', ['declare', 'k30', g])
  root = "gsdv-spec/ps/#{NmkScene::PROJECT}/root.md"
  scene.commit(tree.(g), "#{docs}/ui/new.md", "# new\n")
  scene.commit(tree.(g), "#{docs}/old.md", "# old\n\nsecond\n")
  scene.commit(tree.(g), "#{docs}/data.bin", "a\0b")
  proof = ['--run', "test -f #{docs}/ui/new.md && grep -q second #{docs}/old.md"]
  [root, task, 'gsdv-spec/.panels/x.json'].each do |path|
    scene.commit(tree.(g), path, "x\n")
    row = deliver.('k30', 'td0029', proof)
    check.(row['status'] == 1 && row['err'].include?(path) && !row['err'].include?("#{docs}/"), "#{path} is no K's to change", row)
    scene.git('reset', '-q', '--hard', 'HEAD~1', dir: tree.(g))
  end
  # The same new file lies uncommitted in the user's checkout, as when an N had written it there.
  mine = File.join(scene.workspace, docs, 'ui', 'new.md')
  FileUtils.mkdir_p(File.dirname(mine))
  File.write(mine, "# new\n")
  row = deliver.('k30', 'td0029', proof)
  check.(row['status'].zero?, 'docs files are delivered', row)
  land.(g)
  check.(rows.('manager_review', g).map { |one| one['why'] } == [''], 'docs files are no tests: nothing to mind', rows.('manager_review', g))
  check.(scene.git('show', "main:#{docs}/old.md").end_with?('second') && scene.git('ls-tree', '-r', '--name-only', 'main', docs).lines.size == 3, 'the three files are on main')
  check.(File.read(mine) == "# new\n" && scene.git('status', '--porcelain', '--', 'gsdv-spec').empty?, 'the checkout has them, committed', scene.git('status', '--porcelain'))

  # Other content in the user's checkout blocks the landing and is not touched.
  h = change.('te0030')
  scene.json('m1', ['declare', 'k31', h])
  scene.commit(tree.(h), "#{docs}/clash.md", "from the K\n")
  clash = File.join(scene.workspace, docs, 'clash.md')
  File.write(clash, "from the user\n")
  deliver.('k31', 'te0030', ['--run', "test -f #{docs}/clash.md"])
  scene.accept(h)
  scene.wait_for("#{h} held") { scene.ledger['mail'].to_a.any? { |mail| mail['text'].include?("#{h} 已验收，但合不进去") && mail['text'].include?('clash.md') } }
  check.(File.read(clash) == "from the user\n" && !scene.ledger.dig('changes', h, 'landed_at'), 'the user\'s file stays')
  File.delete(clash)
  scene.json('m1', ['continue', h])
  landed.(h)
  check.(File.read(clash) == "from the K\n", 'landed once it was out of the way')

  # An old copy of a document conflicts with main: main's is taken, the docs file is kept.
  i = change.('tf0031')
  scene.json('m1', ['declare', 'k32', i])
  line = 'Sho的说明。'
  scene.commit(tree.(i), task, File.read(File.join(tree.(i), task)).sub(line, 'Sho的旧说明。'))
  scene.commit(tree.(i), "#{docs}/kept.md", "kept\n")
  File.write(File.join(scene.workspace, task), scene.git('show', "main:#{task}").sub(line, 'Sho的新说明。') + "\n")
  scene.git('commit', '-qm', 'reworded', '--', task)
  row = deliver.('k32', 'tf0031', ['--run', "test -f #{docs}/kept.md && grep -q 新说明 #{task}"])
  check.(row['status'].zero?, 'delivered over a conflicting old document', row)
  land.(i)
  check.(scene.git('show', "main:#{docs}/kept.md") == 'kept' && scene.git('show', "main:#{task}").include?('Sho的新说明。') && ticked.('tf0031'), 'the docs file landed, the document is main\'s')
  puts 'ok docs/: documents refused, docs files land over the same uncommitted ones, other content blocks, a document conflict keeps them'

  # C + H. Land queue: c4, tested before c3 landed, waits for its M and is not tested again.
  c, d = change.('sc0003'), change.('sd0004')
  scene.json('m1', ['declare', 'k3', c])
  scene.json('m1', ['declare', 'k4', d])
  scene.commit(tree.(c), 'src/gamma.txt', "gamma\n")
  scene.commit(tree.(d), 'tests/delta_test.txt', "delta\n")
  # c4 first: its gate runs on the trunk before c3 lands.
  deliver.('k4', 'sd0004', ['--run', 'test -f tests/delta_test.txt'])
  deliver.('k3', 'sc0003', ['--run', 'test -f src/gamma.txt'])
  scene.pending_round(d)
  land.(c)
  scene.accept(d, round: 1)
  scene.wait_for("#{d} waits for its M") { scene.asked?(d) }
  told = scene.json('m1', ['inbox'])['mail'].select { |mail| mail['kind'] == 'land_held' && mail['text'].start_with?("#{d} ") }
  check.(told.size == 1 && told.first['text'].include?("#{d} 已验收，还没合入：main 又进了别的代码，动了 src/gamma.txt（#{c} "), 'm1 reads what c3 brought', told)
  sleep 2
  check.(!scene.ledger.dig('changes', d, 'landed_at'), 'and c4 waits')
  scene.json('m1', ['continue', d])
  scene.wait_for("#{d} landed") { scene.ledger.dig('changes', d, 'landed_at') }
  sleep 3
  land_runs = ->(x) { rows.('verify', x).count { |row| row['purpose'] == 'land' && row['state'] == 'running' } }
  check.(land_runs.(d).zero? && land_runs.(c).zero?, 'neither ran its test again',
         rows.('verify', d))
  check.(scene.git('show', 'main:src/gamma.txt') == 'gamma' && scene.git('show', 'main:tests/delta_test.txt') == 'delta', 'both on main')
  puts 'ok land queue: c3 landed; c4, tested before that, was asked about, landed on continue without another run'

  # E. A delivery that changes nothing still lands (check-off only).
  f = change.('sf0006')
  scene.json('m1', ['declare', 'k6', f])
  deliver.('k6', 'sf0006', ['--run', 'true'])
  land.(f)
  check.(ticked.('sf0006') && rows.('trunk_advance', f).size == 1, 'the empty change checked its step off', rows.('land', f))
  puts 'ok no diff: the change landed as its step\'s check-off'

  # 1. The change is declared to another K after its delivery: the delivery stays the change's.
  statuses = ->(c) { scene.ledger.dig('changes', c, 'reviews').to_a.map { |r| r['status'].is_a?(Hash) ? r['status'].keys.first : r['status'] } }
  rounds = ->(c, n) { scene.wait_for("#{c} manager review #{n}") { rows.('manager_review', c).size == n } }
  moved = change.('su0020')
  scene.json('m1', ['declare', 'k20', moved])
  scene.commit(tree.(moved), 'tests/upsilon_test.txt', "upsilon\n")
  deliver.('k20', 'su0020', ['--run', 'test -f tests/upsilon_test.txt'])
  rounds.(moved, 1)
  scene.json('m1', ['declare', 'k21', moved])
  scene.json('m1', ['accept', moved, '1'])
  landed.(moved)
  check.(scene.git('ls-tree', '--name-only', 'main', 'tests/upsilon_test.txt') != '' && ticked.('su0020'), 'the delivery of k20 landed under k21')
  gate = change.('tc0028')
  scene.json('m1', ['declare', 'k22', gate])
  scene.commit(tree.(gate), 'src/sampi.txt', "sampi\n")
  deliver.('k22', 'tc0028', ['--run', 'sleep 3; test -f src/sampi.txt'])
  scene.json('m1', ['declare', 'k23', gate])
  land.(gate)
  check.(scene.git('show', 'main:src/sampi.txt') == 'sampi', 'its running gate counts under the new K')
  puts 'ok declared to another K after the delivery: the delivery and its running gate stay with the change'

  # 2. A second result while the M reads the first: only what the M read lands.
  twice = change.('sv0021')
  scene.json('m1', ['declare', 'k24', twice])
  phi = ['--run', 'test -f tests/phi_test.txt']
  scene.commit(tree.(twice), 'tests/phi_test.txt', "v1\n")
  deliver.('k24', 'sv0021', phi)
  rounds.(twice, 1)
  scene.commit(tree.(twice), 'tests/phi_test.txt', "v2\n")
  row = deliver.('k24', 'sv0021', phi)
  check.(row['status'].zero? && !JSON.parse(row['out'])['duplicate'], 'the same words on a new commit are a new delivery', row)
  rounds.(twice, 2)
  head = scene.git('rev-parse', 'HEAD', dir: tree.(twice))
  mail = scene.json('m1', ['inbox'])['mail'].select { |m| m['kind'] == 'review' }.last
  check.(mail['text'].include?("accept #{twice} 2") && mail['text'].include?(head[0, 10]) && mail['text'].include?('第 1 轮作废'), 'the mail names round 2, its commit and that round 1 is void', mail)
  row = scene.run('m1', ['accept', twice, '1'])
  check.(row['status'] == 1 && row['err'].include?("#{twice} 第 1 轮已作废") && row['err'].include?('第 2 轮'), 'round 1 takes no verdict', row)
  # The same commit, verified another way: a new round, though the trial tree does not change.
  row = deliver.('k24', 'sv0021', phi)
  check.(JSON.parse(row['out'])['duplicate'], 'a plain repeat is told so', row)
  deliver.('k24', 'sv0021', ['--run', 'grep -q v2 tests/phi_test.txt'])
  rounds.(twice, 3)
  check.(scene.run('m1', ['return', twice, '2', 'x'])['status'] == 1, 'round 2 is void as well')
  scene.json('m1', ['accept', twice, '3'])
  landed.(twice)
  check.(scene.git('show', 'main:tests/phi_test.txt') == 'v2' && statuses.(twice) == %w[superseded superseded accepted], 'the accepted commit landed', statuses.(twice))
  puts 'ok a second result supersedes the round the M reads: old rounds refused, the accepted commit lands'

  # 8. The test its M wanted before landing the first in the queue fails: the one behind it lands.
  first, behind = change.('sw0022'), change.('sx0023')
  scene.json('m1', ['declare', 'k25', first])
  scene.json('m1', ['declare', 'k26', behind])
  scene.commit(tree.(first), 'tests/chi_test.txt', "chi\n")
  scene.commit(tree.(behind), 'tests/psi_test.txt', "psi\n")
  deliver.('k25', 'sw0022', ['--run', 'sleep 4; test ! -f src/blocker.txt'])
  deliver.('k26', 'sx0023', ['--run', 'true'])
  rounds.(first, 1)
  rounds.(behind, 1)
  scene.commit(scene.workspace, 'src/blocker.txt', "in the way\n")
  scene.json('m1', ['accept', first, '1', '--run', 'sleep 4; test ! -f src/blocker.txt'])
  scene.json('m1', ['accept', behind, '1'])
  landed.(behind, 40)
  check.(statuses.(first) == ['returned'] && !scene.ledger.dig('changes', first, 'landed_at'), 'the first went back', scene.ledger.dig('changes', first))
  flight = scene.json('m1', ['change', first])['flight']
  check.(flight['state']['state'] == 'failed', 'and reads as failed', flight)
  puts 'ok land queue: a test that fails before landing does not stop the change behind it'

  # 10. A step whose cases are gone: nothing verified it, the M reads the code; it is checked off.
  bare = change.('sy0024')
  scene.json('m1', ['declare', 'k27', bare])
  scene.commit(tree.(bare), 'src/omega.txt', "omega\n")
  row = scene.run('m1', {argv: ['--json', 'result', 'done', '--change', bare], as: 'k27'})
  check.(row['status'].zero?, 'a result without cases', row)
  rounds.(bare, 1)
  mail = scene.json('m1', ['inbox'])['mail'].select { |m| m['kind'] == 'review' }.last
  check.(mail['text'].include?('没有写 case'), 'the M is told why', mail)
  scene.json('m1', ['accept', bare, '1'])
  landed.(bare)
  check.(ticked.('sy0024') && scene.git('show', 'main:src/omega.txt') == 'omega', 'landed and checked off')
  puts 'ok a step without cases: read by the M, landed, checked off'

  # 11. The check-off cannot go in (the spec branch is locked): owed until it is in.
  scene.open('c-main')
  side = change.('sz0025')
  row = scene.run('c-main', ['branch', scene.node('sz0025'), 'side', '--from', 'main'])
  check.(row['status'].zero?, 'the step gets a target branch of its own', row)
  scene.json('m1', ['declare', 'k28', side])
  scene.commit(tree.(side), 'src/digamma.txt', "digamma\n")
  lock = File.join(scene.workspace, '.git', 'refs', 'heads', 'main.lock')
  File.write(lock, '')
  deliver.('k28', 'sz0025', ['--run', 'test -f src/digamma.txt'])
  land.(side)
  scene.wait_for('the check-off tried') { scene.journal.any? { |r| r['ev'] == 'merge_failed' || (r['ev'] == 'land' && r['change'] == side && r['outcome'] == 'check_waits') } }
  check.(!ticked.('sz0025'), 'not checked off while locked')
  File.delete(lock)
  scene.wait_for('the owed check-off', 50) { ticked.('sz0025') }
  puts 'ok check-off: kept owed and tried again by itself once the spec branch is free'

  # 4. amend: what was delivered for the old plan is void.
  voided = change.('ta0026')
  scene.json('m1', ['declare', 'k29', voided])
  scene.commit(tree.(voided), 'tests/stigma_test.txt', "stigma\n")
  stigma = ['--run', 'test -f tests/stigma_test.txt']
  deliver.('k29', 'ta0026', stigma)
  rounds.(voided, 1)
  amend = ->(c, step) { scene.run('c-main', ['amend', c, '--invalidates', scene.case_of(step), '预期变了']) }
  check.(amend.(voided, 'ta0026')['status'].zero?, 'amended while the M reads the code')
  scene.wait_for('round 1 superseded') { statuses.(voided) == ['superseded'] }
  row = scene.run('m1', ['accept', voided, '1'])
  check.(row['status'] == 1 && row['err'].include?('已作废'), 'the round of the old plan takes no verdict', row)
  check.(scene.json('m1', ['change', voided])['flight']['state']['state'] == 'developing', 'back in development')
  scene.wait_for('out of the trial worktree') { !scene.ledger['lanes'].to_a.to_json.include?("\"#{voided}\"") }
  deliver.('k29', 'ta0026', stigma)
  rounds.(voided, 2)
  question = scene.json('m1', ['ask', '现在合入吗？'])['question']
  scene.json('m1', ['block', voided, '--hold', 'land', '--wait', question])
  scene.json('m1', ['accept', voided, '2'])
  row = amend.(voided, 'ta0026')
  check.(row['status'] == 1 && row['err'].include?('accepted and landing'), 'an accepted change takes no amend', row)
  scene.json('m1', ['withdraw', question, '合'])
  landed.(voided)
  # A test that runs is stopped with everything it started.
  running = change.('tb0027')
  scene.json('m1', ['declare', 'k30', running])
  scene.commit(tree.(running), 'src/koppa.txt', "koppa\n")
  sleeping = -> { system('pgrep', '-qf', 'sleep 300.27') }
  deliver.('k30', 'tb0027', ['--run', 'sleep 300.27; true'])
  scene.wait_for('the gate runs') { sleeping.() }
  check.(amend.(running, 'tb0027')['status'].zero?, 'amended while the gate runs')
  scene.wait_for('its command is gone', 15) { !sleeping.() }
  deliver.('k30', 'tb0027', ['--run', 'test -f src/koppa.txt'])
  land.(running)
  puts 'ok amend: the pending round and the running test go, an accepted change refuses it'

  # G. Trunk rewritten (like `git pull --rebase`) and edited again: deliveries cut before it go in.
  g, h = change.('sg0007'), change.('sh0008')
  sleep 2
  doc = "gsdv-spec/ps/#{NmkScene::PROJECT}/#{NmkScene::TASK}"
  edit = ->(from, to) { File.write(File.join(scene.workspace, doc), File.read(File.join(scene.workspace, doc)).sub(from, to)) }
  edit.('任务说明。', '任务说明（e1）。')
  scene.git('commit', '-qam', 'spec e1')
  e1 = scene.git('rev-parse', 'HEAD')
  scene.json('m1', ['declare', 'k7', g])
  scene.json('m1', ['declare', 'k8', h])
  scene.commit(tree.(g), 'src/eta.txt', "eta\n")
  scene.commit(tree.(h), 'src/theta.txt', "theta\n")
  scene.git('reset', '-q', '--hard', 'HEAD~1')
  scene.commit(scene.workspace, 'mate.txt', "mate\n")
  scene.git('cherry-pick', e1)
  edit.('任务说明（e1）。', '任务说明（e2）。')
  scene.git('commit', '-qam', 'spec e2')
  check.(!system('git', '-C', scene.workspace, 'merge-base', '--is-ancestor', e1, 'main'), 'main was rewritten')
  [[g, 'k7', 'sg0007', 'src/eta.txt'], [h, 'k8', 'sh0008', 'src/theta.txt']].each do |id, k, step, file|
    row = deliver.(k, step, ['--run', "test -f #{file}"])
    check.(row['status'].zero?, "#{id} delivered from before the rewrite", row)
  end
  land.(g)
  land.(h)
  check.(rows.('merge', g).none? { |row| %w[refused bounced].include?(row['outcome']) } &&
         rows.('merge', h).none? { |row| %w[refused bounced].include?(row['outcome']) }, 'nothing refused or retracted')
  main_doc = scene.git('show', "main:#{doc}")
  check.(main_doc.include?('任务说明（e2）。') && scene.git('show', 'main:mate.txt') == 'mate', 'main kept its document and history', main_doc)
  check.(land_runs.(h).zero? && land_runs.(g).zero?, 'no run before landing')
  puts 'ok rewritten trunk: deliveries cut before the rewrite were neither refused nor retracted, landed keeping main\'s document'

  # Scenario 14: a K waits for a landing and a question; when both are done, one mail, either order.
  [%w[si0009 sj0010 question], %w[sk0011 sl0012 landing]].each do |held_step, blocker_step, first|
    held, blocker = change.(held_step), change.(blocker_step)
    k, kb = "k#{held_step[-2..].to_i}", "k#{blocker_step[-2..].to_i}"
    scene.json('m1', ['declare', k, held])
    scene.json('m1', ['declare', kb, blocker])
    question = scene.json('m1', ['ask', "#{held} 用哪个接口？"])['question']
    waits = scene.json('m1', ['depend', question, blocker, '--change', held], as: k)
    check.(waits['waits_for'] == [question, blocker], "#{held} waits for both", waits)
    settle_question = -> { scene.json('m1', ['withdraw', question, '已定']) }
    land_blocker = lambda do
      scene.commit(tree.(blocker), "src/#{blocker}.txt", "#{blocker}\n")
      deliver.(kb, blocker_step, ['--run', "test -f src/#{blocker}.txt"])
      land.(blocker)
    end
    met = -> { scene.ledger['mail'].to_a.count { |mail| mail['kind'] == 'dependency_met' && mail['change'] == held } }
    first == 'question' ? settle_question.() : land_blocker.()
    sleep 1
    check.(met.().zero?, "#{held}: one of two done, no mail yet")
    first == 'question' ? land_blocker.() : settle_question.()
    scene.wait_for("#{held} released") { met.() == 1 }
    sleep 2
    mine = scene.json('m1', ['inbox'])
    wake = mine['wake'].select { |line| line['k'] == k && line['change'] == held }
    check.(met.() == 1 && wake.size == 1 && wake.first['unread'] == 1, "#{held}: exactly one mail, one wake line", mine)
    read = scene.json('m1', ['inbox'], as: k)
    check.(read['mail'].map { |mail| mail['kind'] } == ['dependency_met'], "#{k} reads it", read)
    check.(scene.ledger.dig('changes', held, 'blocks').to_a.empty?, "#{held} hold released")
  end
  puts 'ok scenario 14: depend on a landing and a question -> one DependencyMet mail in either order, one wake line'

  # R. The user rewrites main: every open change on it is mailed; deliveries are not retracted.
  dev, sent = change.('sm0013'), change.('sn0014')
  scene.json('m1', ['declare', 'k13', dev])
  scene.json('m1', ['declare', 'k14', sent])
  scene.commit(tree.(sent), 'tests/xi_test.txt', "xi\n")
  deliver.('k14', 'sn0014', ['--run', 'test -f tests/xi_test.txt'])
  scene.wait_for("#{sent} manager review") { rows.('manager_review', sent).any? }
  # The spec checkout's record is the head the last load saw: let a load (a view switch) catch up.
  seen = -> { Dir.glob(File.join(scene.nmk_dir, 'spec', 'workspace-*.head')).map { |path| File.read(path).strip } }
  before = scene.git('rev-parse', 'main')
  scene.show('m1')
  scene.wait_for('a load saw main') { seen.call == [before] }
  scene.git('reset', '-q', '--hard', 'HEAD~1')
  scene.commit(scene.workspace, 'mate2.txt', "mate2\n")
  scene.git('cherry-pick', before)
  check.(!system('git', '-C', scene.workspace, 'merge-base', '--is-ancestor', before, 'main'), 'main was rewritten again')
  scene.show('m1')
  told = scene.wait_for('trunk_rewritten journaled') do
    scene.journal.find { |row| row['ev'] == 'trunk_rewritten' && row['old'] == before }
  end
  # Scenario 14's held changes are still open on main too: they are told to merge as well.
  check.(told['merge'].include?(dev) && !told['merge'].include?(sent) && told['delivered'] == [sent],
         'c13 told to merge, c14 delivered', told)
  mine = scene.json('m1', ['inbox'])
  [[dev, 'k13'], [sent, 'k14']].each do |id, k|
    check.(mine['wake'].any? { |line| line['k'] == k && line['change'] == id }, "m1 sees a wake line for #{k}", mine)
  end
  read = scene.json('m1', ['inbox'], as: 'k13')
  note = read['mail'].find { |mail| mail['kind'] == 'target_rewritten' }
  check.(note && note['text'].include?('git merge main') && note['text'].include?(before[0, 12]), 'k13 reads: merge main first', read)
  read = scene.json('m1', ['inbox'], as: 'k14')
  note = read['mail'].find { |mail| mail['kind'] == 'target_rewritten' }
  check.(note && note['text'].include?('不会撤回'), 'k14 reads: its delivery goes on', read)
  check.(scene.ledger.dig('changes', sent, 'reviews').last['status'] == 'pending', "#{sent}'s round is still pending")
  scene.json('m1', ['accept', sent, '1'])
  landed.(sent)
  scene.commit(tree.(dev), 'src/nu.txt', "nu\n")
  scene.git('merge', '-q', '--no-edit', 'main', dir: tree.(dev))
  row = deliver.('k13', 'sm0013', ['--run', 'test -f src/nu.txt'])
  check.(row['status'].zero?, "#{dev} delivered after merging main", row)
  land.(dev)
  check.([dev, sent].all? { |id| rows.('merge', id).none? { |row| %w[refused bounced].include?(row['outcome']) } }, 'nothing refused or retracted')
  check.(scene.git('show', 'main:mate2.txt') == 'mate2' && scene.git('show', 'main:src/nu.txt') == 'nu', 'main kept the rewrite and got c13')
  puts 'ok rewritten target: both open changes mailed on themselves (merge first / goes on), M saw the wake lines, both landed'

  # F. gsdv cannot run the gate three times: paused; the resume runs the recorded gate.
  n = change.('so0015')
  scene.json('m1', ['declare', 'k15', n])
  scene.commit(tree.(n), 'src/omicron.txt', "omicron\n")
  runs = File.join(scene.nmk_dir, 'runs')
  FileUtils.rm_rf(runs)
  File.write(runs, '')
  deliver.('k15', 'so0015', ['--run', 'test -f src/omicron.txt'])
  scene.wait_for('NMK paused after three errors', 150) { scene.ledger['environment_pause'] }
  check.(scene.ledger.dig('changes', n, 'verify', 'state') == 'queued', 'the run stays recorded', scene.ledger.dig('changes', n, 'verify'))
  File.delete(runs)
  scene.click_text('Confirm resume')
  land.(n)
  puts 'ok a gate gsdv could not run: paused, the resume runs it again and it lands'

  # P. Paused by hand: m1 ends at once and stays down; the gate of q that ran finishes, q does not land.
  pause = lambda do
    scene.nmk_menu('Pause workspace')
    scene.find_text('Pause this workspace?')
    scene.keys('Enter')
    scene.wait_for('paused by the user') { scene.ledger.dig('environment_pause', 'reported_by') == 'user' }
  end
  # Deliver `step`'s change as `k` with a test-only diff, up to the M's review of round 1.
  reviewed = lambda do |k, step|
    id = change.(step)
    scene.json('m1', ['declare', k, id])
    scene.commit(tree.(id), "tests/#{step}_test.txt", "#{step}\n")
    deliver.(k, step, ['--run', "test -f tests/#{step}_test.txt"])
    scene.wait_for("#{id} manager review") { rows.('manager_review', id).any? }
    id
  end
  accepted = ->(id) { scene.ledger.dig('changes', id, 'reviews').to_a.last.to_h['status'] == 'accepted' }
  starts = -> { File.readlines(scene.peer('m1', '.pids')).size }
  nudged = -> { scene.journal.count { |row| row['ev'] == 'nudge' && row['agent'] == 'm1' } }
  gone = -> { system('kill', '-0', File.readlines(scene.peer('m1', '.pids')).last.strip, err: File::NULL) ? nil : true }
  q = reviewed.('k17', 'sq0017')
  marker = File.join(scene.run_dir, 'sigma-gate-ran')
  scene.json('m1', ['accept', q, '1', '--run', "echo ran >> #{marker}; sleep 6; true"])
  scene.wait_for("#{q}'s gate runs") { File.exist?(marker) }
  before = starts.()
  pause.()
  scene.wait_for('m1 is stopped by the pause', 10) { gone.() }
  waits = lambda do |moment|
    sleep 4
    check.(accepted.(q) && rows.('trunk_advance', q).empty? && !scene.ledger.dig('changes', q, 'landed_at') && !ticked.('sq0017'),
           "#{q} does not land #{moment}", scene.ledger.dig('changes', q))
    check.(starts.() == before, "m1 stays down #{moment}", starts.())
  end
  # The gate that ran already finishes; what it allows waits.
  sleep 6
  waits.('while paused')
  loads = -> { Dir.glob(File.join(scene.nmk_dir, 'spec', 'workspace-*.head')).map { |path| File.read(path).strip } }
  scene.commit(scene.workspace, 'mate3.txt', "mate3\n")
  scene.show('c-main')
  scene.wait_for('a load saw main') { loads.() == [scene.git('rev-parse', 'main')] }
  waits.('after a document load')
  ran = File.read(marker).lines.size
  scene.stop
  scene.start
  waits.('after a restart')
  check.(File.read(marker).lines.size == ran, 'no gate starts while paused', File.read(marker))
  check.(scene.ledger.dig('environment_pause', 'reported_by') == 'user', 'still paused by the user')
  scene.click_text('Confirm resume')
  landed.(q)
  scene.wait_for('m1 back') { starts.() == before + 1 }
  check.(ticked.('sq0017'), 'landed after the resume')
  puts 'ok paused by hand: m1 and its K end at once and stay down, an accepted change does not land (load, restart); all go on after Confirm resume'

  # S. The main dialogue stops m1 while a gate runs, then gsdv restarts: the line is gsdv's, so the
  # gate runs; m1 is not started, nor nudged for the mail it gets, and nobody accepts for it.
  p = change.('sp0016')
  scene.json('m1', ['declare', 'k16', p])
  scene.commit(tree.(p), 'src/pi.txt', "pi\n")
  scene.open('c-main')
  deliver.('k16', 'sp0016', ['--run', 'sleep 15; test -f src/pi.txt'])
  scene.wait_for("#{p} gate running") { scene.ledger.dig('changes', p, 'verify', 'state') == 'running' }
  # The main dialogue stops m1, which has open changes: the user agreed.
  stop_m1 = lambda do
    scene.json('c-main', ['m', 'stop', 'm1', '--force'])
    scene.wait_for('m1 stopped') { scene.ledger.dig('agents', 'm1', 'stopped_by_main') }
  end
  stop_m1.()
  check.(scene.ledger.dig('changes', p, 'verify', 'state') == 'running', 'stopped with the gate unfinished')
  before = [starts.(), nudged.()]
  scene.stop
  scene.start
  scene.pending_round(p)
  scene.wait_for('[看代码] for m1') { scene.ledger['mail'].to_a.any? { |mail| mail['kind'] == 'review' && mail['text'].include?("#{p} 第 1 轮") } }
  sleep 4
  check.(scene.ledger.dig('changes', p, 'reviews').last['status'] == 'pending' && !scene.ledger.dig('changes', p, 'landed_at'), 'it waits for its M')
  check.([starts.(), nudged.()] == before, 'the stopped m1 is neither started nor nudged', [before, starts.(), nudged.()])
  # The center brings the main dialogue it showed back.
  scene.show('c-main')
  scene.wait_for('c-main back') { scene.json('c-main', ['whoami']) rescue nil }
  scene.json('c-main', ['m', 'start', 'm1'])
  scene.wait_for('m1 back') { starts.() == before.first + 1 }
  land.(p)
  check.(ticked.('sp0016') && scene.git('show', 'main:src/pi.txt') == 'pi', "#{p} on main, checked off")
  puts 'ok stopped M: its running gate goes on after a restart and its round waits; the M stays down, no nudge; started again it accepts'

  # T. The same with nothing left but the landing: accepted while paused, m1 stopped, gsdv quit; the
  # pause is taken out of the ledger, so the start alone (in the Agents view) has to land it.
  t = reviewed.('k19', 'st0019')
  scene.json('m1', ['accept', t, '1', '--run', 'sleep 5; true'])
  pause.()
  scene.wait_for("#{t}'s gate passed") { accepted.(t) && scene.ledger.dig('changes', t, 'verify').nil? }
  stop_m1.()
  before = [starts.(), nudged.()]
  scene.stop
  saved = scene.ledger
  check.(!saved.dig('changes', t, 'landed_at') && saved.dig('changes', t, 'verify').nil?, "#{t} only waits to land", saved.dig('changes', t))
  File.write(scene.ledger_path, JSON.pretty_generate(saved.except('environment_pause')))
  scene.start('agents')
  landed.(t)
  scene.wait_for("#{t} checked off") { ticked.('st0019') }
  scene.wait_for('its Landed mail') { scene.ledger['mail'].to_a.any? { |mail| mail['kind'] == 'landed' && mail['change'] == t } }
  sleep 4
  check.([starts.(), nudged.()] == before, 'the stopped m1 is neither started nor nudged', [before, starts.(), nudged.()])
  puts 'ok stopped M, a change that only waits to land: a start in the Agents view lands it, the M stays down'
  scene.stop
  scene.start
  # The center brings the main dialogue it showed back.
  scene.show('c-main')
  scene.wait_for('c-main back') { scene.json('c-main', ['whoami']) rescue nil }
  scene.json('c-main', ['m', 'start', 'm1'])
  scene.wait_for('m1 back') { starts.() == before.first + 1 }

  # D. Restart mid-gate, the workspace's gate not passed after the restart.
  e = change.('se0005')
  scene.json('m1', ['declare', 'k5', e])
  scene.commit(tree.(e), 'src/epsilon.txt', "epsilon\n")
  deliver.('k5', 'se0005', ['--run', 'sleep 6; test -f src/epsilon.txt'])
  scene.wait_for("#{e} gate running") { scene.ledger.dig('changes', e, 'verify', 'state') == 'running' }
  scene.stop
  agents = File.join(scene.workspace, 'AGENTS.md')
  File.write(agents, "# Rules\n")
  scene.start
  scene.pending_round(e)
  check.(rows.('verify', e).count { |row| row['purpose'] == 'gate' && row['state'] == 'running' } >= 2, 'the gate ran again after the restart')
  check.(!File.read(agents).include?('反复验证：'), 'before the workspace has a way to run its tests', File.read(agents))
  scene.stop
  LeaseGate.local(scene.workspace)
  scene.start
  land.(e)
  check.(scene.git('show', 'main:src/epsilon.txt') == 'epsilon', 'epsilon landed')
  puts 'ok restart mid-gate: the recorded test ran again before the workspace\'s gate passed; accepted after it, the change landed'

rescue
  puts(scene.screen) rescue nil
  raise
ensure
  scene.cleanup
end

# F. Evidence expires 7 days after its change closed: c1 (landed) and c2 (cancelled) go; c3 (open,
# old files), c4 (landed yesterday), c5 (a symlink out of the evidence folder), c9 (unknown) stay.
require File.expand_path('tests/e2e/fixtures/nmk_v2_tui.rb')
now = (Time.now.to_f * 1000).to_i
day = 24 * 60 * 60 * 1000
one = ->(i, more) { {ns: 'main', m: 'm1', node: 'workspace#p001', text: 'look', at: 1, branch: "nmk/main/c#{i}"}.merge(more) }
evidence_ledger = {
  agents: {'m1' => {ns: 'main', role: 'm', label: 'dev', stopped_by_main: true}}, serials: {change: 9, m: 1},
  changes: {'c1' => one.(1, landed_at: now - 8 * day), 'c2' => one.(2, cancelled: {reason: 'x', at: now - 8 * day, by: 'c-main'}),
            'c3' => one.(3, {}), 'c4' => one.(4, landed_at: now - day), 'c5' => one.(5, landed_at: now - 8 * day)}
}
NmkV2Tui.run('evidence', evidence_ledger) do |t|
  root = File.join(File.dirname(t.ledger_path), 'evidence')
  outside = File.join(t.run_dir, 'outside')
  FileUtils.mkdir_p(outside)
  File.write(File.join(outside, 'mine.txt'), "mine\n")
  old = Time.now - 30 * 24 * 60 * 60
  %w[c1 c2 c3 c4 c9].each do |id|
    FileUtils.mkdir_p(File.join(root, id, 'r1', 'a1'))
    File.write(File.join(root, id, 'r1', 'a1', 'shot.txt'), "#{id}\n")
    File.utime(old, old, File.join(root, id, 'r1', 'a1', 'shot.txt'), File.join(root, id))
  end
  File.symlink(outside, File.join(root, 'c1', 'r1', 'link'))
  File.symlink(outside, File.join(root, 'c5'))
  # What K ran themselves, by the code it ran on.
  %w[oldtree newtree].each do |tree|
    FileUtils.mkdir_p(File.join(root, 'ran', tree))
    File.write(File.join(root, 'ran', tree, 'r1.json'), "{}\n")
  end
  File.utime(old, old, File.join(root, 'ran', 'oldtree'))
  t.start
  swept = t.wait_for('the sweep journaled') { t.events('evidence_swept').first }
  t.check(swept['changes'] == %w[c1 c2], 'c1 and c2 swept', swept)
  t.check(Dir.children(root).sort == %w[c3 c4 c5 c9 ran], 'the others stay', Dir.children(root))
  t.check(Dir.children(File.join(root, 'ran')) == %w[newtree], 'runs of code nobody ran for 7 days go', Dir.children(File.join(root, 'ran')))
  t.check(%w[c3 c4 c9].all? { |id| File.file?(File.join(root, id, 'r1', 'a1', 'shot.txt')) }, 'their files stay')
  t.check(File.read(File.join(outside, 'mine.txt')) == "mine\n", 'nothing outside the evidence folder is touched')
  sleep 2
  t.check(t.events('evidence_swept').size == 1, 'one sweep')
end
puts 'ok evidence: expired 7 days after landing or cancelling; open, recent, unknown and symlinked folders stay'
puts 'PASS nmk_verify'
RUBY
