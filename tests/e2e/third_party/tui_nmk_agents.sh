#!/bin/sh
# Role settings and what saving them restarts, per-agent restart / new session / stop, the pause
# by hand and the list keys of the TUI NMK view, through the real TUI with the fake provider v2.
# Behaviour is asserted on the launch arguments, sessions and processes of the fake agents, the
# store, the ledger and the journal:
#   1. saving role settings that change nothing for a running agent asks nothing; a changed model
#      asks once: cancel saves nothing, confirm restarts the busy m1 in its session;
#   2. m1 on another Codex provider, then on Claude, then back: each asks and says that the
#      conversation does not go on, starts a new session and writes one mail that names the K with
#      open changes; `history` and `--as kNN history` print the former conversation of a Codex and
#      of a Claude record file, paged; a K that never talked in between keeps its older one; another
#      Claude profile resumes the session; New session by hand forgets; Restart and Stop of the row;
#   3. the main dialogue and N share a setting: both hand over with a first prompt, the item in
#      focus is still answered; a parked N takes the new CLI at its next start;
#   4. the keyboard menu (`m`) on the NS stops its main dialogue;
#   5. the pause by hand: asks, ledger and journal, Confirm resume lifts it;
#   6. ages on 待确认 items and changes; End / PageUp / Home reach items scrolled out of view;
#   7. a click on a path in an agent's terminal opens the document;
#   8. no git identity (reason and command), 没连上 (an M, the main dialogue) and a target branch
#      behind its remote show in the tab until solved.
# Example: tests/e2e/third_party/tui_nmk_agents.sh [path/to/gsdv]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')
require File.expand_path('tests/e2e/fixtures/nmk_transcripts.rb')

NOW = (Time.now.to_f * 1000).to_i
ask = lambda do |i|
  {ns: 'main', asker: {role: 'm', id: 'm1'}, kind: {kind: 'ask'}, text: "question #{i}?",
   at: NOW - 12 * 60_000 - 5_000, state: {state: 'pending'}}
end
LEDGER = {
  agents: {'n1' => {ns: 'main', role: 'n', label: 'ui'}, 'm1' => {ns: 'main', role: 'm', label: 'alpha'}},
  changes: (3..5).to_h { |i| ["c#{i}", {ns: 'main', m: 'm1', node: "shop#p1/t1/s#{i}", text: "s#{i}", at: 1, branch: "nmk/main/c#{i}"}] }
                 .tap { |changes| changes['c5'][:landed_at] = 2 },
  # k15 has no open change left.
  declarations: {'m1' => {'k13' => ['c3'], 'k14' => ['c4'], 'k15' => ['c5']}},
  questions: (1..40).to_h { |i| ["d#{i}", ask.call(i)] },
  serials: {change: 5, n: 1, m: 1, question: 40}
}

