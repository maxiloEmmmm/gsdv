#!/bin/sh
# NMK v2 process lifecycle (docs/nmk-v2.md §3, plan §4) through the real TUI with the fake
# provider v2: an M with work comes back on every gsdv start with a Resume mail that lists only
# the K that still have open changes, and the nudge as its first prompt (scenario 18, three
# starts); an M without work, or one its main dialogue stopped, does not; an N
# stops when unshown and idle for GSDV_NMK_PARK_AFTER_SECS and resumes into the same session, a
# main dialogue keeps running and resumes its session after a gsdv restart (also after a nested `codex exec` reported another session, scenario 35); `m stop`
# without open changes stops the M at once with every process it started, mail does not start
# it again; with open changes it asks the user first; `m start` brings it back to its inbox;
# Codex launch flags per role.
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_tui.rb')

M2_THREAD = '11111111-1111-4111-a111-111111111111'
change = ->(m, i) { {ns: 'main', m: m, source: m, node: "shop#p1/t1/s#{i}", kind: 'development', text: "s#{i}", at: 1, branch: "nmk/main/c#{i}"} }
changes = (1..5).to_h { |i| ["c#{i}", change.call('m2', i)] }
(6..7).each { |i| changes["c#{i}"] = change.call('m2', i).merge(landed_at: 2) }
changes['c8'] = change.call('m3', 8)
ledger = {
  agents: {'n1' => {ns: 'main', role: 'n', label: 'ui'},
           'm1' => {ns: 'main', role: 'm', label: 'idle'},
           'm2' => {ns: 'main', role: 'm', label: 'busy', sessions: {codex: M2_THREAD}, session_providers: {codex: ''}},
           'm3' => {ns: 'main', role: 'm', label: 'stopped', stopped_by_main: true}},
  changes: changes,
  # k1..k5 have open changes (k5 also a landed one); k6, k7 only landed ones.
  declarations: {'m2' => {'k1' => ['c1'], 'k2' => ['c2'], 'k3' => ['c3'], 'k4' => ['c4'], 'k5' => ['c5', 'c7'],
                          'k6' => ['c6'], 'k7' => ['c7']}},
  serials: {change: 8, n: 1, m: 3}
}
RESUME_LINES = ['k1 → c1', 'k2 → c2', 'k3 → c3', 'k4 → c4', 'k5 → c5']

