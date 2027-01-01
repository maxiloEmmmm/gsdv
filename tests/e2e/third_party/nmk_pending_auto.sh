#!/bin/sh
# 待确认 items the user leaves lying are clicked by gsdv itself (docs/nmk-workflow.md 「待确认」),
# through the real TUI, socket, ledger and store writer with the fake provider v2. 5 minutes are 5
# seconds here and 10 minutes 12. Asserted on the journal, the ledger and the fake agents' `.inputs`:
#   1. no N at all: items of two tasks and one about no document lie 5 s: both N are created and
#      started and so is the main dialogue, each once, with all of its own items in its first prompt;
#      the center still shows m1;
#   2. agents that run and have items to get: the main dialogue, used a moment ago, gets its one 12 s
#      after its last turn; an N in a longer turn 12 s after that turn; an N the user types into 12 s
#      after the last key; the center stays at the last one;
#   3. an item the user clicked before is not given again, and nothing is after a restart of gsdv;
#   4. a start that is refused (the lease is not settled) or fails is tried again only 5 s later and
#      the refusal is told once; when it can start, the items arrive, each once.
# Example: tests/e2e/third_party/nmk_pending_auto.sh [path/to/gsdv]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'time'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')

LYING = 5
UNUSED = 12
STEP = ->(id, title) { "## [ ]#{id} #{title}\n\n#{title}。\n\n### 需要验证如下\n#### #{title} case\n可用。\n" }
LEDGER = {agents: {'m1' => {ns: 'main', role: 'm', label: 'alpha'}}, serials: {m: 1},
          branches: {repos: {'' => 'main'}}, doc_owner: {'workspace#p001' => 'm1'}}

