#!/bin/sh
# NMK v2 restart and unanswered questions (docs/nmk-v2.md §10.7) through the real TUI, socket and
# ledger with the fake provider v2: an M and its K each ask the user; after gsdv restarts, the
# M's `inbox` still lists both (its own and its K's) and the K's `--as k1 inbox` lists its own;
# a withdrawn question leaves both lists.
# A workspace closed while its tests run and opened again: the closed one's run ends, the recorded
# one runs once more and the change lands; the first run's end starts nothing.
# gsdv killed with SIGKILL during a test and started again: the command and the process it
# detached end, its checkout goes with its git record and its $TMPDIR, a checkout an older gsdv left (no lock file)
# goes too, the recorded run is done again and lands. A run another gsdv is still doing (its lock is
# held) keeps its checkout, record and process.
# Example: sh tests/e2e/third_party/nmk_restart.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_scene.rb')

scene = NmkScene.new('restart', ms: %w[m1], steps: {'sa0001' => 'Alpha'})
check = scene.method(:check)
# The question IDs an inbox reply lists. Example: ids.(reply) -> ["d1", "d2"].
ids = ->(reply) { reply['questions'].map { |question| question['id'] } }
begin
  scene.start
  scene.open('m1')
  scene.json('m1', ['start', scene.node('sa0001')])
  scene.json('m1', %w[declare k1 c1])
  m_question = scene.json('m1', ['ask', 'M 想确认：要不要拆两步？', '--option', '拆', '--option', '不拆', '--recommend', '拆'])['question']
  k_question = scene.json('m1', ['ask', 'K 想确认：接口用 v2 吗？'], as: 'k1')['question']
  check.(ids.(scene.json('m1', ['inbox'])) == [m_question, k_question], 'M lists its and its K\'s questions')
  check.(ids.(scene.json('m1', ['inbox'], as: 'k1')) == [k_question], 'K lists its own')
  thread = JSON.parse(File.readlines(scene.peer('m1', '.sessions')).last).fetch('thread')
  puts 'ok before the restart: both questions listed'

  scene.stop
  scene.start
  scene.open('m1')
  session = JSON.parse(File.readlines(scene.peer('m1', '.sessions')).last)
  check.(session['resumed'] && session['thread'] == thread, 'm1 resumed its session', session)
  m_inbox = scene.run('m1', ['inbox'])
  check.(m_inbox['status'].zero? && m_inbox['out'].include?("还没答复的问题") &&
         m_inbox['out'].include?("#{m_question}（m1）M 想确认") && m_inbox['out'].include?("#{k_question}（m1:k1 · c1）K 想确认"),
         'M inbox after the restart lists both questions', m_inbox)
  k_inbox = scene.run('m1', {argv: ['inbox'], as: 'k1'})
  check.(k_inbox['status'].zero? && k_inbox['out'].include?("#{k_question}（m1:k1 · c1）") && !k_inbox["out"].include?("#{m_question}（"),
         'K inbox after the restart lists its own question only', k_inbox)
  puts 'ok after the restart: M and K inboxes list their unanswered questions'

  row = scene.run('m1', {argv: ['withdraw', m_question, 'x'], as: 'k1'})
  check.(row['status'] == 1 && row['err'].include?('did not ask'), 'a K cannot withdraw the M\'s question', row)
  scene.json('m1', ['withdraw', k_question, '自己查到了'], as: 'k1')
  check.(ids.(scene.json('m1', ['inbox'])) == [m_question], 'the withdrawn question left M\'s list')
  check.(ids.(scene.json('m1', ['inbox'], as: 'k1')).empty?, 'and K\'s')
  puts 'ok withdraw: only the asker withdraws; withdrawn questions leave the lists'
rescue
  puts(scene.screen) rescue nil
  raise
ensure
  scene.cleanup
end

# A directory chosen in the form is resolved: the scene's own path is, too.
scene = NmkScene.new('reopen', ms: %w[m1], steps: {'sa0001' => 'Alpha'}, root: File.realpath('/tmp'))
begin
  # A second workspace keeps gsdv open and becomes the first one again after its close.
  other = File.join(scene.run_dir, 'other')
  FileUtils.mkdir_p(other)
  store = JSON.parse(File.read(scene.store))
  store['workspaces'] << {path: other, agent_kind: 'codex'}
  File.write(scene.store, JSON.generate(store))
  scene.start
  scene.open('m1')
  scene.json('m1', ['start', scene.node('sa0001')])
  scene.json('m1', %w[declare k1 c1])
  scene.commit(File.join(scene.nmk_dir, 'worktrees', 'c1'), 'src/a.txt', "a\n")
  scene.json('m1', ['result', 'done', '--case', 'c001', '--run', 'sleep 8; test -f src/a.txt'], as: 'k1')
  runs = -> { scene.journal.select { |row| row['ev'] == 'verify' && row['state'] == 'running' }.map { |row| row['attempt'] } }
  scene.wait_for('the gate runs') { runs.().size == 1 && scene.ledger.dig('changes', 'c1', 'verify', 'state') == 'running' }
  # Pick `item` in the menu of the first workspace row (its name is cut off on screen).
  menu = lambda do |item|
    system('tmux', '-L', scene.socket, 'send-keys', '-t', scene.pane, '-l', "\e[<2;4;1M\e[<2;4;1m") || raise('right click failed')
    scene.click_text(item)
  end
  scene.keys('F8')
  scene.wait_for('the Agents view') { !scene.nmk_shown? }
  menu.('Close workspace')
  scene.click_text('[Confirm]')
  scene.wait_for('closed') { JSON.parse(File.read(scene.store))['workspaces'].size == 1 }
  menu.('Change directory...')
  scene.find_text('Change Workspace Directory')
  scene.keys('-l', scene.workspace)
  scene.keys('Enter')
  scene.wait_for('the recorded gate runs again') { runs.().size >= 2 }
  scene.land('c1')
  sleep 9
  check.(runs.().size == 2, 'one run per opening, none after the landing', runs.())
  puts 'ok reopened: the recorded run was done once more, the closed workspace\'s run started nothing'
