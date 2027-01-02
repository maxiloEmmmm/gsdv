#!/bin/sh
# The queue for the test machines (docs/nmk-workflow.md 「测试机排队」) through the real TUI, socket, ledger and
# the processes that run the tests, with the fake provider v2, four machines that do not exist and a
# lease service of the workspace's own that fails on demand (fixtures/nmk_queue_scene.rb).
# After every case: no two that may not share were on a machine, no machine is held, one mail for
# each job.
#
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them):
# run       handed in, run, mailed; the same again only tells the results; uncommitted work is refused; the
#           delivery waits for them and takes them over; the same tests of older code that still wait go.
# order     a whole machine is not overtaken by small tests that come later; two machines are taken together or not
#           at all; `queue --first`.
# any       `--machine any`: each test gets a free machine that has what it needs, the one with the fewest tags first, two
#           at once as well; a need no machine has, or a machine named without a reason, is refused at once; a new
#           tag counts at once; a borrowed one; one that waits for two machines lets its free one be used once, then it is
#           kept for it, also when gsdv is killed meanwhile.
# together  tests of one commit handed in one by one: deployed once when their turn comes on the same machine, each
#           mailed when it is over, nobody in between overtaken, free machines used side by side; gsdv and the process
#           that runs them killed meanwhile.
# split     of several that run together: one returned, the queue stopped after the first is over, the change cancelled.
# borrow    a borrowed machine: what is committed runs there at once, nothing else; longer once; given back; overdue
#           while nothing runs, it is taken back; `--keep` after a failure.
# faults    a release that fails holds no result up and is tried until it works; the lease service down; the process
#           that runs the tests killed: once more, then 没测成.
# restart   gsdv killed while it takes a machine, during a test, and while a test ends: one result, one mail.
# stop      a waiting and a running job returned, the change cancelled, `queue --stop` and `--go`; an outsider has the
#           machine.
# build     what the tests need is built before they get a machine, which stands free meanwhile: once for the tests of
#           one commit that wait, then for those handed in meanwhile; what does not build is mailed and takes no
#           machine; gsdv, then the process that builds killed; a job returned meanwhile; deliveries; a build for
#           some machines only; what a K borrows a machine for is built first too. What a test needs is said once.
# broken    code broken on purpose is handed in once: its tests run on it, then on the normal code on the same machine, in
#           one go, each mailed; gsdv killed in between; withdrawn, the normal code still goes onto the machine.
# turns     two M's take turns at one machine, whoever handed in more; `queue --first` goes before.
# chaos     jobs of four K's with gsdv killed at random and a lease service that fails one time in five.
#           CHAOS_SEED and CHAOS_ROUNDS (6) say how.
# Example: E2E_ONLY=restart sh tests/e2e/third_party/nmk_machine_queue.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')
require File.expand_path('tests/e2e/fixtures/nmk_queue_scene.rb')

E2eCases.declare({
  'run' => 'handed in, run, mailed, not run again, taken over by the delivery',
  'order' => 'whole machine not starved, two machines all or nothing, --first',
  'any' => 'any machine that has what the test needs; two that wait let their free one be used once',
  'together' => 'one deployment for tests of one commit, each told when it is over',
  'split' => 'return, stop and cancel of tests that run together',
  'borrow' => 'borrow, run there what is committed, extend once, return, overdue, --keep',
  'faults' => 'release fails, lease service down, runner killed',
  'restart' => 'gsdv killed while taking a machine, during a test, while it ends',
  'stop' => 'return, cancel, queue --stop and --go, an outsider',
  'build' => 'built before a machine is taken: together, failing, killed, returned, delivered',
  'broken' => 'broken on purpose, then the normal code on the same machine',
  'turns' => 'two M take turns at a machine, --first goes before',
  'chaos' => 'random kills and a lease service that fails one time in five'
})

if E2eCases.run?('run')
  QueueScene.run('qrun', ks: 2) do |s|
    File.write(s.flag('wait'), '')
    t1 = s.tests('k1', 'small', 'other')
    s.wait_for('both run') { s.uses('begin').size == 1 }
    s.check(s.held == {'lab1' => ["workspace/gsdv/#{t1}"]}, 'gsdv holds lab1 for it', s.held)
    row = s.verify('k2', 'run', 'alone', *s.on('lab1'))
    s.check(row['out'].match?(/^t2 排上了：等 lab1：t1 占着/), 'the reply says who has it', row)
    s.check(s.run('m1', ['queue'])['out'].match?(/在用机器 1：\n  t1 .*\n排队 1：\n  t2 /), 'gsdv nmk queue', s.run('m1', ['queue']))
    s.check(s.tests('k2', 'alone') == 't2', 'the same is not handed in twice')
    result = {argv: ['result', 'done', '--case', 'c001', '--run', 'small', '--machine', 'lab1'], as: 'k1'}
    refused = s.run('m1', result)
    s.check(refused['status'] == 1 && refused['err'].include?('t1（small、other）还没结束'), 'the delivery waits for its tests', refused)
    s.check(s.run('m1', {argv: ['inbox'], as: 'k1'})['out'].include?("测试机上的：\nt1 "), 'its inbox has the job')
    # Newer code, handed in again: nobody needs the older result any more.
    s.work('k2')
    row = s.verify('k2', 'run', 'alone', 'small', *s.on('lab1'))
    s.check(row['out'].include?('t2 是旧代码的同样测试，还没轮到，不排了'), 'the older one goes', row)
    s.wait_for('it is gone') { s.jobs.keys.sort == %w[t1 t3] }
    File.delete(s.flag('wait'))
    s.done('t1', 't3')
    s.check(s.mail('t2').empty?, 'nothing about the one that went')
    text = s.mail('t1')[0]['text']
    s.check(text.include?('在 lab1 上跑完了') && text.scan('通过').size == 2, 'every result in the mail', text)
    again = s.verify('k1', 'run', 'small', *s.on('lab1'))
    s.check(again['out'].include?('这份代码上都跑过了，没有再跑') && s.jobs.empty?, 'not again', again)
    File.write(File.join(s.tree('k1'), 'src', 'k1.txt'), "other\n")
    row = s.verify('k1', 'run', 'small', *s.on('lab1'))
    s.check(row['status'] == 1 && row['err'].include?('有没提交的改动：src/k1.txt'), 'uncommitted work is refused', row)
    s.git('checkout', '--', 'src/k1.txt', dir: s.tree('k1'))
    row = s.verify('k1', 'run', 'small', *s.on('lab9'))
    s.check(row['status'] == 1 && row['err'].include?('没有机器是「lab9」。登记的是 lab1（x86、ui）、lab2（x86）'), 'no such machine', row)
    s.wait_for('it is not in the queue') { s.jobs.empty? }
    reply = s.run('m1', result)
    s.check(reply['status'].zero? && reply['out'].include?('gsdv 不再跑'), 'the delivery takes them', reply)
    s.land(s.changes['k1'])
    # A delivery that names a test nobody ran goes into the same queue.
    s.json('m1', ['result', 'done', '--case', 'c002', '--run', 'whole', '--machine', 'x86'], as: 'k2')
    s.land(s.changes['k2'])
    s.check(s.uses('end').last[2] == 'whole', 'run once for the delivery', s.uses('end'))
    s.clean
  end
  puts 'ok run: queued, run, mailed once; same code not again; uncommitted refused; the delivery takes the results or queues'
