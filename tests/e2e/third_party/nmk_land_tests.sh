#!/bin/sh
# NMK v2: the target branch got other code after the tests of a delivery (docs/nmk-workflow.md 「合入」):
# gsdv runs nothing again by itself, the M says whether the change lands as it is or which tests pass
# first. Through the real TUI, socket, ledger, leases and land queue with the fake provider v2; the
# machines do not exist (fixtures/nmk_run_scene.rb).
#
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them):
# before     main moved before the round: [看代码] names the files and commits; `accept` lands, no run and no
#            further question.
# after      main moves between the round and the landing: held, one [合入受阻] naming the code, shown as
#            being accepted, nothing run; `continue` lands. Moved again before the answer: asked again,
#            about the new code alone.
# run        `continue --run` on lab1: waits for lab1, meanwhile another accepted change lands; its tests
#            ran on the candidate; asked again only about what landed meanwhile.
# accept-run `accept … --run` behind a change that is still on its way in: its tests run when its turn
#            comes, on main with that change, then it lands without a question; the same with
#            a test that fails on the newest main: the round goes back to the K, nothing lands.
# broken     `--run` of a test the code does not have and on a machine nobody registered: nothing proven
#            against the code, the M is asked again; `continue` lands.
# documents  only requirement documents moved: not asked, lands.
# old        an accepted change in the ledger of an older gsdv, one case proved by `cmd`, one by `on`: it
#            loads, `change C` shows both, the moved main is asked about and `continue` lands it.
# Example: sh tests/e2e/third_party/nmk_land_tests.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')
require File.expand_path('tests/e2e/fixtures/nmk_run_scene.rb')

E2eCases.declare({
  'before' => 'main moved before the round: [看代码] says so, accept lands',
  'after' => 'main moved after it: held, M asked, continue lands; moved again, asked again about that alone',
  'run' => 'continue --run waits for lab1, runs on the candidate; another change lands meanwhile',
  'accept-run' => 'accept --run: runs in its turn, passes and lands; fails and goes back to the K',
  'broken' => 'an unknown test or machine: M asked again, continue lands',
  'documents' => 'only requirement documents moved: not asked',
  'old' => 'an older gsdv\'s cmd and on proofs load; asked, continue lands'
})

steps = {'sa0001' => 'Alpha', 'sb0002' => 'Beta', 'sc0003' => 'Gamma', 'sd0004' => 'Delta', 'se0005' => 'Epsilon',
         'sf0006' => 'Zeta', 'sg0007' => 'Eta', 'sh0008' => 'Theta', 'si0009' => 'Iota', 'sj0010' => 'Kappa'}
