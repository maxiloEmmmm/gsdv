#!/bin/sh
# NMK v2 spin breaker (docs/nmk-v2.md §11 「空转熔断」, pitfalls scenario 15) through the real
# TUI with the fake provider v2: an M that redispatches an amended change every round (5 rounds,
# each brought in by the change's mail) and one that sends a new command in each of 5 turns of
# its own are never marked; turns in a row that bring nothing in and do nothing new mark the M
# 疑似空转 (journal `spin`) and its process keeps running; a turn with progress clears the mark.
# A Claude M (m2) woken by a finished K (SubagentStop with agent_id, no input gsdv sees) is not
# marked for those turns; the same turns without the SubagentStop are (control).
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_tui.rb')

ledger = {agents: {'m1' => {ns: 'main', role: 'm', label: 'dispatch'},
                   'm2' => {ns: 'main', role: 'm', label: 'claude', provider: 'claude'}}, serials: {m: 2}}

NmkV2Tui.run('antispin', ledger, 'GSDV_NMK_PARK_AFTER_SECS' => '600') do |t|
  spins = -> { t.events('spin').select { |row| row['agent'] == 'm1' } }
  runs = -> { t.rows('m1', '.runs').size }

  t.start
  t.open('c-main')
  t.open('m1')
  t.wait_for('m1 first prompt') { t.rows('m1', '.inputs').any? { |row| row['via'] == 'argv' } }
  t.run('m1', ['inbox'])
  t.show('c-main')

  # 1. Five rounds: the change is amended (its mail), m1 reads and redispatches the same change.
  publish_trigger(t.peer('m1', '.on-nudge'), [{argv: ['inbox']}, {argv: ['declare', 'k1', 'c1']}].to_json)
  5.times do |round|
    before = runs.call
    row = t.run('c-main', ['submit', 'research', 'workspace#p001', "amend #{round + 1}", '--m', 'm1'])
    t.check(row['status'].zero?, "amend round #{round + 1}", row)
    t.wait_for("m1 redispatched (round #{round + 1})") { runs.call >= before + 2 }
    t.wait_for('m1 idle') { !t.busy?('m1') }
  end
  File.delete(t.peer('m1', '.on-nudge'))
  t.check(spins.call.empty?, 'five redispatch rounds are not a spin', spins.call)
  puts 'ok 5 rounds of redispatching an amended change: not marked'

  # 2. Five turns of its own, each with a new command: work, not a spin.
  5.times { |round| t.run('m1', ['declare', "k#{round + 2}", 'c1']) }
  t.wait_for('m1 idle') { !t.busy?('m1') }
  sleep 1
  t.check(spins.call.empty?, 'turns with new commands are not a spin', spins.call)
  puts 'ok 5 own turns with new commands: not marked'

  # 3. Empty turns in a row: marked 疑似空转, the process keeps running and answering.
  pid = t.pids('m1').last
  t.trigger('m1', '.storm', '4')
  mark = t.wait_for('m1 marked 疑似空转', 30) { spins.call.find { |row| row['turns'] } }
  t.check(mark['turns'] >= 3, 'marked after 3 empty turns', mark)
  t.wait_for('storm over') { !t.busy?('m1') }
  sleep 1
  t.check(t.alive?(pid) && t.pids('m1').size == 1, 'm1 keeps running (not stopped)', t.pids('m1'))
  t.check(t.events('stop').none? { |row| row['agent'] == 'm1' }, 'no stop for m1')
  row = t.run('m1', ['declare', 'k9', 'c9'])
  t.check(row['argv'] && t.alive?(pid), 'm1 still runs commands', row)
  t.wait_for('mark cleared by progress') { spins.call.any? { |row| row['cleared'] } }
  puts 'ok empty turns: marked 疑似空转, process kept, progress clears the mark'

  # 4. Claude M: each turn after a K finished (SubagentStop) only reads the inbox again; gsdv
  #    sees no input for it, but the K's end is its input: not marked. Without it: marked.
  m2_spins = -> { t.events('spin').select { |row| row['agent'] == 'm2' } }
  t.open('m2')
  t.run('m2', ['inbox'])
  4.times do |round|
    hooks = t.rows('m2', '.hooks').size
    t.trigger('m2', '.hook', {hook_event_name: 'SubagentStop', agent_id: "a#{round}k", agent_type: 'general-purpose'}.to_json)
    t.wait_for('SubagentStop reported') { t.rows('m2', '.hooks').size > hooks }
    t.run('m2', ['inbox'])
  end
  t.wait_for('m2 idle') { !t.busy?('m2') }
  sleep 1
  t.check(m2_spins.call.empty?, 'turns woken by a finished K are not a spin', m2_spins.call)
  4.times { t.run('m2', ['inbox']) }
  mark = t.wait_for('m2 marked without SubagentStop', 30) { m2_spins.call.find { |row| row['turns'] } }
  t.check(mark['turns'] >= 3, 'the same turns without a finished K are marked', mark)
  puts 'ok Claude M: a finished K (SubagentStop) feeds the turn it wakes; without it the turns are marked'
  puts 'PASS nmk_antispin'
end
RUBY