end

if E2eCases.run?('order')
  QueueScene.run('qorder', ks: 4) do |s|
    s.tags('lab1' => %w[x86 ui odd], 'lab2' => %w[x86], 'lab3' => %w[x86 odd])
    File.write(s.flag('wait'), '')
    s.tests('k1', 'small')
    s.wait_for('t1 runs') { s.uses('begin').size == 1 }
    s.tests('k2', 'whole')
    s.tests('k3', 'small')
    s.check(s.state('t3') == 'waiting', 'a later small one does not overtake the whole machine', s.jobs['t3'])
    s.check(s.tests('k4', 'small', on: %w[lab1 lab2]) == 't4' && s.held.keys == ['lab1'], 'two machines: none is held while one is missing', s.held)
    s.tests('k4', 'other', on: 'odd')
    s.wait_for('lab3 is free and wanted by nobody before') { s.held['lab3'] == ['workspace/gsdv/t5'] }
    s.tests('k3', 'alone')
    # The same in the tab 机器.
    s.keys('F7')
    s.tab('main', 'Machines')
    s.find_text(/ t1  c1 k1：small/)
    s.find_text(/Queue \(4\)/)
    s.find_text(/ t2  c2 k2：whole/)
    s.find_text('等 lab1：t1 占着')
    s.find_text(/等 lab1：排在 t2 后面 *(│|$)/)
    s.check(s.run('c-main', ['queue', '--first', 't6'])['out'].match?(/排队 4：\n  t6 /), 'moved to the front')
    File.delete(s.flag('wait'))
    s.done(*(1..6).map { |at| "t#{at}" })
    order = s.uses('begin').select { |row| row[0].start_with?('lab1') }.map { |row| row[1][/t\d+/] }
    s.check(order == %w[t1 t6 t2 t3 t4] || order == %w[t1 t6 t2 t4 t3], 'in the order of the queue', order)
    pairs = s.uses('begin').select { |row| row[4] }.map { |row| row.values_at(0, 1, 4) }
    s.check(pairs == [['lab1', 'workspace/gsdv/t4', 'lab2']], 'the test is told which machine is which', pairs)
    # Any of several pairs will do: each machine and who has it once.
    s.borrow('k1', %w[lab2 lab3], minutes: 5)
    row = s.verify('k2', 'run', 'small', *s.on(%w[x86 x86]))
    s.check(row['out'].start_with?('t8 排上了：等 lab2、lab3：t7 占着。'), 'why it waits, once', row)
    s.check(s.verify('k1', 'return', 't7')['status'].zero?, 'given back')
    s.done('t8')
    s.clean
  end
  puts 'ok order: the whole machine is not starved, two machines together or not at all, each by its name, --first'
end