RunScene.run('landtests', steps: steps, cases: {'si0009' => %w[i002]}) do |s|
  # The purposes of the runs a change had. Example: purposes.('c1') -> ["gate"].
  purposes = ->(c) { s.runs(c, 'running').map { |row| row['purpose'] } }
  # K `k` delivers the change of `step` with one file and `proof`, up to the M's round.
  # Example: due.('sa0001', 'k1', 'alpha', ['--run', 'tasks']) -> "c1".
  due = lambda do |step, k, name, proof|
    s.begin_change(step, k).tap do |c|
      s.commit(s.tree(c), "src/#{name}.txt", "#{name}\n")
      s.deliver(k, c, s.case_of(step) => proof)
      s.pending_round(c)
    end
  end
  # Somebody else's commit on main. Example: others.('mate') -> src/mate.txt is on main.
  others = ->(name) { s.commit(s.workspace, "src/#{name}.txt", "#{name}\n", "add #{name}") }
  # The change landed in its first round without another question.
  done = lambda do |c, name|
    s.wait_for("#{c} landed") { s.ledger.dig('changes', c, 'landed_at') }
    s.check(s.git('show', "main:src/#{name}.txt") == name && s.ledger.dig('changes', c, 'reviews').size == 1, "#{c} landed in its round", s.ledger.dig('changes', c, 'reviews'))
  end
  asked = ->(c) { s.ledger['mail'].to_a.count { |one| one['kind'] == 'land_held' && one['text'].include?("#{c} ") } }

  if E2eCases.run?('before')
    a = s.begin_change('sa0001', 'k1')
    s.commit(s.tree(a), 'src/alpha.txt', "alpha\n")
    said = s.try('k1', a, 'tasks/重启后还在')
    s.check(said.include?('已记下'), 'k1 ran it on its own code', said)
    others.('mate1')
    s.deliver('k1', a, 'c001' => ['--run', 'tasks/重启后还在'])
    s.pending_round(a)
    mail = s.json('m1', ['inbox'])['mail'].find { |one| one['kind'] == 'review' }
    s.check(mail['text'].include?('它测过以后 main 又进了别的代码，动了 src/mate1.txt（add mate1）：会不会影响它由你判断。'), 'm1 reads what main got', mail)
    s.accept(a)
    done.(a, 'alpha')
    s.check(purposes.(a).empty? && asked.(a).zero?, 'nothing run, nothing asked again', s.runs(a))
    puts 'ok before: [看代码] names what main got since the tests; accepted it landed without a run'
  end

  if E2eCases.run?('after')
    b = due.('sb0002', 'k2', 'beta', ['--run', 'tasks'])
    others.('mate2')
    s.accept(b)
    text = s.asks(b)
    s.check(text.include?("#{b} 已验收，还没合入：main 又进了别的代码，动了 src/mate2.txt（add mate2）。") && text.include?("`gsdv nmk continue #{b}`") && !text.include?('beta'), 'm1 is asked', text)
    shown = s.json('m1', ['change', b])['flight']
    s.check(shown['state']['state'] == 'accepting', 'shown as being accepted', shown)
    others.('mate3')
    s.json('m1', ['continue', b])
    text = s.asks(b)
    s.check(text.include?('动了 src/mate3.txt（add mate3）') && !text.include?('mate2'), 'asked again, about the new code alone', text)
    s.check(!s.ledger.dig('changes', b, 'landed_at'), 'and not landed')
    s.json('m1', ['continue', b])
    done.(b, 'beta')
    s.check(purposes.(b) == ['gate'] && s.ticked?('sb0002'), 'not run again', s.runs(b))
    puts 'ok after: held and asked with the code main got; continue landed it without a run; moved again, asked about that alone'
  end

  if E2eCases.run?('run')
    c = due.('sc0003', 'k3', 'gamma', ['--run', 'tasks'])
    d = due.('sd0004', 'k4', 'delta', ['--note', '只改了说明'])
    others.('mate4')
    s.accept(c)
    s.asks(c)
    s.lease('c-main', 'acquire', 'lab1')
    s.json('m1', ['continue', c, *s.on_lab1('tasks/重启后还在'), *s.on_lab1('page')])
    s.said(c, '等 lab1：')
    s.accept(d)
    done.(d, 'delta')
    s.check(!s.ledger.dig('changes', c, 'landed_at') && s.lab1.size == 1, 'the one waiting for lab1 did not hold it up', s.ledger.dig('changes', c))
    s.lease('c-main', 'release', 'lab1')
    text = s.asks(c)
    row = s.runs(c).last
    s.check(row.values_at('purpose', 'verdict') == %w[land passed] && row['results'].size == 2 && s.outs(c).size == 1 &&
            s.lines(s.outs(c)[0], 'deploys').one? { |line| line.match?(%r{\Alab1 workspace/gsdv/t\d+\z}) }, 'both ran in one deployment', row)
    s.check(text.include?('动了 src/delta.txt') && !text.include?('mate4'), 'what was tested with is settled, what landed meanwhile is not', text)
    s.json('m1', ['continue', c])
    done.(c, 'gamma')
    s.wait_for('lab1 is free') { s.lab1.empty? }
    s.check(purposes.(c) == %w[gate land], 'run once before landing', s.runs(c))
    puts 'ok run: waiting for lab1 it let another accepted change land, ran on the candidate, and landed'
  end

  if E2eCases.run?('accept-run')
    e = due.('se0005', 'k5', 'epsilon', ['--run', 'test -f src/epsilon.txt'])
    f = due.('sf0006', 'k6', 'zeta', ['--run', 'test -f src/zeta.txt'])
    j = due.('sj0010', 'k10', 'kappa', ['--run', 'test -f src/kappa.txt'])
    others.('mate5')
    s.json('m1', ['accept', j, '1', '--run', 'sleep 5'])
    s.json('m1', ['accept', e, '1', '--run', 'page/首屏', '--run', 'test -f src/mate5.txt && test -f src/kappa.txt'])
    s.check(!s.ledger.dig('changes', j, 'landed_at'), 'the one before it is still on its way in')
    done.(j, 'kappa')
    done.(e, 'epsilon')
    row = s.runs(e).last
    s.check(row.values_at('purpose', 'verdict') == %w[land passed] && row['results'].keys.sort == ['page/首屏', 'test -f src/mate5.txt && test -f src/kappa.txt'] && [j, e].sum(&asked).zero?, 'they passed on main with what landed before it', row)
    others.('lost')
    s.json('m1', ['accept', f, '1', '--run', 'tasks/重启后还在'])
    s.wait_for("#{f} went back") { s.ledger.dig('changes', f, 'reviews').last['status'].to_s.include?('returned') }
    mail = s.json('m1', ['inbox'], as: 'k6')['mail'].find { |one| one['kind'] == 'returned' }
    s.check(mail && mail['text'].include?('合入前在最新的目标分支上跑测试，没有过') && mail['text'].include?('任务少了 3 个（停在「检查」）'), 'k6 reads why', mail)
    s.check(!s.ledger.dig('changes', f, 'landed_at') && !s.ticked?('sf0006') && asked.(f).zero?, 'not landed', s.ledger.dig('changes', f))
    s.git('rm', '-q', 'src/lost.txt')
    s.git('commit', '-qm', 'found')
    puts 'ok accept-run: the tests ran in its turn, on main with the change that landed before it, and it landed; one that fails sends the round back to the K'
  end

  if E2eCases.run?('broken')
    g = due.('sg0007', 'k7', 'eta', ['--run', 'test -f src/eta.txt'])
    s.json('m1', ['accept', g, '1', '--run', 'tasks/断网后还在', '--run', 'todo-check', '--run', 'page', '--machine', 'lab9'])
    text = s.asks(g)
    s.check(text.include?('合入前要跑的测试没有都通过') && text.include?('测试 tasks/断网后还在 没有测成') && text.include?('测试 todo-check 没有测成') && text.include?('没有测试机 lab9：有 lab1、lab2'), 'm1 reads what was not tested', text)
    s.check(s.ledger.dig('changes', g, 'reviews').last['status'] == 'accepted' && !s.ledger.dig('changes', g, 'landed_at'), 'it stays accepted', s.ledger.dig('changes', g, 'reviews'))
    s.json('m1', ['continue', g])
    done.(g, 'eta')
    puts 'ok broken: what tested nothing does not go back to the K; asked again, continue landed it'
  end

  if E2eCases.run?('documents')
    h = due.('sh0008', 'k8', 'theta', ['--run', 'test -f src/theta.txt'])
    s.commit(s.workspace, "gsdv-spec/ps/#{NmkScene::PROJECT}/docs/note.md", "# note\n")
    s.accept(h)
    done.(h, 'theta')
    s.check(purposes.(h) == ['gate'] && asked.(h).zero?, 'neither run nor asked', s.runs(h))
    puts 'ok documents: requirement documents are no code, it landed without a question'
  end

  if E2eCases.run?('old')
    i = s.begin_change('si0009', 'k9')
    s.commit(s.tree(i), 'src/iota.txt', "iota\n")
    # Accepted and held from landing by a question; then the ledger as the older gsdv wrote it.
    question = s.json('m1', ['ask', '现在合入吗？'])['question']
    s.json('m1', ['block', i, '--hold', 'land', '--wait', question])
    s.deliver('k9', i, 'c009' => ['--run', 'tasks'], 'i002' => ['--note', '读代码确认'])
    s.accept(i)
    s.wait_for('accepted') { s.ledger['land_queue'].to_a.include?(i) }
    s.stop
    evidence = File.join(s.nmk_dir, 'evidence', i, 'r00000000000000aa', 'i002', 'seen.txt')
    FileUtils.mkdir_p(File.dirname(evidence))
    File.write(evidence, "seen\n")
    ran = File.join(s.run_dir, 'old-command-ran')
    saved = s.ledger
    change = saved['changes'][i]
    change['delivery']['verified']['cases'] = {'c009' => {'cmd' => "echo x >> #{ran}; test -f src/iota.txt"},
                                               'i002' => {'on' => {'machine' => 'lab1', 'evidence' => [evidence]}}}
    change['delivery']['verified']['review'] = 'i002 在测试机上验的'
    change['reviews'].last['manager_review'] = 'i002 在测试机上验的'
    File.write(s.ledger_path, JSON.pretty_generate(saved))
    others.('mate6')
    s.start
    s.wait_for('m1 back') { s.json('m1', ['whoami']) rescue nil }
    told = s.run('m1', ['change', i])['out']
    s.check(told.include?('case c009 命令 echo x') && told.include?("case i002 在 lab1 上验过（证据：#{evidence}）"), 'change C shows both', told)
    s.json('m1', ['withdraw', question, '合'])
    text = s.asks(i)
    s.check(text.include?('动了 src/mate6.txt'), 'asked about the moved main', text)
    s.json('m1', ['continue', i])
    done.(i, 'iota')
    s.check(!File.exist?(ran) && s.ticked?('si0009'), 'landed and ticked, its command not run again', s.runs(i))
    puts 'ok old: cmd and on proofs of an older gsdv load; asked about the moved main, continue landed it'
  end
end
puts 'PASS nmk_land_tests'
RUBY
