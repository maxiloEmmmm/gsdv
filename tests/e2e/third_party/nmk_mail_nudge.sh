#!/bin/sh
# NMK v2 fallback nudge (docs/nmk-v2.md §4, pitfalls scenarios 1-4) through the real TUI with the
# fake provider v2: 50 mails within a second give an idle M one nudge, reading and one more mail
# give one more; no nudge while the M is busy, it goes at idle; a failed `codex queue` leaves
# nothing in flight and is tried once more at the next idle (no spam); Codex gets it through
# `codex queue`, Claude through its inbox socket; a sub-agent's hook events (a K inside the M)
# never mark the M busy; N and the main dialogue get no input from gsdv; no /tmp/gsdv message
# files.
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_tui.rb')

ledger = {agents: {'n1' => {ns: 'main', role: 'n', label: 'ui'},
                   'm1' => {ns: 'main', role: 'm', label: 'codex'},
                   'm2' => {ns: 'main', role: 'm', label: 'claude', provider: 'claude'}},
          serials: {n: 1, m: 2}}
tmp_gsdv = File.exist?('/tmp/gsdv') ? File.mtime('/tmp/gsdv') : nil

NmkV2Tui.run('nudge', ledger, 'GSDV_NMK_PARK_AFTER_SECS' => '600') do |t|
  nudges = ->(id) { t.rows(id, '.nudges') }
  attempts = ->(id) { t.events('nudge').select { |row| row['agent'] == id } }
  submit = lambda do |m, text|
    row = t.run('c-main', ['submit', 'research', 'workspace#p001', text, '--m', m])
    t.check(row['status'].zero?, "submit to #{m}", row)
  end
  # Wait until `id` has `count` nudges, then make sure no more come for `settle` seconds.
  exactly = lambda do |id, count, settle = 2|
    t.wait_for("#{id}: #{count} nudges") { nudges.call(id).size >= count }
    sleep settle
    t.check(nudges.call(id).size == count, "#{id}: exactly #{count} nudges", nudges.call(id))
  end

  t.start
  t.open(0, 'c-main')
  t.open(1, 'n1')
  t.open(2, 'm1')
  t.open(3, 'm2')
  # Their first prompt is the nudge (in flight until `inbox`).
  %w[m1 m2].each do |id|
    t.wait_for("#{id} first prompt") { t.rows(id, '.inputs').any? { |row| row['via'] == 'argv' } }
    t.check(t.run(id, ['inbox'])['status'].zero?, "#{id} inbox")
  end
  t.show(0)

  # 1. 50 mails within a second: one nudge. Read, one more mail: one more.
  started = Process.clock_gettime(Process::CLOCK_MONOTONIC)
  batch = (1..50).map { |i| {argv: ['submit', 'research', 'workspace#p001', "r#{i}", '--m', 'm1']} }
  rows = t.run('c-main', batch)
  took = Process.clock_gettime(Process::CLOCK_MONOTONIC) - started
  t.check(rows.size == 50 && rows.all? { |row| row['status'].zero? }, '50 submits', rows.reject { |row| row['status'].zero? })
  exactly.call('m1', 1)
  t.check(nudges.call('m1').first['via'] == 'queue' && nudges.call('m1').first['text'].include?('看看 inbox'), 'Codex nudge via codex queue', nudges.call('m1'))
  row = t.run('m1', ['--json', 'inbox'])
  t.check(JSON.parse(row['out'])['mail'].size == 50, 'm1 reads the 50', row)
  exactly.call('m1', 1)
  submit.call('m1', 'one more')
  exactly.call('m1', 2)
  puts "ok 50 mails in #{took.round(2)} s -> 1 nudge; read + 1 mail -> 1 more"

  # 2. Busy M: no nudge until its turn ends.
  t.run('m1', ['inbox'])
  t.wait_for('m1 idle') { !t.busy?('m1') }
  t.trigger('m1', '.busy', '3')
  t.wait_for('m1 busy') { t.busy?('m1') }
  submit.call('m1', 'while busy')
  sleep 1
  t.check(t.busy?('m1') && nudges.call('m1').size == 2, 'no nudge while m1 is busy', nudges.call('m1'))
  t.wait_for('m1 turn over') { File.exist?(t.peer('m1', '.busy-done')) }
  exactly.call('m1', 3)
  puts 'ok busy M: the nudge waits for idle'

  # 3. A failed codex queue: nothing in flight, one retry at the next idle, no spam.
  t.run('m1', ['inbox'])
  t.wait_for('m1 idle') { !t.busy?('m1') }
  failed_before = attempts.call('m1').count { |row| !row['ok'] }
  t.trigger('m1', '.queue-error', 'queue boom')
  submit.call('m1', 'fails once')
  t.wait_for('failed attempt') { attempts.call('m1').count { |row| !row['ok'] } == failed_before + 1 }
  tried = attempts.call('m1').size
  submit.call('m1', 'no retry storm')
  submit.call('m1', 'still none')
  sleep 1.5
  t.check(attempts.call('m1').size == tried && nudges.call('m1').size == 3, 'no retry before the next idle', attempts.call('m1'))
  File.delete(t.peer('m1', '.busy-done')) if File.exist?(t.peer('m1', '.busy-done'))
  t.trigger('m1', '.busy', '0.4')
  t.wait_for('m1 turn over') { File.exist?(t.peer('m1', '.busy-done')) }
  exactly.call('m1', 4)
  t.check(attempts.call('m1').last['ok'] && attempts.call('m1').count { |row| !row['ok'] } == failed_before + 1, 'retried once at idle', attempts.call('m1'))
  puts 'ok failed nudge: retried once at the next idle'

  # 4. Claude M: nudge through its inbox socket; a sub-agent's hooks do not make it busy.
  submit.call('m2', 'for claude')
  exactly.call('m2', 1)
  t.check(nudges.call('m2').first['via'] == 'inbox', 'Claude nudge via the inbox socket', nudges.call('m2'))
  t.run('m2', ['inbox'])
  t.wait_for('m2 idle') { !t.busy?('m2') }
  hooks = t.rows('m2', '.hooks').size
  t.trigger('m2', '.hook', [{hook_event_name: 'PreToolUse', tool_name: 'Bash', agent_id: 'a1b2', agent_type: 'general-purpose'}].to_json)
  t.wait_for('sub-agent hook sent') { t.rows('m2', '.hooks').size > hooks }
  row = t.run('m2', {argv: ['whoami'], as: 'k1'})
  t.check(row['status'].zero?, 'K whoami inside m2', row)
  sleep 0.5
  t.check(!t.busy?('m2'), 'sub-agent events left m2 idle', t.events.last(5))
  submit.call('m2', 'while K works')
  exactly.call('m2', 2)
  puts 'ok Claude: inbox socket; sub-agent hook events do not mark M busy'

  # 5. N and the main dialogue got nothing from gsdv; no /tmp/gsdv message files.
  %w[c-main n1].each do |id|
    t.check(t.rows(id, '.inputs').none? { |row| row['via'] != 'terminal' } && nudges.call(id).empty?, "#{id} got no input from gsdv", t.rows(id, '.inputs'))
  end
  dirs = Dir.glob(File.join(t.run_dir, '**', 'gsdv')).select { |path| File.directory?(path) }
  t.check(dirs.empty?, 'no gsdv message dir under TMPDIR', dirs)
  now = File.exist?('/tmp/gsdv') ? File.mtime('/tmp/gsdv') : nil
  t.check(now == tmp_gsdv, '/tmp/gsdv untouched', [tmp_gsdv, now])
  puts 'ok N and main dialogue: 0 inputs from gsdv; no /tmp/gsdv'
  puts 'PASS nmk_mail_nudge'
end
RUBY