if E2eCases.run?('any')
  QueueScene.run('qany', ks: 4) do |s|
    s.commit(s.tree('k1'), 'tests/e2e/screen.sh', QueueScene.script('screen', 'svc-a', 'ui'))
    s.commit(s.tree('k1'), 'tests/e2e/gpu.sh', QueueScene.script('gpu', 'svc-a', 'x86, gpu'))
    row = s.verify('k1', 'run', 'small', '--minutes', '5', '--machine', 'lab1')
    s.check(row['status'] == 1 && row['err'].include?('写死了机器「lab1」') && row['err'].include?('就写 `any`') && row['err'].include?('--why'), 'a machine named without a reason', row)
    row = s.verify('k1', 'run', 'gpu', '--machine', 'any')
    s.check(row['status'] == 1 && row['err'].include?('没有机器是「gpu」') && row['err'].include?('lab2（x86）') && row['err'].include?('lab4（没有标）'), 'what is missing, and what there is', row)
    row = s.verify('k1', 'run', 'screen', *s.on(%w[any any]))
    s.check(row['status'] == 1 && row['err'].include?('凑不齐「2 台机器（ui；ui）」'), 'two are not there', row)
    s.wait_for('none is in the queue') { s.jobs.empty? }
    # The plain machine first, the one with the rare tag last.
    File.write(s.flag('wait'), '')
    s.verify('k2', 'run', 'whole', '--machine', 'any')
    s.verify('k3', 'run', 'whole', '--machine', 'any')
    s.wait_for('two run') { s.held.size == 2 }
    s.check(s.held.keys.sort == %w[lab2 lab4], 'the fewest tags first', s.held)
    s.verify('k1', 'run', 'screen', '--machine', 'any')
    s.wait_for('lab1 is taken') { s.held.key?('lab1') }
    row = s.verify('k4', 'run', 'whole', *s.on(%w[any any]))
    id = row['out'][/^(t\d+) /, 1]
    s.check(s.state(id) == 'waiting' && s.held.size == 3, 'two at once wait while one is free', [row, s.held])
    # That one goes to a later job once.
    s.commit(s.tree('k1'), 'src/x.txt', "x\n")
    s.verify('k1', 'run', 'whole', '--machine', 'any')
    s.wait_for('lab3 is used meanwhile') { s.held.key?('lab3') }
    s.wait_for('noted') { s.jobs[id]['let_by'] == ['lab3'] }
    File.delete(s.flag('wait'))
    s.done(*s.jobs.keys)
    pair = s.uses('begin').find { |one| one[4] }
    s.check(pair && pair[0] != pair[4] && pair[1].end_with?("/#{id}"), 'two machines for it', s.uses('begin'))
    # A tag given now counts now; what a K has borrowed is `any` too.
    s.tags('lab4' => %w[x86 gpu])
    row = s.verify('k1', 'run', 'gpu', '--machine', 'any')
    s.done(row['out'][/^(t\d+) /, 1])
    s.check(s.uses('end').last.values_at(0, 2) == %w[lab4 gpu], 'on the one that has it now', s.uses('end').last)
    lent = s.borrow('k2', 'gpu', minutes: 5)
    s.check(s.held == {'lab4' => ["workspace/gsdv/#{lent}"]}, 'borrowed by what it has', s.held)
    s.work('k2')
    row = s.verify('k2', 'run', 'small', '--on', lent)
    s.check(row['out'].include?('"result":"pass"') && s.uses('end').last[0] == 'lab4', 'runs there at once', row)
    s.verify('k2', 'return', lent)
    s.wait_for('given back') { s.held.empty? }
    # lab1 is taken by somebody else: who wants it together with lab2 lets lab2 go once, then no more.
    s.lease('acquire', 'lab1', 'ws/else')
    %w[k1 k2 k3 k4].each { |k| s.work(k) }
    pair = s.tests('k4', 'whole', on: %w[lab1 lab2])
    first = s.tests('k1', 'whole', on: 'lab2')
    s.done(first)
    second = s.tests('k2', 'whole', on: 'lab2')
    sleep 2
    s.check(s.state(second) == 'waiting' && s.held.keys == ['lab1'], 'kept for it now', s.held)
    s.kill
    s.start
    sleep 2
    s.check(s.state(second) == 'waiting' && s.held.keys == ['lab1'], 'also after a restart', s.held)
    s.lease('release', 'lab1', 'ws/else')
    s.done(pair, second)
    order = s.uses('begin').last(2).map { |one| one[1][/t\d+/] }
    s.check(order == [pair, second], 'its turn came first', order)
    s.clean
  end
  puts 'ok any: a free machine that has what is needed, plain ones first; refused at once with the reason; two that wait let one go once'
end

if E2eCases.run?('together')
  QueueScene.run('qtogether', ks: 3) do |s|
    %w[whole other].each { |test| File.write(s.flag("wait.#{test}"), '') }
    s.tests('k2', 'whole')
    s.wait_for('t1 runs') { s.uses('begin').size == 1 }
    [%w[k1 small], %w[k3 alone], %w[k1 other], %w[k1 whole], %w[k1 alone]].each { |k, test| s.tests(k, test) }
    s.keys('F7')
    s.tab('main', 'Machines')
    s.find_text(/ t4-t6  c1 k1：other、whole、alone/)
    File.delete(s.flag('wait.whole'))
    # t2 and t4 share lab1; t3 came before t5 and t6.
    s.wait_for('t2 is told while t4 goes on') { s.mail('t2').any? && s.uses('begin').size == 3 }
    text = s.mail('t2')[0]['text']
    s.check(text.include?('small：通过') && !text.include?('other') && text.include?('t4 还在 lab1 上接着跑'), 'its own result only', text)
    s.check(s.held == {'lab1' => ['workspace/gsdv/t2']} && s.uses('deploy').map(&:last) == %w[workspace/gsdv/t1 workspace/gsdv/t2], 'one lease, one deployment', [s.held, s.uses('deploy')])
    queue = s.run('m1', ['queue'])['out']
    s.check(queue.match?(/在用机器 1：\n  t4 c1 k1：other · lab1 · 1\/2 · other/), 'gsdv nmk queue', queue)
    s.find_text(/ t4  c1 k1：other/)
    again = s.verify('k1', 'run', 'small', *s.on('lab1'))
    s.check(again['out'].include?('没有再跑'), 'its result counts already', again)
    s.check(s.verify('k1', 'return', 't2')['status'] == 1, 'it is over for its K')
    # gsdv, then the process that runs them: what is over stays over, the rest runs once more.
    s.kill
    s.start
    sleep 1
    runner = -> { IO.popen(['pgrep', '-f', 'verify runner .*/queue/t2 '], &:read).split.map(&:to_i).first }
    s.check(s.mail('t2').size == 1 && s.uses('begin').size == 3, 'nothing twice', s.mail('t2'))
    Process.kill('KILL', runner.())
    s.wait_for('t4 runs again') { s.uses('begin').size == 4 }
    s.kill
    File.delete(s.flag('wait.other'))
    s.wait_for('it ends without gsdv') { runner.().nil? }
    s.start
    s.done(*(1..6).map { |at| "t#{at}" })
    s.check(s.uses('begin').map { |row| row[2] } == %w[whole small other other alone whole alone], 'in order, what is over not again', s.uses('begin'))
    s.check(s.uses('deploy').map { |row| row[1][/t\d+/] } == %w[t1 t2 t2 t3 t5], 'one deployment for t5 and t6', s.uses('deploy'))
    %w[small other whole alone].each do |test|
      again = s.verify('k1', 'run', test, *s.on('lab1'))
      s.check(again['out'].include?('没有再跑'), "#{test} counts for the delivery", again)
    end
    # Free machines are used side by side.
    s.back
    s.work('k1')
    File.write(s.flag('wait'), '')
    s.tags('lab1' => %w[near ui], 'lab2' => %w[near])
    s.tests('k1', 'whole', on: 'near')
    s.tests('k1', 'alone', on: 'near')
    s.wait_for('both machines are used') { s.held == {'lab2' => ['workspace/gsdv/t7'], 'lab1' => ['workspace/gsdv/t8']} }
    File.delete(s.flag('wait'))
    s.done('t7', 't8')
    s.clean
  end
  puts 'ok together: deployed once, each told when it is over, in order, through kills of gsdv and of the run'
