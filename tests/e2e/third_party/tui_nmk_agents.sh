#!/bin/sh
# Role settings, per-agent restart / new session / stop, the pause by hand and the list keys of
# the TUI NMK view, through the real TUI with the fake provider v2. Behaviour is asserted on the
# launch arguments, sessions and processes of the fake agents, the store, the ledger and the
# journal:
#   1. the role settings form saves M's Codex model: the running m1 keeps its process and
#      arguments, its row says so, the next launch carries the model;
#   2. Restart of m1 (open change: asks first) resumes the same session once the old process is
#      gone, with a Resume mail naming k13; New session starts another one, not resumed, again
#      with a Resume mail; Stop ends it and it stays down;
#   3. N's Codex provider changed: a restarted n1 still resumes on the session's own provider
#      (a toast says which), a new session uses the new one; N moved to Claude: a plain new
#      start (no --continue, --fork-session, -p), then --resume of that session;
#   4. the keyboard menu (`m`) stops the main dialogue;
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

NOW = (Time.now.to_f * 1000).to_i
ask = lambda do |i|
  {ns: 'main', asker: {role: 'm', id: 'm1'}, kind: {kind: 'ask'}, text: "question #{i}?",
   at: NOW - 12 * 60_000 - 5_000, state: {state: 'pending'}}
end
LEDGER = {
  agents: {'n1' => {ns: 'main', role: 'n', label: 'ui'}, 'm1' => {ns: 'main', role: 'm', label: 'alpha'}},
  changes: {'c3' => {ns: 'main', m: 'm1', source: 'm1', node: 'shop#p1/t1/s1', kind: 'development', text: 's1',
                     at: 1, branch: 'nmk/main/c3'}},
  declarations: {'m1' => {'k13' => ['c3']}},
  questions: (1..40).to_h { |i| ["d#{i}", ask.call(i)] },
  serials: {change: 3, n: 1, m: 1, question: 40}
}

