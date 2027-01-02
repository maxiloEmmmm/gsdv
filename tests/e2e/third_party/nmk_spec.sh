#!/bin/sh
# NMK v2 spec writes of an N through the real TUI, socket, spec branch and loads, with the fake
# provider v2 (docs/nmk-v2.md §1 「文档变更就是派活」, docs/nmk-v2-pitfalls.md I, 30, 31):
#   1. add-step commits on the spec branch and replies only once a load has it: the reply names
#      where the new step went (n1's one M), and a `spec edit` of the new step by its bare ID
#      right after finds it; a write without --why is refused;
#      `spec docs` commits the new, changed and deleted files of the project's `docs/` folder and
#      nothing else; on another branch it merges them onto the spec branch, or refuses a line both
#      changed; a second run has nothing to commit;
#   2. `fact` writes the line and mails it on the open change below its node; `fact --drop` takes lines out
#      and says so there; `amend` needs
#      --invalidates, names unknown cases, and starts a new plan whose snapshot has an ID on
#      every case, one written by hand meanwhile included (mail on the change);
#   3. `spec drop` of a step cancels its open change and withdraws the change's question;
#   4. a step deleted by a direct commit on the spec branch cancels its open change too;
#   5. gsdv killed while it holds `refs/heads/main.lock` mid-commit leaves no lock behind: the
#      next spec write after a restart commits;
#   6. `branch` lists the spec branch gsdv owns; switching the repository to a branch without the
#      steps in progress (and writing there at once) cancels nothing and mails nothing about them,
#      nor does switching back.
#   7. two more repositories without a spec, libs/extra and libs/common: `spec init`,
#      `spec add-project` and `spec add-task` write extra's first root, project and task; `spec
#      add-step common --coord workspace#p001/t001` scaffolds common's root, project and task
#      (citing the coordination task) around the new step; once the coordination task lists that
#      step in its References, m1's declare records the task in the plan's spec snapshot (at the
#      workspace's commit, kept by a snapshot ref there) and `change C` names its document; the
#      feed row of n1's next commit counts the characters the user typed to n1 (原话), the one
#      after it 0.
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')

TASK = 'gsdv-spec/ps/p001.shop/t001.task-shop.md'
MISC = 'gsdv-spec/ps/p001.shop/t002.task-misc.md'
SHOP = <<~MD
  # shop

  订单相关。

  ## [ ]aaaaa1 导出订单

  导出 CSV。

  ### 需要验证如下
  #### 打开 case {#op01}
  点导出得到文件。
  #### 关闭 case
  关掉窗口。

  ## [ ]bbbbb2 退款

  退款流程。

  ### 需要验证如下
  #### 退款 case
  可用。
MD
MISC_TEXT = <<~MD
  # misc

  杂项。

  ## [ ]ccccc3 日志

  记录日志。

  ### 需要验证如下
  #### 日志 case
  可用。

  ## [ ]ddddd4 统计

  统计。

  ### 需要验证如下
  #### 统计 case
  可用。
MD
LEDGER = {agents: {'n1' => {ns: 'main', role: 'n', label: 'docs'}, 'm1' => {ns: 'main', role: 'm', label: 'alpha'}},
          bindings: [{n: 'n1', m: 'm1'}],
          branches: {repos: {'' => 'main', 'libs/extra' => 'main', 'libs/common' => 'main'}}, serials: {n: 1, m: 1}}