end

if E2eCases.run?('split')
  QueueScene.run('qsplit', ks: 2) do |s|
    # Three of k1 that start together on lab1 behind t1.
    three = lambda do |first|
      File.write(s.flag('wait.whole'), '')
      s.tests('k2', 'whole')
      s.wait_for('lab1 is taken') { s.held.key?('lab1') }
      %w[small other alone].each { |test| s.tests('k1', test) }
      File.write(s.flag('wait'), '')
      File.delete(s.flag('wait.whole'))
      File.write(s.flag('wait.other'), '')
      s.check(s.state("t#{first + 3}") == 'waiting', 'they wait')
      # `whole` ends, `small` begins and waits.
      File.delete(s.flag('wait'))
      s.wait_for('the first is over, the second runs') { s.mail("t#{first + 1}").any? && s.state("t#{first + 3}") == 'held' }
    end
    three.(1)
    row = s.verify('k1', 'return', 't4')
    s.check(row['out'].include?('t4 不要了，不再来信；同一次运行里的 t3 接着跑'), 'one of them is returned', row)
    s.check(s.run('c-main', ['queue', '--stop'])['status'].zero?, 'stopped')
    s.wait_for('t3 waits again, t2 is gone') { s.held.empty? && s.jobs.keys == ['t3'] && s.state('t3') == 'waiting' }
    File.delete(s.flag('wait.other'))
    s.check(s.run('c-main', ['queue', '--go'])['status'].zero?, 'goes on')
    s.done('t1', 't2', 't3')
    s.check(s.mail('t4').empty? && s.uses('end').map { |row| row[2] } == %w[whole small other], 'what was over is not run again', s.uses('end'))
    # The last one wanted ends the run.
    %w[k1 k2].each { |k| s.work(k) }
    three.(5)
    %w[t7 t8].each { |id| s.check(s.verify('k1', 'return', id)['status'].zero?, "#{id} returned") }
    s.wait_for('the run ended') { s.held.empty? && s.jobs.empty? }
    # Returned while the first runs, which is told; then nobody is left and the run ends too.
    %w[k1 k2].each { |k| s.work(k) }
    File.write(s.flag('wait.whole'), '')
    s.tests('k2', 'whole')
    s.wait_for('lab1 is taken') { s.held.key?('lab1') }
    %w[small other].each { |test| s.tests('k1', test) }
    %w[small other].each { |test| File.write(s.flag("wait.#{test}"), '') }
    File.delete(s.flag('wait.whole'))
    s.wait_for('small runs') { s.uses('begin').any? { |row| row[1].end_with?('/t10') } }
    s.check(s.verify('k1', 'return', 't11')['status'].zero?, 'the second is returned')
    File.delete(s.flag('wait.small'))
    s.done('t10')
    s.wait_for('lab1 is free') { s.held.empty? && s.jobs.empty? }
    s.check(s.mail('t11').empty? && File.file?(s.flag('wait.other')), 'nobody waited for the second', s.mail('t11'))
    %w[k1 k2].each { |k| s.work(k) }
    three.(12)
    s.check(s.run('c-main', ['cancel', s.changes['k1'], '不做了'])['status'].zero?, 'the change is cancelled')
    s.wait_for('all are gone') { s.held.empty? && s.jobs.empty? }
    s.check(%w[t7 t8 t14 t15].all? { |id| s.mail(id).empty? }, 'no result of what nobody wants', s.ledger['mail'])
    s.clean
  end
  puts 'ok split: one returned, the rest goes on; stopped, only the rest runs again; cancelled, all end'
end

