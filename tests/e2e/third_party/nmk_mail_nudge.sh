#!/bin/sh
# NMK v2 nudges (docs/nmk-v2.md §4, pitfalls scenarios 1-4) through the real TUI with the fake
# provider v2, from gsdv's own facts only. Unread mail: 50 mails within a second give one nudge,
# reading and one more mail one more, mail read in time none, a busy M one all the same; a failed
# `codex queue` is retried once an interval later; Codex through `codex queue`, Claude through its
# inbox socket (registered by its first command when no SessionStart was reported); what the M
# reports of itself (OSC 7501: working, waiting for the user, failed, a K below it) shows in `status`
# and in its row, one turn whatever happens inside it, and ends with its process; N and the main dialogue get no input from
# gsdv; no /tmp/gsdv message files. Read mail of cancelled changes leaves ledger.json and stays
# readable in `log C`. Quiet: no command of the M or its K for a while and work of its own left
# gives the todo text (「看看 inbox」 when only mail is left), at most one per interval. Mail a
# stopped K waits for (a failed test, the answer to its question) is nudged at once, other mail
# after the wait.
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')

ledger = {agents: {'n1' => {ns: 'main', role: 'n', label: 'ui'},
                   'm1' => {ns: 'main', role: 'm', label: 'codex'}},
          # Mail is made by cancelling an open change of m1, one mail each (so gsdv starts it by itself).
          changes: (1..70).to_h { |i| ["c#{i}", {ns: 'main', m: 'm1', node: "shop#p1/t1/s#{i}", text: "s#{i}", at: 1, branch: "nmk/main/c#{i}"}] },
          serials: {change: 70, n: 1, m: 1}}
tmp_gsdv = File.exist?('/tmp/gsdv') ? File.mtime('/tmp/gsdv') : nil