NmkV2Tui.run('pending-auto', LEDGER, 'GSDV_NMK_PENDING_CLICK_SECS' => LYING.to_s, 'GSDV_NMK_PENDING_UNUSED_SECS' => UNUSED.to_s) do |t|
  t.add_files('gsdv-spec/ps/p001.shop/t001.task-export.md' => "# 导出\n\n导出订单。\n\n#{STEP.('aaaaa1', '导出CSV')}\n#{STEP.('aaaaa2', '导出重试')}",
              'gsdv-spec/ps/p001.shop/t002.task-import.md' => "# 导入\n\n导入订单。\n\n#{STEP.('bbbbb1', '导入CSV')}")
  t.start
  t.baseline
  t.open('m1')
  changes = %w[t001/aaaaa1 t001/aaaaa2 t002/bbbbb1].map do |step|
    row = t.run('m1', ['start', "workspace#p001/#{step}"])
    t.check(row['status'].zero?, "m1 starts #{step}", row)
    row['out'][/\bc\d+\b/]
  end
  # Ask, about a change or about no document. Example: ask.('列名？', c1) -> "d2".
  ask = lambda do |text, change = nil|
    row = t.run('m1', ['ask', text, *(change ? ['--change', change] : [])])
    t.check(row['status'].zero?, "ask #{text}", row)
    t.saved(text) { |l| l['questions'].to_h.any? { |_, one| one['text'] == text } }['questions'].find { |_, one| one['text'] == text }.first
  end
  now = -> { Time.now.to_f }
  # The journal's rows of items given to an agent. Example: given.('n1') -> [{"questions" => ["d1"], …}].
  given = ->(id) { t.events('pending').select { |row| row['agent'] == id } }
  # The items in the texts an agent received, in order. Example: got.('n1') -> ["d1", "d2"].
  got = ->(id) { t.rows(id, '.inputs').select { |row| row['text'].include?('待确认里有') }.flat_map { |row| row['text'].scan(/^### (d\d+) /).flatten } }
  # When the last turn of an agent ended, in seconds. Example: rested.('n1') -> 1767225600.1.
  rested = ->(id) { t.events('idle').reverse.find { |row| row['agent'] == id }['at'] / 1000.0 }
  n_of = ->(node) { t.ledger['agents'].find { |_, agent| agent['node'] == node }&.first }

  # 1.
  asked = now.()
  csv = ask.('要不要支持 Excel？', changes[0])
  retries = ask.('重试几次？', changes[1])
  import = ask.('导入要不要去重？', changes[2])
  more = ask.('要不要再加一个 M？')
  t.check(now.() - asked > LYING - 1 || t.events('pending').empty?, 'nothing before its time', t.events('pending'))
  t.wait_for('all three', 30) { t.events('pending').size >= 3 }
  export_n = n_of.('workspace#p001/t001')
  import_n = n_of.('workspace#p001/t002')
  t.wait_for('their first prompts', 60) { got.(export_n).any? && got.(import_n).any? && got.('c-main').any? }
  {export_n => [csv, retries], import_n => [import], 'c-main' => [more]}.each do |id, items|
    t.check(got.(id) == items && t.pids(id).size == 1, "#{id} gets its own at its start", [got.(id), t.pids(id)])
    row = given.(id)
    t.check(row.size == 1 && row[0].values_at('questions', 'origin') == [items, 'auto'] && row[0]['at'] / 1000.0 >= asked + LYING, "journal of #{id}", row)
    t.saved("#{id} told") { |l| l.dig('agents', id, 'told') == items }
  end
  t.check(t.rows(export_n, '.inputs').size == 1, 'one first prompt', t.rows(export_n, '.inputs'))
  t.find_text(/\(m1\)/)
  puts 'ok nobody ran: two N and the main dialogue start with their items at once, the center stays'

  # 2.
  t.show(export_n)
  t.find_text(/\(#{export_n}\)/)
  [export_n, import_n, 'c-main'].each { |id| t.wait_for("#{id} idle", 30) { !t.busy?(id) } }
  t.trigger(import_n, '.busy', '18')
  t.wait_for('the long turn', 10) { t.busy?(import_n) }
  new = {export_n => ask.('分隔符用什么？', changes[0]), import_n => ask.('重复的怎么报？', changes[2]), 'c-main' => ask.('谁来发布？')}
  typed = nil
  3.times do
    sleep 4
    t.keys('x')
    sleep 0.3
    t.keys('BSpace')
    typed = now.()
  end
  t.check(given.(export_n).size == 1, 'the user types: not yet', given.(export_n))
  new.each { |id, item| t.wait_for("#{item} for #{id}", 60) { got.(id).last == item } }
  used = {export_n => typed, import_n => t.events('busy').select { |row| row['agent'] == import_n }[1]['at'] / 1000.0 + 18, 'c-main' => t.events('idle').find { |row| row['agent'] == 'c-main' }['at'] / 1000.0}
  new.each do |id, item|
    row = given.(id)
    at = row.last['at'] / 1000.0
    t.check(row.size == 2 && row.last.values_at('questions', 'origin') == [[item], 'auto'], "journal of #{id}", row)
    t.check((at - used[id]).between?(UNUSED - 0.5, UNUSED + 4), "#{id}: #{UNUSED} s after its last use", at - used[id])
    t.check(t.pids(id).size == 1, 'the same process', t.pids(id))
  end
  t.find_text(/\(#{export_n}\)/)
  puts 'ok agents that run: after 12 s without a turn or a key, never in a turn; the center stays'

  # 3.
  mine = ask.('要不要表头？', changes[0])
  t.keys('F7')
  t.click_text(/#{mine} m1 /)
  t.wait_for('the click', 30) { got.(export_n).last == mine }
  t.check(given.(export_n).last['origin'] == 'desktop', 'clicked by the user', given.(export_n).last)
  t.saved('told') { |l| l.dig('agents', export_n, 'told').include?(mine) }
  t.wait_for('idle', 30) { !t.busy?(export_n) }
  sleep [rested.(export_n) + UNUSED + 2 - now.(), 0].max
  before = t.events('pending').size
  pids = [export_n, import_n, 'c-main'].to_h { |id| [id, t.pids(id).size] }
  t.restart
  t.wait_for('m1 is back', 60) { t.pids('m1').size == 2 }
  sleep LYING + 1
  t.check(t.events('pending').size == before && pids.all? { |id, count| t.pids(id).size == count }, 'nothing again', t.events('pending').drop(before))
  puts 'ok an item once given, by gsdv or by a click, is not given again, nor after a restart'

  # 4.
  export = ask.('编码用什么？', changes[0])
  main = ask.('谁来验收？')
  failing = File.join(t.peers, 'fail-start-main')
  File.write(failing, "no login\n")
  File.write(File.join(t.workspace, 'AGENTS.md'), '')
  t.restart
  start = now.()
  rows = -> { given.('c-main').select { |row| row['questions'].include?(main) } }
  told = []
  shown = false
  while now.() < start + 3 * LYING + 1
    seen = t.screen.include?('how this workspace runs its tests')
    told << now.() - start if seen && !shown
    shown = seen
    sleep 0.1
  end
  t.check(told.size == 1, 'the refusal once', told)
  t.check(rows.().size.between?(2, 4), 'a failed start again after 5 s, not on every tick', rows.())
  t.check(rows.().each_cons(2).all? { |a, b| b['at'] - a['at'] >= LYING * 1000 - 100 }, 'the time between', rows.())
  t.check(given.(export_n).none? { |row| row['questions'].include?(export) } && !got.('c-main').include?(main), 'nobody has them')
  File.delete(failing)
  t.wait_for('the main dialogue', 30) { got.('c-main').include?(main) }
  t.saved('told') { |l| l.dig('agents', 'c-main', 'told').to_a.include?(main) }
  LeaseGate.local(t.workspace)
  t.restart
  t.wait_for('the N', 30) { got.(export_n).include?(export) }
  sleep LYING + 1
  [export_n, import_n, 'c-main'].each { |id| t.check(got.(id).uniq == got.(id), "#{id}: each item once", got.(id)) }
  puts 'ok a start that cannot be: told once, tried every 5 s, the items arrive when it can'
  puts 'PASS nmk_pending_auto'
end
RUBY
