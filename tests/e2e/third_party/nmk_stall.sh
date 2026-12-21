#!/bin/sh
# ★ Open changes nobody moves (docs/nmk-v2.md §11 「停摆可见」, docs/nmk-v2-pitfalls.md D/E/F,
# scenarios 2, 12, 13, 18, 19) through the real TUI, socket and ledger with the fake provider
# v2; run it repeatedly. One M m1 with 10 ready steps:
#   1. (13) 10 changes opened, none declared, m1 running idle with nothing unread: the main
#      dialogue's and m1's own `status` mark 有在途变更没人做 with all 10;
#   2. (2) m1 busy (waiting for its sub-agents) when new work arrives: no nudge while busy, a K
#      command's reply ends with 「未读 1 条」, one nudge right after m1 goes idle;
#   3. (12) a provider storm (empty turns): m1 marked 疑似空转 and kept running, at most one
#      nudge in flight; it reads its inbox afterwards and its K deliver and land;
#   4. (18) m1's process killed twice while gsdv runs, with declared K on open changes: gsdv
#      does not restart it (no restart loop) but the stall is visible: m1's row says 停摆 for
#      every open change; `m start m1` brings it back with a Resume mail naming each K with work;
#   5. (19) the main dialogue force-stops m1 with open changes (ConfirmStopM, --yes): its row
#      says 停摆 and nothing is lost; `m start m1` re-claims them (Resume names the K); (37) the
#      exclusive lease its k3 held stays listed, others are told the holder, the main dialogue
#      takes it over and releases it; (20) after the gsdv restart in between, k2 finds its
#      refused last command and the reason with `log`.
# Example: sh tests/e2e/third_party/nmk_stall.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_scene.rb')

steps = (1..10).to_h { |i| [format('sa%04d', i), "Step #{i}"] }
scene = NmkScene.new('stall', ms: %w[m1], steps: steps)
check = scene.method(:check)
rows = ->(id, suffix) { File.file?(scene.peer(id, suffix)) ? File.readlines(scene.peer(id, suffix)).map { |l| JSON.parse(l) } : [] }
pids = -> { File.file?(scene.peer('m1', '.pids')) ? File.readlines(scene.peer('m1', '.pids')).map(&:to_i) : [] }
alive = ->(pid) { (s = IO.popen(['ps', '-o', 'stat=', '-p', pid.to_s], &:read).strip) && !s.empty? && !s.start_with?('Z') }
busy = lambda do
  edge = scene.journal.reverse.find { |r| %w[busy idle].include?(r['ev']) && r['agent'] == 'm1' }
  edge && edge['ev'] == 'busy'
end
nudges = -> { rows.('m1', '.nudges').size }
# m1's `status --json` row read by `who` once `ok` holds (a few tries: reads are limited).
row_of = lambda do |who, ok|
  row = nil
  6.times do
    reply = scene.run(who, ['--json', 'status'])
    row = JSON.parse(reply['out'])['ns'].first['m'].find { |m| m['id'] == 'm1' } if reply['status'].zero?
    return row if row && ok.(row)
    sleep 2
  end
  check.(false, "m1 row for #{who}", row)
