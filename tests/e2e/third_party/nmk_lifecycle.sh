#!/bin/sh
# NMK v2 process lifecycle (docs/nmk-v2.md §3, plan §4) through the real TUI with the fake
# provider v2: an M with work comes back on every gsdv start with a Resume mail that lists only
# the K that still have open changes, and the nudge as its first prompt (scenario 18, three
# starts); an M without work, or one its main dialogue stopped, does not; an N
# stops when unshown and idle for GSDV_NMK_PARK_AFTER_SECS and resumes into the same session, a
# main dialogue keeps running; switching the NS shows the agent the center had of it last, resumed when
# it was parked, one never opened its main dialogue without starting it, a click on the shown NS its
# main dialogue; an NS and an M renamed by a right click keep their processes, an NS removed that way
# (asked first; refused at once with the reason while it has open changes) stops its own and the
# center shows the other NS, and created again by its name it is back with its sessions; after a gsdv restart it shows without running, also when its NS is
# clicked again, other keys do nothing and Enter resumes its session (also after a nested `codex exec` reported another session, scenario 35); `m stop`
# without open changes stops the M at once with every process it started, mail does not start
# it again; with open changes it is refused until the user agreed (`--force`); `m start` brings it back to its inbox;
# Codex launch flags per role. What an M that was killed, or a gsdv that was killed, left running
# (detached runners) is ended before the M starts again; the new process and what it starts stay.
# A workspace that opens in the Agents view brings its M with work back too, and starts nothing
# without such work, without a ledger or before the lease gate passed. An M whose repository has
# no git identity is held with the reason and the fix and starts once it is set. A process that
# never registers its session (held by a dialog) is marked 没连上, a Codex N waiting for the
# user's first message is not. An M whose settings name another CLI than its recorded session's is
# handed over to a new session, which replaces the recorded one only once it registered.
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')