NmkV2Tui.run('nudge', ledger, 'GSDV_NMK_PARK_AFTER_SECS' => '600', 'GSDV_NMK_MAIL_NUDGE_SECS' => '2') do |t|
  nudges = ->(id) { t.rows(id, '.nudges') }
  attempts = ->(id) { t.events('nudge').select { |row| row['agent'] == id } }
  open = {'m1' => (51..70).to_a}
  submit = lambda do |m, text|
    row = t.run('c-main', ['cancel', "c#{open.fetch(m).shift}", text])
    t.check(row['status'].zero?, "mail to #{m}", row)
  end
  # Wait until `id` has `count` nudges, then make sure no more come for `settle` seconds.
  exactly = lambda do |id, count, settle = 2|
    t.wait_for("#{id}: #{count} nudges") { nudges.call(id).size >= count }
    sleep settle
    t.check(nudges.call(id).size == count, "#{id}: exactly #{count} nudges", nudges.call(id))
  end

  t.start
  t.open('c-main')
  t.open('n1')
  # Their first prompt is the nudge (in flight until `inbox`).
  t.wait_for('m1 first prompt') { t.rows('m1', '.inputs').any? { |row| row['via'] == 'argv' } }
  t.check(t.run('m1', ['inbox'])['status'].zero?, 'm1 inbox')
  t.show('c-main')

  # 1. 50 mails within a second: one nudge. Read, one more mail: one more.
  started = Process.clock_gettime(Process::CLOCK_MONOTONIC)
  long = "r7 #{'长' * 400} 末尾"
  batch = (1..50).map { |i| {argv: ['cancel', "c#{i}", i == 7 ? long : "r#{i}"]} }
  rows = t.run('c-main', batch)
  took = Process.clock_gettime(Process::CLOCK_MONOTONIC) - started
  t.check(rows.size == 50 && rows.all? { |row| row['status'].zero? }, '50 mails', rows.reject { |row| row['status'].zero? })
  exactly.call('m1', 1)
  before = t.saved('50 mails in ledger.json') { |l| l['mail'].to_a.count { |mail| mail['m'] == 'm1' } == 50 } && File.size(t.ledger_path)
  t.check(nudges.call('m1').first['via'] == 'queue' && nudges.call('m1').first['text'].include?('看看 inbox'), 'Codex nudge via codex queue', nudges.call('m1'))
  row = t.run('m1', ['--json', 'inbox'])
  t.check(JSON.parse(row['out'])['mail'].size == 50, 'm1 reads the 50', row)
  # Read mail of closed changes leaves the ledger; the journal has it in full.
  t.saved('the 50 read mails left ledger.json') { |l| l['mail'].to_a.none? { |mail| mail['m'] == 'm1' } }
  t.check(File.size(t.ledger_path) < before - 10_000, 'ledger.json shrank', [before, File.size(t.ledger_path)])
  row = t.run('c-main', ['log', 'c7', '-n', '100'])
  t.check(row['status'].zero? && row['out'].include?(long), 'log c7 has the full text', row)
  exactly.call('m1', 1)
  submit.call('m1', 'one more')
  exactly.call('m1', 2)
  puts "ok 50 mails in #{took.round(2)} s -> 1 nudge; read + 1 mail -> 1 more"

  # 2. Mail read in time: no nudge. A busy M with old unread mail gets one (its CLI queues it).
  t.run('m1', ['inbox'])
  submit.call('m1', 'read at once')
  t.run('m1', ['inbox'])
  exactly.call('m1', 2, 3)
  t.trigger('m1', '.busy', '6')
  t.wait_for('m1 busy') { t.busy?('m1') }
  submit.call('m1', 'while busy')
  t.wait_for('nudged while busy', 5) { nudges.call('m1').size == 3 }
  t.check(!File.exist?(t.peer('m1', '.busy-done')), 'the nudge did not wait for the turn to end')
  t.wait_for('m1 turn over') { File.exist?(t.peer('m1', '.busy-done')) }
  exactly.call('m1', 3)
  puts 'ok mail read in time: no nudge; busy M: one nudge all the same'

  # 3. A failed codex queue counts as not sent: one retry, no storm.
  t.run('m1', ['inbox'])
  failed_before = attempts.call('m1').count { |row| !row['ok'] }
  t.trigger('m1', '.queue-error', 'queue boom')
  submit.call('m1', 'fails once')
  submit.call('m1', 'no retry storm')
  exactly.call('m1', 4)
  failed, retried = attempts.call('m1').last(2)
  t.check(!failed['ok'] && retried['ok'] && retried['at'] - failed['at'] >= 1800 &&
          attempts.call('m1').count { |row| !row['ok'] } == failed_before + 1, 'one failure, one retry an interval later', attempts.call('m1'))
  puts 'ok failed nudge: retried once, an interval later'

  # 5. N and the main dialogue got nothing from gsdv; no /tmp/gsdv message files.
  %w[c-main n1].each do |id|
    t.check(t.rows(id, '.inputs').none? { |row| row['via'] != 'terminal' } && nudges.call(id).empty?, "#{id} got no input from gsdv", t.rows(id, '.inputs'))
  end
  dirs = Dir.glob(File.join(t.run_dir, '**', 'gsdv')).select { |path| File.directory?(path) }
  t.check(dirs.empty?, 'no gsdv message dir under TMPDIR', dirs)
  now = File.exist?('/tmp/gsdv') ? File.mtime('/tmp/gsdv') : nil
  t.check(now == tmp_gsdv, '/tmp/gsdv untouched', [tmp_gsdv, now])
  puts 'ok N and main dialogue: 0 inputs from gsdv; no /tmp/gsdv'
end

# 4. A Claude M: nudge through its inbox socket; its reported states, a K inside its turn. m7 reported
# no SessionStart.
work = ->(m, extra = {}) { {ns: 'main', m: m, node: "shop#p1/t1/#{m}", text: m, at: 1, branch: "nmk/main/#{m}"}.merge(extra) }
ledger = {agents: %w[m2 m7].to_h { |m| [m, {ns: 'main', role: 'm', label: m}] },
          changes: {'c1' => work.call('m2'), 'c2' => work.call('m2'), 'c3' => work.call('m2'), 'c7' => work.call('m7')},
          serials: {change: 7, m: 7}}
