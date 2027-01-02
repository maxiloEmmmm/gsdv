#!/bin/sh
# NMK v2: gsdv runs the tests of a delivery itself, on the machine they name (docs/nmk-workflow.md
# 「跑测试」, 「反复验证」), through the real TUI, socket, ledger and leases with the fake provider v2.
# The machines do not exist (fixtures/nmk_run_scene.rb); what happens before landing is
# nmk_land_tests.sh.
#
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them):
# accept     three cases on lab1: one deployment, each script once, lab1 held for exactly what they name;
#            the M gets [看代码] with every result and nothing lands without it; accepted it lands, ticked,
#            and nothing runs again.
# fail       two of three fail: one mail on the change names both with where they stopped and not the third,
#            the `gsdv verify show` in it works; a failed deployment is 「没有测成」 and does not count
#            towards the three failures the M is told of; lab1 is free after each.
# busy       somebody has lab1: `change C` says it waits and for whom, nothing is deployed; given back, it
#            runs.
# cancel     cancelled while its tests run: the script and what it started end, lab1 is free.
# ran        the K borrowed lab1 and ran its tests there on the code it delivers: taken, gsdv runs nothing; only the test
#            that also failed on that code, or that names another machine, is run; a run of uncommitted
#            work says it does not count; a second run of the same code only tells the results, unless
#            `--again`. What the K still has of lab1, borrowed or taken itself, goes back with `result`.
# ui         `--ui` with evidence: nothing is run, the M reads it, the file is kept after the landing; other
#            code on main is no question.
# unknown    a machine that is not registered, then a test no script prints, then no script and no command:
#            the case is not tested, the mail names those there are and nothing counts towards the three.
# needs      `--machine any`: of three tests handed in together the two that need nothing special run on the machine
#            with fewer tags, the one that needs `ui` on the one that has it, at the same time; the M reads where.
# make       the workspace's own verify-* targets: tests nobody said the needs of are not tested, and what
#            passed beside it is not run again; one pass and one fail; fixed, accepted, landed.
# Example: sh tests/e2e/third_party/nmk_run_tests.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')
require File.expand_path('tests/e2e/fixtures/nmk_run_scene.rb')

E2eCases.declare({
  'accept' => 'three cases on lab1: one deployment, [看代码] with each result, accept lands',
  'fail' => 'two of three fail: one mail names both; a failed deployment does not count; three failures told to the M',
  'busy' => 'lab1 taken: change C says who has it; the run goes on once it is given back',
  'cancel' => 'cancelled during the run: processes gone, lab1 free',
  'ran' => 'what the K ran on the delivered code is taken; the rest gsdv runs',
  'ui' => '--ui with evidence: nothing run, M reads, file kept',
  'unknown' => 'no such machine, test or command: not tested, the mail names those there are, not counted',
  'needs' => '--machine any: each test on a machine that has what it needs, side by side',
  'make' => 'the workspace\'s verify-* targets: needs said once, one pass and one fail, landed'
})

