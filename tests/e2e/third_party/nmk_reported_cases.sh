#!/bin/sh
# NMK v2 delivery proofs per case (docs/nmk-v2.md §8 「保留」: result --cmd / --on / --note, M
# reads the diff) through the real TUI, socket and ledger with the fake provider v2. The workspace
# root's 「## 测试环境」 names machine lab1; step sc0003's case says 「在 lab1 上」.
#   1. syntax: an unknown case, a case named twice, a step case left out, `--on` without
#      `--evidence` are refused before anything runs, nothing recorded;
#   2. a failing `--cmd` is not recorded: the K reads which case failed and its output; the
#      same delivery passing lands;
#   3. `--on lab1 --evidence FILE` goes to M review (the N gets nothing), evidence kept, M
#      accepts and it lands;
#   4. `--note` for the lab1 case is refused naming `--on lab1`; a `--note` for a plain case
#      goes to M, M returns it, the K reads why, the next round with `--cmd` lands;
#   5. AGENTS.md `## gsdv` and the Makefile include of .gsdv/lease.mk that gsdv writes into the
#      user's checkout (pitfall 38) stay out of the K's branch (even with `git add -A`) and of
#      main; the result is not refused and the checkout keeps them after the landing.
# Example: sh tests/e2e/third_party/nmk_reported_cases.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_scene.rb')

steps = {'sa0001' => 'Alpha', 'sb0002' => 'Beta', 'sc0003' => '在 lab1 上导出', 'sd0004' => 'Delta'}
scene = NmkScene.new('cases', ms: %w[m1], steps: steps,
                     files: {'AGENTS.md' => "# Rules\n", 'Makefile' => "all:\n\ttrue\n"})
check = scene.method(:check)
tree = ->(change) { File.join(scene.nmk_dir, 'worktrees', change) }
landed = ->(c) { scene.wait_for("#{c} landed", 120) { scene.ledger.dig('changes', c, 'landed_at') } }
rows = ->(ev, c) { scene.journal.select { |row| row['ev'] == ev && row['change'] == c } }
result = lambda do |k, c, *claims|
  scene.run('m1', {argv: ['--json', 'result', 'done', *claims, '--change', c], as: k})