NmkV2Tui.run('lifecycle', ledger, 'GSDV_NMK_PARK_AFTER_SECS' => '3') do |t|
  # Start `start` brought m2 back by itself: its own thread, the nudge first, a Resume mail
  # naming k1..k5 only; m3 (stopped by its main dialogue) stays down.
  restored = lambda do |start|
    t.wait_for("m2 restored (start #{start})") { t.pids('m2').size == start }
    # .pids grows at launch, .sessions a moment later.
    session = t.wait_for("m2 session (start #{start})") do
      lines = File.file?(t.peer('m2', '.sessions')) ? File.readlines(t.peer('m2', '.sessions')) : []
      lines.size >= start && JSON.parse(lines.last)
    end
    t.check(session['resumed'] && session['thread'] == M2_THREAD, 'm2 resumed its own thread', session)
    first = t.wait_for('m2 first prompt') do
      rows = t.rows('m2', '.inputs').select { |row| row['via'] == 'argv' }
      rows.size == start && rows
    end
    t.check(first.last['text'].include?('看看 inbox'), 'nudge is m2 first prompt', first)
    resumes = t.wait_for("Resume mail #{start} in ledger.json") do
      mail = (t.ledger['mail'] || []).select { |row| row['kind'] == 'resume' && row['m'] == 'm2' }
      mail.size == start && mail
    end
    text = resumes.last['text']
    t.check(RESUME_LINES.all? { |line| text.include?(line) }, 'Resume lists every K with work', text)
    t.check(!text.include?('k6') && !text.include?('k7') && !text.include?('c7'), 'Resume skips K without work', text)
    t.check(t.pids('m3').empty?, 'm3 stopped by its main dialogue stays down', t.pids('m3'))
  end

  # 1. First start: m2 restored; Codex flags of an M; m1 (no work), N and main not started.
  t.start
  restored.call(1)
  t.check(t.pids('m1').empty? && t.pids('n1').empty? && t.pids('c-main').empty?, 'only M with work start')
  args = t.argv('m2')
  %w[agents.enabled=true agents.max_concurrent_threads_per_session=20 agents.max_depth=1].each do |flag|
    t.check(args.each_cons(2).include?(['-c', flag]), "M flag #{flag}", args)
  end
  t.check(args.none? { |arg| arg.include?('sleep_tool') || arg.include?('agents.enabled=false') }, 'M: no sleep_tool, subagents on', args)
  t.check(args.any? { |arg| arg.start_with?('hooks={SessionStart=') }, 'M: SessionStart hook registered', args)
  # Who an agent is comes from its process, not from its environment; only the cleanup marker is left.
  no_identity = lambda do |id|
    names = JSON.parse(JSON.parse(File.read(t.peer(id, '.json'))).fetch('env_names'))
    found = names & %w[GSDV_NMK_TOKEN GSDV_NMK_ROLE GSDV_NMK_MANAGED_HOOK]
    t.check(found.empty? && names.include?('GSDV_NMK_PROC'), "#{id}: no identity variable in its environment", found)
  end
  t.wait_for('m2 launch facts') { File.size?(t.peer('m2', '.json')) }
  no_identity.call('m2')
  puts 'ok start 1: m2 resumed, Resume mail names k1..k5 only, nudge first; m1, m3, N, main not started; M flags'

  # 2. N and main dialogue: flags and sessions; a nested codex exec's SessionStart is not n1's.
  t.open('n1')
  t.check(t.run('n1', ['whoami'])['status'].zero?, 'n1 whoami')
  hooks_before = t.rows('n1', '.hooks').size
  t.trigger('n1', '.hook', {hook_event_name: 'SessionStart', session_id: '22222222-2222-4222-a222-222222222222'}.to_json)
  t.wait_for('nested SessionStart sent') { t.rows('n1', '.hooks').size > hooks_before }
  # From here n1 is not shown: its idle time runs.
  t.open('c-main')
  t.check(t.run('c-main', ['whoami'])['status'].zero?, 'c-main whoami')
  %w[c-main n1].each do |id|
    no_identity.call(id)
    args = t.argv(id)
    t.check(args.each_cons(2).include?(['-c', 'agents.enabled=false']), "#{id}: subagents off", args)
    t.check(args.none? { |arg| arg.include?('max_concurrent_threads') || arg.include?('sleep_tool') }, "#{id}: no M flags", args)
    t.check(args.any? { |arg| arg.start_with?('hooks={SessionStart=') }, "#{id}: SessionStart hook registered", args)
    t.check(t.rows(id, '.inputs').none? { |row| row['via'] == 'argv' }, "#{id}: no first prompt", t.rows(id, '.inputs'))
  end
  n1_thread = JSON.parse(File.readlines(t.peer('n1', '.sessions')).last)['thread']
  c_thread = JSON.parse(File.readlines(t.peer('c-main', '.sessions')).last)['thread']
  t.wait_for('sessions in ledger.json') do
    agents = t.ledger['agents']
    agents.dig('n1', 'sessions', 'codex') == n1_thread && agents.dig('c-main', 'sessions', 'codex') == c_thread
  end
  puts 'ok N and main dialogue: subagents off, SessionStart hook, sessions recorded'

  # 3. Park: n1 unshown -> stops after the idle time; c-main keeps running, shown or not.
  n1_pid = t.pids('n1').last
  c_pid = t.pids('c-main').last
  t.wait_for('n1 parked', 20) { !t.alive?(n1_pid) }
  t.check(t.alive?(c_pid), 'shown c-main keeps running')
  stop = t.events('stop').find { |row| row['agent'] == 'n1' }
  t.check(stop && stop['reason'] == 'parked', 'journal: n1 parked', stop)
  sleep 4
  t.check(t.alive?(c_pid), 'shown c-main still running past the idle time')
  t.hide
  sleep 6
  t.check(t.alive?(c_pid) && t.events('stop').none? { |row| row['agent'] == 'c-main' }, 'unshown idle c-main keeps running')
  t.check(t.ledger.dig('agents', 'n1', 'sessions', 'codex') == n1_thread, 'nested session not recorded for n1', t.ledger['agents'])
  t.open('n1')
  session = JSON.parse(File.readlines(t.peer('n1', '.sessions')).last)
  t.check(session['resumed'] && session['thread'] == n1_thread, 'n1 resumed into its own session', session)
  t.show('c-main')
  %w[n1 c-main].each do |id|
    t.check(t.rows(id, '.inputs').none? { |row| row['via'] != 'terminal' }, "#{id} got nothing from gsdv", t.rows(id, '.inputs'))
  end
  puts 'ok park: the unshown idle N stops and resumes its session, the main dialogue keeps running'

  # 4. m stop without open changes: m1 and the runner it left behind end at once.
  t.open('m1')
  t.check(t.run('m1', ['inbox'])['status'].zero?, 'm1 inbox')
  t.trigger('m1', '.spawn', '')
  child = t.wait_for('m1 runner') { File.size?(t.peer('m1', '.child')) && File.read(t.peer('m1', '.child')).to_i }
  apart = t.wait_for('m1 setsid runner') { File.size?(t.peer('m1', '.child-setsid')) && File.read(t.peer('m1', '.child-setsid')).to_i }
  m1_pid = t.pids('m1').last
  t.check(t.alive?(child) && t.alive?(apart), 'runners alive before the stop')
  t.check(Process.getsid(apart) != Process.getsid(m1_pid) && Process.getpgid(apart) != Process.getpgid(m1_pid),
          "the setsid runner shares neither m1's session nor its group")
  t.show('c-main')
  row = t.run('c-main', ['m', 'stop', 'm1'])
  t.check(row['status'].zero? && row['out'].include?('m1 已停'), 'm stop m1', row)
  t.wait_for('m1 and its runners gone', 15) { !t.alive?(m1_pid) && !t.alive?(child) && !t.alive?(apart) }
  t.wait_for('m1 stopped_by_main') { t.ledger.dig('agents', 'm1', 'stopped_by_main') == true }
  row = t.run('c-main', ['submit', 'research', 'workspace#p001', 'look', '--m', 'm1'])
  t.check(row['status'].zero?, 'submit to the stopped m1', row)
  sleep 1.5
  t.check(t.pids('m1').size == 1, 'stopped m1 not started by its mail', t.pids('m1'))
  puts 'ok m stop: m1 and its detached runners (nohup, setsid) end at once; its mail does not start it'

  # 5. m stop with open changes asks the user first; m start brings m1 back to its inbox.
  m2_pid = t.pids('m2').last
  row = t.run('c-main', ['m', 'stop', 'm2'])
  t.check(row['status'].zero? && row['out'].include?('已进待确认'), 'm stop m2 asks first', row)
  t.wait_for('ConfirmStopM question') do
    (t.ledger['questions'] || {}).values.any? { |q| q.dig('kind', 'kind') == 'confirm_stop_m' && q.dig('kind', 'm') == 'm2' }
  end
  sleep 1
  t.check(t.alive?(m2_pid) && !t.ledger.dig('agents', 'm2', 'stopped_by_main'), 'm2 still running')
  row = t.run('c-main', ['m', 'start', 'm1'])
  t.check(row['status'].zero?, 'm start m1', row)
  t.wait_for('m1 started again') { t.pids('m1').size == 2 }
  t.wait_for('m1 no longer stopped') { !t.ledger.dig('agents', 'm1', 'stopped_by_main') }
  t.wait_for('m1 nudge first again') { t.rows('m1', '.inputs').count { |r| r['via'] == 'argv' } == 2 }
  row = t.run('m1', ['inbox'])
  t.check(row['out'].include?('look'), 'm1 reads the mail that waited', row)
  puts 'ok m stop with open changes asks the user; m start brings m1 back to its inbox'

  # 6. Two more gsdv starts: m2 back each time with a new Resume mail; m1 (open change from the
  # submit) back too; m3, N and the main dialogue stay down.
  [2, 3].each do |start|
    m1_before = t.pids('m1').size
    t.stop
    t.start
    restored.call(start)
    t.wait_for("m1 back with its open change (start #{start})") { t.pids('m1').size == m1_before + 1 }
    sleep 1
    t.check(t.pids('n1').size == 2 && t.pids('c-main').size == 1, 'N and main dialogue stay down')
    puts "ok start #{start}: m2 and m1 back, Resume names only K with work, m3 stays down"
  end
  t.open('c-main')
  session = JSON.parse(File.readlines(t.peer('c-main', '.sessions')).last)
  t.check(session['resumed'] && session['thread'] == c_thread, 'c-main resumed its own session after the restart', session)
  puts 'PASS nmk_lifecycle'
end
RUBY