NmkV2Tui.run('claude', ledger, 'GSDV_NMK_PARK_AFTER_SECS' => '600', 'GSDV_NMK_MAIL_NUDGE_SECS' => '2', roles: {m: 'claude'}) do |t|
  nudges = ->(id) { t.rows(id, '.nudges') }
  File.write(t.peer('m7', '.no-session'), '')
  t.start
  t.open('c-main')
  %w[m2 m7].each { |id| t.wait_for("#{id} first prompt") { t.rows(id, '.inputs').any? { |row| row['via'] == 'argv' } } }
  t.check(t.run('m2', ['inbox'])['status'].zero?, 'm2 inbox')
  submit = ->(change, text) { t.check(t.run('c-main', ['cancel', change, text])['status'].zero?, "mail for #{text}") }
  exactly = lambda do |id, count|
    t.wait_for("#{id}: #{count} nudges") { nudges.call(id).size >= count }
    sleep 2
    t.check(nudges.call(id).size == count, "#{id}: exactly #{count} nudges", nudges.call(id))
  end
  submit.call('c1', 'for claude')
  exactly.call('m2', 1)
  t.check(nudges.call('m2').first['via'] == 'inbox', 'Claude nudge via the inbox socket', nudges.call('m2'))
  t.run('m2', ['inbox'])
  t.wait_for('m2 idle') { !t.busy?('m2') }
  submit.call('c2', 'while K works')
  exactly.call('m2', 2)
  puts 'ok Claude: inbox socket'

  # Print OSC 7501 reports as m2, then return its row of `status` and of the M tab.
  report = lambda do |*bodies|
    File.delete(t.peer('m2', '.status-done')) if File.exist?(t.peer('m2', '.status-done'))
    t.trigger('m2', '.status', bodies.map { |body| "#{body}:app=claude-code" }.to_json)
    t.wait_for('m2 reported') { File.exist?(t.peer('m2', '.status-done')) }
    row = t.status[/M m2「m2」\S+/]
    [row, t.screen[/(\S) m2 · m2/, 1]]
  end
  edges = -> { t.events.select { |row| row['agent'] == 'm2' && %w[busy idle].include?(row['ev']) }.map { |row| row['ev'] } }
  t.run('m2', ['inbox'])
  t.wait_for('m2 idle again') { !t.busy?('m2') }
  before = edges.call.size
  t.tab('main', 'M')
  {['state=working'] => ['在跑·忙', '◐'],
   ['state=blocked:kind=permission'] => ['在跑·等用户', '?'],
   ['state=working', 'state=blocked:kind=question:id=k1'] => ['在跑·等用户', '?'],
   # The K is over, then the M: still the one turn that began with the first report.
   ['state=clear:id=k1'] => ['在跑·忙', '◐'],
   ['state=error'] => ['在跑·上一轮出错', '!'],
   ['state=idle'] => ['在跑·空闲', '●']}.each do |bodies, (words, glyph)|
    row, shown = report.call(*bodies)
    t.check(row&.end_with?(words) && shown == glyph, "m2 after #{bodies.join(', ')}", [row, shown, t.screen])
  end
  t.check(edges.call.drop(before) == %w[busy idle], 'one turn through working, waiting and a K below it', edges.call.drop(before))
  # Its process ends in a turn: no state survives it.
  report.call('state=working')
  Process.kill('KILL', t.pids('m2').last)
  t.wait_for('m2 idle after its end') { !t.busy?('m2') }
  t.check(t.status[/M m2「m2」\S+/].end_with?('未运行'), 'm2 is not running', t.screen)
  puts 'ok states: busy, waiting for the user, failed and idle told apart; one turn; none after the exit'

  # A Claude command registers the session and its socket when no SessionStart did.
  t.check(t.events('session').none? { |row| row['agent'] == 'm7' }, 'm7 reported no session')
  t.check(t.run('m7', ['inbox'])['status'].zero?, 'm7 inbox')
  own = JSON.parse(File.readlines(t.peer('m7', '.sessions')).last)['thread']
  t.saved('m7 session from its command') { |l| l.dig('agents', 'm7', 'sessions', 'claude') == own }
  nested = {argv: ['whoami'], env: {CLAUDE_CODE_SESSION_ID: '22222222-2222-4222-a222-222222222222', CLAUDE_CODE_MESSAGING_SOCKET: '/tmp/none.sock'}}
  t.check(t.run('m7', nested)['status'].zero?, 'a nested claude runs a command')
  t.check(t.run('c-main', ['cancel', 'c7', '不做了'])['status'].zero?, 'mail for m7')
  t.wait_for('m7 nudged through its socket', 10) { t.rows('m7', '.nudges').any? { |row| row['via'] == 'inbox' } }
  t.check(t.ledger.dig('agents', 'm7', 'sessions', 'claude') == own, 'a nested claude does not replace the session', t.ledger['agents']['m7'])
  puts 'ok Claude: a command registers session and socket; a nested claude replaces neither'
