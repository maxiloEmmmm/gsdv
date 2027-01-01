#!/bin/sh
# ★ How many K work under one M (docs/nmk-v2-pitfalls.md F, scenarios 11 and 16) through the
# real TUI, socket, worktrees, gates and land queue with the fake provider v2; run it repeatedly.
# One M with 25 independent ready steps:
#   1. 25 `start` in one turn open 25 changes; `status --json` shows all 25 unclaimed and the
#      idle M marked 有在途变更没人做;
#   2. 20 `declare` in one turn give 20 K a worktree each (20 distinct trees on 20 branches);
#      `status` lists the 5 changes without K;
#   3. the 20 K read 3 times each at once (60 reads): none refused for a sibling's count;
#   4. the 20 K deliver at once (`--run`): all taken, the M accepts each once its tests passed; as each lands its K takes one of the
#      5 left (空位即补) until all 25 landed, within GSDV_E2E_CAPACITY_SECS (default 300); the M is asked about other code main got for one change at a time, at most once each;
#   5. afterwards nothing is open, no 停摆 / 有在途变更没人做, and M got at most one nudge in
#      flight at a time (never more nudges than inbox reads + 1).
# Prints the timings (declare, deliver, all landed). Example: sh tests/e2e/third_party/nmk_capacity.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_scene.rb')

COUNT = 25
KS = 20
LIMIT = Integer(ENV.fetch('GSDV_E2E_CAPACITY_SECS', '300'))
steps = (1..COUNT).to_h { |i| [format('sa%04d', i), "Step #{i}"] }
scene = NmkScene.new('capacity', ms: %w[m1], steps: steps)
check = scene.method(:check)
clock = -> { Process.clock_gettime(Process::CLOCK_MONOTONIC) }
# m1's row of `status --json` as the main dialogue reads it, once `ok` holds for it (a few tries
# 2 s apart: reads are limited to 20 a minute, so no tight polling). Example: m1.(->(m) { m['stall'] }).
m1 = lambda do |ok|
  row = nil
  6.times do
    row = JSON.parse(scene.run('c-main', ['--json', 'status'])['out'])['ns'].first['m'].find { |m| m['id'] == 'm1' }
    return row if ok.(row)
    sleep 2
  end
  check.(false, 'm1 status row', row)
end
batch = lambda do |entries, seconds = 120|
  rows = scene.run('m1', entries, seconds)
  rows = [rows] unless rows.is_a?(Array)
  bad = rows.reject { |row| row['status'].zero? }
  check.(bad.empty?, "batch of #{entries.size}", bad.first(3))
  rows.map { |row| JSON.parse(row['out']) }