end
text_of = ->(who) { scene.run(who, ['status'])['out'] }
resumes = -> { scene.ledger['mail'].to_a.select { |m| m['kind'] == 'resume' && m['m'] == 'm1' } }
begin
  machines = File.join(scene.workspace, '.gsdv', 'machines.json')
  FileUtils.mkdir_p(File.dirname(machines))
  File.write(machines, JSON.generate(lab1: {address: '10.0.0.5'}))
  File.open(File.join(scene.workspace, '.git', 'info', 'exclude'), 'a') { |file| file.puts '/.gsdv/' }
  scene.start
  scene.open('m1')
  scene.open('c-main')
  scene.wait_for('m1 first prompt') { rows.('m1', '.inputs').any? { |r| r['via'] == 'argv' } }
  scene.json('m1', ['inbox'])
  c = steps.keys.map { |step| scene.json('m1', ['start', scene.node(step)])['change'] }

  # 1. Ten unclaimed changes, m1 idle with nothing unread.
  scene.wait_for('m1 idle') { !busy.() }
  m = row_of.('c-main', ->(r) { r['idle_unclaimed'] && r['flights'].count { |f| f['unclaimed'] } == 10 })
  check.(!m['stall'], 'running m1 is no stall', m)
  mine = text_of.('m1')
  check.(mine.scan('⚠无人认领').size >= 5, "m1's own status marks its unclaimed changes (it is busy while it asks)", mine)
  puts 'ok 13: 10 unclaimed changes on an idle M are marked for the main dialogue and the M'

  # 2. Busy M: no nudge, the K's reply carries the unread line, one nudge at idle.
  scene.json('m1', ['declare', 'k1', c[0]])
  before = nudges.()
  File.delete(scene.peer('m1', '.busy-done')) if File.exist?(scene.peer('m1', '.busy-done'))
  publish_trigger(scene.peer('m1', '.busy'), '6')
  scene.wait_for('m1 busy') { busy.() }
  row = scene.run('c-main', ['amend', c[0], '--invalidates', 'c001', '格式改了'])
  check.(row['status'].zero?, 'new work for m1 while it is busy', row)
  sleep 1
  check.(nudges.() == before, 'no nudge while m1 is busy', rows.('m1', '.nudges'))
  started = Process.clock_gettime(Process::CLOCK_MONOTONIC)
  scene.wait_for('m1 turn over', 30) { File.exist?(scene.peer('m1', '.busy-done')) }
  scene.wait_for('one nudge at idle', 15) { nudges.() == before + 1 }
  waited = Process.clock_gettime(Process::CLOCK_MONOTONIC) - started
  sleep 2
  check.(nudges.() == before + 1, 'exactly one nudge', rows.('m1', '.nudges'))
  reply = scene.run('m1', {argv: ['whoami'], as: 'k1'})
  check.(reply['out'].include?('未读'), "a K's reply carries the unread line", reply)
  scene.json('m1', ['inbox'])
  puts "ok 2: busy M gets no nudge; one nudge #{waited.round(1)} s after its turn ended"

  # 3. Storm: empty turns -> 疑似空转, process kept, no nudge pile-up; then work goes on.
  pid = pids.().last
  before = nudges.()
  scene.run('c-main', ['amend', c[0], '--invalidates', 'c001', '又改了'])
  publish_trigger(scene.peer('m1', '.storm'), '5')
  scene.wait_for('m1 marked 疑似空转', 40) { scene.journal.any? { |r| r['ev'] == 'spin' && r['agent'] == 'm1' && r['turns'] } }
  scene.wait_for('storm over', 40) { !busy.() }
  sleep 2
  check.(alive.(pid) && pids.().size == 1, 'm1 kept running', pids.())
  check.(nudges.() <= before + 1, 'at most one nudge in flight through the storm', rows.('m1', '.nudges'))
  scene.json('m1', ['inbox'])
  tree = File.join(scene.nmk_dir, 'worktrees', c[0])
  scene.commit(tree, 'src/one.txt', "one\n")
  scene.json('m1', ['result', 'done', '--case', 'c001', '--cmd', 'test -f src/one.txt', '--change', c[0]], as: 'k1')
  scene.wait_for("#{c[0]} landed", 120) { scene.ledger.dig('changes', c[0], 'landed_at') }
  puts 'ok 12: storm -> 疑似空转, process kept, <=1 nudge; afterwards the K delivered and it landed'

  # 4. m1 killed twice while gsdv runs: no restart loop, the stall is visible, m start resumes.
  (1..5).each { |i| scene.json('m1', ['declare', "k#{i + 1}", c[i]]) }
  2.times do |round|
    pid = pids.().last
    Process.kill('KILL', pid)
    scene.wait_for('m1 gone') { !alive.(pid) }
    sleep 3
    check.(pids.().last == pid, 'gsdv does not restart a crashed M by itself', pids.())
    m = row_of.('c-main', ->(r) { !r['live']['running'] })
    check.(m['stall'], "round #{round + 1}: a crashed M with open changes is 停摆", m)
    check.(text_of.('c-main').include?('⚠ 停摆'), 'status text says 停摆')
    count = resumes.().size
    row = scene.run('c-main', ['m', 'start', 'm1'])
    check.(row['status'].zero?, 'm start m1', row)
    scene.wait_for('m1 back') { pids.().size > pids.().index(pid) + 1 && alive.(pids.().last) }
    text = scene.wait_for('Resume mail') { resumes.().size > count && resumes.().last['text'] }
    check.((1..5).all? { |i| text.include?("k#{i + 1} → #{c[i]}") } && !text.include?("k1 → #{c[0]}"), 'Resume names k2..k6', text)
    scene.json('m1', ['inbox'])
    puts "ok 18 (round #{round + 1}): crashed M not restarted by gsdv, 停摆 visible, m start resumes k2..k6"
  end

  # 5. Forced destroy with open changes, then back. Before it: k3 holds lab1 exclusively
  # (scenario 37) and k2's last command is refused (scenario 20).
  lease = lambda do |who, *args|
    env = JSON.parse(File.read(scene.peer(who, '.json'))).slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID')
    out, err, status = Open3.capture3(env, scene.binary, 'lease', *args)
    [status.success?, out + err]
  end
  ok, out = lease.('m1', '--as', 'k3', 'acquire', 'lab1')
  check.(ok, 'k3 holds lab1', out)
  row = scene.run('m1', {argv: ['result', 'done', '--case', 'c999', '--cmd', 'true', '--change', c[1]], as: 'k2'})
  check.(row['status'] == 1, "k2's refused last command", row)
  row = scene.run('c-main', ['m', 'stop', 'm1'])
  question = row['out'][/d\d+/]
  check.(row['status'].zero? && question, 'm stop asks first', row)
  scene.wait_for('question saved') { scene.ledger.dig('questions', question) }
  scene.stop
  ledger = scene.ledger
  ledger['ns'] = {'main' => {'label' => 'Main'}} unless ledger['ns'].is_a?(Hash)
  ledger['ns']['main']['focus'] = question
  File.write(scene.ledger_path, JSON.pretty_generate(ledger))
  scene.start
  scene.open('c-main')
  row = scene.run('c-main', ['answer', question, '--yes'])
  check.(row['status'].zero?, 'force stop confirmed', row)
  scene.wait_for('m1 stopped') { scene.ledger.dig('agents', 'm1', 'stopped_by_main') && !alive.(pids.().last) }
  m = row_of.('c-main', ->(r) { !r['live']['running'] })
  check.(m['stall'] && m['flights'].size == 9, 'stopped M: 停摆 with its 9 open changes kept', m)
  # 37: the stopped M's K lease stays visible and its holder name lets the main dialogue free it.
  ok, out = lease.('c-main', 'list')
  check.(ok && out.include?('"workspace/m1/k3"'), 'the lease of the stopped K is listed', out)
  ok, out = lease.('c-main', 'acquire', 'lab1')
  check.(!ok && out.include?('workspace/m1/k3'), 'another holder is told who holds it', out)
  ok, out = lease.('c-main', 'take', 'lab1', '--from', 'workspace/m1/k3')
  check.(ok, 'the main dialogue takes it over', out)
  ok, out = lease.('c-main', 'release', 'lab1')
  check.(ok && !lease.('c-main', 'list')[1].include?('workspace/m1/k3'), 'released', out)
  puts 'ok 37: a stopped M\'s K lease is listed, named to others and can be taken over and released'
  count = resumes.().size
  scene.run('c-main', ['m', 'start', 'm1'])
  text = scene.wait_for('Resume mail after the forced stop') { resumes.().size > count && resumes.().last['text'] }
  check.((1..5).all? { |i| text.include?("k#{i + 1} → #{c[i]}") }, 'changes re-claimed by their K', text)
  puts 'ok 19: forced stop -> 停摆 with nothing lost; m start re-claims through the Resume mail'
  # 20: after the gsdv restart in between, the K's refused last command and why are in `log`.
  scene.wait_for('m1 back') { alive.(pids.().last) }
  row = scene.run('m1', {argv: ['log', '--agent', 'm1:k2', '-n', '5'], as: 'k2'})
  check.(row['status'].zero? && row['out'].include?('result') && row['out'].include?('c999'), "k2 reads its refused command in log", row)
  puts 'ok 20: after a restart the K finds its refused last command and the reason with `log`'
  puts 'PASS nmk_stall'
rescue
  puts(scene.screen) rescue nil
  raise
ensure
  scene.cleanup
end
RUBY
