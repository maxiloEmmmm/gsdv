#!/bin/sh
# NMK v2 `cancel C REASON` and mail on a change that moves (docs/nmk-v2.md §11, pitfalls 9, 10)
# through the real TUI, socket and ledger with the fake provider v2:
#   1. the main dialogue cancels c1 while k1 holds it with an unread mail and a pending
#      question: the question is withdrawn, the change stays cancelled, k1 reads the earlier
#      mail and the cancel once each; c2, waiting on c1 (`depend`), is released with one
#      DependencyMet mail naming 「c1 已取消」; a K's later `result` on c1 is refused;
#   2. refusals: another NS's main dialogue, an M, a K, a second cancel, a landed change, no
#      reason;
#   3. mail on c3 unread while c3 moves from k3 to k4 reaches k4 only, once; with no K
#      declared on c4, its mail is M's to read in full; two mails with the same text both come;
#   5. a cancel takes what the change delivered with it: a running `--cmd` ends with everything it
#      started, a round the M reads is superseded and the delivery that waited behind it goes on; a
#      change being squashed right now is not cancelled, it lands;
#   6. a step deleted (`spec drop`) while its change is landing: a landing that is overtaken by the
#      deletion on its own branch writes nothing and the change stays cancelled; one on another
#      target branch goes in, and the change ends landed, not cancelled, its M told so;
#   4. a restart keeps c1 cancelled and m1's Resume mail names only K with open changes.
# Example: sh tests/e2e/third_party/nmk_cancel.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_scene.rb')

steps = {'sa0001' => 'Alpha', 'sb0002' => 'Beta', 'sc0003' => 'Gamma', 'sd0004' => 'Delta', 'se0005' => 'Epsilon',
         'sf0006' => 'Zeta', 'sg0007' => 'Eta', 'sh0008' => 'Theta', 'si0009' => 'Iota',
         'sj0010' => 'Kappa', 'sk0011' => 'Lambda'}
scene = NmkScene.new('cancel', ms: %w[m1], steps: steps)
check = scene.method(:check)
tree = ->(change) { File.join(scene.nmk_dir, 'worktrees', change) }
mail = ->(kind, change) { scene.ledger['mail'].to_a.select { |m| m['kind'] == kind && m['change'] == change } }
# A `git` on gsdv's PATH that holds the checkout update of a landing while <run>/slow exists, and
# the next move of a branch once <run>/hold exists: it renames that to hold.hit and waits until
# the script deletes it.
slow = File.join(scene.run_dir, 'slow')
hold = File.join(scene.run_dir, 'hold')
real_git = IO.popen(['sh', '-c', 'command -v git'], &:read).strip
File.write(File.join(scene.run_dir, 'bin', 'git'), <<~SH)
  #!/bin/sh
  case " $* " in
    *" read-tree -m -u "*) [ -f '#{slow}' ] && { touch '#{slow}.hit'; sleep 5; } ;;
    *" update-ref --stdin "*) mv '#{hold}' '#{hold}.hit' 2>/dev/null && while [ -f '#{hold}.hit' ]; do sleep 0.1; done ;;
  esac
  exec '#{real_git}' "$@"