NmkV2Tui.run('tui-nmk-agents', LEDGER) do |t|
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
  # Open the settings form of a menu entry. Example: form.call(/N: codex/).
  form = lambda do |entry|
    t.keys('F7')
    t.click_text('Role settings', offset: 1)
    t.click_text(entry, offset: 1)
    t.find_text('next start')
  end
  store = -> { JSON.parse(File.read(File.join(t.run_dir, 'store.json'))) }
  role = ->(at) { store.call.dig('workspaces', 0, 'nmk_settings', 'models', 'roles', at) || {} }

  t.start
  first = launched.call('m1', 1)
  t.check(t.run('m1', ['whoami'])['status'].zero?, 'm1 whoami')
  thread = last_session.call('m1')['thread']
  t.saved('m1 session') { |l| l.dig('agents', 'm1', 'sessions', 'codex') == thread }

  # 1. Settings: saved, not applied to the running m1.
  t.check(first.each_cons(2).any? { |pair| pair == ['--model', 'gpt-6.2-astra'] }, 'the built-in model first', first)
  form.call(/M: codex/)
  t.keys('Tab', 'gpt-test', 'Tab', 'Down', 'Enter')
  t.wait_for('store: M model') { role.call(2).dig('codex', 'model') == 'gpt-test' }
  t.check(role.call(2).dig('codex', 'effort') == 'medium', 'store: M effort', role.call(2))
  t.tab('main', 'M')
  t.find_text('Restart to apply the settings')
  t.check(t.pids('m1').size == 1 && t.alive?(t.pids('m1').last) && t.argv('m1') == first, 'the running m1 is untouched')
  puts 'ok role settings: saved to the store, the running agent keeps its own'

  # 2. Restart (asks: c3 is open), new session, stop.
  resumes = -> { (t.ledger['mail'] || []).select { |row| row['kind'] == 'resume' } }
  mails = resumes.call.size
  old = t.pids('m1').last
  pick.call('m1', /Restart(?! to)/, /Restart m1\? .*/)
  args = launched.call('m1', 2)
  t.check(!t.alive?(old), 'the old process is gone before the new one runs')
  t.check(args.each_cons(2).include?(['--model', 'gpt-test']) && args.include?('model_reasoning_effort="medium"'), 'the saved settings apply now', args)
  t.check(last_session.call('m1') == {'thread' => thread, 'resumed' => true}, 'the restart resumes the same session', last_session.call('m1'))
  t.saved('a Resume mail') { resumes.call.size == mails + 1 && resumes.call.last['text'].include?('k13 → c3') }
  t.check(t.events('stop').any? { |row| row['agent'] == 'm1' && row['reason'] == 'restarted' }, 'journal: restarted')
  t.wait_for('the mark goes') { !t.screen.include?('Restart to apply the settings') }
  puts 'ok Restart: same session, new settings, Resume mail'

  pick.call('m1', 'New session…', /Start m1 over/)
  args = launched.call('m1', 3)
  fresh = last_session.call('m1')
  t.check(!fresh['resumed'] && fresh['thread'] != thread && !args.include?('resume'), 'a new session, nothing resumed', [fresh, args])
  t.saved('a second Resume mail') { resumes.call.size == mails + 2 }
  t.check(t.run('m1', ['whoami'])['status'].zero?, 'm1 whoami in the new session')
  t.saved('the new session recorded') { |l| l.dig('agents', 'm1', 'sessions', 'codex') == fresh['thread'] }
  puts 'ok New session: another session, recorded, Resume mail again'

  pid = t.pids('m1').last
  pick.call('m1', /Stop(?!ped)/, /Stop m1\?/)
  t.wait_for('m1 stopped') { !t.alive?(pid) }
  t.saved('m1 marked stopped') { |l| l.dig('agents', 'm1', 'stopped_by_main') }
  t.check(t.events('stop').last['reason'] == 'stopped by user', 'journal: stopped by user', t.events('stop').last)
  t.find_text(/m1 · alpha  >_ Stopped/)
  sleep 1.5
  t.check(t.pids('m1').size == 3, 'gsdv does not start it again', t.pids('m1'))
  puts 'ok Stop: asks with the open change, ends m1, it stays down'

  # 3. N: another provider, then another CLI.
  t.open('n1')
  t.check(t.run('n1', ['whoami'])['status'].zero?, 'n1 whoami')
  codex = last_session.call('n1')['thread']
  t.saved('n1 session') { |l| l.dig('agents', 'n1', 'sessions', 'codex') == codex }
  form.call(/N: codex/)
  t.keys('Tab', 'Tab', 'Tab', 'Tab', 'Tab', 'frank', 'Enter')
  t.wait_for('store: N provider') { role.call(1)['provider'] == 'frank' }
  t.tab('main', 'N')
  t.find_text('New session to apply')
  pick.call('n1', /Restart(?! to)/, nil)
  args = launched.call('n1', 2)
  t.check(last_session.call('n1') == {'thread' => codex, 'resumed' => true} && args.none? { |arg| arg.include?('frank') },
          'the session resumes on its own provider', args)
  t.find_text('n1 resumes its codex session on')
  pick.call('n1', 'New session…', /Start n1 over/)
  args = launched.call('n1', 3)
  t.check(!last_session.call('n1')['resumed'] && args.include?('model_provider="frank"'), 'a new session uses the new provider', args)
  t.check(t.run('n1', ['whoami'])['status'].zero?, 'n1 whoami on frank')
  t.saved('the provider recorded') { |l| l.dig('agents', 'n1', 'session_providers', 'codex') == 'frank' }
  puts 'ok provider changed: the old session keeps its provider (toast), a new one takes the new'

  form.call(/N: codex/)
  t.keys('Down', 'Down', 'Enter')
  t.wait_for('store: N on Claude') { role.call(1)['agent'] == 'claude' }
  forbidden = %w[--continue -c --fork-session -p --print --session-id]
  pick.call('n1', /Restart(?! to)/, nil)
  args = launched.call('n1', 4)
  t.check(kind.call('n1') == 'claude' && !args.include?('--resume') && (args & forbidden).empty?, 'a plain new Claude start', args)
  t.find_text('n1 starts a new claude session')
  claude = last_session.call('n1')['thread']
  t.saved('the Claude session') { |l| l.dig('agents', 'n1', 'sessions', 'claude') == claude }
  pick.call('n1', /Restart(?! to)/, nil)
  args = launched.call('n1', 5)
  t.check(args.each_cons(2).include?(['--resume', claude]) && (args & forbidden).empty?, 'then --resume of that session', args)
  puts 'ok CLI changed: a plain new start, then --resume of the recorded session'

  # 4. The keyboard menu on the NS row stops the main dialogue.
  t.open('c-main')
  pid = t.pids('c-main').last
  t.keys('F7')
  sleep 0.3
  t.keys('m')
  t.find_text('New session…')
  t.keys('Down', 'Down', 'Enter')
  t.wait_for('c-main stopped') { !t.alive?(pid) }
  puts 'ok the menu key: the main dialogue stops'

  # 5. Pause by hand.
  t.click_text('Pause workspace', offset: 1)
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
  t.find_text('Pause workspace')
  puts 'ok pause by hand and Confirm resume'

  # 6. Ages, and the paging keys over items that are scrolled out.
  t.find_text(/d1 m1 question 1\? .*1[23] min ago/)
  focus = -> { t.ledger.dig('ns', 'main', 'focus') }
  t.click_text(/d2 m1 question 2/, offset: 1)
  t.saved('focus d2') { focus.call == 'd2' }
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
  t.saved('Home reaches d1') { focus.call == 'd1' }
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
       agents: {'m1' => {ns: 'main', role: 'm', label: 'dev'}, 'c-main' => {provider: 'claude'}},
       changes: {'c1' => {ns: 'main', m: 'm1', source: 'c-main', node: 'workspace#p001', kind: 'research', text: 'look',
                          at: 1, branch: 'nmk/main/c1'}}}
# The screen's tab column without line breaks and spaces, so a wrapped sentence reads as one.
flat = ->(t) { t.screen.lines.map { |line| line.split('│')[2].to_s }.join.gsub(/\s/, '') }

global = File.join(Dir.mktmpdir('gsdv-nmk-gitconfig-', '/tmp'), 'gitconfig')
File.write(global, '')
begin
  NmkV2Tui.run('tui-identity', one, 'GIT_CONFIG_GLOBAL' => global, 'GIT_CONFIG_NOSYSTEM' => '1') do |t|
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

NmkV2Tui.run('tui-marks', one, 'GSDV_NMK_CONNECT_TIMEOUT_SECS' => '3', 'GSDV_NMK_FETCH_SECS' => '1') do |t|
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
