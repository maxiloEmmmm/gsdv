#!/bin/sh
# NMK v2 delivery proofs per case (docs/nmk-workflow.md 「交付」: result --run / --ui / --note, M
# reads the code) through the real TUI, socket and ledger with the fake provider v2. The workspace
# root's 「## 测试环境」 names machine lab1; step sc0003's case says 「在 lab1 上」.
#   1. syntax: an unknown case, a case named twice, a step case left out, `--machine` without
#      `--run`, `--evidence` without `--ui`, and the former `--cmd` and `--on` are refused before
#      anything runs, nothing recorded;
#   2. a failing `--run` is not recorded: the K reads which case failed and its output; the
#      same delivery passing lands;
#   3. `--ui TEXT --evidence FILE` runs nothing and goes to M review (the N gets nothing) with what the
#      K says and the file as gsdv keeps it, M accepts and it lands;
#   4. `--note` for the lab1 case is refused naming lab1; a `--note` for a plain case
#      goes to M, M returns it, the K reads why, the next round with `--run` lands;
#   5. AGENTS.md `## gsdv` and the Makefile include of .gsdv/lease.mk that gsdv writes into the
#      user's checkout (pitfall 38) stay out of the K's branch (even with `git add -A`) and of
#      main; the result is not refused and the checkout keeps them after the landing;
#   6. a step written by hand and committed directly, its cases without IDs, goes from `start` to
#      landed and ticked: gsdv wrote the IDs before the K's snapshot, nothing else in the document
#      changed, nobody was mailed about it;
#   7. a case added by hand (no ID) while the change is open: the next `declare` numbers it for the
#      new snapshot, a `result` numbers one added after that and names it as missing; IDs written
#      before stay; the only document mails are about the user's own two commits;
#   8. a malformed verification section (one ID twice, two sections, a broken marker) and
#      uncommitted edits in the way are refused at `start`, naming the document and the line; no
#      change is opened.
# Example: sh tests/e2e/third_party/nmk_reported_cases.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_scene.rb')

steps = {'sa0001' => 'Alpha', 'sb0002' => 'Beta', 'sc0003' => '在 lab1 上导出', 'sd0004' => 'Delta'}
# A second task, written by hand: no case has an ID; one step is ticked already.
HAND = 'gsdv-spec/ps/pa01.app/tb01.task-hand.md'
HAND_TEXT = <<~MD
  # hand

  手写的任务。

  ## [ ]se0005 Echo

  Echo 的说明。

  ### 需要验证如下
  #### 导出 case
  得到文件。
  #### 重开 case\x20\x20
  文件还在。

  ## [ ]sf0006 Foxtrot
  ### 需要验证如下
  #### 打开 case
  打得开。

  ## [ ]sg0007 Golf
  ### 需要验证如下
  #### 一 case {#dup1}
  一。
  #### 二 case {#dup1}
  二。

  ## [x]sh0008 Hotel
  ### 需要验证如下
  #### 旧的 case
  做完了。
MD
scene = NmkScene.new('cases', ms: %w[m1], steps: steps,
                     files: {'AGENTS.md' => "# Rules\n", 'Makefile' => "all:\n\ttrue\n", HAND => HAND_TEXT})