end

# 6. The quiet nudge (5 s here instead of 30 min, unread mail 2 s instead of 30): no command of the
# M or its K for that long, and work of its own left; also after a nudge that was lost.
# m1, m2: an open change without a K; m3: its change waits; m4: only unread mail, its nudge lost;
# m5: read its document change, never ran `start`; m6: its step waits for m5's; m8: its K keeps
# running commands; m7: its K asked and stopped without `depend`.
wait = {blocks: [{id: 7, action: 'work', reason: '等', since: 1, waits_for: [{question: 'd1'}]}]}
agents = (1..8).to_h { |i| ["m#{i}", {ns: 'main', role: 'm', label: "m#{i}"}] }
ledger = {agents: agents,
          changes: {'c1' => work.call('m1'), 'c2' => work.call('m2'), 'c3' => work.call('m3', wait),
                    'c7' => work.call('m7'), 'c8' => work.call('m8')},
          declarations: {'m7' => {'k1' => ['c7']}},
          mail: [{seq: 1, m: 'm4', kind: 'answer', text: 'd9 answered', at: 1},
                 {seq: 2, m: 'm5', kind: 'doc_change', text: 'aaaaa1 is new', at: 1}],
          questions: {'d1' => {ns: 'main', asker: {role: 'm', id: 'm3'}, kind: {kind: 'ask'}, text: '?', at: 1, state: {state: 'pending'}},
                      'd2' => {ns: 'main', asker: {role: 'k', m: 'm7', label: 'k1'}, kind: {kind: 'ask'}, change: 'c7', text: '??', at: 1, state: {state: 'pending'}}},
          branches: {repos: {'' => 'main'}}, doc_owner: {'workspace#p001/t001/aaaaa1' => 'm5', 'workspace#p001/t001/bbbbb2' => 'm6'},
          serials: {change: 8, question: 2, m: 8, mail: 2}}