SH
File.chmod(0o755, File.join(scene.run_dir, 'bin', 'git'))
begin
  # A second NS whose main dialogue must not cancel Main's changes.
  extra = {'ns' => {'main' => {'label' => 'Main'}, 'search' => {'label' => 'Search'}}}
  ledger = scene.ledger.merge(extra)
  ledger['agents']['c-search'] = {'ns' => 'search', 'role' => 'main', 'label' => 'Search'}
  File.write(scene.ledger_path, JSON.pretty_generate(ledger))
  scene.start
  scene.open('m1')
  c = steps.keys.to_h { |step| [step, scene.json('m1', ['start', scene.node(step)])['change']] }
  c1, c2, c3, c4, c5, c6, c7, c8, c9, c10, c11 = c.values
  scene.json('m1', ['declare', 'k1', c1])
  scene.json('m1', ['declare', 'k2', c2])
  scene.json('m1', ['declare', 'k3', c3])
  scene.json('m1', ['declare', 'k5', c5])

  # 1. k1 has a pending question and an unread mail on c1; k2 waits on c1.
  question = scene.json('m1', ['ask', '导出格式用哪个？', '--change', c1], as: 'k1')['question']
  scene.json('m1', ['depend', c1, '--change', c2], as: 'k2')
  scene.open('c-main')
  row = scene.run('c-main', ['amend', c1, '--invalidates', 'c001', '格式改成 CSV'])
  check.(row['status'].zero?, 'an unread mail on c1 before the cancel', row)
  # Unfinished work in c1's tree survives the cancel as wip on its branch.
  FileUtils.mkdir_p(File.join(tree.(c1), 'src'))
  File.write(File.join(tree.(c1), 'src', 'half.txt'), "half\n")
  row = scene.run('c-main', ['cancel', c1, '需求取消'])
  check.(row['status'].zero? && row['out'].include?("已取消 #{c1}") && row['out'].include?(question), 'cancel reply', row)
  l = scene.wait_for('c1 cancelled') { (l = scene.ledger).dig('changes', c1, 'cancelled', 'by') == 'c-main' && l }
  check.(row['out'].include?('还没勾选') && row['out'].include?('spec drop'), 'the reply says the step will be handed out again', row)
  check.(l.dig('questions', question, 'state', 'state') == 'withdrawn', 'the question withdrawn', l.dig('questions', question))
  scene.wait_for('c1 tree gone') { !File.exist?(tree.(c1)) && !scene.git('worktree', 'list').include?(tree.(c1)) }
  scene.wait_for('c1 tree gone from the ledger') { !scene.ledger['worktrees'].to_h.key?(c1) }
  check.(scene.git('show', "nmk/main/#{c1}:src/half.txt") == 'half', 'the unfinished work is wip on the kept branch')
  check.(File.exist?(tree.(c2)), 'an open change keeps its tree')
  read = scene.json('m1', ['inbox'], as: 'k1')
  kinds = read['mail'].select { |m| m['change'] == c1 }.map { |m| m['kind'] }
  check.(kinds.count('cancelled') == 1 && kinds.size == 2, 'k1 reads the earlier mail and the cancel once each', read)
  again = scene.json('m1', ['inbox'], as: 'k1')
  check.(again['mail'].none? { |m| m['change'] == c1 }, 'read once', again)
  # c1 is closed and its mail read: it moved to the journal; k2's unread mail on c2 stays.
  scene.wait_for('c1 mail left ledger.json') { scene.ledger['mail'].to_a.none? { |m| m['change'] == c1 } }
  row = scene.run('c-main', ['log', c1, '-n', '100'])
  check.(row['out'].include?('格式改成 CSV') && row['out'].include?('需求取消') && row['out'].include?('kind=cancelled'), 'log c1 shows its mail', row)
  scene.wait_for('c2 released') { mail.('dependency_met', c2).size == 1 }
  check.(mail.('dependency_met', c2).first['text'].include?("#{c1} 已取消"), 'DependencyMet names the cancel', mail.('dependency_met', c2))
  check.(scene.ledger.dig('changes', c2, 'blocks').to_a.empty?, 'c2 hold released')
  k2 = scene.json('m1', ['whoami'], as: 'k2')
  check.(k2['unread'] == 1, 'k2 still has its one unread mail', k2)
  row = scene.run('m1', {argv: ['result', 'done', '--case', 'c001', '--cmd', 'true', '--change', c1], as: 'k1'})
  check.(row['status'] == 1, 'result on a cancelled change refused', row)
  puts 'ok cancel: question withdrawn, K reads it once, the change waiting on it released, result refused'

  # 2. Refusals.
  scene.open('c-search')
  row = scene.run('c-search', ['cancel', c4, 'x'])
  check.(row['status'] == 1 && row['err'].include?('belongs to NS main'), 'another NS refused', row)
  row = scene.run('m1', ['cancel', c4, 'x'])
  check.(row['status'] == 1 && row['err'].include?('not a command of m1'), 'an M does not cancel', row)
  row = scene.run('m1', {argv: ['cancel', c5, 'x'], as: 'k5'})
  check.(row['status'] == 1 && row['err'].include?('not a command'), 'a K does not cancel', row)
  row = scene.run('c-main', ['cancel', c1, 'again'])
  check.(row['status'] == 1, 'a second cancel refused', row)
  row = scene.run('c-main', ['cancel', c4, ' '])
  check.(row['status'] != 0, 'a cancel without a reason refused', row)
  scene.commit(tree.(c5), 'src/e.txt', "e\n")
  scene.json('m1', ['result', 'done', '--case', 'c005', '--cmd', 'test -f src/e.txt', '--change', c5], as: 'k5')
  scene.wait_for('c5 landed', 120) { scene.ledger.dig('changes', c5, 'landed_at') }
  row = scene.run('c-main', ['cancel', c5, 'late'])
  check.(row['status'] == 1, 'a landed change cannot be cancelled', row)
  puts 'ok refusals: other NS, M, K, twice, no reason, landed'

  # 3. Mail on a change that moves to another K; mail on an unclaimed change; equal texts.
  scene.run('c-main', ['amend', c3, '--invalidates', 'c003', '同样的话'])
  scene.run('c-main', ['amend', c3, '--invalidates', 'c003', '同样的话'])
  scene.json('m1', ['declare', 'k3', '--none'])
  scene.json('m1', ['declare', 'k4', c3])
  k3 = scene.json('m1', ['inbox'], as: 'k3') rescue nil
  check.(k3.nil? || k3['mail'].none? { |m| m['change'] == c3 }, 'k3 no longer reads c3', k3)
  k4 = scene.json('m1', ['inbox'], as: 'k4')
  same = k4['mail'].select { |m| m['change'] == c3 && m['text'].include?('同样的话') }
  check.(same.size == 2, 'k4 reads both equal mails', k4)
  check.(scene.json('m1', ['inbox'], as: 'k4')['mail'].none? { |m| m['change'] == c3 }, 'k4 reads them once')
  scene.run('c-main', ['amend', c4, '--invalidates', 'c004', '没人认领'])
  mine = scene.json('m1', ['inbox'])
  check.(mine['mail'].any? { |m| m['change'] == c4 && m['text'].include?('没人认领') }, 'M reads unclaimed mail in full', mine)
  puts 'ok mail follows the change to its current K, once; equal mails both read; unclaimed mail is M\'s'

  # 4. Restart: c1 stays cancelled; the Resume mail names only K with open changes.
  resumes = -> { scene.ledger['mail'].to_a.select { |m| m['kind'] == 'resume' && m['m'] == 'm1' } }
  before = resumes.().size
  scene.stop
  scene.start
  text = scene.wait_for('Resume mail') { resumes.().size > before && resumes.().last['text'] }
  check.(scene.ledger.dig('changes', c1, 'cancelled', 'by') == 'c-main', 'c1 still cancelled')
  check.(text.include?("k2 → #{c2}") && text.include?("k4 → #{c3}") && !text.include?('k1') && !text.include?('k5'),
         'Resume names k2 and k4 only', text)
  puts 'ok restart: cancelled stays cancelled; Resume skips K without open changes'

  # 5. What a cancelled change delivered goes with it.
  scene.open('c-main')
  rows = ->(ev, id) { scene.journal.select { |r| r['ev'] == ev && r['change'] == id } }
  deliver = lambda do |k, id, step, command|
    row = scene.run('m1', {argv: ['--json', 'result', 'done', '--case', scene.case_of(step), '--cmd', command, '--change', id], as: k})
    check.(row['status'].zero?, "#{id} delivered", row)
  end
  sleeping = -> { system('pgrep', '-qf', 'sleep 300.56') }
  scene.json('m1', ['declare', 'k6', c6])
  scene.commit(tree.(c6), 'src/zeta.txt', "zeta\n")
  deliver.('k6', c6, 'sf0006', 'sleep 300.56; true')
  scene.wait_for('the gate runs') { sleeping.() }
  check.(scene.run('c-main', ['cancel', c6, '不做了'])['status'].zero?, 'cancelled while its --cmd runs')
  scene.wait_for('its command is gone', 15) { !sleeping.() }
  scene.wait_for('no run left in the ledger') { scene.ledger.dig('changes', c6, 'verify').nil? }
  puts 'ok cancel: the running --cmd is stopped'

  # c7 and c8 write the same new file: c8 waits behind c7 in the trial worktree.
  scene.json('m1', ['declare', 'k7', c7])
  scene.json('m1', ['declare', 'k8', c8])
  scene.commit(tree.(c7), 'tests/same_test.txt', "eta\n")
  scene.commit(tree.(c8), 'tests/same_test.txt', "theta\n")
  deliver.('k7', c7, 'sg0007', 'true')
  scene.wait_for("m1 reads #{c7}") { rows.('manager_review', c7).any? }
  deliver.('k8', c8, 'sh0008', 'true')
  scene.wait_for("#{c8} waits behind #{c7}") { scene.journal.any? { |r| r['ev'] == 'integration' && r['waiting'].to_s.include?(c8) } }
  check.(scene.run('c-main', ['cancel', c7, '不做了'])['status'].zero?, 'cancelled while the M reads it')
  scene.wait_for("m1 reads #{c8}", 25) { rows.('manager_review', c8).any? }
  row = scene.run('m1', ['accept', c7, '1'])
  check.(row['status'] == 1, 'a cancelled change takes no verdict', row)
  check.(scene.ledger.dig('changes', c7, 'reviews').last['status'] == 'superseded', 'its round is superseded')
  puts 'ok cancel: the pending round goes, the delivery that waited behind it goes on'

  # A landing under way is not cancelled.
  File.write(slow, '')
  scene.json('m1', ['accept', c8, '1'])
  scene.wait_for('the landing updates the checkout') { File.exist?(slow + '.hit') }
  row = scene.run('c-main', ['cancel', c8, '晚了'])
  check.(row['status'] == 1 && row['err'].include?('正在合入'), 'refused while it is squashed', row)
  File.delete(slow)
  scene.wait_for("#{c8} landed", 60) { scene.ledger.dig('changes', c8, 'landed_at') }
  check.(scene.ledger.dig('changes', c8, 'cancelled').nil? && scene.git('show', 'main:tests/same_test.txt') == 'theta', 'it landed')
  puts 'ok cancel: refused while the lane squashes the change, which lands'

  # 6. The step is deleted while its change is landing.
  row = scene.run('c-main', ['branch', scene.node('sk0011'), 'side', '--from', 'main'])
  check.(row['status'].zero?, 'the second step gets a target branch of its own', row)
  document = "gsdv-spec/ps/#{NmkScene::PROJECT}/#{NmkScene::TASK}"
  # Land `id` as `k`, delete its step while git is about to move the branch, then let git go on.
  drop_while_landing = lambda do |k, id, step, file|
    scene.json('m1', ['declare', k, id])
    scene.commit(tree.(id), file, "#{id}\n")
    File.write(hold, '')
    deliver.(k, id, step, "test -f #{file}")
    scene.wait_for("#{id} is about to move its branch") { File.exist?(hold + '.hit') }
    row = scene.run('c-main', ['spec', 'drop', scene.node(step), '--why', '不要了'])
    check.(row['status'].zero?, "#{step} deleted while #{id} lands", row)
    scene.wait_for("#{id} cancelled with its step") { scene.ledger.dig('changes', id, 'cancelled') }
    File.delete(hold + '.hit')
  end
  drop_while_landing.('k10', c10, 'sj0010', 'src/kappa.txt')
  sleep 4
  entry = scene.ledger.dig('changes', c10)
  check.(entry['cancelled'] && !entry['landed_at'] && !scene.ledger['land_queue'].to_a.include?(c10), 'overtaken by the deletion: it stays cancelled', entry)
  check.(rows.('trunk_advance', c10).empty? && scene.git('ls-tree', '--name-only', 'main', 'src/kappa.txt').empty?, 'nothing of it is on main')
  check.(!scene.git('show', "main:#{document}").include?('sj0010'), 'its step is gone from the document')
  puts 'ok step deleted while its change lands on the same branch: nothing goes in, it stays cancelled'

  drop_while_landing.('k11', c11, 'sk0011', 'src/lambda.txt')
  scene.wait_for("#{c11} landed", 60) { scene.ledger.dig('changes', c11, 'landed_at') }
  sleep 2
  entry = scene.ledger.dig('changes', c11)
  check.(entry['cancelled'].nil? && scene.git('show', 'side:src/lambda.txt') == c11, 'what went in counts as landed', entry)
  check.(!scene.git('show', "main:#{document}").include?('sk0011'), 'the deleted step does not come back')
  told = scene.journal.select { |r| r['ev'] == 'mail' }.map { |r| r['text'].to_s } + scene.ledger['mail'].to_a.map { |m| m['text'].to_s }
  check.(told.any? { |text| text.include?("#{c11} 已合入 side") && text.include?('取消时它正在合入') }, 'm1 is told it went in all the same', told.last(4))
  puts 'ok step deleted while its change lands on another branch: it is in, landed and not cancelled'
  puts 'PASS nmk_cancel'
rescue
  puts(scene.screen) rescue nil
  raise
ensure
  scene.cleanup
end
RUBY