end
begin
  scene.start
  scene.open('m1')
  scene.open('c-main')
  t0 = clock.()

  # 1. 25 changes in one turn.
  opened = batch.(steps.keys.map { |step| {argv: ['--json', 'start', scene.node(step)]} })
  change_of = steps.keys.zip(opened.map { |reply| reply['change'] }).to_h
  check.(change_of.values.uniq.size == COUNT, '25 distinct changes', change_of)
  row = m1.(->(m) { m['flights'].count { |f| f['unclaimed'] } == COUNT && m['idle_unclaimed'] })
  check.(!row['stall'], 'running m1 is not a stall', row)
  puts 'ok 25 changes opened in one turn; status: 25 unclaimed, 有在途变更没人做'

  # 2. 20 K declared in one turn, each with its own worktree.
  k_of = {}
  pending = change_of.dup
  first = pending.first(KS)
  t1 = clock.()
  declared = batch.(first.each_with_index.map { |(_, c), i| {argv: ['--json', 'declare', "k#{i + 1}", c]} })
  t_declare = clock.() - t1
  trees = declared.map { |reply| reply['worktrees'].first['path'] }
  check.(trees.uniq.size == KS && trees.all? { |path| File.directory?(path) }, '20 distinct worktrees', trees)
  first.each_with_index { |(step, c), i| k_of[c] = ["k#{i + 1}", step]; pending.delete(step) }
  m = m1.(->(m) { m['flights'].count { |f| f['unclaimed'] } == COUNT - KS })
  check.(m['ks'].size == KS, '20 K in status', m['ks'])
  puts "ok 20 K declared in one turn (#{t_declare.round(1)} s), 20 worktrees; status lists the 5 without K"

  # 3. 60 reads at once: 3 per K.
  reads = k_of.flat_map { |c, (k, _)| Array.new(3) { {argv: ['change', c], as: k} } }
  rows = scene.run('m1', reads, 120)
  refused = rows.reject { |row| row['status'].zero? }
  check.(refused.empty?, '60 sibling reads, none refused', refused.first(3))
  puts 'ok 20 K x 3 reads at once: none refused'

  # 4. Deliver all 20 at once; refill from the 5 left as changes land.
  deliver = lambda do |c|
    k, step = k_of.fetch(c)
    tree = File.join(scene.nmk_dir, 'worktrees', c)
    scene.commit(tree, "src/#{c}.txt", "#{c}\n")
    {argv: ['--json', 'result', 'done', '--case', scene.case_of(step), '--run', "test -f src/#{c}.txt", '--change', c], as: k}
  end
  t2 = clock.()
  batch.(k_of.keys.map { |c| deliver.(c) }, 180)
  t_deliver = clock.() - t2
  refilled = []
  accepted = []
  went_on = 0
  loop do
    changes = scene.ledger['changes']
    landed = changes.select { |_, ch| ch['landed_at'] }.keys
    break if landed.size == COUNT
    check.(clock.() - t2 < LIMIT, "all landed within #{LIMIT} s", [landed.size, refilled])
    free = landed.map { |c| k_of[c]&.first }.compact - k_of.reject { |c, _| landed.include?(c) }.values.map(&:first)
    free.uniq.each do |k|
      break if pending.empty?
      step, c = pending.first
      pending.delete(step)
      batch.([{argv: ['--json', 'declare', k, c]}])
      k_of[c] = [k, step]
      refilled << [k, c]
      batch.([deliver.(c)])
    end
    # The M accepts in one turn whatever passed its tests.
    due = changes.filter_map do |c, ch|
      last = ch['reviews'].to_a.last.to_h
      [c, last['round']] if last['status'] == 'pending' && ch['verify'].nil? && !accepted.include?(c)
    end
    accepted.concat(due.map(&:first))
    batch.(due.map { |c, round| {argv: ['--json', 'accept', c, round.to_s]} }) if due.any?
    # Each landing is other code for the accepted ones behind it: the M lets them go on, one by one.
    asked = accepted.select { |c| scene.asked?(c) }
    check.(asked.size <= 1, 'the M is asked about one change at a time', asked)
    went_on += [scene.run('m1', asked.map { |c| {argv: ['continue', c]} })].flatten.count { |row| row['status'].zero? } if asked.any?
    sleep 0.5
  end
  t_all = clock.() - t2
  check.(refilled.size == COUNT - KS, '5 refills', refilled)
  check.(went_on <= COUNT, 'the M is asked at most once per change', went_on)
  puts "ok 20 delivered at once (#{t_deliver.round(1)} s); refilled #{refilled.map { |k, c| "#{k}→#{c}" }.join(' ')}; all 25 landed in #{t_all.round(1)} s, the M let accepted ones go on #{went_on} times"

  # 5. Nothing open, nothing marked; nudges never piled up.
  m = m1.(->(m) { m['flights'].empty? })
  check.(!m['stall'] && !m['idle_unclaimed'], 'no marks at the end', m)
  reads_inbox = scene.journal.count { |r| r['ev'] == 'cmd' && r['agent'] == 'm1' && r['op'] == 'inbox' }
  nudges = File.file?(scene.peer('m1', '.nudges')) ? File.readlines(scene.peer('m1', '.nudges')).size : 0
  check.(nudges <= reads_inbox + 1, 'at most one nudge in flight', [nudges, reads_inbox])
  puts "ok end: nothing open, no marks, #{nudges} nudge(s) for #{reads_inbox} inbox read(s); total #{(clock.() - t0).round(1)} s"
  puts 'PASS nmk_capacity'
rescue
  puts(scene.screen) rescue nil
  raise
ensure
  scene.cleanup
end
RUBY