real_git = IO.popen(['sh', '-c', 'command -v git'], &:read).strip
NmkV2Tui.run('spec', LEDGER) do |t|
  # A `git` on gsdv's PATH that holds the checkout update of a spec commit (gsdv holds the branch
  # lock then) while <run>/slow exists, so the test can kill gsdv mid-commit.
  slow = File.join(t.run_dir, 'slow')
  # Every git call gsdv makes is listed in <run>/git.log.
  git_log = File.join(t.run_dir, 'git.log')
  File.write(File.join(t.bin, 'git'), <<~SH)
    #!/bin/sh
    echo "$*" >>'#{git_log}'
    case " $* " in
      *" read-tree -m -u "*)
        if [ -f '#{slow}' ] && [ -z "${GIT_WORK_TREE:-}" ] && [ -z "${GIT_INDEX_FILE:-}" ]; then
          touch '#{slow}.hit'; sleep 20; exit 1
        fi ;;
    esac
    exec '#{real_git}' "$@"
  SH
  File.chmod(0o755, File.join(t.bin, 'git'))
  docs = 'gsdv-spec/ps/p001.shop/docs'
  t.add_files('gsdv-spec/ps/p001.shop/root.md' => "# app\n\n项目说明。\n", TASK => SHOP, MISC => MISC_TEXT,
              "#{docs}/old.md" => "one\n\ntwo\n\nthree\n", "#{docs}/gone.md" => "gone\n")
  files = File.join(t.run_dir, 'files')
  FileUtils.mkdir_p(files)
  # A fragment file for a spec write, e.g. fragment('body.md', "导出 Excel。") -> its path.
  fragment = lambda do |name, text|
    path = File.join(files, name)
    File.write(path, text)
    path
  end
  mail = ->(ledger) { ledger.fetch('mail', []) }
  # Two nested repositories with one commit each and no spec yet (kept out of the workspace's git).
  libs = %w[extra common].to_h { |name| [name, File.join(t.workspace, 'libs', name)] }
  libs.each_value do |dir|
    FileUtils.mkdir_p(dir)
    File.write(File.join(dir, 'README.md'), "# #{File.basename(dir)}\n")
    ok = [%w[init -q -b main], ['config', 'user.name', 'NMK Fixture'], ['config', 'user.email', 'nmk@example.test'],
          %w[add -A], %w[commit -qm first]].all? { |args| system(t.git_env, 'git', '-C', dir, *args) }
    t.check(ok, "nested repository #{dir}")
  end
  File.open(File.join(t.workspace, '.git', 'info', 'exclude'), 'a') { |file| file.puts '/libs/' }
  # Files of `dir`'s main under gsdv-spec, and one file's text there.
  listed = ->(dir) { IO.popen([t.git_env, 'git', '-C', dir, 'ls-tree', '-r', '--name-only', 'main', 'gsdv-spec'], &:read).lines.map(&:strip) }
  shown = ->(dir, path) { IO.popen([t.git_env, 'git', '-C', dir, 'show', "main:#{path}"], err: File::NULL, &:read) }

  t.start
  t.baseline
  t.open('n1')

  # 1. add-step: committed, held until loaded, routed to n1's one M; the new step is found.
  body = fragment.call('step.md', "导出 Excel 文件。\n\n### 需要验证如下\n#### 导出 case\n得到 xlsx。\n")
  row = t.run('n1', ['spec', 'add-step', 'workspace#p001/t001', '--title', '导出 Excel', '--file', body])
  t.check(row['status'].zero? && row['out'].include?('已写入 workspace#p001/t001/'), 'add-step reply', row)
  step = row['out'][%r{workspace#p001/t001/([0-9a-z]{6})}, 1]
  t.check(step && row['out'].include?("文档变更 workspace#p001/t001/#{step} → m1"), 'the reply names the M the new step went to', row)
  t.check(t.on_main(TASK).include?("#{step} 导出 Excel"), 'the step is on main')
  old = fragment.call('old.md', '导出 Excel 文件。')
  new = fragment.call('new.md', '导出 Excel 文件，带表头。')
  row = t.run('n1', ['spec', 'edit', step, '--old-file', old, '--new-file', new])
  t.check(row['status'].zero? && row['out'].include?('→ m1'), 'spec edit of the new step by its bare ID right after', row)
  ledger = t.saved('both changes mailed to m1') do |l|
    mail.call(l).count { |m| m['m'] == 'm1' && m['kind'] == 'doc_change' && m['text'].include?(step) } >= 2
  end
  t.check(mail.call(ledger).any? { |m| m['text'].start_with?("n1 changed workspace#p001/t001/#{step}: 新增了") }, 'add mail', ledger['mail'])
  row = t.run('n1', ['spec', 'edit', step, '--old-file', old, '--new-file', new, '--no-why'])
  t.check(row['status'] == 1 && row['err'].include?('--why TEXT is required'), 'a spec write needs --why', row)
  # Fragments in the agent's own TMPDIR: kept by a refused command, deleted by one that went through.
  tmp = File.join(File.dirname(t.ledger_path), 'tmp', 'n1')
  mine = {'o' => '导出 Excel 文件，带表头。', 'n' => '导出 Excel 文件，带一行表头。'}.map { |name, text| File.join(tmp, name).tap { |path| File.write(path, text) } }
  edit = ['spec', 'edit', step, '--old-file', mine[0], '--new-file', mine[1]]
  row = t.run('n1', [*edit, '--no-why'])
  t.check(row['status'] == 1 && mine.all? { |path| File.exist?(path) }, 'a refused command keeps the fragments', row)
  row = t.run('n1', edit)
  t.check(row['status'].zero? && mine.none? { |path| File.exist?(path) } && File.exist?(old), 'the fragments in TMPDIR are deleted, no others', row)
  puts 'ok add-step / edit: replies after the load, routed to n1\'s M, new step found at once'

  # 1b. spec docs: the material of the project, uncommitted in the user's checkout, goes to main.
  git = ->(*args) { IO.popen([t.git_env, 'git', '-C', t.workspace, *args], &:read) }
  put = lambda do |path, text|
    full = File.join(t.workspace, path)
    FileUtils.mkdir_p(File.dirname(full))
    File.binwrite(full, text)
  end
  put.call("#{docs}/界面/新 图.md", "# new\n")
  put.call("#{docs}/p.bin", "a\0b")
  put.call("#{docs}/old.md", "ONE\n\ntwo\n\nthree\n")
  File.delete(File.join(t.workspace, docs, 'gone.md'))
  put.call('gsdv-spec/docs/repo.md', "the repository's\n")
  put.call('notes.txt', "mine\n")
  put.call('staged.txt', "staged\n")
  t.git('add', 'staged.txt')
  commit_docs = ->(why) { t.run('n1', ['spec', 'docs', 'workspace#p001/t001', '--why', why]) }
  row = commit_docs.call('调研写完')
  t.check(row['status'].zero? && row['out'].include?("已提交 #{docs}/ 的 4 个文件") && !row['out'].include?('未激活'), 'spec docs of a task commits its project\'s folder', row)
  wrote = git.call('-c', 'core.quotePath=false', 'show', '--format=%s', '--name-status', '--no-renames', 'main').lines.map(&:strip).reject(&:empty?)
  t.check(wrote == ['spec(p001): docs', "D\t#{docs}/gone.md", "M\t#{docs}/old.md", "A\t#{docs}/p.bin", "A\t#{docs}/界面/新 图.md"], 'one commit with these files only', wrote)
  left = git.call('status', '--porcelain').lines.map(&:chomp).sort
  t.check(left == ['?? gsdv-spec/docs/', '?? notes.txt', 'A  staged.txt'], 'the rest is as it was, the files are committed', left)
  row = commit_docs.call('再来一次')
  t.check(row['status'].zero? && row['out'].include?("#{docs}/ 没有要提交的改动"), 'nothing left to commit', row)
  # Another branch, from before that commit: old.md still starts with `one` there.
  t.check(t.git('switch', '-q', '-c', 'side', 'main~1'), 'on another branch')
  put.call("#{docs}/old.md", "one\n\ntwo\n\nTHREE\n")
  put.call("#{docs}/side.md", "side\n")
  side = git.call('rev-parse', 'side')
  row = commit_docs.call('在别的分支上写的')
  t.check(row['status'].zero? && row['out'].include?('2 个文件'), 'committed from another branch', row)
  t.check(t.on_main("#{docs}/old.md") == "ONE\n\ntwo\n\nTHREE\n" && t.on_main("#{docs}/side.md") == "side\n", 'both changes of old.md are on main', t.on_main("#{docs}/old.md"))
  t.check(git.call('rev-parse', 'side') == side && git.call('branch', '--show-current').strip == 'side' && File.read(File.join(t.workspace, docs, 'old.md')).start_with?('one'),
          'the branch and its files stay')
  row = commit_docs.call('没有新的')
  t.check(row['status'].zero? && row['out'].include?('没有要提交的改动'), 'nothing new from there', row)
  put.call("#{docs}/old.md", "eins\n\ntwo\n\nTHREE\n")
  row = commit_docs.call('同一行')
  t.check(row['status'] == 1 && row['err'].include?("#{docs}/old.md") && t.on_main("#{docs}/old.md").start_with?('ONE'), 'a line both changed is refused', row)
  t.check(t.git('checkout', '-q', '--', docs) && File.delete(File.join(t.workspace, docs, 'side.md')) == 1 && t.git('switch', '-q', 'main') && t.git('rm', '-q', '--cached', 'staged.txt'), 'back on main')
  %w[notes.txt staged.txt gsdv-spec/docs/repo.md].each { |path| File.delete(File.join(t.workspace, path)) }
  puts 'ok spec docs: only that folder committed, clean afterwards; from another branch merged or refused'

  # 2. fact reaches the open change below its node; amend checks its cases.
  # m1 (started by its first mail) opens a change on a step.
  start = lambda do |step, change|
    t.wait_for('m1 runs') { File.size?(t.peer('m1', '.json')) && t.alive?(t.pids('m1').last) }
    row = t.run('m1', ['start', step])
    t.check(row['status'].zero? && row['out'].include?("开了 #{change}"), "m1 starts #{step}", row)
    # Its K's worktree; returns the path.
    row = t.run('m1', ['--json', 'declare', change.sub('c', 'k'), change])
    path = JSON.parse(row['out'])['worktrees'].first['path']
    t.check(File.directory?(path), "#{change} has a worktree", row)
    path
  end
  start.call('workspace#p001/t001/aaaaa1', 'c1')
  row = t.run('n1', ['fact', '测试机：lab-b', '--scope', 'workspace#p001/t001'])
  t.check(row['status'].zero? && row['out'].include?('已发给在做的变更：c1'), 'fact reply', row)
  t.check(t.on_main(TASK).include?('测试机：lab-b'), 'the fact is in the task document')
  t.saved('the fact mailed on c1') { |l| mail.call(l).any? { |m| m['change'] == 'c1' && m['kind'] == 'fact' } }
  row = t.run('m1', ['inbox'])
  t.check(row['out'].include?('叫醒 k1：c1') && row['out'].include?('[约定更新]') && !row['out'].include?('declare'), 'a fact wakes the K and asks for no declare', row)
  # Facts that no longer hold go, the others stay.
  t.check(t.run('n1', ['fact', '账号：qa', '--scope', 'workspace#p001/t001'])['status'].zero?, 'a second fact')
  row = t.run('n1', ['fact', '--drop', '测试机', '--drop', '网关', '--scope', 'workspace#p001/t001', '--why', '改由 gsdv 排'])
  t.check(row['status'] == 1 && row['err'].include?('没有写着「网关」') && row['err'].include?('测试机、账号'), 'an unknown key refused with those there are', row)
  row = t.run('n1', ['fact', '--drop', '测试机', '--scope', 'workspace#p001/t001', '--why', '改由 gsdv 排'])
  t.check(row['status'].zero? && row['out'].include?('已发给在做的变更：c1'), 'drop reply', row)
  t.check(!t.on_main(TASK).include?('lab-b') && t.on_main(TASK).include?('- 账号：qa'), 'only that line is gone', t.on_main(TASK))
  t.saved('mailed on c1') { |l| mail.call(l).any? { |m| m['change'] == 'c1' && m['text'].include?('不再算数，已经删掉：「测试机」。改由 gsdv 排') } }
  t.check(t.run('n1', ['fact', '--drop', '账号', '--scope', 'workspace#p001/t001', '--why', '不用了'])['status'].zero? && !t.on_main(TASK).include?('测试环境'), 'the empty section goes too', t.on_main(TASK))
  t.run('m1', ['inbox'])
  row = t.run('n1', ['amend', 'c1', '关闭改成最小化'])
  t.check(row['status'] == 1 && row['err'].include?('--invalidates'), 'amend without --invalidates refused', row)
  row = t.run('n1', ['amend', 'c1', '--invalidates', '不存在', '关闭改成最小化'])
  t.check(row['status'] == 1 && row['err'].include?('没有 case「不存在」') && row['err'].include?('关闭 case'), 'unknown case named', row)
  File.write(File.join(t.workspace, TASK), t.on_main(TASK).sub("关掉窗口。\n", "关掉窗口。\n#### 重开 case\n再打开。\n"))
  t.check(t.git('commit', '-qm', 'a case by hand', '--', TASK), 'a case committed by hand')
  row = t.run('n1', ['amend', 'c1', '--invalidates', '关闭 case', '关闭改成最小化'])
  t.check(row['status'].zero? && row['out'].include?('c1 进入 plan 1'), 'amend by case title', row)
  ledger = t.saved('amendment recorded') { |l| l.dig('changes', 'c1', 'amendments')&.size == 1 }
  t.check(mail.call(ledger).any? { |m| m['change'] == 'c1' && m['kind'] == 'amended' }, 'amend mailed on c1', ledger['mail'])
  t.check(ledger.dig('changes', 'c1', 'plan_specs').keys == %w[0 1], 'the new plan has its document snapshot', ledger.dig('changes', 'c1'))
  commit = ledger.dig('changes', 'c1', 'plan_specs', '1', 'commit')
  read = IO.popen([t.git_env, 'git', '-C', t.workspace, 'show', "#{commit}:#{TASK}"], &:read)
  t.check(read.include?('#### 打开 case {#op01}') && read.match?(/^#### 关闭 case \{#[0-9a-f]{4}\}$/) && read.match?(/^#### 重开 case \{#[0-9a-f]{4}\}$/),
          'every case has its ID in the new snapshot', read)
  puts 'ok fact mailed below its node; amend refuses no / unknown cases, its snapshot has every case ID'

  # 3. spec drop cancels the step's open change and withdraws its question.
  c2_tree = start.call('workspace#p001/t001/bbbbb2', 'c2')
  t.saved('c2 and its tree written') { |l| l.dig('worktrees', 'c2') }
  t.restart do |l|
    l['questions'] ||= {}
    l['questions']['d9'] = {ns: 'main', asker: {role: 'm', id: 'm1'}, kind: {kind: 'ask'}, change: 'c2',
                            text: '退款走哪个通道？', at: 0, state: {state: 'pending'}}
    # Asked by c1's K after its snapshot: answered in 3b.
    l['questions']['d8'] = {ns: 'main', asker: {role: 'k', m: 'm1', label: 'k1'}, kind: {kind: 'ask'}, change: 'c1',
                            text: '列名用中文吗？', at: (Time.now.to_f * 1000).to_i, state: {state: 'pending'}}
    l['serials']['question'] = 9
  end
  t.open('n1')
  row = t.run('n1', ['spec', 'drop', 'workspace#p001/t001/bbbbb2'])
  t.check(row['status'].zero? && row['out'].include?('已取消 c2'), 'drop reply names the cancelled change', row)
  t.check(!t.on_main(TASK).include?('bbbbb2'), 'the step is gone from main')
  ledger = t.saved('c2 cancelled, d9 withdrawn') do |l|
    l.dig('changes', 'c2', 'cancelled', 'by') == 'n1' && l.dig('questions', 'd9', 'state', 'state') == 'withdrawn'
  end
  t.check(mail.call(ledger).any? { |m| m['change'] == 'c2' && m['kind'] == 'cancelled' }, 'cancel mailed on c2', ledger['mail'])
  t.wait_for('c2 tree gone') { !File.exist?(c2_tree) }
  puts 'ok spec drop: open change cancelled, its question withdrawn, its tree gone'

  # 3b. A conclusion written into the document, then the answer: one instruction for the K. The
  # edit alone tells m1 to `declare` for a new snapshot; the answer renews it by itself.
  t.open('c-main')
  t.wait_for('m1 runs again') { t.alive?(t.pids('m1').last) }
  row = t.run('c-main', ['spec', 'edit', 'workspace#p001/t001/aaaaa1', '--old-file', fragment.call('col-old.md', '导出 CSV。'),
                         '--new-file', fragment.call('col-new.md', '导出 CSV。列名用中文。'), '--why', 'E2E 列名'])
  t.check(row['status'].zero? && row['out'].include?('挂在 c1 上'), 'the conclusion goes into the step', row)
  row = t.run('m1', ['inbox'])
  t.check(row['out'].include?('[文档变更]') && row['out'].include?('先 `declare k1 c1`'), 'the edit alone asks for a declare', row)
  row = t.run('c-main', ['answer', 'd8', '用中文'])
  t.check(row['status'].zero?, 'answer d8', row)
  row = t.run('m1', ['inbox'])
  t.check(row['out'].include?('叫醒 k1：c1') && row['out'].include?('[答复]') && !row['out'].include?('declare'), 'after the answer no declare is left to do', row)
  told = JSON.parse(t.run('m1', {argv: ['--json', 'inbox'], as: 'k1'})['out'])['mail'].last(2)
  t.check(told.map { |m| m['kind'] } == %w[doc_change answer] && told.last['text'].include?('以文档为准'), 'k1 reads the edit and the answer together', told)
  t.saved('the snapshot has the conclusion') do |l|
    commit = l.dig('changes', 'c1', 'plan_specs', '1', 'commit')
    commit && IO.popen([t.git_env, 'git', '-C', t.workspace, 'show', "#{commit}:#{TASK}"], &:read).include?('列名用中文')
  end
  puts 'ok a conclusion written into the document, then the answer: the snapshot renewed, one instruction'

  # 4. A step deleted by a direct commit cancels its open change as well.
  c3_tree = start.call('workspace#p001/t002/ccccc3', 'c3')
  File.write(File.join(t.workspace, MISC), MISC_TEXT.sub(/## \[ \]ccccc3.*?(?=## \[ \]ddddd4)/m, ''))
  File.write(File.join(t.workspace, TASK), t.on_main(TASK).sub('列名用中文。', '列名用中文，逗号分隔。'))
  t.check(t.git('commit', '-qam', 'drop the log step'), 'direct commit')
  # No spec command, no focus event: gsdv's own look at the branch (every 30 s) finds it.
  ledger = t.saved('the direct commit found by itself', 45) { |l| l.dig('changes', 'c3', 'cancelled', 'by') == 'gsdv' }
  t.check(mail.call(ledger).any? { |m| m['m'] == 'm1' && m['change'] == 'c1' && m['kind'] == 'doc_change' && m['text'].start_with?('git changed') },
          'm1 told of the direct edit on c1', ledger['mail'])
  # Nothing moves: the next look reads the head and loads no documents.
  sleep 3 # the load's own follow-ups end
  from = File.readlines(git_log).size
  sleep 33
  calls = File.readlines(git_log).drop(from)
  t.check(calls.any? { |line| line.include?('rev-parse --verify -q refs/heads/main') } && calls.none? { |line| line.include?('ls-tree') },
          'the look alone loads nothing', calls)
  old = fragment.call('old2.md', '统计。')
  new = fragment.call('new2.md', '统计 PV。')
  row = t.run('n1', ['spec', 'edit', 'ddddd4', '--old-file', old, '--new-file', new])
  t.check(row['status'].zero?, 'a later spec write', row)
  t.check(mail.call(ledger).any? { |m| m['change'] == 'c3' && m['text'].include?('已从规格中删除') }, 'M told on c3', ledger['mail'])
  t.wait_for('c3 tree gone') { !File.exist?(c3_tree) }
  puts 'ok a direct commit is found without focus or command: its M is told, a deleted step\'s change cancelled, its tree gone; nothing moved, nothing loaded'

  # 5. gsdv killed mid-commit (branch lock held) leaves no lock; the next write commits.
  lock = File.join(t.workspace, '.git', 'refs', 'heads', 'main.lock')
  File.write(slow, '')
  old = fragment.call('old3.md', '导出 CSV。')
  new = fragment.call('new3.md', '导出 CSV，UTF-8。')
  t.trigger('n1', '.run', ['spec', 'edit', 'aaaaa1', '--old-file', old, '--new-file', new,
                           '--why', 'E2E kill mid-commit'].to_json)
  t.wait_for('the checkout update under the branch lock', 60) { File.exist?(slow + '.hit') }
  t.check(File.exist?(lock), 'the branch lock is held mid-commit')
  t.kill_gsdv
  t.wait_for('the branch lock released after the kill', 15) { !File.exist?(lock) }
  File.delete(slow)
  t.restart
  t.open('n1')
  row = t.run('n1', ['spec', 'edit', 'aaaaa1', '--old-file', old, '--new-file', new])
  t.check(row['status'].zero? && row['out'].include?('已写入'), 'the next spec write after the kill commits', row)
  t.check(t.on_main(TASK).include?('导出 CSV，UTF-8。'), 'the edit is on main')
  puts 'ok kill mid-commit: no lasting main.lock, the next write commits'

  # 6. branch lists the spec branch gsdv owns.
  row = t.run('n1', ['branch'])
  t.check(row['status'].zero? && row['out'].include?('workspace：main（gsdv 设置）'), 'branch list', row)
  t.check(system(t.git_env, 'git', '-C', t.workspace, 'branch', 'old', IO.popen([t.git_env, 'git', '-C', t.workspace, 'rev-list', '--max-parents=0', 'main'], &:read).strip), 'a branch without the tasks')
  start.call('workspace#p001/t002/ddddd4', 'c4')
  t.saved('c4 written') { |l| l.dig('changes', 'c4') }
  about = ->(l) { [mail.call(l).size, l['questions'].to_h.size, l['changes'].values.count { |c| c['cancelled'] }] }
  before = about.call(t.ledger)
  switch = lambda do |branch|
    row = t.run('n1', ['branch', 'workspace', branch])
    t.check(row['status'].zero?, "branch workspace #{branch}", row)
  end
  switch.call('old')
  row = t.run('n1', ['spec', 'add-task', 'workspace#p001', '--name', 'side', '--file', fragment.call('side.md', "# side\n\n旁支。\n")])
  t.check(row['status'].zero? && row['out'].include?('→ m1'), 'a write on the new branch is routed', row)
  ledger = t.saved('the new branch recorded, the write mailed') { |l| l.dig('doc_repos', '') == 'old' && mail.call(l).size > before[0] && l }
  now = about.call(ledger)
  t.check(now == [before[0] + 1, before[1], before[2]], 'only the write is a change: nothing cancelled', [before, now, ledger['changes'].transform_values { |c| c['cancelled'] }])
  switch.call('main')
  ledger = t.saved('main recorded again') { |l| l.dig('doc_repos', '') == 'main' && l }
  t.check(about.call(ledger) == now && ledger.dig('changes', 'c1', 'cancelled').nil? && ledger.dig('changes', 'c4', 'cancelled').nil?, 'nor on the way back', ledger['mail'])
  puts 'ok branch lists the spec branch gsdv owns; another spec branch is a new baseline, open changes go on'

  # 7. init / add-project / add-task in a new repository; --coord scaffolding; the snapshot's
  #    coordination node; the user's words in the feed.
  spec_json = lambda do |*argv|
    row = t.run('n1', ['--json', 'spec', *argv, '--why', "E2E spec #{argv.first}"])
    t.check(row['status'].zero?, "spec #{argv.first(2).join(' ')}", row)
    JSON.parse(row['out'])
  end
  root_body = fragment.call('extra-root.md', "# extra\n\n公共库。\n")
  spec_json.call('init', 'extra', '--file', root_body)
  roots = listed.(libs['extra']).select { |path| path.end_with?('root.md') && path.count('/') == 1 }
  t.check(roots.size == 1 && shown.(libs['extra'], roots.first).include?('公共库。'), 'spec init wrote extra\'s first root on main', listed.(libs['extra']))
  spec_json.call('add-project', 'extra', '--name', 'core', '--file', fragment.call('core.md', "# core\n\n核心。\n"))
  project = listed.(libs['extra']).find { |path| path.match?(%r{\Agsdv-spec/ps/[0-9a-z]+\.core/root\.md\z}) }
  t.check(project && shown.(libs['extra'], project).include?('核心。'), 'spec add-project wrote ps/<id>.core/root.md', listed.(libs['extra']))
  pid = project[%r{ps/([0-9a-z]+)\.core/}, 1]
  spec_json.call('add-task', "extra##{pid}", '--name', 'api', '--file', fragment.call('api.md', "# api\n\n接口。\n\n## References\n"))
  task = listed.(libs['extra']).find { |path| path.match?(%r{\Agsdv-spec/ps/#{pid}\.core/[0-9a-z]+\.task-api\.md\z}) }
  t.check(task && shown.(libs['extra'], task).include?('接口。'), 'spec add-task wrote <id>.task-api.md in the project', listed.(libs['extra']))
  # The first step moves the task's `## References` out of its description: the task is not changed.
  tid = task[%r{/([0-9a-z]+)\.task-api}, 1]
  spec_json.call('add-step', "extra##{pid}/#{tid}", '--title', '接口一', '--file', body)
  ledger = t.saved('the new step routed') { |l| (l['mail'].to_a + l['questions'].to_h.values).any? { |row| row.to_json.include?('接口一') } }
  told = (ledger['mail'].to_a + ledger['questions'].to_h.values).map(&:to_json).select { |text| text.include?('改了task「api') }
  t.check(told.empty?, 'the first step of a task does not report the task as changed', told)
  puts 'ok spec init / add-project / add-task: extra\'s root, project and task on its main; its first step reports only itself'

  step_body = fragment.call('common-step.md', "公共导出。\n\n### 需要验证如下\n#### 公共导出 case\n得到文件。\n")
  added = spec_json.call('add-step', 'common', '--coord', 'workspace#p001/t001', '--title', '公共导出', '--file', step_body)
  common_step = added['spec_id']
  t.check(common_step.to_s.match?(%r{\Acommon#[0-9a-z]+/[0-9a-z]+/[0-9a-z]{6}\z}), 'the scaffolded step\'s ID', added)
  scaffolded = listed.(libs['common'])
  scaffold_task = scaffolded.find { |path| path.match?(%r{\Agsdv-spec/ps/[0-9a-z]+\.shop/[0-9a-z]+\.task-shop\.md\z}) }
  t.check(scaffolded.any? { |path| path.end_with?('root.md') && path.count('/') == 1 } && scaffold_task &&
          scaffolded.any? { |path| path.match?(%r{\Agsdv-spec/ps/[0-9a-z]+\.shop/root\.md\z}) }, '--coord scaffolded root, project and task', scaffolded)
  text = shown.(libs['common'], scaffold_task)
  t.check(text.include?("#{common_step.split('/').last} 公共导出") && text.include?('## References') &&
          text.include?("workspace/#{TASK}"), 'the scaffolded task holds the step and cites the coordination task', text)
  puts 'ok --coord: common\'s root, project and task scaffolded around the step, citing the coordination task'

  # The coordination task lists the new step among its parts (a direct commit; the next load has it).
  File.write(File.join(t.workspace, TASK), t.on_main(TASK) + "\n## References\n[1] common##{common_step.split('/').last}\n")
  t.check(t.git('commit', '-qam', 'the coordination task lists the common step'), 'reference commit')
  # The user types one line to n1; n1's next spec commit counts it in the feed, the one after it 0.
  t.show('n1')
  said = '告警阈值改成 五分钟'
  t.keys('-l', said)
  t.keys('Enter')
  t.wait_for('n1 got the typed line') { t.rows('n1', '.inputs').any? { |input| input['via'] == 'terminal' && input['text'] == said } }
  first = fragment.call('said-old.md', '统计 PV。')
  second = fragment.call('said-new.md', '统计 PV 和 UV。')
  row = t.run('n1', ['spec', 'edit', 'ddddd4', '--old-file', first, '--new-file', second, '--why', 'E2E 原话'])
  t.check(row['status'].zero?, 'the spec write after the typed line', row)
  row = t.run('n1', ['spec', 'edit', 'ddddd4', '--old-file', second, '--new-file', first, '--why', 'E2E 原话 again'])
  t.check(row['status'].zero?, 'the next spec write', row)
  ledger = t.saved('both feed rows') { |l| l.fetch('doc_changes', []).count { |r| r['why'].start_with?('E2E 原话') } == 2 }
  rows = ledger['doc_changes'].select { |r| r['why'].start_with?('E2E 原话') }
  t.check(rows.map { |r| r.dig('growth', 'said') } == [said.gsub(/\s/, '').size, 0], 'the feed counts the user\'s words once', rows)
  puts "ok feed: 原话 #{said.gsub(/\s/, '').size} 字 on the commit after the typed line, 0 on the next"

  t.open('m1') unless t.pids('m1').last && t.alive?(t.pids('m1').last)
  started = JSON.parse(t.run('m1', ['--json', 'start', common_step])['out'])
  change = started['change']
  row = t.run('m1', ['declare', 'k1', change])
  t.check(row['status'].zero?, 'declare the common step\'s change', row)
  view = JSON.parse(t.run('m1', ['--json', 'change', change])['out'])
  snapshot = view.dig('change', 'plan_specs', '0')
  reference = snapshot && snapshot['references']&.first
  head = IO.popen([t.git_env, 'git', '-C', t.workspace, 'rev-parse', 'main'], &:read).strip
  t.check(snapshot && snapshot['repo'] == 'libs/common' && reference && reference['node'] == 'workspace#p001/t001' &&
          reference['repo'] == '' && reference['document'] == TASK && reference['commit'] == head,
          'the plan snapshot records the coordination task at the workspace\'s commit', snapshot)
  text = t.run('m1', ['change', change])['out']
  t.check(text.include?("（引用 workspace#p001/t001：#{TASK} @ #{head[0, 7]}）"), 'change C names the coordination task\'s document', text)
  refs = IO.popen([t.git_env, 'git', '-C', t.workspace, 'for-each-ref', '--format=%(objectname)', "refs/nmk/snap/#{change}/"], &:read).split
  t.check(refs == [head], 'a snapshot ref keeps the workspace commit', refs)
  puts 'ok snapshot: the coordination task above the step recorded at its commit, named by change C, kept by a ref'
  puts 'PASS nmk_spec'
end
RUBY