end
begin
  root = File.join(scene.workspace, 'gsdv-spec', 'r001.root.md')
  File.write(root, File.read(root) + "\n## 测试环境\n- lab1（http://10.0.0.5）：主测试机\n")
  scene.git('commit', '-qm', 'test machine', '--', 'gsdv-spec/r001.root.md')
  scene.start
  scene.open('m1')
  c = steps.keys.to_h { |step| [step, scene.json('m1', ['start', scene.node(step)])['change']] }
  a, b, lab, d = c.values
  %w[k1 k2 k3 k4].zip(c.values).each { |k, change| scene.json('m1', ['declare', k, change]) }

  # 1. Syntax refusals: nothing recorded.
  scene.commit(tree.(a), 'src/a.txt', "a\n")
  [[%w[--case c999 --cmd true], 'c999'],
   [%w[--case c001 --cmd true --case c001 --note x], 'c001'],
   [%w[--case c001 --on lab1], '--evidence']].each do |claims, word|
    row = result.('k1', a, *claims)
    check.(row['status'] != 0 && row['err'].include?(word), "refused: #{claims.join(' ')}", row)
  end
  row = result.('k1', a)
  check.(row['status'] != 0, 'a result without its case refused', row)
  check.(rows.('verify', a).empty? && scene.ledger.dig('changes', a, 'deliveries').to_a.empty?, 'nothing recorded', rows.('verify', a))
  puts 'ok syntax: unknown, twice, --on without --evidence, missing case refused; nothing recorded'

  # 2. A failing --cmd: the K reads which case failed; then it passes and lands.
  row = result.('k1', a, '--case', 'c001', '--cmd', 'echo boom-out; exit 3')
  check.(row['status'].zero?, 'the gate is queued', row)
  scene.wait_for('gate failed') { scene.ledger['mail'].to_a.any? { |m| m['change'] == a && m['kind'] == 'verify_failed' } }
  failed = scene.json('m1', ['inbox'], as: 'k1')['mail'].find { |m| m['kind'] == 'verify_failed' }
  check.(failed && failed['text'].include?('c001') && failed['text'].include?('boom-out'), 'k1 reads the failed case and output', failed)
  check.(!scene.ledger.dig('changes', a, 'landed_at'), 'not landed')
  result.('k1', a, '--case', 'c001', '--cmd', 'test -f src/a.txt')
  landed.(a)
  puts 'ok failing --cmd: K told the case and output, not recorded; the next delivery landed'

  # 3. --on with evidence goes to M review; M accepts; it lands.
  scene.commit(tree.(b), 'src/b.txt', "b\n")
  evidence = File.join(scene.run_dir, 'beta-evidence.log')
  File.write(evidence, "GET /beta 200\n")
  row = result.('k2', b, '--case', 'c002', '--on', 'lab1', '--evidence', evidence)
  check.(row['status'].zero?, '--on delivery', row)
  scene.wait_for("#{b} manager review") { rows.('manager_review', b).any? }
  mine = scene.json('m1', ['inbox'])
  review = mine['mail'].find { |m| m['kind'] == 'review' && m['text'].include?("#{b} 第 1 轮") }
  check.(review && review['text'].include?('lab1'), 'm1 reads the review with the machine', mine)
  kept = Dir.glob(File.join(scene.nmk_dir, '**', 'beta-evidence.log'))
  check.(kept.any? { |path| File.read(path) == "GET /beta 200\n" }, 'evidence kept by gsdv', kept)
  scene.json('m1', ['accept', b, '1'])
  landed.(b)
  puts 'ok --on --evidence: M review with the machine, evidence kept, accept lands'

  # 4. --note: refused for the lab1 case; for a plain case M returns it, then --cmd lands.
  row = result.('k3', lab, '--case', 'c003', '--note', '本地看过')
  check.(row['status'] != 0 && row['err'].include?('--on lab1'), 'note for a machine case refused, naming --on lab1', row)
  scene.commit(tree.(d), 'src/d.txt', "d\n")
  row = result.('k4', d, '--case', 'c004', '--note', '读代码确认')
  check.(row['status'].zero?, '--note delivery', row)
  scene.wait_for("#{d} manager review") { rows.('manager_review', d).any? }
  scene.json('m1', ['return', d, '1', '要真的跑一遍'])
  back = scene.json('m1', ['inbox'], as: 'k4')
  check.(back['mail'].any? { |m| m['kind'] == 'returned' && m['text'].include?('要真的跑一遍') }, 'k4 reads the return', back)
  result.('k4', d, '--case', 'c004', '--cmd', 'test -f src/d.txt')
  landed.(d)
  puts 'ok --note: machine case refused naming --on lab1; plain case to M, returned, next round landed'

  # 5. What gsdv wrote into the user's checkout (AGENTS.md `## gsdv`, the Makefile include of
  # .gsdv/lease.mk, uncommitted) stays out of the K's branch, even with `git add -A` there, and
  # survives the landing.
  File.write(File.join(scene.workspace, 'Makefile'), "all:\n\ttrue\ninclude .gsdv/lease.mk\n")
  FileUtils.mkdir_p(File.join(scene.workspace, '.gsdv'))
  File.write(File.join(scene.workspace, '.gsdv', 'lease.mk'), "lease-acquire:\n\tgsdv lease acquire $(MACHINE)\n")
  FileUtils.mkdir_p(File.join(tree.(lab), 'src'))
  File.write(File.join(tree.(lab), 'src', 'lab.txt'), "lab\n")
  scene.git('add', '-A', dir: tree.(lab))
  scene.git('commit', '-qm', 'lab', dir: tree.(lab))
  diff = scene.git('diff', '--name-only', "main...nmk/main/#{lab}").lines.map(&:strip)
  check.(diff == ['src/lab.txt'], 'only the K file in its branch', diff)
  row = result.('k3', lab, '--case', 'c003', '--cmd', 'test -f src/lab.txt')
  check.(row['status'].zero?, 'result accepted with gsdv files in the checkout', row)
  landed.(lab)
  check.(scene.git('show', 'main:src/lab.txt') == 'lab', 'landed on main')
  check.(File.read(File.join(scene.workspace, 'AGENTS.md')).include?('## gsdv') &&
         File.read(File.join(scene.workspace, 'Makefile')).include?('include .gsdv/lease.mk'),
         'the user checkout keeps what gsdv wrote')
  check.(!scene.git('show', 'main:AGENTS.md').include?('## gsdv') && !scene.git('show', 'main:Makefile').include?('lease.mk'),
         'main has none of it')
  puts 'ok pitfall 38: gsdv files in the checkout stay out of the K branch and main; result not refused'
  puts 'PASS nmk_reported_cases'
rescue
  puts(scene.screen) rescue nil
  raise
ensure
  scene.cleanup
end
RUBY