check = scene.method(:check)
tree = ->(change) { File.join(scene.nmk_dir, 'worktrees', change) }
landed = ->(c) { scene.landed(c) }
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
  [[%w[--case c999 --run true], 'c999'],
   [%w[--case c001 --run true --case c001 --note x], 'c001'],
   [%w[--case c001 --ui x --machine lab1], '--machine goes once after --run'],
   [%w[--case c001 --run true --evidence Makefile], '--evidence goes after --ui'],
   [%w[--case c001 --cmd true], 'no flag --cmd'],
   [%w[--case c001 --on lab1 --evidence Makefile], 'no flag --on']].each do |claims, word|
    row = result.('k1', a, *claims)
    check.(row['status'] != 0 && row['err'].include?(word), "refused: #{claims.join(' ')}", row)
  end
  row = result.('k1', a)
  check.(row['status'] != 0, 'a result without its case refused', row)
  check.(rows.('verify', a).empty? && scene.ledger.dig('changes', a, 'deliveries').to_a.empty?, 'nothing recorded', rows.('verify', a))
  puts 'ok syntax: unknown, twice, a flag in the wrong place, --cmd, --on, missing case refused; nothing recorded'

  # 2. A failing --run: the K reads which case failed; then it passes and lands.
  row = result.('k1', a, '--case', 'c001', '--run', 'echo boom-out; exit 3')
  check.(row['status'].zero?, 'the gate is queued', row)
  scene.wait_for('gate failed') { scene.ledger['mail'].to_a.any? { |m| m['change'] == a && m['kind'] == 'verify_failed' } }
  failed = scene.json('m1', ['inbox'], as: 'k1')['mail'].find { |m| m['kind'] == 'verify_failed' }
  check.(failed && failed['text'].include?('c001') && failed['text'].include?('boom-out'), 'k1 reads the failed case and output', failed)
  check.(!scene.ledger.dig('changes', a, 'landed_at'), 'not landed')
  result.('k1', a, '--case', 'c001', '--run', 'test -f src/a.txt')
  scene.land(a)
  puts 'ok failing --run: K told the case and output, not recorded; the next delivery landed'

  # 3. --ui with evidence goes to M review; M accepts; it lands.
  scene.commit(tree.(b), 'src/b.txt', "b\n")
  evidence = File.join(scene.run_dir, 'beta-evidence.log')
  File.write(evidence, "GET /beta 200\n")
  row = result.('k2', b, '--case', 'c002', '--ui', '在 lab1 上打开首屏，任务列表在', '--evidence', evidence)
  check.(row['status'].zero?, '--ui delivery', row)
  scene.wait_for("#{b} manager review") { rows.('manager_review', b).any? }
  mine = scene.json('m1', ['inbox'])
  review = mine['mail'].find { |m| m['kind'] == 'review' && m['text'].include?("#{b} 第 1 轮") }
  check.(review && review['text'].include?('在 lab1 上打开首屏，任务列表在'), 'm1 reads the review with what k2 says', mine)
  kept = Dir.glob(File.join(scene.nmk_dir, 'evidence', b, '**', 'beta-evidence.log'))
  check.(kept.size == 1 && review['text'].include?(kept.first) && rows.('verify', b).empty?, 'the mail names the kept file, nothing was run', [kept, review])
  check.(kept.any? { |path| File.read(path) == "GET /beta 200\n" }, 'evidence kept by gsdv', kept)
  scene.json('m1', ['accept', b, '1'])
  landed.(b)
  puts 'ok --ui --evidence: nothing run, M review with what k2 says, evidence kept, accept lands'

  # 4. --note: refused for the lab1 case; for a plain case M returns it, then --run lands.
  row = result.('k3', lab, '--case', 'c003', '--note', '本地看过')
  check.(row['status'] != 0 && row['err'].include?('测试机 lab1') && row['err'].include?('--machine any'), 'note for a machine case refused, naming lab1', row)
  scene.commit(tree.(d), 'src/d.txt', "d\n")
  row = result.('k4', d, '--case', 'c004', '--note', '读代码确认')
  check.(row['status'].zero?, '--note delivery', row)
  scene.wait_for("#{d} manager review") { rows.('manager_review', d).any? }
  scene.json('m1', ['return', d, '1', '要真的跑一遍'])
  back = scene.json('m1', ['inbox'], as: 'k4')
  check.(back['mail'].any? { |m| m['kind'] == 'returned' && m['text'].include?('要真的跑一遍') }, 'k4 reads the return', back)
  result.('k4', d, '--case', 'c004', '--run', 'test -f src/d.txt')
  scene.land(d)
  puts 'ok --note: machine case refused naming --machine lab1; plain case to M, returned, next round landed'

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
  row = result.('k3', lab, '--case', 'c003', '--run', 'test -f src/lab.txt')
  check.(row['status'].zero?, 'result accepted with gsdv files in the checkout', row)
  scene.land(lab)
  check.(scene.git('show', 'main:src/lab.txt') == 'lab', 'landed on main')
  check.(File.read(File.join(scene.workspace, 'AGENTS.md')).include?('## gsdv') &&
         File.read(File.join(scene.workspace, 'Makefile')).include?('include .gsdv/lease.mk'),
         'the user checkout keeps what gsdv wrote')
  check.(!scene.git('show', 'main:AGENTS.md').include?('## gsdv') && !scene.git('show', 'main:Makefile').include?('lease.mk'),
         'main has none of it')
  puts 'ok pitfall 38: gsdv files in the checkout stay out of the K branch and main; result not refused'

  # 6. A step written by hand, no case with an ID: from start to landed and ticked.
  hand_file = File.join(scene.workspace, HAND)
  hand_node = ->(step) { "workspace#pa01/tb01/#{step}" }
  bare = ->(text) { text.gsub(/ \{#[0-9a-z]{4}\}/, '') }
  on_main = -> { scene.git('show', "main:#{HAND}") }
  doc_mail = -> { scene.ledger['mail'].to_a.select { |m| m['kind'] == 'doc_change' }.map { |m| m['text'] } }
  # The case IDs of a step on main by title, e.g. ids.('sf0006') -> {"打开 case" => "1a2b"}.
  ids = lambda do |step|
    on_main.call[/^## \[.\]#{step}.*?(?=^## \[|\z)/m].scan(/^#### (.*? case)(?: \{#([0-9a-z]{4})\})?\s*$/).to_h
  end
  # What the K of `change` reads: the document at the snapshot of its plan.
  snapshot = ->(change) { scene.git('show', "#{scene.ledger.dig('changes', change, 'plan_specs', '0', 'commit')}:#{HAND}") }
  open_hand = lambda do |step, k|
    change = scene.json('m1', ['start', hand_node.(step)])['change']
    scene.json('m1', ['declare', k, change])
    change
  end
  e = open_hand.('se0005', 'k5')
  scene.commit(tree.(e), 'src/e.txt', "e\n")
  row = result.('k5', e, '--case', '导出 case', '--run', 'test -f src/e.txt', '--case', '重开 case', '--run', 'true')
  check.(row['status'].zero?, 'the delivery of a hand-written step is taken', row)
  scene.land(e)
  scene.wait_for('the step ticked') { on_main.call.include?('## [x]se0005 Echo') }
  check.(ids.('se0005').values.all? && ids.('se0005').size == 2, 'both cases have an ID', on_main.call)
  check.(snapshot.(e).include?("#### 导出 case {##{ids.('se0005')['导出 case']}}"), 'the snapshot has the IDs', snapshot.(e))
  want = HAND_TEXT.sub('## [ ]se0005', '## [x]se0005').strip
  check.(bare.(on_main.call) == bare.(want) && ids.('sh0008') == {'旧的 case' => nil} && ids.('sf0006') == {'打开 case' => nil},
         'nothing else in the document changed', on_main.call)
  puts 'ok hand-written step without IDs: start to landed and ticked, only IDs written'

  # 7. Cases added by hand while the change is open.
  f = open_hand.('sf0006', 'k6')
  first = ids.('sf0006')['打开 case']
  add = lambda do |title|
    text = File.read(hand_file)
    File.write(hand_file, text.sub("\n## [ ]sg0007", "#### #{title} case\n#{title}。\n\n## [ ]sg0007"))
    scene.git('commit', '-qm', "by hand: #{title}", '--', HAND)
  end
  add.('关闭')
  scene.json('m1', ['declare', 'k6', f])
  second = ids.('sf0006')['关闭 case']
  check.(second && ids.('sf0006')['打开 case'] == first, 'the new case has an ID, the old one keeps its own', ids.('sf0006'))
  scene.wait_for('the new snapshot') { snapshot.(f).include?("#### 关闭 case {##{second}}") }
  add.('重试')
  scene.commit(tree.(f), 'src/f.txt', "f\n")
  claims = [first, second].flat_map { |id| ['--case', id, '--run', 'test -f src/f.txt'] }
  row = result.('k6', f, *claims)
  third = ids.('sf0006')['重试 case']
  check.(row['status'] != 0 && third && row['err'].include?("缺 #{third} 的验证方式"), 'the result names the case it lacks', row)
  scene.wait_for('m1 told of the user\'s commits', 45) { doc_mail.call.any? }
  row = result.('k6', f, *claims, '--case', third, '--run', 'true')
  check.(row['status'].zero?, 'all three cases delivered', row)
  scene.land(f)
  scene.wait_for('the step ticked') { on_main.call.include?('## [x]sf0006') }
  sleep 3 # a load of the last commit is routed
  told = doc_mail.call
  check.(told.size.between?(1, 2) && told.all? { |text| text.start_with?("git changed #{hand_node.('sf0006')}") },
         'the only document mails are about the user\'s own commits', told)
  puts 'ok cases added by hand: numbered at declare and at result, earlier IDs kept, no mail about IDs'

  # 8. Malformed sections and uncommitted edits: refused at start, no change opened.
  before = scene.ledger['changes'].size
  line_of = ->(text) { File.read(hand_file).lines.index { |line| line.start_with?(text) } + 1 }
  refused = lambda do |what, *words|
    row = scene.run('m1', ['start', hand_node.('sg0007')])
    check.(row['status'] != 0 && words.all? { |word| row['err'].include?(word) }, "refused at start: #{what}", row)
    puts "   #{row['err'].lines.first}"
  end
  rewrite = lambda do |from, to|
    File.write(hand_file, File.read(hand_file).sub(from, to))
    scene.git('commit', '-qm', 'by hand', '--', HAND)
  end
  refused.('one ID twice', "#{HAND} line #{line_of.('#### 二 case')}", 'dup1')
  rewrite.('#### 二 case {#dup1}', '#### 二 case {#dup1')
  refused.('a broken marker', "#{HAND} line #{line_of.('#### 二 case')}", '#### 标题 case')
  rewrite.('#### 二 case {#dup1', "### 需要验证如下\n#### 二 case")
  refused.('two sections', "#{HAND} line #{line_of.('#### 二 case') - 1}", 'second `### 需要验证如下`')
  rewrite.("### 需要验证如下\n#### 二 case", '#### 二 case')
  good = File.read(hand_file)
  File.write(hand_file, good + "\n没提交的一行。\n")
  refused.('uncommitted edits', 'uncommitted edits in', HAND)
  check.(File.read(hand_file).end_with?("没提交的一行。\n"), 'the user\'s edits are untouched')
  check.(scene.ledger['changes'].size == before, 'no change opened', scene.ledger['changes'].keys)
  File.write(hand_file, good)
  scene.json('m1', ['start', hand_node.('sg0007')])
  check.(ids.('sg0007')['一 case'] == 'dup1' && ids.('sg0007')['二 case'], 'started once the document is right', ids.('sg0007'))
  puts 'ok malformed section or uncommitted edits: refused at start with document and line'
  puts 'PASS nmk_reported_cases'
rescue
  puts(scene.screen) rescue nil
  raise
ensure
  scene.cleanup
end
RUBY