if E2eCases.run?('borrow')
  QueueScene.run('qborrow', ks: 2) do |s|
    row = s.verify('k1', 'borrow', '--machine', 'lab1', '--minutes', '30', '改一下配置')
    s.check(row['status'] == 1 && row['err'].include?('没有写 `--takes`'), 'it has to say what it takes', row)
    row = s.verify('k1', 'borrow', '--machine', 'lab1', '--takes', 'all', '--minutes', '30', '改一下配置')
    s.check(row['out'].include?('lab1 借给你了（t1），到 ') && row['out'].include?('--on t1') && s.held == {'lab1' => ['workspace/gsdv/t1']}, 'borrowed', row)
    File.write(File.join(s.tree('k1'), 'src', 'k1.txt'), "other\n")
    row = s.verify('k1', 'run', 'small', '--on', 't1')
    s.check(row['status'] == 1 && row['err'].include?('先提交') && s.uses('begin').empty?, 'uncommitted code is refused there too', row)
    s.work('k1')
    row = s.verify('k1', 'run', 'small', '--on', 't1')
    s.check(row['status'].zero? && row['out'].include?('"result":"pass"') && row['out'].include?('已记下'), 'what is committed runs there at once and counts', row)
    s.check(s.uses('end') == [['lab1', 'workspace/gsdv/t1', 'small', s.uses('end')[0][3]]], 'under the lease', s.uses('end'))
    s.tests('k2', 'alone')
    s.check(s.verify('k2', 'return', 't1')['err'].include?('t1 不在队列里，或不是你的'), 'not of another')
    s.check(s.verify('k1', 'extend', 't1', '--minutes', '10')['status'].zero?, 'longer')
    s.check(s.verify('k1', 'extend', 't1', '--minutes', '10')['err'].include?('已经延过一次'), 'once')
    s.check(s.state('t2') == 'waiting' && s.verify('k1', 'return', 't1')['status'].zero?, 'given back')
    s.done('t2')
    s.check(s.mail('t1').empty?, 'no mail for what the K did itself', s.mail('t1'))
    # Overdue: a minute, used until after its end, then taken back.
    s.borrow('k1', 'lab2', minutes: 1)
    File.write(s.flag('secs'), '75')
    s.run('m1', {argv: ['run', 'other', '--on', 't3'], as: 'k1', tool: 'verify', dir: s.tree('k1')}, 120)
    File.delete(s.flag('secs'))
    s.wait_for('taken back') { s.held.empty? }
    s.check(s.uses('end').any? { |one| one[0] == 'lab2' }, 'what ran there ended by itself', s.uses('end'))
    words = s.mail('t3').map { |one| one['text'] }
    s.check(words.last.to_s.include?('lab2') && words.size >= 2, 'told before and after', words)
    # Kept after a failure.
    File.write(s.flag('fail'), '')
    s.tests('k1', 'alone', on: 'lab4', more: ['--keep', '20'])
    s.wait_for('the failure is told') { s.mail('t4').any? }
    s.check(s.mail('t4')[0]['text'].include?('任务少了 3 个') && s.held == {'lab4' => ['workspace/gsdv/t4']}, 'and the machine is kept', [s.mail('t4'), s.held])
    File.delete(s.flag('fail'))
    row = s.verify('k1', 'run', 'alone', '--on', 't4', '--again')
    s.check(row['status'].zero?, 'it runs there again', row)
    s.work('k1')
    reply = s.run('m1', {argv: ['result', 'done', '--case', 'c001', '--run', 'small', '--machine', 'lab4'], as: 'k1'})
    s.check(reply['status'].zero?, 'the delivery gives it back by itself', reply)
    s.pending_round(s.changes['k1'])
    s.clean
  end
  puts 'ok borrow: committed code at once, nothing else, longer once, overdue taken back when idle, kept after a failure'
end

if E2eCases.run?('faults')
  QueueScene.run('qfaults', ks: 2) do |s|
    s.fault(release: true)
    s.tests('k1', 'alone')
    s.wait_for('the result does not wait for the release') { s.mail('t1').any? }
    s.check(s.held.keys == ['lab1'] && s.jobs.key?('t1'), 'not given back yet', s.held)
    s.tests('k2', 'alone')
    sleep 3
    s.check(s.state('t2') == 'waiting', 'and nobody else gets it')
    s.fault
    s.done('t1', 't2')
    s.fault(down: true)
    row = s.verify('k1', 'run', 'small', *s.on('lab1'))
    s.check(row['status'].zero? && row['out'].include?('the lease service does not answer'), 'handed in all the same, and why it waits', row)
    sleep 3
    s.fault(late: true)
    sleep 3
    s.fault
    s.done('t3')
    # The process that runs the tests is killed.
    File.write(s.flag('wait'), '')
    s.tests('k2', 'small')
    runner = ->(id) { IO.popen(['pgrep', '-f', "verify runner .*/queue/#{id} "], &:read).split.map(&:to_i) }
    first = s.wait_for('t4 runs') { s.uses('begin').size == 4 && runner.('t4').first }
    Process.kill('KILL', first)
    again = s.wait_for('it runs again') { s.uses('begin').size == 5 && runner.('t4').find { |pid| pid != first } }
    Process.kill('KILL', again)
    s.done('t4')
    s.check(s.mail('t4')[0]['text'].include?('没有测成') && s.uses('begin').size == 5, 'twice, then not tested', s.mail('t4'))
    s.clean
  end
  puts 'ok faults: a failing release holds no result up, the service down is waited for, a killed run is done once more'
end

if E2eCases.run?('restart')
  QueueScene.run('qrestart', ks: 2) do |s|
    # During a test: it goes on without gsdv, which follows it again.
    File.write(s.flag('wait'), '')
    s.tests('k1', 'small')
    s.tests('k2', 'alone')
    s.wait_for('t1 runs') { s.uses('begin').size == 1 }
    s.kill
    s.check(Process.kill(0, s.uses('begin')[0][3].to_i), 'the test goes on without gsdv')
    s.start
    sleep 1
    s.check(s.held == {'lab1' => ['workspace/gsdv/t1']} && s.uses('begin').size == 1, 'nothing runs twice', s.held)
    # It ends while gsdv is down.
    s.kill
    File.delete(s.flag('wait'))
    s.wait_for('t1 ended') { s.uses('end').size == 1 }
    sleep 1
    s.start
    s.done('t1', 't2')
    s.check(s.uses('begin').size == 2, 'each once', s.uses('begin'))
    s.clean
    # While a machine is being taken, a few times.
    s.back
    log = File.join(s.leases, 'log.jsonl')
    taken = -> { File.readlines(log).count { |row| row.include?('"acquire"') } }
    3.times do |at|
      s.work('k1')
      before = taken.()
      hand = Thread.new { s.tests('k1', 'small') rescue nil }
      s.wait_for('a machine is taken') { taken.() > before }
      s.kill
      hand.kill
      s.start
      s.wait_for("the queue is empty after kill #{at + 1}") { s.jobs.empty? }
      s.back if at < 2
    end
    s.clean
    ids = s.ledger['mail'].to_a.select { |one| one['kind'] == 'tests_done' }.map { |one| one['text'][/t\d+/] }
    s.check(ids == ids.uniq && ids.size == 5, 'one mail for each', ids)
  end
  puts 'ok restart: a test goes on without gsdv, its result is told once, no machine is lost in between'