NmkV2Tui.run('tui-nmk-agents', LEDGER) do |t|
  FileUtils.mkdir_p(File.join(t.run_dir, 'home', '.gsdv', 'claudes'))
  File.write(File.join(t.run_dir, 'home', '.gsdv', 'claudes', 'work.json'), '{}')
  t.add_files('docs/guide.md' => "# guide\n\nopened from the terminal\n")
  # The fake agent's last launch: {"thread", "resumed"}.
  last_session = ->(id) { JSON.parse(File.readlines(t.peer(id, '.sessions')).last) }
  kind = ->(id) { t.events('start').reverse.find { |row| row['agent'] == id }['provider'] }
  # Wait for launch number `count` of `id` with its facts written, and return its argv.
  launched = lambda do |id, count|
    t.wait_for("#{id} launch #{count}", 40) do
      t.pids(id).size == count && File.readlines(t.peer(id, '.sessions')).size == count
    end
    t.argv(id)
  end
  # Open the menu at `id`'s ⋯ and pick `label`; `confirm` answers the question it asks.
  pick = lambda do |id, label, confirm|
    t.keys('F7')
    t.tab('main', id.start_with?('n') ? 'N' : 'M')
    _, y, line = t.find_text(/ #{id} · /)
    t.click(t.cells(line[0, line.index('⋯')]) + 1, y)
    t.click_text(label, offset: 1)
    next unless confirm
    t.find_text(confirm)
    t.keys('Enter')
  end
  # Open the form of `role` ('M' or 'N') of NS Main: its submenu, then the entry.
  form = lambda do |role|
    t.keys('F7')
    t.nmk_menu('Role settings')
    t.click_text(/Main +Global defaults/, offset: 1)
    t.click_text(role == 'M' ? /M: (codex|claude) ·/ : %r{Main dialogue / N: (codex|claude) ·}, offset: 1)
    t.find_text('empty inherits')
  end
  # The form's fields in Tab order: CLI, then model, effort and provider of Codex, then of Claude.
  store = -> { JSON.parse(File.read(File.join(t.run_dir, 'store.json'))) }
  role = ->(name) { store.call.dig('workspaces', 0, 'nmk_settings', 'ns', 'main', name) || {} }
  # The question a save asks on screen, spaces dropped (it may wrap), or nil.
  question = -> { t.screen.gsub(/[\s│]+/, '')[/Saveandrestart.*?now\?(Newsessionfor.*?goon\.)?/] }
  asked = ->(text) { t.wait_for("the question #{text}") { (now = question.call) && now.include?(text.delete(' ')) && now } }
  resumes = -> { (t.ledger['mail'] || []).select { |row| row['kind'] == 'resume' } }
  # Run a K's command inside m1 and return the thread it ran in.
  as_k = ->(k) { t.run('m1', {'argv' => ['whoami'], 'as' => k}).then { |row| t.check(row['status'].zero?, "#{k} whoami", row); row['thread'] } }
  # `history` of agent `id` (of its K `k`) as [text, what to give --before next].
  history = lambda do |id, k = nil, before = nil|
    row = t.run(id, {'argv' => ['history', *(before ? ['--before', before] : [])], 'as' => k}.compact)
    t.check(row['status'].zero?, "#{id} #{k} history", row)
    t.check(NmkV2Tui::HIDDEN.none? { |word| row['out'].include?(word) }, 'nothing hidden is printed', row['out'])
    [row['out'], row['out'][/history --before (\d+)`/, 1]]
  end

  t.start
  first = launched.call('m1', 1)
  t.check(t.run('m1', ['whoami'])['status'].zero?, 'm1 whoami')
  thread_a = last_session.call('m1')['thread']
  t.saved('m1 session') { |l| l.dig('agents', 'm1', 'sessions', 'codex') == thread_a }
  k13_a, k14_a = %w[k13 k14].map(&as_k)
  t.saved('the threads of both K') { |l| l.dig('agents', 'm1', 'ks') == {'k13' => {'cli' => 'codex', 'session' => k13_a}, 'k14' => {'cli' => 'codex', 'session' => k14_a}} }
  t.check(history.call('m1').first.include?('没有 m1 的上一段对话') && history.call('m1', 'k13').first.include?('没有 m1:k13 的上一段对话'), 'no former conversation yet')

  # 1. Role settings. What a launch would not change is saved without a question.
  t.check(first.each_cons(2).any? { |pair| pair == ['--model', 'gpt-6.2-astra'] }, 'the built-in model first', first)
  form.call('M')
  t.keys('Tab', 'Tab', 'Down', 'Down', 'Down', 'Enter')
  t.wait_for('store: M effort') { role.call('m').dig('codex', 'effort') == 'xhigh' }
  sleep 1
  t.check(question.call.nil? && t.pids('m1').size == 1, 'the built-in effort written out: no question, no restart')
  # Cancel saves nothing.
  form.call('M')
  t.keys('Tab', 'gpt-test', 'Tab', 'Up', 'Up', 'Enter')
  text = asked.call('Save and restart m1 now?')
  t.check(!text.include?('New'), 'the conversation goes on', text)
  t.keys('Escape')
  t.wait_for('the question gone') { question.call.nil? }
  sleep 1.5
  t.check(role.call('m')['codex'] == {'effort' => 'xhigh'} && t.pids('m1').size == 1 && t.alive?(t.pids('m1').last), 'cancel: nothing saved, m1 untouched', role.call('m'))
  # Confirm saves and restarts m1, which is in a turn, in its session.
  t.trigger('m1', '.busy', '60')
  t.wait_for('m1 busy') { t.busy?('m1') }
  form.call('M')
  t.keys('Tab', 'gpt-test', 'Tab', 'Up', 'Up', 'Enter')
  asked.call('Save and restart m1 now?')
  old = t.pids('m1').last
  mails = resumes.call.size
  t.keys('Enter')
  args = launched.call('m1', 2)
  t.wait_for('store: M model') { role.call('m')['codex'] == {'model' => 'gpt-test', 'effort' => 'medium'} }
  t.check(!t.alive?(old), 'the old process is gone before the new one runs')
  t.check(args.each_cons(2).include?(['--model', 'gpt-test']) && args.include?('model_reasoning_effort="medium"'), 'the saved settings', args)
  t.check(last_session.call('m1') == {'thread' => thread_a, 'resumed' => true}, 'the same session', last_session.call('m1'))
  t.saved('the ordinary Resume mail') { resumes.call.size == mails + 1 && resumes.call.last['text'].start_with?('m1 恢复了') && resumes.call.last['text'].include?('k13 → c3') }
  puts 'ok role settings: no difference no question; cancel saves nothing; confirm restarts the busy m1 in its session'

  # 2. M moves to another provider, then another CLI, and back. The record files are the test's.
  said = (1..60).map { |i| t.said('assistant', "m1 entry #{i} #{'填' * 300}") }
  t.codex_record(thread_a, [*t.codex_noise, t.said('user', '先做 A 组'), *said, {type: 'response_item', payload: {type: 'message', role: 'user', blob: 'x' * 5_000_000}},
                            *t.ran('make check', "FAIL: a2\n", 2), t.said('assistant', '长' * 5000), t.said('user', 'm1 最后一句')])
  {'k13' => k13_a, 'k14' => k14_a}.each do |k, thread|
    t.codex_k_record(thread, thread_a, [t.said('assistant', 'm1 entry 1')], [*t.codex_noise, *t.ran('python3 measure.py a1', "a1 offset=4971\n", 0), t.said('assistant', "#{k} 读完 a1")])
  end
  switch = lambda do |keys, asks, launch, change|
    form.call('M')
    t.keys(*keys, 'Enter')
    asked.call(asks)
    t.keys('Enter')
    args = launched.call('m1', launch)
    t.check(!last_session.call('m1')['resumed'], 'a new session', args)
    t.saved('the mail of the handover') { resumes.call.last&.fetch('text')&.include?(change) }
    text = resumes.call.last['text']
    t.check(text.start_with?("m1 换了供应商（#{change}），这是新会话：之前的对话和 K 都不在了。") && text.include?("\nk13 → c3\nk14 → c4\n") &&
            text.include?('nmk --as kNN history` 看它做到哪') && text.include?('你自己之前做过什么：') && !text.include?('k15'), 'the handover mail', text)
    out = t.run('m1', ['inbox'])['out']
    t.check(out.scan('换了供应商').size == 1 && !out.include?('m1 恢复了'), 'm1 reads that mail and no ordinary one', out)
    args
  end
  asks = 'Save and restart m1 now? New session for m1: the conversation does not go on.'
  args = switch.call(['Tab', 'Tab', 'Tab', 'acme'], asks, 3, '默认 → acme')
  t.check(args.include?('model_provider="acme"') && !args.include?('resume'), 'on the new provider', args)
  thread_b = last_session.call('m1')['thread']
  t.saved('A is the former conversation') do |l|
    m1 = l.dig('agents', 'm1')
    m1['sessions'] == {'codex' => thread_b} && m1['session_providers'] == {'codex' => 'acme'} && m1['ks'].nil? &&
      m1['former'] == {'cli' => 'codex', 'session' => thread_a} && m1['former_ks'].transform_values { |at| at['session'] } == {'k13' => k13_a, 'k14' => k14_a}
  end
  text, before = history.call('m1')
  t.check(text.include?('m1 的上一段对话（codex），从旧到新') && text.lines.last(3).join.include?('收到：m1 最后一句') && text.include?('命令：make check') &&
          text.include?("输出：FAIL: a2\n（退出码 2）") && text.include?('…[省略 3000 字]…') && text.bytesize.between?(20_000, 26_000), 'the end of the Codex conversation', text)
  # Paged back to its start, every entry comes once and in order.
  pages = [text]
  while before
    text, before = history.call('m1', nil, before)
    pages.unshift(text)
  end
  t.check(pages.size >= 3 && pages.join.scan(/m1 entry (\d+) /).flatten.map(&:to_i) == (1..60).to_a && pages.first.include?('收到：先做 A 组') && pages.first.include?('前面没有了'), 'paged to the start', pages.map(&:size))
  text, before = history.call('m1', 'k14')
  t.check(text.include?('m1:k14 的上一段对话') && text.include?('输出：a1 offset=4971') && text.include?('说：k14 读完 a1') && !text.include?('m1 entry') && before.nil?, 'k14: its own part only', text)
  puts 'ok Codex provider: one handover mail with the K, history of m1 (paged) and of k14'

  # Only k14 talks in B: the next switch keeps the older k13.
  k14_b = as_k.call('k14')
  t.check(k14_b != k14_a, 'k14 has a new thread')
  t.saved('k14 noted') { |l| l.dig('agents', 'm1', 'ks', 'k14', 'session') == k14_b }
  args = switch.call(%w[Down Down], asks, 4, 'codex → claude')
  t.check(kind.call('m1') == 'claude' && !args.include?('--resume'), 'on Claude', args)
  claude_c = last_session.call('m1')['thread']
  t.saved('k13 of A, k14 of B') do |l|
    m1 = l.dig('agents', 'm1')
    m1['sessions'] == {'claude' => claude_c} && m1.dig('former', 'session') == thread_b && m1['ks'].nil? && m1['former_ks'].transform_values { |at| at['session'] } == {'k13' => k13_a, 'k14' => k14_b}
  end
  t.check(history.call('m1', 'k13').first.include?('k13 读完 a1'), 'k13 still reads its older conversation')
  # Another settings profile of Claude: the same session goes on.
  form.call('M')
  t.keys('Tab', 'Tab', 'Tab', 'Tab', 'Tab', 'Tab', 'Down', 'Enter')
  t.check(!asked.call('Save and restart m1 now?').include?('New'), 'the conversation goes on')
  t.keys('Enter')
  args = launched.call('m1', 5)
  t.check(args.each_cons(2).include?(['--resume', claude_c]) && role.call('m')['claude_provider'] == 'work', 'the Claude session on the new profile', args)
  puts 'ok second switch: k13 keeps its older conversation; a Claude profile resumes the session'

  t.saved('k13 in the Claude session') { |l| l.dig('agents', 'm1', 'ks') == {'k13' => {'cli' => 'claude', 'session' => claude_c}} }
  other = t.claude_ran('"${GSDV_BIN:-gsdv}" nmk --as k131 inbox', '没有新信')
  mine = [t.claude_row('user', '你接替上一个 k13'), *t.claude_ran('"${GSDV_BIN:-gsdv}" nmk --as k13 inbox', [{type: 'text', text: '没有新信。'}]), t.claude_row('assistant', [{type: 'text', text: 'k13 接着读 a2'}])]
  t.claude_record(claude_c, [t.claude_row('user', '还差什么？'), t.claude_row('user', 'HIDDEN-META', isMeta: true), *t.claude_ran('git status', 'clean'),
                             t.claude_row('assistant', [{type: 'text', text: 'm1 在 Claude 上说'}])], 'a1' => mine, 'a2' => other)
  switch.call(%w[Up], asks, 6, 'claude → codex')
  text, = history.call('m1')
  t.check(text.include?('（claude）') && text.include?('收到：还差什么？') && text.include?('命令：git status') && text.include?('输出：clean') && text.include?('说：m1 在 Claude 上说'), 'the Claude conversation', text)
  text, = history.call('m1', 'k13')
  t.check(text.include?('收到：你接替上一个 k13') && text.include?('输出：没有新信。') && text.include?('说：k13 接着读 a2') && !text.include?('k131'), 'k13 inside Claude', text)
  row = t.run('m1', {'argv' => ['history'], 'as' => 'k14'})
  t.check(row['status'] != 0 && row['err'].include?('找不到这段对话的记录文件（codex'), 'a record file that is gone', row)
  t.saved('k14 keeps the one of B') { |l| l.dig('agents', 'm1', 'former_ks', 'k14') == {'cli' => 'codex', 'session' => k14_b} }
  puts 'ok Claude and back: history of its session and of its subagent'

  # New session by hand forgets, and is no handover.
  mails = resumes.call.size
  pick.call('m1', 'New session…', /Start m1 over/)
  launched.call('m1', 7)
  t.check(!last_session.call('m1')['resumed'], 'a new session')
  t.saved('the ordinary Resume mail') { resumes.call.size == mails + 1 && resumes.call.last['text'].start_with?('m1 恢复了') }
  t.check(history.call('m1').first.include?('没有 m1 的上一段对话') && history.call('m1', 'k13').first.include?('没有 m1:k13 的上一段对话'), 'forgotten')
  t.saved('no former conversation') { |l| (l.dig('agents', 'm1').keys & %w[former former_ks]).empty? }
  puts 'ok New session: forgets, the ordinary Resume mail'

  # Restart and Stop from the row.
  old = t.pids('m1').last
  thread = last_session.call('m1')['thread']
  pick.call('m1', /Restart(?! to)/, /Restart m1\? .*/)
  launched.call('m1', 8)
  t.check(!t.alive?(old) && last_session.call('m1') == {'thread' => thread, 'resumed' => true}, 'Restart: the same session')
  pid = t.pids('m1').last
  pick.call('m1', /Stop(?!ped)/, /Stop m1\?/)
  t.wait_for('m1 stopped') { !t.alive?(pid) }
  t.saved('m1 marked stopped') { |l| l.dig('agents', 'm1', 'stopped_by_main') }
  t.check(t.events('stop').last['reason'] == 'stopped by user', 'journal: stopped by user', t.events('stop').last)
  t.find_text(/m1 · alpha  >_ Stopped/)
  sleep 1.5
  t.check(t.pids('m1').size == 8, 'gsdv does not start it again', t.pids('m1'))
  puts 'ok Restart and Stop: ask with the open change; stopped, it stays down'

  # 3. The main dialogue and N share a setting: both restart, whichever has the focus of the user.
  t.open('n1')
  t.check(t.run('n1', ['whoami'])['status'].zero?, 'n1 whoami')
  t.open('c-main')
  t.check(t.run('c-main', ['whoami'])['status'].zero?, 'c-main whoami')
  talk = %w[c-main n1].to_h { |id| [id, last_session.call(id)['thread']] }
  t.saved('both sessions') { |l| talk.all? { |id, thread| l.dig('agents', id, 'sessions', 'codex') == thread } }
  t.keys('F7')
  t.click_text(/d1 (in talk )?m1 question 1/, offset: 1)
  t.wait_for('d1 pasted into c-main') { t.rows('c-main', '.inputs').any? { |row| row['text'].include?('这是待确认 d1') } }
  t.codex_record(talk['n1'], [t.said('user', '导出要不要带表头')])
  form.call('N')
  t.keys('Tab', 'Tab', 'Tab', 'acme', 'Enter')
  asked.call('Save and restart c-main, n1 now? New session for c-main, n1: the conversation does not go on.')
  t.keys('Enter')
  %w[c-main n1].each do |id|
    args = launched.call(id, 2)
    t.check(!last_session.call(id)['resumed'] && args.include?('model_provider="acme"'), "#{id}: a new session on acme", args)
    prompt = t.wait_for("#{id} first prompt") { t.rows(id, '.inputs').find { |row| row['via'] == 'argv' } }['text']
    t.check(prompt.start_with?('你换了供应商，这是新会话') && prompt.include?('nmk rules`') && prompt.include?('nmk history`') && prompt.end_with?('然后等用户。'), "#{id}: reads where it was", prompt)
    t.saved("#{id} handed over") { |l| l.dig('agents', id, 'former', 'session') == talk[id] && l.dig('agents', id, 'session_providers', 'codex') == 'acme' }
  end
  t.check(history.call('n1').first.include?('收到：导出要不要带表头'), 'n1 reads where it was')
  row = t.run('c-main', ['answer', 'd1', '带表头'])
  t.check(row['status'].zero?, 'the focus of before the switch is answered', row)
  t.saved('d1 answered') { |l| l.dig('questions', 'd1', 'state', 'state') != 'pending' }
  puts 'ok main dialogue and N: both hand over; the pending item in focus is still answered'

  # A parked N takes changed settings at its next start.
  pid = t.pids('n1').last
  pick.call('n1', /Stop(?!ped)/, nil)
  t.wait_for('n1 stopped') { !t.alive?(pid) }
  form.call('N')
  t.keys('Down', 'Down', 'Enter')
  asked.call('Save and restart c-main now? New session for c-main: the conversation does not go on.')
  t.keys('Enter')
  t.wait_for('store: N on Claude') { role.call('talk')['agent'] == 'claude' }
  launched.call('c-main', 3)
  t.check(t.pids('n1').size == 2, 'n1 stays down')
  forbidden = %w[--continue -c --fork-session -p --print --session-id]
  t.open('n1')
  args = launched.call('n1', 3)
  t.check(kind.call('n1') == 'claude' && !args.include?('--resume') && (args & forbidden).empty? && args.last.start_with?('你换了供应商'), 'a new Claude session that reads where it was', args)
  claude = last_session.call('n1')['thread']
  t.saved('the Claude session') { |l| l.dig('agents', 'n1', 'sessions') == {'claude' => claude} }
  pick.call('n1', /Restart(?! to)/, nil)
  args = launched.call('n1', 4)
  t.check(args.each_cons(2).include?(['--resume', claude]) && (args & forbidden).empty?, 'then --resume of that session, no prompt', args)
  t.check(t.rows('n1', '.inputs').count { |row| row['via'] == 'argv' } == 2, 'no first prompt on a resume', t.rows('n1', '.inputs'))
  puts 'ok a parked N: the new CLI at its next start, then --resume of the recorded session'

  # 4. The keyboard menu on the NS stops the main dialogue.
  t.show('c-main')
  pid = t.pids('c-main').last
  t.keys('F7')
  sleep 0.3
  t.keys('m')
  t.find_text('New session…')
  t.keys('Down', 'Down', 'Enter')
  t.wait_for('c-main stopped') { !t.alive?(pid) }
  puts 'ok the menu key: the main dialogue stops'

  # 5. Pause by hand.
  t.nmk_menu('Pause workspace')
  t.find_text('Pause this workspace?')
  t.check(t.ledger['environment_pause'].nil?, 'nothing paused before the answer')
  t.keys('Enter')
  t.saved('paused by the user') { |l| l.dig('environment_pause', 'reported_by') == 'user' }
  t.check(t.events('halt').last['by'] == 'user', 'journal: halt by the user', t.events('halt'))
  t.find_text('NMK paused by you')
  t.find_text('Landing and --cmd runs wait')
  t.check(t.alive?(t.pids('n1').last), 'agents keep running')
  t.click_text('[Confirm resume]', offset: 1)
  t.saved('no pause') { |l| l['environment_pause'].nil? }
  t.check(t.events('resume').last['reported_by'] == 'user', 'journal: resume', t.events('resume'))
  t.wait_for('the banner gone') { !t.screen.include?('NMK paused') }
  puts 'ok pause by hand and Confirm resume'

  # 6. Ages, and the paging keys over items that are scrolled out.
  t.find_text(/d2 m1 question 2\? .*1[2-9] min ago/)
  focus = -> { t.ledger.dig('ns', 'main', 'focus') }
  t.click_text(/d3 m1 question 3/, offset: 1)
  t.saved('focus d3') { focus.call == 'd3' }
  t.keys('F7')
  sleep 0.3
  t.keys('End', 'Enter')
  t.saved('End reaches d40') { focus.call == 'd40' }
  t.keys('F7')
  sleep 0.3
  t.keys('PageUp', 'Enter')
  t.saved('PageUp moves one page') { focus.call.delete_prefix('d').to_i.between?(15, 35) }
  t.keys('F7')
  sleep 0.3
  t.keys('Home', 'Enter')
  t.saved('Home reaches d2') { focus.call == 'd2' }
  puts 'ok ages, End / PageUp / Home over the whole list'

  # 7. A path in an agent's terminal.
  t.show('n1')
  t.trigger('n1', '.print', 'see docs/guide.md:3 for it')
  t.click_text('docs/guide.md:3', offset: 2)
  t.find_text('opened from the terminal')
  puts 'ok a click on a path opens the document'
end

# 8. The marks the user has to see to, on the row they concern, in the words of `status`.
one = {branches: {repos: {'' => 'main'}}, serials: {change: 1, m: 1},
       agents: {'m1' => {ns: 'main', role: 'm', label: 'dev'}},
       changes: {'c1' => {ns: 'main', m: 'm1', node: 'workspace#p001', text: 'look',
                          at: 1, branch: 'nmk/main/c1'}}}
# The rows of the tab without line breaks and spaces, so a wrapped sentence reads as one.
flat = ->(t) { t.screen.lines.map { |line| line.split('│')[1].to_s }.join.gsub(/\s/, '') }

global = File.join(Dir.mktmpdir('gsdv-nmk-gitconfig-', '/tmp'), 'gitconfig')
File.write(global, '')
begin
  NmkV2Tui.run('tui-identity', one, 'GIT_CONFIG_GLOBAL' => global, 'GIT_CONFIG_NOSYSTEM' => '1', roles: {talk: 'claude'}) do |t|
    %w[user.name user.email].each { |key| system('git', '-C', t.workspace, 'config', '--unset', key) || raise("unset #{key}") }
    t.start
    t.keys('F7')
    t.tab('main', 'M')
    t.wait_for('no identity on m1') { flat.call(t).include?('没有git身份') && flat.call(t).include?('gitconfig--globaluser.email') }
    t.check(t.pids('m1').empty?, 'm1 held')
    File.write(global, "[user]\n\tname = Fixture\n\temail = fixture@example.test\n")
    t.wait_for('m1 started, the mark gone') { t.pids('m1').size == 1 && !flat.call(t).include?('没有git身份') }
  end
ensure
  FileUtils.rm_rf(File.dirname(global))
end
puts 'ok no git identity: the reason and the command on the M row, gone once set'

NmkV2Tui.run('tui-marks', one, 'GSDV_NMK_CONNECT_TIMEOUT_SECS' => '3', 'GSDV_NMK_FETCH_SECS' => '1', roles: {talk: 'claude'}) do |t|
  dialogs = %w[m1 c-main].map { |id| File.join(t.peers, "dialog-#{id}") }
  dialogs.each { |path| File.write(path, "Do you trust the files in this folder?\n") }
  bare, mate = File.join(t.run_dir, 'remote.git'), File.join(t.run_dir, 'mate')
  git = ->(dir, *args) { system(t.git_env, 'git', '-C', dir, *args, err: File::NULL) || raise("git #{args.join(' ')}") }
  git.call(t.run_dir, 'init', '-q', '--bare', '-b', 'main', bare)
  git.call(t.workspace, 'remote', 'add', 'origin', bare)
  git.call(t.workspace, 'push', '-q', 'origin', 'main')
  git.call(t.run_dir, 'clone', '-q', bare, mate)
  %w[user.name user.email].each { |key| git.call(mate, 'config', key, 'mate@example.test') }
  git.call(mate, 'commit', '-q', '--allow-empty', '-m', 'mate')
  git.call(mate, 'push', '-q', 'origin', 'main')
  t.start
  t.open_ns('main')
  t.wait_for('c-main at its dialog') { File.exist?(t.peer('c-main', '.dialog')) }
  t.tab('main', 'M')
  t.wait_for('m1 not connected') { flat.call(t).include?('打开m1的终端处理') }
  t.wait_for('the main dialogue not connected') { flat.call(t).include?('打开c-main的终端处理') }
  t.wait_for('main behind its remote') { flat.call(t).include?('本地main落后origin/main1个提交') && flat.call(t).include?('（c1）') }
  dialogs.each { |path| File.delete(path) }
  t.wait_for('both registered, the marks gone') { !flat.call(t).include?('没连上') }
  git.call(t.workspace, 'pull', '-q', '--ff-only', 'origin', 'main')
  t.wait_for('level again') { !flat.call(t).include?('落后') }
end
puts 'ok not connected and behind its remote: on the rows until solved'
puts 'PASS tui_nmk_agents'
RUBY