NmkV2Tui.run('quiet', ledger, 'GSDV_NMK_PARK_AFTER_SECS' => '600', 'GSDV_NMK_MAIL_NUDGE_SECS' => '2', 'GSDV_NMK_QUIET_NUDGE_SECS' => '5') do |t|
  sent = ->(id, quiet) { t.events('nudge').select { |row| row['agent'] == id && row['quiet'] == quiet } }
  t.add_files('gsdv-spec/ps/p001.shop/t001.task-shop.md' => <<~MD)
    # shop

    先 [1] 再 [2]。

    ## [ ]aaaaa1 导出

    导出。

    ### 需要验证如下
    #### 导出 case
    可用。

    ## [ ]bbbbb2 退款

    退款。

    ### 需要验证如下
    #### 退款 case
    可用。

    ## References
    [1] workspace#aaaaa1
    [2] workspace#bbbbb2（前置：[1]）
  MD
  t.start
  %w[m1 m2 m3 m4 m5 m7 m8].each do |id|
    t.wait_for("#{id} started by gsdv", 60) { t.rows(id, '.inputs').any? { |row| row['via'] == 'argv' } }
  end
  t.open('m6')
  t.open('c-main')
  %w[m3 m5 m6 m7].each { |id| t.check(t.run(id, ['inbox'])['status'].zero?, "#{id} inbox") }

  # m8's K runs a command every 1.5 s for longer than the interval.
  before = sent.call('m8', true).size
  6.times { t.run('m8', {argv: ['whoami'], as: 'k1'}); sleep 1.5 }
  t.check(sent.call('m8', true).size <= before + 1 && sent.call('m8', true).drop(before).none? { |row| row['at'] > Time.now.to_f * 1000 - 7000 },
          'no quiet nudge while its K runs commands', sent.call('m8', true))
  t.wait_for('m8 nudged once its K went quiet', 15) { sent.call('m8', true).any? { |row| row['at'] > Time.now.to_f * 1000 - 3000 } }

  todo = "你闲了一阵，名下还有没做完的：运行 `\"${GSDV_BIN:-gsdv}\" nmk todo` 看一遍，没人做的派出去，派了没回话的 K 问一句进度；有未读先看 inbox。"
  %w[m1 m2 m5].each do |id|
    t.wait_for("#{id} quiet nudge", 20) { sent.call(id, true).any? }
    t.check(sent.call(id, true).all? { |row| row['text'] == 'todo' } && t.rows(id, '.nudges').any? { |row| row['text'] == todo },
            "#{id} gets the todo text", {received: t.rows(id, '.nudges'), journal: sent.call(id, true)})
  end
  t.wait_for('m4 nudged again for its unread mail', 20) { sent.call('m4', true).any? }
  t.check(sent.call('m4', true).all? { |row| row['text'] == 'inbox' }, 'only mail is left: the inbox text', sent.call('m4', true))
  # The todo text says nothing about mail: new mail still gets its own nudge.
  t.run('m2', ['inbox'])
  before = sent.call('m2', false).size
  t.check(t.run('c-main', ['cancel', 'c2', '不做了'])['status'].zero?, 'new mail for m2')
  t.wait_for('m2 nudged for it', 5) { sent.call('m2', false).size == before + 1 }
  t.wait_for('m1 nudged once more', 20) { sent.call('m1', true).size >= 2 }
  gaps = %w[m1 m4 m5].to_h { |id| [id, sent.call(id, true).map { |row| row['at'] }.each_cons(2).map { |a, b| b - a }] }
  t.check(gaps.values.flatten.all? { |gap| gap >= 4900 }, 'at most one per interval', [gaps, t.events('nudge').reject { |row| row['ok'] }])
  %w[m3 m6 m7].each { |id| t.check(sent.call(id, true).empty?, "#{id} only waits: nothing", sent.call(id, true)) }
  before = sent.call('m7', false).size
  t.check(t.run('c-main', ['answer', 'd2', '好'])['status'].zero?, 'd2 answered')
  t.wait_for('m7 told to wake its K', 5) { sent.call('m7', false).size == before + 1 }
  t.run('m7', ['inbox'])
  t.wait_for('answered, c7 is work again', 20) { sent.call('m7', true).any? }
  t.check(t.events('spin').empty?, 'the nudges are input, not a spin', t.events('spin'))

  # The user pauses the workspace: every M ends and none starts, so nothing is nudged; resumed, the
  # M's with work come back and read what came meanwhile.
  t.nmk_menu('Pause workspace')
  t.find_text('Pause this workspace?')
  t.keys('Enter')
  t.saved('paused') { |l| l.dig('environment_pause', 'reported_by') == 'user' }
  all = %w[m1 m2 m8].to_h { |id| [id, t.pids(id)] }
  t.wait_for('every M ended') { all.values.none? { |pids| t.alive?(pids.last) } }
  sleep 1 # a nudge handed over before the pause is journaled by now
  before = t.events('nudge').size
  t.check(t.run('c-main', ['cancel', 'c8', '不做了'])['status'].zero?, 'mail while paused')
  sleep 7
  t.check(t.events('nudge').size == before, 'silent while paused', t.events('nudge').drop(before))
  t.check(all.all? { |id, pids| t.pids(id) == pids }, 'no M starts while paused, not even for new mail', all)
  t.click_text('Confirm resume')
  t.wait_for('m8 comes back once resumed', 15) { t.pids('m8').size > all['m8'].size }
  puts 'ok paused by the user: every M ends, none starts; resumed: they come back'
  puts 'ok quiet: work of its own or unread mail -> nudged once per interval; not while its K runs commands or it only waits'
end