M2_THREAD = '11111111-1111-4111-a111-111111111111'
change = ->(m, i) { {ns: 'main', m: m, node: "shop#p1/t1/s#{i}", text: "s#{i}", at: 1, branch: "nmk/main/c#{i}"} }
changes = (1..5).to_h { |i| ["c#{i}", change.call('m2', i)] }
(6..7).each { |i| changes["c#{i}"] = change.call('m2', i).merge(landed_at: 2) }
changes['c8'] = change.call('m3', 8)
ledger = {
  ns: {'shop' => {label: 'Shop'}},
  agents: {'n1' => {ns: 'main', role: 'n', label: 'ui'},
           'n2' => {ns: 'shop', role: 'n', label: 'cart'},
           'm1' => {ns: 'main', role: 'm', label: 'idle'},
           'm2' => {ns: 'main', role: 'm', label: 'busy', sessions: {codex: M2_THREAD}, session_providers: {codex: ''}},
           'm3' => {ns: 'main', role: 'm', label: 'stopped', stopped_by_main: true}},
  changes: changes,
  # k1..k5 have open changes (k5 also a landed one); k6, k7 only landed ones.
  declarations: {'m2' => {'k1' => ['c1'], 'k2' => ['c2'], 'k3' => ['c3'], 'k4' => ['c4'], 'k5' => ['c5', 'c7'],
                          'k6' => ['c6'], 'k7' => ['c7']}},
  branches: {repos: {'' => 'main'}},
  serials: {change: 8, n: 2, m: 3}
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
    t.check(first.last['text'].include?('nmk rules') && first.last['text'].include?('nmk inbox`，信里要你做的现在就做'), 'rules, then the inbox, is m2 first prompt', first)
    resumes = t.wait_for("Resume mail #{start} in ledger.json") do
      mail = (t.ledger['mail'] || []).select { |row| row['kind'] == 'resume' && row['m'] == 'm2' }
      mail.size == start && mail
    end
    text = resumes.last['text']
    t.check(RESUME_LINES.all? { |line| text.include?(line) }, 'Resume lists every K with work', text)
    t.check(!text.include?('k6') && !text.include?('k7') && !text.include?('c7'), 'Resume skips K without work', text)
    t.check(t.pids('m3').empty?, 'm3 stopped by its main dialogue stays down', t.pids('m3'))
  end

  t.add_files('gsdv-spec/ps/p001.shop/t001.task-shop.md' => "# shop\n\n订单。\n")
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

  # 3a. Switching the NS: shop, never opened, shows its main dialogue; main shows n1 again, which was
  # parked meanwhile; main clicked once more shows its main dialogue.
  t.show('n1')
  t.find_text('(n1)')
  t.click_ns('shop')
  t.find_text('(c-shop)')
  t.find_text(NmkV2Nav::STOPPED)
  t.open('n2')
  t.find_text('(n2)')
  t.wait_for('n1 parked again', 20) { !t.alive?(t.pids('n1').last) }
  n1_starts = t.pids('n1').size
  t.click_ns('main')
  t.find_text('(n1)')
  t.wait_for('n1 resumed') { t.pids('n1').size == n1_starts + 1 }
  t.click_ns('main')
  t.find_text('(c-main)')
  t.click_ns('shop')
  t.find_text('(n2)')
  t.click_ns('main')
  t.find_text('(c-main)')
  t.check(t.pids('c-shop').empty? && t.alive?(c_pid), 'switching starts no main dialogue', t.events('start').last(4))
  puts 'ok NS switch: the agent open there last shows again, the parked one resumed; a second click: the main dialogue'

  # 3b. Names by a right click: only the name changes, whoever runs goes on.
  runs = -> { %w[c-main c-shop n1 n2 m1 m2].to_h { |id| [id, t.pids(id).size] } }
  before = runs.call
  rename = lambda do |entry, name, &row|
    t.right_click(*row.call)
    t.click_text(/ #{entry}…/, offset: 1)
    t.find_text('New name')
    12.times { t.keys('BSpace') }
    t.keys('-l', name)
    t.keys('Enter')
  end
  t.keys('F7')
  rename.call('Rename NS', 'Store') { t.ns_at('shop') }
  t.saved('the NS called Store') { |l| l.dig('ns', 'shop', 'label') == 'Store' }
  t.find_text(/[●○] Store /)
  t.tab('main', 'M')
  rename.call('Rename', 'quiet') { t.find_text(' m1 · idle')[0, 2] }
  t.saved('m1 called quiet') { |l| l.dig('agents', 'm1', 'label') == 'quiet' }
  t.find_text(' m1 · quiet')
  t.check(runs.call == before, 'nothing restarted', runs.call)
  # 3c. Main has open changes: refused with the reason, nothing asked. Store goes once confirmed.
  t.right_click(*t.ns_at('main'))
  t.click_text(/ Remove NS/, offset: 1)
  t.find_text('还有在途变更')
  t.check(!t.screen.include?('[Confirm]') && t.ledger['ns'].key?('main'), 'refused at once', t.screen)
  t.open('n2')
  n2_pid = t.pids('n2').last
  t.check(t.run('n2', ['whoami'])['out'].include?('NS「Store」'), 'n2 reads the new name')
  n2_thread = t.rows('n2', '.sessions').last['thread']
  t.saved('its session recorded') { |l| l.dig('agents', 'n2', 'sessions', 'codex') == n2_thread }
  t.keys('F7')
  t.right_click(*t.ns_at('shop'))
  t.click_text(/ Remove NS/, offset: 1)
  t.find_text('Remove NS Store? This stops n2')
  t.click_text('[Confirm]', offset: 1)
  ledger = t.saved('Store is removed') { |l| l.dig('removed_ns', 'shop') }
  t.check(!ledger['ns'].key?('shop') && (ledger['agents'].keys & %w[c-shop n2]).empty?, 'out of the lists', ledger['agents'].keys)
  t.wait_for('n2 ended') { !t.alive?(n2_pid) }
  t.find_text('(c-main)')
  t.wait_for('its tab is gone') { !t.screen.match?(/[●○] Store /) }
  row = t.run('c-main', %w[ns new Store])
  t.check(row['status'].zero? && row['out'].include?('NS shop 之前移除过'), 'back by its name', row)
  t.open('n2')
  t.check(t.rows('n2', '.sessions').last.values_at('thread', 'resumed') == [n2_thread, true], 'n2 resumes its session', t.rows('n2', '.sessions'))
  t.show('c-main')
  starts = %w[n1 n2 c-main].to_h { |id| [id, t.pids(id).size] }
  puts 'ok names and removal by a right click: nothing restarts; an NS goes when nothing is under way and comes back whole'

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
  t.check(t.run('c-main', ['assign', 'workspace#p001/t001', 'm1'])['status'].zero?, 'the task is m1\'s')
  body = File.join(t.run_dir, 'step.md')
  File.write(body, "看一眼。\n\n### 需要验证如下\n#### 看 case\n看到了。\n")
  row = t.run('c-main', ['spec', 'add-step', 'workspace#p001/t001', '--title', 'look', '--file', body])
  step = row['out'][%r{workspace#p001/t001/[0-9a-z]{6}}]
  t.check(row['status'].zero? && row['out'].include?('→ m1'), 'a document change for the stopped m1', row)
  sleep 1.5
  t.check(t.pids('m1').size == 1, 'stopped m1 not started by its mail', t.pids('m1'))
  puts 'ok m stop: m1 and its detached runners (nohup, setsid) end at once; its mail does not start it'

  # 5. m stop with open changes is refused naming them; m start brings m1 back to its inbox.
  m2_pid = t.pids('m2').last
  row = t.run('c-main', ['m', 'stop', 'm2'])
  t.check(row['status'] == 1 && row['err'].include?('m2 还有在途变更') && row['err'].include?('`m stop m2 --force`'), 'm stop m2: ask first', row)
  sleep 1
  t.check(t.alive?(m2_pid) && !t.ledger.dig('agents', 'm2', 'stopped_by_main'), 'm2 still running')
  row = t.run('c-main', ['m', 'start', 'm1'])
  t.check(row['status'].zero?, 'm start m1', row)
  t.wait_for('m1 started again') { t.pids('m1').size == 2 }
  t.wait_for('m1 no longer stopped') { !t.ledger.dig('agents', 'm1', 'stopped_by_main') }
  t.wait_for('m1 nudge first again') { t.rows('m1', '.inputs').count { |r| r['via'] == 'argv' } == 2 }
  row = t.run('m1', ['inbox'])
  t.check(row['out'].include?('look'), 'm1 reads the mail that waited', row)
  t.check(t.run('m1', ['start', step])['status'].zero?, 'm1 opens a change on the new step')
  t.saved('m1 has its change') { |l| l['changes'].values.any? { |c| c['m'] == 'm1' } }
  puts 'ok m stop with open changes is refused naming them; m start brings m1 back to its inbox'

  # 5a. m1 dies (SIGKILL) and leaves runners behind: `m start` ends them first.
  runners = lambda do
    files = %w[.child .child-setsid].map { |suffix| t.peer('m1', suffix) }
    files.each { |path| File.delete(path) if File.exist?(path) }
    t.trigger('m1', '.spawn', '')
    pids = t.wait_for('m1 runners') { files.all? { |path| File.size?(path) } && files.map { |path| File.read(path).to_i } }
    t.check(pids.all? { |pid| t.alive?(pid) }, 'the runners run', pids)
    pids
  end
  left = runners.call
  Process.kill('KILL', t.pids('m1').last)
  t.wait_for('gsdv saw m1 exit') { t.events('stop').any? { |row| row['agent'] == 'm1' && row['exited'] } }
  t.check(left.all? { |pid| t.alive?(pid) }, 'they outlive m1', left)
  started = t.pids('m1').size
  t.check(t.run('c-main', ['m', 'start', 'm1'])['status'].zero?, 'm start after the crash')
  t.wait_for('m1 back') { t.pids('m1').size == started + 1 }
  t.check(left.none? { |pid| t.alive?(pid) } && t.alive?(t.pids('m1').last), 'the leftovers are gone, the new m1 runs', left)
  puts 'ok a killed M: what it left running ends before it starts again'

  # 6. Two more gsdv starts: m2 back each time with a new Resume mail; m1 (open change from the
  # its `start`) back too; m3, N and the main dialogue the center shows stay down.
  [2, 3].each do |start|
    m1_before = t.pids('m1').size
    # The second start follows a killed gsdv: nothing of it cleaned up after itself.
    left = start == 2 ? runners.call : []
    t.kill_gsdv if start == 2
    t.stop
    t.check(left.all? { |pid| t.alive?(pid) }, 'the runners outlive gsdv', left)
    t.start
    restored.call(start)
    t.wait_for("m1 back with its open change (start #{start})") { t.pids('m1').size == m1_before + 1 }
    fresh = start == 2 ? runners.call : []
    sleep 4
    t.check(left.none? { |pid| t.alive?(pid) } && fresh.all? { |pid| t.alive?(pid) }, 'only the leftovers of the old m1 are ended', [left, fresh])
    t.find_text('(c-main)')
    t.find_text(NmkV2Nav::STOPPED)
    t.keys('-l', 'hello')
    if start == 3
      # Looking at an NS and back starts nothing either, also at the N that was open there.
      t.click_ns('shop')
      t.find_text('(n2)')
      t.find_text(NmkV2Nav::STOPPED)
      %w[shop main].each do |ns|
        t.open_ns(ns)
        t.find_text("(c-#{ns})")
        t.find_text(NmkV2Nav::STOPPED)
      end
    end
    sleep 1
    t.check(starts.all? { |id, count| t.pids(id).size == count } && t.pids('c-shop').empty?, 'N and main dialogues stay down', t.events('start').last(4))
    puts "ok start #{start}: m2 and m1 back, Resume names only K with work, m3 stays down"
  end
  t.keys('Enter')
  t.wait_for('Enter starts it') { t.pids('c-main').size == starts['c-main'] + 1 && File.readlines(t.peer('c-main', '.sessions')).size == 2 }
  t.check(t.rows('c-main', '.inputs').none? { |row| row['text'].include?('hello') }, 'the other keys went nowhere', t.rows('c-main', '.inputs'))
  session = JSON.parse(File.readlines(t.peer('c-main', '.sessions')).last)
  t.check(session['resumed'] && session['thread'] == c_thread, 'c-main resumed its own session after the restart', session)

  # 7. The Agents view remembered: m2 and m1 come back without the N:M:K view being opened.
  counts = -> { %w[m1 m2 m3 n1 c-main].to_h { |id| [id, t.pids(id).size] } }
  before = counts.call
  t.stop
  t.start('agents')
  restored.call(before['m2'] + 1)
  t.wait_for('m1 back in the Agents view') { t.pids('m1').size == before['m1'] + 1 }
  sleep 1
  t.check(!t.nmk_shown?, 'the Agents view stays')
  t.check(counts.call == before.merge('m1' => before['m1'] + 1, 'm2' => before['m2'] + 1), 'only M with work start', counts.call)
  puts 'ok Agents view: the M with work come back by themselves, the view stays, m3, N and main dialogue not started'

  # The lease gate not passed: nothing starts.
  t.stop
  agents_md = File.join(t.workspace, 'AGENTS.md')
  settled = File.read(agents_md)
  File.write(agents_md, "# Rules\n")
  before = counts.call
  t.start('agents')
  sleep 4
  t.check(counts.call == before, 'no agent before the lease gate passed', counts.call)
  t.stop
  File.write(agents_md, settled)

  # No M with work (all closed, nothing unread; only the stopped m3 has an open change).
  edited = t.ledger
  edited['changes'].each { |id, one| one['landed_at'] = 2 unless id == 'c8' }
  edited.delete('mail')
  File.write(t.ledger_path, JSON.pretty_generate(edited))
  # The overview's own rows (gsdv open / close, a change's phase) are no work.
  events = -> { t.events.reject { |row| %w[open close phase].include?(row['ev']) }.size }
  events_before = events.call
  t.start('agents')
  sleep 4
  t.check(counts.call == before && events.call == events_before, 'nothing starts without work', t.events.last(3))
  t.stop
  # A workspace that never used NMK: no ledger, no journal.
  FileUtils.rm_rf(File.dirname(t.ledger_path))
  t.start('agents')
  sleep 4
  t.check(counts.call == before && !File.exist?(t.ledger_path) && !File.exist?(t.events_path), 'NMK not started without a ledger')
  puts 'ok Agents view: nothing starts before the lease gate passed, without work or without a ledger'
end

one_change = {branches: {repos: {'' => 'main'}},
              changes: {'c1' => {ns: 'main', m: 'm1', node: 'workspace#p001', text: 'look', at: 1, branch: 'nmk/main/c1'}}}

# 8. Git identity: no user.name / user.email anywhere (an empty global config of the run).
global = File.join(Dir.mktmpdir('gsdv-nmk-gitconfig-', '/tmp'), 'gitconfig')
File.write(global, '')
begin
  ledger = {agents: {'m1' => {ns: 'main', role: 'm', label: 'dev'}}, serials: {change: 1, m: 1}}.merge(one_change)
  NmkV2Tui.run('identity', ledger, 'GIT_CONFIG_GLOBAL' => global, 'GIT_CONFIG_NOSYSTEM' => '1') do |t|
    %w[user.name user.email].each { |key| system('git', '-C', t.workspace, 'config', '--unset', key) || raise("unset #{key}") }
    t.start
    t.open('c-main')
    text = t.wait_for('m1 marked') { (out = t.status).include?('没有 git 身份') && out }
    t.check(text.scan('没有 git 身份').size == 1 && text.include?('git config --global user.name') &&
            text.include?('git config --global user.email') && !text.include?('m start m1'), 'the reason and the fix, once', text)
    row = t.run('c-main', ['m', 'start', 'm1'])
    t.check(row['status'] != 0 && row['err'].include?('git config --global user.name'), 'm start is refused with the fix', row)
    sleep 2
    t.check(t.pids('m1').empty? && (t.ledger['mail'] || []).empty?, 'm1 held: no process, no mail', t.ledger['mail'])
    File.write(global, "[user]\n\tname = Fixture\n")
    t.wait_for('only user.email missing') do
      out = t.status
      out.include?('user.email') && !out.include?('user.name')
    end
    t.check(t.pids('m1').empty?, 'm1 still held')
    File.write(global, "[user]\n\tname = Fixture\n\temail = fixture@example.test\n")
    t.wait_for('m1 starts by itself') { t.pids('m1').size == 1 }
    out = t.status
    t.check(!out.include?('没有 git 身份'), 'the mark is gone', out)
    # Lost while m1 runs: its K gets no worktree to work in, with the reason.
    File.write(global, '')
    row = t.run('m1', ['declare', 'k1', 'c1'])
    t.check(row['out'].include?('git config --global user.name'), 'no worktree without an identity', row)
    t.check(!File.exist?(File.join(File.dirname(t.ledger_path), 'worktrees', 'c1')), 'no worktree made')
    File.write(global, "[user]\n\tname = Fixture\n\temail = fixture@example.test\n")
    row = t.run('m1', ['declare', 'k1', 'c1'])
    t.check(row['out'].include?('（新建）'), 'the worktree once it is set', row)
  end
ensure
  FileUtils.rm_rf(File.dirname(global))
end
puts 'ok git identity: m1 held with the reason and the fix, started by itself once set; no worktree without it'

# 9. 没连上: m1 (Codex) and n2 (Claude) held by a dialog.
ledger = {agents: {'m1' => {ns: 'main', role: 'm', label: 'dev'}, 'n2' => {ns: 'main', role: 'n', label: 'api'}},
          serials: {change: 1, m: 1, n: 2}}.merge(one_change)
NmkV2Tui.run('connect', ledger, 'GSDV_NMK_CONNECT_TIMEOUT_SECS' => '3', roles: {talk: 'claude'}) do |t|
  dialogs = %w[m1 n2].to_h { |id| [id, File.join(t.peers, "dialog-#{id}")] }
  dialogs.each_value { |path| File.write(path, "Do you trust the files in this folder?\n") }
  t.start
  t.wait_for('m1 at its dialog') { File.exist?(t.peer('m1', '.dialog')) }
  t.wait_for('n2 at its dialog', 60) { t.show('n2'); sleep 1; File.exist?(t.peer('n2', '.dialog')) }
  t.open('c-main')
  text = t.wait_for('m1 and n2 marked') { (out = t.status).scan('没连上').size == 2 && out }
  t.check(text.include?('打开 m1 的终端处理') && text.include?('打开 n2 的终端处理'), 'both named', text)
  t.check(t.events('not_ready').map { |row| row['agent'] }.sort == %w[m1 n2], 'journaled once each', t.events('not_ready'))
  dialogs.each_value { |path| File.delete(path) }
  t.wait_for('marks cleared') { !t.status.include?('没连上') }
end
# n1 (Codex) registers at its first turn: it waits for the user, no dialog holds it.
ledger = {agents: {'n1' => {ns: 'main', role: 'n', label: 'ui'}}, serials: {n: 1}}
NmkV2Tui.run('waiting', ledger, 'GSDV_NMK_CONNECT_TIMEOUT_SECS' => '3') do |t|
  t.start
  t.open('n1')
  t.open('c-main')
  sleep 5
  text = t.status
  t.check(t.rows('n1', '.hooks').empty? && !text.include?('没连上') && t.events('not_ready').empty?, 'n1 waits for the user: not marked', text)
end
puts 'ok 没连上: an M and a Claude N held by a dialog are marked and cleared once registered; a waiting Codex N is not'

# 10. The settings name another CLI than the recorded session's: the start hands m1 over, and does
# so again until a new session registered; only then does it replace the recorded one.
ledger = {agents: {'m1' => {ns: 'main', role: 'm', label: 'dev', sessions: {codex: M2_THREAD}, session_providers: {codex: 'acme'}}},
          serials: {change: 1, m: 1}}.merge(one_change)
NmkV2Tui.run('handover', ledger, roles: {m: 'claude'}) do |t|
  File.write(t.peer('m1', '.no-session'), '')
  [1, 2].each do |start|
    t.start
    t.wait_for("m1 started (start #{start})") { t.pids('m1').size == start }
    t.saved('one unread mail of the handover') do |l|
      mail = (l['mail'] || []).select { |row| row['kind'] == 'resume' }
      mail.size == 1 && mail[0]['text'] == "m1 换了供应商（codex → claude），这是新会话：之前的对话和 K 都不在了。\n你自己之前做过什么：`\"${GSDV_BIN:-gsdv}\" nmk history`。"
    end
    t.check(!t.argv('m1').include?('--resume'), 'a new Claude session', t.argv('m1'))
    m1 = t.ledger.dig('agents', 'm1')
    t.check(m1['sessions'] == {'codex' => M2_THREAD} && m1['former'].nil?, 'nothing registered: the recorded session stays', m1)
    t.stop
  end
  File.delete(t.peer('m1', '.no-session'))
  t.start
  t.wait_for('m1 started (start 3)') { t.pids('m1').size == 3 }
  t.saved('the recorded session is the former one') do |l|
    m1 = l.dig('agents', 'm1')
    m1['sessions'].keys == ['claude'] && m1['former'] == {'cli' => 'codex', 'session' => M2_THREAD}
  end
end
puts 'ok another CLI in the settings: handed over at the start, the old session kept until a new one registered'
puts 'PASS nmk_lifecycle'
RUBY