end

if E2eCases.run?('stop')
  QueueScene.run('qstop', ks: 3) do |s|
    s.lease('acquire', 'lab1', 'ws/else')
    row = s.verify('k1', 'run', 'small', *s.on('lab1'))
    s.check(row['out'].include?('等 lab1：ws/else 占着'), 'an outsider has it', row)
    s.check(s.verify('k1', 'return', 't1')['out'].include?('t1 不排了'), 'returned while it waits')
    s.lease('release', 'lab1', 'ws/else')
    File.write(s.flag('wait'), '')
    s.tests('k1', 'small')
    pid = s.wait_for('t2 runs') { s.uses('begin').first }[3].to_i
    s.check(s.verify('k1', 'return', 't2')['status'].zero?, 'returned while it runs')
    s.wait_for('its test ends') { !(Process.kill(0, pid) rescue false) }
    s.wait_for('lab1 is free') { s.held.empty? }
    # Stop everything, go on later.
    s.tests('k2', 'small')
    s.tests('k3', 'alone')
    s.wait_for('t3 runs') { s.uses('begin').size == 2 }
    s.check(s.run('c-main', ['queue', '--stop'])['out'].include?('队列停着'), 'stopped')
    s.wait_for('nothing is held') { s.held.empty? && s.state('t3') == 'waiting' }
    row = s.verify('k1', 'run', 'other', *s.on('lab2'))
    s.check(row['status'].zero? && row['out'].include?('队列停着'), 'handed in meanwhile', row)
    sleep 2
    s.check(s.held.empty?, 'nothing is taken', s.held)
    s.check(s.run('c-main', ['queue', '--go'])['status'].zero?, 'goes on')
    s.wait_for('t3 runs again') { s.uses('begin').any? { |one| one[1].end_with?('/t3') } && s.held.key?('lab1') }
    s.check(s.run('c-main', ['cancel', s.changes['k3'], '不做了'])['status'].zero?, 'a waiting job goes with its change')
    s.wait_for('t4 is gone') { !s.jobs.key?('t4') }
    s.check(s.run('c-main', ['cancel', s.changes['k2'], '不做了'])['status'].zero?, 'a running one too')
    s.wait_for('t3 is gone') { !s.jobs.key?('t3') }
    File.delete(s.flag('wait'))
    s.done('t5')
    s.check(%w[t1 t2 t3 t4].all? { |id| s.mail(id).empty? }, 'no result of what nobody wants', s.ledger['mail'])
    s.clean
  end
  puts 'ok stop: returned, cancelled, stopped and gone on; an outsider is waited for'
end