# 7. Mail a stopped K waits for does not wait (ordinary mail: 12 s here). m1 has k1 on c1, whose
# test fails, and k2 on c2, which asked d1 (the item the user opened); c3 makes ordinary mail.
step = ->(change, node) { {ns: 'main', m: 'm1', node: "workspace#p001/t001/#{node}", text: node, at: 1, branch: "nmk/main/#{change}"} }
ledger = {ns: {main: {label: 'Main'}},
          agents: {'m1' => {ns: 'main', role: 'm', label: 'work'}},
          changes: {'c1' => step.call('c1', 'aaaaa1'), 'c2' => step.call('c2', 'bbbbb2'), 'c3' => step.call('c3', 'ccccc3')},
          declarations: {'m1' => {'k1' => ['c1'], 'k2' => ['c2']}},
          questions: {'d1' => {ns: 'main', asker: {role: 'k', m: 'm1', label: 'k2'}, kind: {kind: 'ask'}, change: 'c2',
                               text: '全额还是部分？', at: 1, state: {state: 'pending'}}},
          branches: {repos: {'' => 'main'}}, doc_owner: {'workspace#p001' => 'm1'},
          serials: {change: 3, question: 1, m: 1}}
NmkV2Tui.run('urgent', ledger, 'GSDV_NMK_PARK_AFTER_SECS' => '600', 'GSDV_NMK_MAIL_NUDGE_SECS' => '12') do |t|
  t.add_files('gsdv-spec/ps/p001.shop/t001.task-shop.md' => %w[aaaaa1 bbbbb2 ccccc3].map { |id|
    "## [ ]#{id} 做 #{id}\n\n做。\n\n### 需要验证如下\n#### 可用 case {##{id[0]}001}\n可用。\n"
  }.unshift("# shop\n").join("\n"))
  sent = -> { t.events('nudge').select { |row| row['agent'] == 'm1' && row['ok'] } }
  # The nudge after the first `count` ones, and how long after `at` (ms) it came.
  delay = lambda do |count, at, what, seconds|
    t.wait_for(what, seconds) { sent.call.size > count }
    sent.call[count]['at'] - at
  end
  t.start
  t.wait_for('m1 started', 60) { t.rows('m1', '.inputs').any? { |row| row['via'] == 'argv' } }
  t.open('c-main')
  t.check(t.run('m1', ['inbox'])['status'].zero?, 'm1 inbox')
  row = t.run('m1', {argv: ['--json', 'worktree', 'c1'], as: 'k1'})
  tree = JSON.parse(row['out'])['path']
  t.check(system(t.git_env, 'git', '-C', tree, 'commit', '-q', '--allow-empty', '-m', 'work'), 'k1 commits in its tree')

  # Twice in a row: a second failure right after the M read the first does not wait either.
  2.times do |round|
    before = sent.call.size
    row = t.run('m1', {argv: ['result', 'done', '--case', 'a001', '--run', 'false', '--change', 'c1'], as: 'k1'})
    t.check(row['status'].zero?, 'result accepted for its gate', row)
    failed = t.wait_for('the gate failed') { t.events('verify').select { |r| r['verdict'] == 'failed' }[round] }
    took = delay.call(before, failed['at'], "m1 nudged for failure #{round + 1}", 8)
    t.check(took < 4000, 'a failed test is nudged at once', took)
    t.check(t.run('m1', ['inbox'])['out'].include?('[验证失败]'), 'm1 reads whom to wake')
  end
  before = sent.call.size
  row = t.run('c-main', ['answer', 'd1', '全额'])
  t.check(row['status'].zero?, 'answer d1', row)
  took = delay.call(before, Time.now.to_f * 1000, 'm1 nudged for the answer', 8)
  t.check(took < 4000, 'the answer to a K is nudged at once', took)
  # At most one until the M reads: another urgent mail adds none.
  before = sent.call.size
  t.run('m1', {argv: ['result', 'done', '--case', 'a001', '--run', 'false', '--change', 'c1'], as: 'k1'})
  t.wait_for('the third failure') { t.events('verify').count { |r| r['verdict'] == 'failed' } == 3 }
  sleep 3
  t.check(sent.call.size == before, 'one nudge until inbox', sent.call)
  t.run('m1', ['inbox'])
  before = sent.call.size
  at = Time.now.to_f * 1000
  t.check(t.run('c-main', ['cancel', 'c3', '不做了'])['status'].zero?, 'ordinary mail')
  took = delay.call(before, at, 'm1 nudged for ordinary mail', 25)
  t.check(took >= 11_000, 'ordinary mail still waits', took)
  puts 'ok a failed test and the answer to a K: nudged at once, one until inbox; ordinary mail waits'
  puts 'PASS nmk_mail_nudge'
end
RUBY
