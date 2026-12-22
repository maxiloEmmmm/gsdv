#!/bin/sh
# NMK v2 spin breaker (docs/nmk-v2.md §11 「空转熔断」, pitfalls scenario 15) through the real
# TUI with the fake provider v2: an M that redispatches an amended change every round (5 rounds,
# each brought in by the change's mail) and one that sends a new command in each of 5 turns of
# its own are never marked; turns in a row that bring nothing in and do nothing new mark the M
# 疑似空转 (journal `spin`) and its process keeps running; a turn with progress clears the mark.
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')

TASK = "# shop\n\n订单。\n\n## [ ]aaaaa1 导出\n\n导出 CSV。\n\n### 需要验证如下\n#### 导出 case\n得到文件。\n"

ledger = {agents: {'m1' => {ns: 'main', role: 'm', label: 'dispatch'}}, branches: {repos: {'' => 'main'}}, serials: {m: 1}}

NmkV2Tui.run('antispin', ledger, 'GSDV_NMK_PARK_AFTER_SECS' => '600') do |t|
  spins = -> { t.events('spin').select { |row| row['agent'] == 'm1' } }
  runs = -> { t.rows('m1', '.runs').size }

  t.add_files('gsdv-spec/ps/p001.shop/t001.task-shop.md' => TASK)
  t.start
  t.baseline
  t.open('c-main')
  t.open('m1')
  t.wait_for('m1 first prompt') { t.rows('m1', '.inputs').any? { |row| row['via'] == 'argv' } }
  t.run('m1', ['inbox'])
  row = t.run('m1', ['start', 'workspace#p001/t001/aaaaa1'])
  t.check(row['status'].zero? && row['out'].include?('开了 c1'), 'm1 starts c1', row)
  t.show('c-main')

  # 1. Five rounds: the change is amended (its mail), m1 reads and redispatches the same change.
  publish_trigger(t.peer('m1', '.on-nudge'), [{argv: ['inbox']}, {argv: ['declare', 'k1', 'c1']}].to_json)
  5.times do |round|
    before = runs.call
    row = t.run('c-main', ['amend', 'c1', '--invalidates', '导出 case', "amend #{round + 1}"])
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
  puts 'PASS nmk_antispin'
end
RUBY