if E2eCases.run?('build')
  QueueScene.run('qbuild', ks: 3, own: true) do |s|
    hold = -> { File.write(s.flag('wait.build'), '') }
    go = -> { File.delete(s.flag('wait.build')) }
    row = s.verify('k1', 'run', 'a', '--machine', 'x86')
    s.check(row['status'] == 1 && row['err'].include?('a：没有写 `--takes`') && row['err'].include?('`--minutes`'), 'what it has to say', row)
    hold.()
    say = %w[--takes svc-a --minutes 5]
    row = s.verify('k1', 'run', 'a', '--machine', 'x86', *say)
    s.check(row['out'].match?(/^t1 收下了：编译中.*编好就去排机器/), 'the reply says it is built first', row)
    s.wait_for('it is built') { s.uses('build').size == 1 }
    s.tests('k1', 'b', on: 'x86', more: say)
    s.tests('k1', 'c', on: 'lab1', more: say)
    queue = -> { s.run('m1', ['queue'])['out'] }
    s.wait_for('what it is at is shown') { queue.().match?(/先编译，不占机器 3：\n  t1 .*编译中：compile，没占机器/) }
    s.tests('k2', 'a', on: 'x86')
    s.wait_for('another change is built at the same time') { s.uses('build').size == 2 }
    sleep 2
    s.check(s.held.empty?, 'no machine is taken meanwhile', s.held)
    s.keys('F7')
    s.tab('main', 'Machines')
    s.find_text('编译中：compile，没占机器')
    go.()
    s.done('t1', 't2', 't3', 't4')
    all = 'lab1,lab2,lab3'
    s.check(s.uses('build') == [['a', all], ['a', all], ['b', all], ['c', 'lab1']], 'for each machine they may get, those that want others after it', s.uses('build'))
    s.check(s.uses('unbuilt').empty? && s.uses('begin').map(&:last) == ['svc-a:exclusive'] * 4, 'the runs took what was built and know what they have', s.uses('begin'))
    s.check(s.uses('list').empty?, 'nobody lists the tests')
    s.clean
    # It does not compile; the same code is built again when it is handed in again.
    File.write(s.flag('fail.build'), '')
    hold.()
    s.work('k1')
    s.tests('k1', 'a', on: 'x86')
    go.()
    s.done('t5')
    text = s.mail('t5')[0]['text']
    s.check(text.include?('没有编译过，没有占机器') && text.include?('no such symbol'), 'why', text)
    s.check(File.read(text[/日志：(\S+)/, 1]).include?('no such symbol'), 'its log', text)
    s.check(s.uses('begin').size == 4, 'no machine was taken for it')
    File.delete(s.flag('fail.build'))
    s.tests('k1', 'a', on: 'x86')
    s.done('t6')
    # gsdv is killed meanwhile: the same build goes on.
    hold.()
    s.work('k1')
    s.tests('k1', 'a', 'b', on: 'x86')
    s.wait_for('t7 is built') { s.uses('build').size == 7 }
    s.kill
    s.start
    s.back
    sleep 2
    go.()
    s.done('t7')
    s.check(s.uses('build').size == 7 && s.uses('unbuilt').empty?, 'built once', s.uses('build'))
    # The process that builds is killed: once more. Then nobody wants it: it ends.
    hold.()
    s.work('k1')
    s.tests('k1', 'c', on: 'x86')
    s.wait_for('t8 is built') { s.uses('build').size == 8 }
    pids = IO.popen(['pgrep', '-f', "verify runner #{s.nmk_dir}/builds/"], &:read).split.map(&:to_i)
    s.check(pids.size == 1, 'the process that builds', pids)
    Process.kill('KILL', pids[0])
    s.wait_for('once more') { s.uses('build').size == 9 }
    s.check(s.verify('k1', 'return', 't8')['status'].zero?, 'returned')
    s.clean
    go.()
    s.check(s.mail('t8').empty?, 'no mail for it', s.mail('t8'))
    # Deliveries nobody ran before.
    s.json('m1', ['result', 'done', '--case', 'c002', '--run', 'b', '--machine', 'any'], as: 'k2')
    s.land(s.changes['k2'])
    s.check(s.uses('build').size == 10 && s.uses('unbuilt').empty?, 'built before for a delivery too', s.uses('build'))
    File.write(s.flag('fail.build'), '')
    s.json('m1', ['result', 'done', '--case', 'c003', '--run', 'b', '--machine', 'any'], as: 'k3')
    s.wait_for('the K hears why') { s.ledger['mail'].to_a.any? { |one| one['change'] == s.changes['k3'] && one['text'].include?('no such symbol') } }
    File.delete(s.flag('fail.build'))
    s.wait_for('nothing is queued') { s.jobs.empty? }
    # The workspace builds for one of them only: the test goes there, though others are free.
    File.write(s.flag('for.build'), '["lab3"]')
    s.work('k1')
    s.done(s.tests('k1', 'a', on: 'x86'))
    s.check(s.uses('begin').last[0] == 'lab3', 'where what was built runs', s.uses('begin'))
    File.delete(s.flag('for.build'))
    # What a K wants to run on a machine it borrows is built before; there nothing else runs.
    s.work('k1')
    hold.()
    lent = s.borrow('k1', 'lab1', minutes: 5, tests: %w[a])
    sleep 2
    s.check(s.held.empty? && s.state(lent) == 'waiting', 'built before it is lent', s.held)
    go.()
    s.wait_for('lent') { s.held == {'lab1' => ["workspace/gsdv/#{lent}"]} }
    row = s.verify('k1', 'run', 'a', '--on', lent)
    s.check(row['status'].zero? && s.uses('unbuilt').empty?, 'what was built runs there', row)
    row = s.verify('k1', 'run', 'b', '--on', lent)
    s.check(row['status'] == 1 && row['err'].include?('占着机器不编译') && row['err'].include?("return #{lent}"), 'nothing else', row)
    s.verify('k1', 'return', lent)
    s.clean
  end
  puts 'ok build: built without a machine, together, on through kills, ended when returned; what does not build takes none'
end

if E2eCases.run?('broken')
  QueueScene.run('qbroken', ks: 2, own: true) do |s|
    say = %w[--takes svc-a --minutes 5]
    good = s.git('rev-parse', 'HEAD', dir: s.tree('k1')).strip
    row = s.verify('k1', 'run', 'a', '--machine', 'x86', *say, '--broken', '--keep', '5')
    s.check(row['status'] == 2 && row['err'].include?('只写一个'), 'the machine is not kept with broken code', row)
    s.git('commit', '-q', '--allow-empty', '-m', 'nothing', dir: s.tree('k1'))
    row = s.verify('k1', 'run', 'a', '--machine', 'x86', *say, '--broken')
    s.check(row['status'] == 1 && row['err'].include?('没有改坏什么'), 'a commit that breaks nothing', row)
    s.git('reset', '-q', '--hard', good, dir: s.tree('k1'))
    # Two machines do; k2 waits for the one it is on, and gets it after the normal code ran there.
    File.write(s.flag('wait'), '')
    first = s.broken('k1', 'a', 'b', path: 'src/broken.txt', on: 'lab1', more: say)
    s.wait_for('the broken code runs') { s.uses('ran').size == 1 }
    s.check(s.uses('build').size == 2, 'both were built before the machine was taken', s.uses('build'))
    other = s.tests('k2', 'a', on: 'lab1', more: say)
    s.work('k1')
    normal = s.tests('k1', 'a', 'b', on: 'lab1')
    s.check(s.state(first) == 'held' && s.state(other) == 'waiting', 'newer code drops neither', s.jobs)
    # gsdv ends in between: nothing is told twice, the normal code follows.
    s.kill
    File.delete(s.flag('wait'))
    s.start
    s.back
    s.done(first, mails: 2)
    s.done(other, normal)
    bad, fine = s.mail(first).map { |one| one['text'] }
    s.check(bad.include?('改坏的提交') && bad.scan('没有通过').size == 2 && bad.scan('（看出来了）').size == 2, 'the tests noticed', bad)
    s.check(fine.include?("提交 #{good[0, 7]}") && fine.scan('：通过').size == 2, 'the normal code after it', fine)
    ran = s.uses('ran')
    s.check(ran[0][0] != good && ran[2..3].map(&:first) == [good, good] && s.uses('begin')[0..3].all? { |one| one[1].end_with?("/#{first}") }, 'nobody in between', [ran, s.uses('begin')])
    s.check(s.uses('unbuilt').empty?, 'each ran what was built of it')
    again = s.git('rev-parse', 'HEAD', dir: s.tree('k1')).strip
    s.git('reset', '-q', '--hard', good, dir: s.tree('k1'))
    row = s.verify('k1', 'run', 'a', 'b', *s.on('lab1'))
    s.check(row['out'].include?('没有再跑'), 'the result of the normal code counts for it', row)
    s.git('reset', '-q', '--hard', again, dir: s.tree('k1'))
    # Withdrawn while the broken code runs: the normal one goes onto the machine all the same, without a word.
    File.write(s.flag('wait'), '')
    gone = s.broken('k1', 'a', path: 'src/broken.txt', on: 'lab2')
    s.wait_for('it runs') { s.uses('ran').last[1] == 'lab2' }
    s.check(s.verify('k1', 'return', gone)['status'].zero?, 'returned')
    s.wait_for('the normal code is on it') { s.uses('ran').last == [again, 'lab2'] }
    s.check(s.held.keys == ['lab2'], 'the machine is still taken', s.held)
    File.delete(s.flag('wait'))
    s.clean
    s.check(s.mail(gone).empty?, 'nobody hears of it', s.mail(gone))
  end
  puts 'ok broken: both versions built, run on one machine in one go and told; the normal one is what stays there'