rescue
  puts(scene.screen) rescue nil
  raise
ensure
  scene.cleanup
end

# gsdv killed hard.
scene = NmkScene.new('killed', ms: %w[m1], steps: {'sa0001' => 'Alpha'}, root: File.realpath('/tmp'))
check = scene.method(:check)
ours = []
begin
  scene.start
  scene.open('m1')
  scene.json('m1', ['start', scene.node('sa0001')])
  scene.json('m1', %w[declare k1 c1])
  scene.commit(File.join(scene.nmk_dir, 'worktrees', 'c1'), 'src/a.txt', "a\n")
  ran, go, scratch = %w[ran go scratch].map { |name| File.join(scene.run_dir, name) }
  # The pid of the shell and of a process it leaves in a session of its own, then a long wait.
  detach = %q(ruby -e 'fork { Process.setsid; puts Process.pid; $stdout.close; sleep }')
  scene.json('m1', ['result', 'done', '--case', 'c001', '--run', "echo \"$TMPDIR\" >> #{scratch}; echo $$ >> #{ran}; [ -f #{go} ] || { #{detach} >> #{ran}; sleep 300; }; test -f src/a.txt"], as: 'k1')
  pids = scene.wait_for('the gate runs') { File.file?(ran) && File.read(ran).split.map(&:to_i).then { |all| all if all.size == 2 } }
  alive = ->(pid) { Process.kill(0, pid) && true rescue false }
  checkouts = -> { Dir.glob(File.join(scene.nmk_dir, 'runs', '*', 'r*')).reject { |path| path.end_with?('.tmp') }.sort }
  records = -> { scene.git('worktree', 'list', '--porcelain').scan(%r{/runs/[^/]+/(r\h+)$}).flatten.sort }
  tree = checkouts.().find { |path| File.directory?(path) }
  check.(checkouts.() == [tree, tree + '.lock'] && records.() == [File.basename(tree)], 'one run, one checkout', checkouts.())
  scene.wait_for('the run is in the ledger') { scene.ledger.dig('changes', 'c1', 'verify', 'state') == 'running' }

  gsdv = Integer(IO.popen(['tmux', '-L', scene.socket, 'display-message', '-p', '-t', scene.pane, '#{pane_pid}'], &:read))
  rest = E2eCleanup.tree(gsdv)
  ours = E2eCleanup.claim(pids)
  Process.kill('KILL', gsdv)
  E2eCleanup.wait_exited(rest.first(1))
  scene.stop
  # The shell goes with gsdv's own terminal (SIGHUP); what it detached does not.
  check.(alive.(pids.last) && File.directory?(tree) && File.directory?(File.read(scratch).strip), 'the kill left a process, the checkout and its $TMPDIR', [pids, checkouts.()])

  # What an older gsdv left, and a run another gsdv is doing right now.
  runs = File.dirname(tree)
  old, live = %w[r00000000000000aa r00000000000000bb].map { |id| File.join(runs, id) }
  [old, live].each { |path| scene.git('worktree', 'add', '-q', '--detach', path) }
  lock = File.open(live + '.lock', 'w')
  lock.flock(File::LOCK_EX)
  marker = "#{File.basename(scene.nmk_dir)}/verify/#{'0' * 16}00000000000000bb"
  theirs = Process.spawn({'GSDV_NMK_PROC' => marker}, RbConfig.ruby, '-e', 'sleep', chdir: live)
  ours += E2eCleanup.claim([theirs])

  File.write(go, '')
  scene.start
  scene.land('c1')
  check.(pids.none?(&alive), 'nothing of the killed run still runs', pids.select(&alive))
  check.(File.read(ran).split.size == 3, 'the run was done once more', File.read(ran))
  scene.wait_for('the left checkouts are gone') { checkouts.() == [live, live + '.lock'] }
  check.(records.() == [File.basename(live)], 'and their git records', records.())
  check.(alive.(theirs) && File.directory?(File.join(live, 'gsdv-spec')), 'the other gsdv\'s run is untouched')
  tmps = File.readlines(scratch, chomp: true)
  check.(tmps.size == 2 && tmps.none? { |path| File.exist?(path) }, 'the $TMPDIR of both runs is gone', tmps.select { |path| File.exist?(path) })
  puts 'ok killed during a test: processes, checkouts, $TMPDIR and git records gone after the restart, the run done again; another gsdv\'s run untouched'
  puts 'PASS nmk_restart'
rescue
  puts(scene.screen) rescue nil
  raise
ensure
  E2eCleanup.kill_and_wait(ours)
  scene.cleanup
end
RUBY