if E2eCases.any?(*%w[accept fail busy cancel ran ui unknown])
  steps = {'sa0001' => 'Alpha', 'sb0002' => 'Beta', 'sc0003' => 'Gamma', 'sd0004' => 'Delta',
           'sg0007' => 'Eta', 'sh0008' => 'Theta', 'si0009' => 'Iota'}
  RunScene.run('runtests', steps: steps, cases: {'sa0001' => %w[a002 a003], 'sb0002' => %w[b002 b003], 'si0009' => %w[i002]}) do |s|
    wait = File.join(s.run_dir, 'wait')

    if E2eCases.run?('accept')
      a = s.begin_change('sa0001', 'k1')
      s.commit(s.tree(a), 'src/alpha.txt', "alpha\n")
      File.write(wait, '')
      reply = s.run('m1', {argv: ['result', 'done', '--case', 'c001', *s.on_lab1('tasks/重启后还在'), '--case', 'a002', *s.on_lab1('tasks/重名被拒绝'),
                                  '--case', 'a003', *s.on_lab1('page/首屏'), '--change', a], as: 'k1'})
      s.check(reply['status'].zero? && reply['out'].include?('3 条测试') && reply['out'].include?('测试机由 gsdv 排队、占用、归还'), 'the reply', reply)
      s.said(a, '验证 gate running')
      s.said(a, 'lab1 · 1/3 · tasks/重启后还在：重启')
      s.check(s.lab1 == {'workspace/gsdv/t1' => {'svc-a' => 'exclusive', 'svc-b' => 'shared'}}, 'lab1 is held for what the scripts name', s.lab1)
      File.delete(wait)
      s.pending_round(a)
      out = s.outs(a)
      s.check(out.size == 1 && s.lines(out[0], 'deploys') == ['lab1 workspace/gsdv/t1'], 'one deployment', out.map { |one| s.lines(one, 'deploys') })
      s.check([s.lines(out[0], 'tasks-runs').size, s.lines(out[0], 'page-runs').size] == [1, 1], 'each script once')
      s.wait_for('lab1 is free') { s.lab1.empty? }
      mail = s.json('m1', ['inbox'])['mail'].select { |one| one['kind'] == 'review' }
      s.check(mail.size == 1 && mail[0]['text'].start_with?("[看代码] #{a} 第 1 轮"), 'm1 is asked to read the code', mail)
      [/^- case a002 --run tasks\/重名被拒绝（lab1）：通过/, /^- case a003 --run page\/首屏（lab1）：通过/,
       /^- case c001 --run tasks\/重启后还在（lab1）：通过，\d+\.\d 秒，启动用时 1\.2 s$/].each do |line|
        s.check(mail[0]['text'].match?(line), "the mail has #{line.inspect}", mail[0])
      end
      proof = s.ledger.dig('changes', a, 'delivery', 'verified', 'cases', 'c001', 'run')
      s.check(proof.slice('test', 'machines') == {'test' => 'tasks/重启后还在', 'machines' => ['lab1']} &&
              proof['result'].slice('verdict', 'step', 'numbers', 'out') == {'verdict' => 'pass', 'step' => '检查', 'numbers' => ['启动用时 1.2 s'], 'out' => out[0]},
              'the proof in the ledger', proof)
      sleep 2
      s.check(!s.ledger.dig('changes', a, 'landed_at') && !s.ticked?('sa0001'), 'nothing lands unread')
      s.land(a)
      s.check(s.git('show', 'main:src/alpha.txt') == 'alpha' && s.ticked?('sa0001') && s.runs(a, 'running').size == 1, 'landed, ticked, not run again', s.runs(a, 'running'))
      puts 'ok accept: three cases on lab1 in one deployment, lab1 held for what they name; [看代码] with each result; accepted it landed'
    end

    if E2eCases.run?('fail')
      b = s.begin_change('sb0002', 'k2')
      proofs = {'c002' => s.on_lab1('tasks/重启后还在'), 'b002' => s.on_lab1('tasks/重名被拒绝'), 'b003' => s.on_lab1('page/首屏')}
      s.commit(s.tree(b), LOST, "x\n")
      s.commit(s.tree(b), DOUBLED, "x\n")
      mail = s.failed('k2', b, proofs)
      s.check(mail['change'] == b && mail['text'].include?('case c002 没有通过：任务少了 3 个（停在「检查」）') &&
              mail['text'].include?('case b002 没有通过：建了两个同名的（停在「创建」）') && !mail['text'].match?(/b003|首屏/), 'both failed cases, not the third', mail)
      row = s.runs(b).last
      s.check(row['results'].transform_values { |one| one['verdict'] } == {'b002' => 'fail', 'b003' => 'pass', 'c002' => 'fail'} && row['case'] == 'b002',
              'the journal has every result and the first failed', row)
      s.wait_for('lab1 is free') { s.lab1.empty? }
      s.check(s.outs(b).size == 1, 'run once', s.outs(b))
      # The command of the mail, as the K runs it.
      show = mail['text'][/`gsdv (verify show \S+ 'tasks\/重启后还在')`/, 1]
      s.check(show, 'the mail says how to look', mail)
      said, status = Open3.capture2e({'GSDV_STORE_PATH' => s.store}, "#{s.binary} #{show}", chdir: s.tree(b))
      s.check(status.success? && said.include?('任务少了 3 个') && said.include?('重启') && said.include?('检查'), 'and that works', said)
      told = -> { s.ledger['mail'].to_a.select { |one| one['kind'] == 'verify_failed' && one['change'].nil? } }
      counted = -> { s.ledger.dig('changes', b, 'verify_failures').to_a.size }
      s.wait_for('one failure counted') { counted.() == 1 }

      # Nothing tested says nothing about the code.
      s.commit(s.tree(b), UNDEPLOYABLE, "x\n")
      mail = s.failed('k2', b, proofs)
      s.check(%w[c002 b002 b003].all? { |id| mail['text'].match?(/case #{id} 没有测成：部署失败：[^`]*svc-a does not start/m) }, 'nothing was tested, and why', mail)
      s.check(s.outs(b).last.then { |out| s.lines(out, 'deploys').size == 1 && s.lines(out, 'tasks-runs').empty? }, 'no script ran on it')
      s.wait_for('lab1 is free') { s.lab1.empty? }
      s.drop(b, UNDEPLOYABLE)
      s.failed('k2', b, proofs)
      s.wait_for('two failures counted') { counted.() == 2 }
      s.check(told.().empty?, 'the M is not told yet', told.())
      s.drop(b, DOUBLED)
      mail = s.failed('k2', b, proofs)
      s.check(mail['text'].include?('case c002') && !mail['text'].include?('b002'), 'only what still fails', mail)
      notice = s.wait_for('the M told of three') { told.().first }
      s.check(notice['text'].start_with?("#{b} 连续三次测试没有通过") && !notice['text'].include?('部署失败') && notice['text'].scan('case c002').size == 3, 'the three that tested something', notice)
      s.drop(b, LOST)
      s.commit(s.tree(b), 'src/beta.txt', "beta\n")
      s.deliver('k2', b, proofs)
      s.land(b)
      puts 'ok fail: one mail names both with where they stopped; verify show works; a failed deployment is 没有测成 and not counted; three told to the M'
    end

    if E2eCases.run?('busy')
      c = s.begin_change('sc0003', 'k3')
      s.commit(s.tree(c), 'src/gamma.txt', "gamma\n")
      s.lease('c-main', 'acquire', 'lab1')
      holder = s.lab1.keys.first
      s.deliver('k3', c, 'c003' => s.on_lab1('tasks'))
      s.said(c, "等 lab1：#{holder} 占着")
      s.check(s.outs(c).all? { |out| s.lines(out, 'deploys').empty? } && s.lab1.keys == [holder], 'nothing is deployed meanwhile', s.lab1)
      s.lease('c-main', 'release', 'lab1')
      s.pending_round(c, seconds: 20)
      s.wait_for('lab1 is free') { s.lab1.empty? }
      s.check(s.outs(c).sum { |out| s.lines(out, 'deploys').size } == 1, 'it ran once')
      s.land(c)
      puts 'ok busy: change C says who has lab1; given back, the run went on and gave it back too'
    end

    if E2eCases.run?('cancel')
      d = s.begin_change('sd0004', 'k4')
      s.commit(s.tree(d), 'src/delta.txt', "delta\n")
      File.write(wait, '')
      s.deliver('k4', d, 'c004' => s.on_lab1('tasks/重启后还在'))
      pid = s.wait_for('the script runs') { s.outs(d).flat_map { |out| s.lines(out, 'tasks-runs') }.first }.to_i
      s.check(s.lab1.keys.one? { |who| who.match?(%r{\Aworkspace/gsdv/t\d+\z}) }, 'lab1 is held for it', s.lab1)
      s.check(s.run('c-main', ['cancel', d, '不做了'])['status'].zero?, 'cancelled while its tests run')
      s.wait_for('the script is gone', 15) { !(Process.kill(0, pid) rescue false) }
      s.wait_for('lab1 is free', 15) { s.lab1.empty? }
      s.wait_for('no checkout left') { Dir.glob(File.join(s.nmk_dir, 'runs', '*', 'r*')).empty? }
      File.delete(wait)
      s.check(s.ledger.dig('changes', d, 'verify').nil? && s.runs(d).empty?, 'no run left and none counted', s.runs(d))
      puts 'ok cancel: the run ended with its script, lab1 is free'
    end

    if E2eCases.run?('ran')
      i = s.begin_change('si0009', 'k9')
      both = {'c009' => s.on_lab1('tasks/重启后还在'), 'i002' => s.on_lab1('page')}
      lent = s.borrow('k9', i)
      FileUtils.mkdir_p(File.join(s.tree(i), 'src'))
      File.write(File.join(s.tree(i), 'src', 'iota.txt'), "iota\n")
      said = s.try('k9', i, 'tasks/重启后还在', '--on', lent)
      s.check(said.include?('有没提交的改动：src/') && said.include?('先提交'), 'not committed: refused', said)
      s.commit(s.tree(i), 'src/iota.txt', "iota\n")
      # Failed on this code, then passed: only gsdv can tell.
      File.write(File.join(s.run_dir, 'flaky'), '')
      said = s.try('k9', i, 'tasks/重启后还在', '--on', lent)
      s.check(said.include?('任务少了 3 个') && said.include?('已记下'), 'failed and kept', said)
      File.delete(File.join(s.run_dir, 'flaky'))
      said = s.try('k9', i, 'tasks/重启后还在', 'page', '--on', lent)
      s.check(said.include?('已记下：交付的就是这份代码时，gsdv 用这次的结果，不再跑'), 'passed and kept', said)
      result = {argv: ['result', 'done', *both.flat_map { |id, proof| ['--case', id, *proof] }, '--change', i], as: 'k9'}
      s.check(s.lab1.keys == ["workspace/gsdv/#{lent}"], 'k9 has lab1', s.lab1)
      reply = s.run('m1', result)
      s.check(reply['out'].include?('的 1 条测试') && reply['out'].include?('其余的用你在这份代码上跑过的结果'), 'only the one that also failed runs', reply)
      s.pending_round(i)
      s.check(s.runs(i).size == 1 && s.runs(i)[0]['results'].keys == ['c009'] && s.outs(i).sum { |out| s.lines(out, 'page-runs').size }.zero?, 'page did not run again', s.runs(i))
      # Other code, run on lab1: the delivery takes it; on lab2 nobody ran it.
      s.commit(s.tree(i), 'src/iota2.txt', "iota\n")
      s.wait_for('lab1 went back with the result') { s.lab1.empty? }
      lent = s.borrow('k9', i)
      said = s.try('k9', i, 'tasks/重启后还在', 'page', '--on', lent)
      out = said[/^输出：(.+)$/, 1]
      kept = -> { Dir.glob(File.join(s.nmk_dir, 'evidence', 'ran', '*', '*.json')).size }
      before = kept.()
      again = s.try('k9', i, 'page', 'tasks/重启后还在', '--on', lent)
      s.check(again.include?('这份代码上都跑过了，没有再跑') && again.match?(/^tasks\/重启后还在：通过/) && !again.include?('"step"') && kept.() == before, 'once is enough', again)
      again = s.try('k9', i, 'page', '--on', lent, '--again')
      s.check(again.include?('"step":"打开"') && kept.() == before + 1, 'unless told to', again)
      s.verify('k9', i, 'return', lent)
      s.wait_for('given back') { s.lab1.empty? }
      # What it takes with the lease commands goes back with the result as well.
      s.lease('m1', '--as', 'k9', 'acquire', 'lab1')
      s.check(out.to_s.include?("/evidence/ran/#{s.git('rev-parse', 'HEAD^{tree}', dir: s.tree(i))}/"), 'kept by its code', said)
      s.check(s.lines(out, 'deploys') == ["lab1 workspace/gsdv/#{lent}"], 'run under its lease', s.lines(out, 'deploys'))
      reply = s.run('m1', result)
      s.check(reply['status'].zero? && reply['out'].include?('测试用你在这份代码上跑过的结果，gsdv 不再跑'), 'the reply', reply)
      s.pending_round(i, round: 2)
      mail = s.json('m1', ['inbox'])['mail'].select { |one| one['kind'] == 'review' }.last
      s.check(mail['text'].include?("[看代码] #{i} 第 2 轮") && mail['text'].match?(/- case c009 --run tasks\/重启后还在（lab1）：通过，\d+\.\d 秒，启动用时 1\.2 s$/) && !mail['text'].include?('又进了别的代码'), 'm1 reads the results', mail)
      s.check(s.runs(i).size == 1 && s.ledger.dig('changes', i, 'delivery', 'verified', 'cases', 'c009', 'run', 'result', 'out') == out, 'not run again', s.runs(i))
      s.deliver('k9', i, both.merge('i002' => ['--run', 'page', '--machine', 'lab2']))
      s.wait_for('page ran on lab2') { s.runs(i).size == 2 }
      s.check(s.runs(i).last['results'].keys == ['i002'] && Dir.glob(File.join(s.nmk_dir, 'evidence', i, 'r*', 'lab2.*')).size == 1, 'another machine runs', s.runs(i))
      s.accept(i, round: 3)
      s.wait_for("#{i} landed") { s.ledger.dig('changes', i, 'landed_at') }
      s.wait_for('lab1 is free') { s.lab1.empty? }
      s.check(s.ticked?('si0009'), 'landed')
      puts 'ok ran: what the K ran on exactly the delivered code counts; uncommitted, failed before or another machine: gsdv runs it'
    end

    if E2eCases.run?('ui')
      g = s.begin_change('sg0007', 'k7')
      s.commit(s.tree(g), 'src/eta.txt', "eta\n")
      shot = File.join(s.run_dir, '首屏.txt')
      File.write(shot, "three tasks\n")
      s.deliver('k7', g, 'c007' => ['--ui', '打开首屏，三个任务都在', '--evidence', shot])
      File.delete(shot)
      s.pending_round(g)
      mail = s.json('m1', ['inbox'])['mail'].select { |one| one['kind'] == 'review' && one['text'].start_with?("[看代码] #{g} ") }
      kept = mail.first.to_h['text'].to_s[/- case c007 --ui 打开首屏，三个任务都在（证据：(\S+)）/, 1]
      s.check(mail.size == 1 && kept && File.read(kept) == "three tasks\n", 'm1 reads what was seen and the kept file', mail)
      s.check(s.journal.none? { |row| row['ev'] == 'verify' && row['change'] == g }, 'nothing was run')
      # Other code on main is no question either: it has no tests.
      s.commit(s.workspace, 'src/mate.txt', "mate\n")
      s.accept(g)
      s.wait_for("#{g} landed") { s.ledger.dig('changes', g, 'landed_at') }
      s.check(s.journal.none? { |row| row['ev'] == 'verify' && row['change'] == g } && File.read(kept) == "three tasks\n", 'nor before landing; the file is kept')
      s.check(s.ledger['mail'].to_a.none? { |one| one['kind'] == 'land_held' }, 'and m1 was not asked again')
      puts 'ok ui: nothing run, the M reads the words and the file, which is kept'
    end

    if E2eCases.run?('unknown')
      h = s.begin_change('sh0008', 'k8')
      s.commit(s.tree(h), 'src/theta.txt', "theta\n")
      mail = s.failed('k8', h, 'c008' => ['--run', 'tasks', '--machine', 'lab9'])
      s.check(mail['text'].include?('case c008 没有测成：没有机器是「lab9」。登记的是 lab1（没有标）、lab2（没有标）'), 'the machines there are', mail)
      mail = s.failed('k8', h, 'c008' => s.on_lab1('tasks/断网后还在'))
      s.check(mail['text'].match?(/case c008 没有测成：没有给出结果.*脚本打出的测试：tasks\/重名被拒绝、tasks\/重启后还在/m), 'the tests the script prints', mail)
      mail = s.failed('k8', h, 'c008' => ['--run', 'todo-check'])
      s.check(mail['text'].include?('case c008 没有测成：没有叫 todo-check 的脚本，也没有这条命令；这份代码里的脚本：') && mail['text'].match?(/脚本：.*page.*tasks/), 'the scripts there are', mail)
      s.wait_for('lab1 is free') { s.lab1.empty? }
      s.check(s.ledger.dig('changes', h, 'verify_failures').to_a.empty?, 'nothing was tested, nothing counted', s.ledger.dig('changes', h))
      puts 'ok unknown: no such machine, test or command: not tested, the mail names those there are, none counted'
    end
  end
end

if E2eCases.run?('needs')
  RunScene.run('runneeds', steps: {'sa0001' => 'Alpha'}, cases: {'sa0001' => %w[a002 a003]}) do |s|
    a = s.begin_change('sa0001', 'k1')
    File.write(File.join(s.workspace, '.gsdv', 'machines.json'), {lab1: {address: 'lab1', tags: ['x86']}, lab2: {address: 'lab2', tags: %w[x86 ui]}}.to_json)
    s.commit(s.tree(a), 'tests/e2e/page.sh', "# needs: ui\n#{PAGE}")
    File.write(File.join(s.run_dir, 'wait'), '')
    any = ->(test) { ['--run', test, '--machine', 'any'] }
    s.deliver('k1', a, 'c001' => any.('tasks/重启后还在'), 'a002' => any.('tasks/重名被拒绝'), 'a003' => any.('page'))
    page = s.wait_for('page ran beside') { Dir.glob(File.join(s.nmk_dir, 'evidence', a, 'r*', '*', 'page-runs')).first }
    s.check(s.lines(File.dirname(page), 'deploys')[0].start_with?('lab2 ') && s.lab1.size == 1, 'the one that needs ui on lab2, the others on lab1', s.lab1)
    File.delete(File.join(s.run_dir, 'wait'))
    s.pending_round(a)
    text = s.json('m1', ['inbox'])['mail'].find { |one| one['kind'] == 'review' }['text']
    s.check(text.match?(/--run page（lab2）：通过/) && text.match?(/重启后还在（lab1）：通过/) && text.match?(/重名被拒绝（lab1）：通过/), 'm1 reads where', text)
    s.land(a)
  end
  puts 'ok needs: each test on a machine that has what it needs, at the same time; the M reads where'
end

if E2eCases.run?('make')
  RunScene.run('runmake', steps: {'sa0001' => 'Alpha'}, cases: {'sa0001' => %w[a002]}, verify: OWN_TARGETS, makefile: MAKEFILE) do |s|
    a = s.begin_change('sa0001', 'k1')
    s.commit(s.tree(a), DOUBLED, "x\n")
    mail = s.failed('k1', a, 'c001' => s.on_lab1('重启后还在'), 'a002' => s.on_lab1('重名被拒绝'))
    s.check(%w[c001 a002].all? { |id| mail['text'].match?(/case #{id} 没有测成：没有说过它要什么，缺 `--takes`/) }, 'nobody said what they need', mail)
    s.check(s.outs(a).all? { |out| s.lines(out, 'asked').empty? }, 'nothing ran')
    # The K says it once, by handing them in; the delivery knows it then.
    said = s.verify('k1', a, 'run', '重启后还在', '重名被拒绝', '--machine', 'lab1', '--why', '只装在这里', '--takes', 'svc-a', '--minutes', '3')
    job = said[/^(t\d+) /, 1]
    s.check(job, 'handed in', said)
    s.wait_for('the K hears of it') { s.ledger['mail'].to_a.any? { |one| one['kind'] == 'tests_done' && one['text'].start_with?(job) } }
    s.check(s.ledger.dig('changes', a, 'verify_failures').to_a.empty?, 'and that does not count', s.ledger.dig('changes', a))
    mail = s.failed('k1', a, 'c001' => s.on_lab1('重启后还在'), 'a002' => s.on_lab1('重名被拒绝'))
    s.check(mail['text'].include?('case a002 没有通过：建了两个同名的（停在「检查」）') && !mail['text'].include?('case c001'), 'one failed, one not named', mail)
    asked = s.lines(s.outs(a).last, 'asked')
    s.check(asked.size == 1 && asked[0].match?(%r{\Alab1 workspace/gsdv/t\d+ }) && asked[0].split.last == '重名被拒绝', 'the one that passed on this code already is not run again', asked)
    s.wait_for('lab1 is free') { s.lab1.empty? }
    s.drop(a, DOUBLED)
    s.commit(s.tree(a), 'src/alpha.txt', "alpha\n")
    s.deliver('k1', a, 'c001' => s.on_lab1('重启后还在'), 'a002' => s.on_lab1('重名被拒绝'))
    s.pending_round(a)
    mail = s.json('m1', ['inbox'])['mail'].find { |one| one['kind'] == 'review' }
    s.check(mail['text'].include?('- case a002 --run 重名被拒绝（lab1）：通过') && mail['text'].include?('- case c001 --run 重启后还在（lab1）：通过'), 'both results for m1', mail)
    s.land(a)
    s.wait_for('lab1 is free') { s.lab1.empty? }
    s.check(s.ticked?('sa0001'), 'landed and ticked')
    puts 'ok make: the workspace\'s own targets: what the tests need is said once, one pass and one fail, fixed it landed'
  end
end
puts 'PASS nmk_run_tests'
RUBY