end

if E2eCases.run?('turns')
  QueueScene.run('qturns', ks: 4, ms: %w[m1 m2]) do |s|
    File.write(s.flag('wait'), '')
    # k1 and k3 are of m1, k2 and k4 of m2.
    s.tests('k1', 'whole')
    s.wait_for('t1 runs') { s.uses('begin').size == 1 }
    [%w[k1 small], %w[k3 whole], %w[k3 small], %w[k2 whole], %w[k4 whole]].each { |k, test| s.tests(k, test) }
    out = s.run('m1', ['queue'])['out']
    s.check(out[/排队 .*/m].scan(/^  (t\d+) /).flatten == %w[t5 t2 t6 t3 t4], 'the M without a machine first, then in turns', out)
    s.check(s.run('c-main', ['queue', '--first', 't4'])['out'].match?(/排队 5：\n  t4 /), 'moved to the front')
    File.delete(s.flag('wait'))
    s.done(*(1..6).map { |at| "t#{at}" })
    order = s.uses('begin').map { |row| row[1][/t\d+/] }
    s.check(order == %w[t1 t4 t5 t2 t6 t3], 'in turns', order)
    s.clean
  end
  puts 'ok turns: two M take turns at a machine, --first goes before'
end

if E2eCases.run?('chaos')
  seed = Integer(ENV.fetch('CHAOS_SEED') { Random.new_seed % 100_000 })
  rounds = Integer(ENV.fetch('CHAOS_ROUNDS', '6'))
  random = Random.new(seed)
  puts "chaos: seed #{seed}, #{rounds} rounds"
  QueueScene.run('qchaos', ks: 4) do |s|
    s.fault(odds: 0.2)
    File.write(s.flag('secs'), '1')
    places = [%w[any], %w[any], %w[any any], %w[lab1], %w[x86], %w[lab2 lab3], %w[disk any], %w[x86 x86], %w[lab4]]
    handed = []
    broken = []
    rounds.times do |round|
      4.times do |at|
        k = "k#{at + 1}"
        s.work(k)
        QueueScene::TESTS.keys.sample(random.rand(1..3), random: random).each do |test|
          handed << s.tests(k, test, on: places.sample(random: random))
        end
        broken << s.broken(k, 'small', path: 'src/broken.txt', text: "#{round}\n", on: 'any') if random.rand < 0.3
      end
      sleep random.rand(0.0..3.0)
      # One is being handed in as gsdv goes: it is in the queue or it is not, its K sees which.
      s.work('k1')
      late = Thread.new { s.tests('k1', 'small', on: 'any') rescue nil }
      sleep random.rand(0.0..1.2)
      s.kill
      late.kill
      sleep random.rand(0.0..2.0)
      s.start
      # Killed again right after it began, now and then.
      if random.rand < 0.4
        sleep random.rand(0.0..1.5)
        s.kill
        s.start
      end
      s.back
    end
    s.wait_for('the queue is empty', 240) { s.jobs.empty? }
    s.fault
    s.clean
    ids = s.ledger['mail'].to_a.select { |one| one['kind'] == 'tests_done' }.map { |one| one['text'][/t\d+/] }
    of = ->(state) { s.journal.select { |row| row['ev'] == 'queue' && row['state'] == state }.map { |row| row['job'] }.uniq }
    queued = of.('queued')
    twice = ids.select { |id| broken.include?(id) }
    s.check(twice.tally == broken.to_h { |id| [id, 2] }, 'two for each that is broken on purpose', [broken, twice])
    ids -= broken
    # (One that was not on disk yet when gsdv was killed is gone; its K had no reply.)
    s.check(ids == ids.uniq && (handed - ids - of.('withdrawn')).empty? && (ids - queued).empty?, 'a mail for each job handed in, one, but for those newer code replaced', [ids, queued, handed])
    bad = s.ledger['mail'].to_a.select { |one| one['kind'] == 'tests_done' && !one['text'].include?('：通过') }
    s.check(bad.empty?, 'all passed', bad)
    puts "chaos: #{ids.size} jobs, #{broken.size} broken, #{s.uses('begin').size} runs, #{File.readlines(File.join(s.leases, 'log.jsonl')).count { |row| row.include?('"ok":false') }} failed lease requests"
  end
  puts 'ok chaos: every job has exactly one result, no machine was shared by mistake or left held'
end
puts 'PASS nmk_machine_queue'
RUBY
