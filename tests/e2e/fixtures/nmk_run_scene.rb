# A scene for the tests gsdv runs of an NMK delivery: gsdv's own leases with two registered machines
# that do not exist (lab1, lab2), scripts of the repository's tests/e2e that only look at files of
# the code they are run in, and the helpers nmk_run_tests.sh and nmk_land_tests.sh share.
# Example: RunScene.run('run', steps: {'sa0001' => 'Alpha'}, cases: {}) { |s| s.begin_change('sa0001', 'k1') }
require File.expand_path('tests/e2e/fixtures/nmk_v2_scene.rb')

# The lines of AGENTS.md: gsdv's leases, and who runs the tests.
LEASE = '测试机租约：gsdv（机器登记在 .gsdv/machines.json，在工作区根目录用 make lease-* 申请和释放）'
OWN_TARGETS = '反复验证：工作区 Makefile（自带）'
# What the code says about how its tests go: a file here makes one fail. Besides, `tasks` waits
# while there is `<run_dir>/wait` and fails while there is `<run_dir>/flaky`, whatever the code.
LOST, DOUBLED, UNDEPLOYABLE = %w[src/lost.txt src/doubled.txt src/undeployable.txt]

DEPLOY = <<~SH
  # resources: svc-a
  echo "$MACHINE $HOLDER" >> "$OUT/deploys"
  [ ! -f #{UNDEPLOYABLE} ] || { echo 'svc-a does not start'; exit 1; }
SH
TASKS = <<~SH
  # resources: svc-a:shared
  # minutes: 5
  echo $$ >> "$OUT/tasks-runs"
  echo '{"test": "重启后还在", "step": "重启"}'
  while [ -f "$WORKSPACE/../wait" ]; do sleep 0.2; done
  sleep 0.2
  echo '{"test": "重启后还在", "step": "检查"}'
  echo '{"test": "重启后还在", "metric": "启动用时", "value": 1.2, "unit": "s", "better": "lower"}'
  if [ -f #{LOST} ] || [ -f "$WORKSPACE/../flaky" ]; then echo '{"test": "重启后还在", "result": "fail", "reason": "任务少了 3 个"}'
  else echo '{"test": "重启后还在", "result": "pass"}'; fi
  echo '{"test": "重名被拒绝", "step": "创建"}'
  if [ -f #{DOUBLED} ]; then echo '{"test": "重名被拒绝", "result": "fail", "reason": "建了两个同名的"}'
  else echo '{"test": "重名被拒绝", "result": "pass"}'; fi
SH
PAGE = <<~SH
  # resources: svc-b:shared
  echo $$ >> "$OUT/page-runs"
  echo '{"test": "首屏", "step": "打开"}'
  echo '{"test": "首屏", "result": "pass"}'
SH
# The workspace's own targets: the same two tests, without a script of tests/e2e.
MAKEFILE = <<~MAKE
  verify-list:
  \t@echo '{"name": "重启后还在", "resources": {"svc-a": "exclusive"}, "minutes": 3}'
  \t@echo '{"name": "重名被拒绝", "resources": {"svc-a": "shared"}}'
  verify-run:
  \t@echo "$(MACHINE) $(HOLDER) $(TESTS)" >> "$(OUT)/asked"
  \t@echo '{"stage": "deploy"}'
  \t@for test in $$(echo "$(TESTS)" | tr , ' '); do \\
  \t  echo "{\\"test\\": \\"$$test\\", \\"step\\": \\"检查\\"}"; \\
  \t  if [ "$$test" = 重名被拒绝 ] && [ -f "$(DIR)/#{DOUBLED}" ]; then \\
  \t    echo "{\\"test\\": \\"$$test\\", \\"result\\": \\"fail\\", \\"reason\\": \\"建了两个同名的\\"}"; \\
  \t  else echo "{\\"test\\": \\"$$test\\", \\"result\\": \\"pass\\"}"; fi; done
  \t@echo '{"end": true, "run": "r81"}'
  verify-show:
  \t@echo "details of $(RUN)"
MAKE

# A scene whose workspace uses gsdv's leases with lab1 and lab2 and runs its tests by `verify`, each of
# its `steps` with the cases `cases` names besides its own: {'sa0001' => %w[a012]}.
class RunScene < NmkScene
  # Example: RunScene.new('run', steps: {'sa0001' => 'Alpha'}, cases: {}, verify: LeaseGate::VERIFY_LINE).
  def initialize(name, steps:, cases:, verify:, files: {})
    super(name, ms: %w[m1], steps: steps, files: files, env: {'GSDV_NMK_MACHINE_RETRY_SECS' => '1'})
    task = "gsdv-spec/ps/#{PROJECT}/#{TASK}"
    cases.each do |step, ids|
      text = File.read(File.join(@workspace, task))
      own = "#{@steps[step]} 可用。\n"
      commit(@workspace, task, text.sub(own, own + ids.map { |id| "\n#### #{@steps[step]} #{id} case {##{id}}\n可用。\n" }.join))
    end
    File.write(File.join(@workspace, '.git', 'info', 'exclude'), "/AGENTS.md\n/.gsdv/\n/Makefile\n")
    File.write(File.join(@workspace, 'AGENTS.md'), "# Rules\n\n## gsdv\n\n#{LEASE}\n#{verify}\n")
    FileUtils.mkdir_p(File.join(@workspace, '.gsdv'))
    File.write(File.join(@workspace, '.gsdv', 'machines.json'), {lab1: {address: 'lab1'}, lab2: {address: 'lab2'}}.to_json)
  end

  # Start the change of `step` for K `k`. Example: begin_change('sa0001', 'k1') -> "c1".
  def begin_change(step, k)
    json('m1', ['start', node(step)])['change'].tap { |c| json('m1', ['declare', k, c]) }
  end

  # The worktree of a change. Example: tree('c1') -> "<nmk dir>/worktrees/c1".
  def tree(change)
    File.join(@nmk_dir, 'worktrees', change)
  end

  # Take files out of a change's branch. Example: drop('c1', 'src/lost.txt').
  def drop(change, *files)
    git('rm', '-q', '--', *files, dir: tree(change))
    git('commit', '-qm', "without #{files.join(' ')}", dir: tree(change))
  end

  # K `k` delivers `change`: each case with the words of its proof; the reply has to take it.
  # Example: deliver('k1', 'c1', 'c001' => ['--run', 'tasks', '--machine', 'lab1']).
  def deliver(k, change, proofs)
    json('m1', ['result', 'done', *proofs.flat_map { |id, proof| ['--case', id, *proof] }, '--change', change], as: k)
  end

  # Run `gsdv lease` as agent `who`. Example: lease('c-main', 'acquire', 'lab1') -> what it prints.
  def lease(who, *args)
    env = JSON.parse(File.read(peer(who, '.json'))).slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID')
    out, err, status = Open3.capture3(env, @binary, 'lease', *args)
    check(status.success?, "gsdv lease #{args.join(' ')}", out + err)
    out
  end

  # Who holds what on lab1. Example: lab1 -> {"workspace/gsdv/t1" => {"svc-a" => "exclusive"}}.
  def lab1
    machine = JSON.parse(lease('c-main', 'list'))['machines'].find { |one| one['machine'] == 'lab1' }
    machine['leases'].to_h { |one| [one.dig('info', 'holder'), one['claims']] }
  end

  # The journal's `verify` rows of a change, those that ended or, given `state`, those in it.
  # Example: runs('c1').last['results'].keys -> ["a002", "c001"]; runs('c1', 'running').size -> 2.
  def runs(change, state = nil)
    journal.select { |row| row['ev'] == 'verify' && row['change'] == change && (state ? row['state'] == state : row['verdict']) }
  end

  # The directories the runs of a change left on lab1, oldest first. Example: -> ["…/c1/r12…/lab1.0"].
  def outs(change)
    Dir.glob(File.join(@nmk_dir, 'evidence', change, 'r*', 'lab1.*')).sort_by { |path| File.birthtime(path) rescue File.mtime(path) }
  end

  # Lines of `file` in the output of one run. Example: lines(out, 'deploys') -> ["lab1 workspace/gsdv/t1"].
  def lines(out, file)
    path = File.join(out, file)
    File.file?(path) ? File.readlines(path, chomp: true) : []
  end

  # Deliver, wait for the run to end and return the [验证失败] mail it left on the change.
  # Example: failed('k1', 'c1', {…}) -> {"kind" => "verify_failed", "text" => "你的 result c1 …"}.
  def failed(k, change, proofs)
    ended = runs(change).size
    deliver(k, change, proofs)
    wait_for("#{change} failed") { runs(change).size > ended }
    check(runs(change).last['verdict'] == 'failed', 'the run failed', runs(change).last)
    mail = json('m1', ['inbox'], as: k)['mail'].select { |one| one['kind'] == 'verify_failed' }
    check(mail.size == 1, 'one mail for one run', mail)
    mail.first
  end

  # What `change C` says, once it has `word` (reads are limited, so a few tries). Example:
  # said('c1', '等 lab1') -> "c1 · NS Main · …".
  def said(change, word)
    text = nil
    6.times do
      text = run('m1', ['change', change])['out']
      return text if text.include?(word)
      sleep 1
    end
    check(false, "change #{change} says #{word}", text)
  end

  # K `k` runs `gsdv verify` in the worktree of its `change`, inside the M's process.
  # Example: verify('k1', 'c1', 'return', 't3') -> what it prints.
  def verify(k, change, *args)
    run('m1', {argv: args, as: k, tool: 'verify', dir: tree(change)}).values_at('out', 'err').join
  end

  # K `k` borrows lab1 for its `change`. Example: borrow('k1', 'c1') -> "t3".
  def borrow(k, change)
    said = verify(k, change, 'borrow', '--machine', 'lab1', '--takes', 'all', '--minutes', '30', '试一下')
    said[/借给你了（(t\d+)）/, 1] || check(false, "#{k} borrows lab1", said)
  end

  # K `k` runs tests of its `change` on a machine it has borrowed.
  # Example: try('k1', 'c1', 'page', '--on', 't3') -> what `gsdv verify run` prints.
  def try(k, change, *args)
    verify(k, change, 'run', *args)
  end

  # The mail that asks the M of the accepted `change` whether it lands, once it waits for that; the
  # M's other unread mail is read with it. Example: asks('c1') -> "[合入受阻] c1 已验收，还没合入：…".
  def asks(change)
    waits = "#{change} 已验收，还没合入"
    wait_for("#{change} waits for its M") do
      ledger['mail'].to_a.any? { |one| one['kind'] == 'land_held' && !one['read_m'] && one['text'].include?(waits) }
    end
    mail = json('m1', ['inbox'])['mail'].select { |one| one['kind'] == 'land_held' && one['text'].include?(waits) }
    check(mail.size == 1, 'one mail for one question', mail)
    mail.first['text']
  end

  # Whether the step is checked off on main. Example: ticked?('sa0001') -> true.
  def ticked?(step)
    git('show', "main:gsdv-spec/ps/#{PROJECT}/#{TASK}").include?("## [x]#{step}")
  end

  # Run the block with the started scene, its M and main dialogue open; always clean up. `verify` is
  # the line of AGENTS.md, `makefile` the workspace's own one.
  # Example: run('make', steps: {…}, cases: {}, verify: OWN_TARGETS, makefile: MAKEFILE) { |s| … }.
  def self.run(name, steps:, cases:, verify: LeaseGate::VERIFY_LINE, makefile: nil)
    scripts = makefile ? {} : {'tests/e2e/deploy.sh' => DEPLOY, 'tests/e2e/tasks.sh' => TASKS, 'tests/e2e/page.sh' => PAGE}
    scene = new(name, steps: steps, cases: cases, verify: verify, files: scripts)
    File.write(File.join(scene.workspace, 'Makefile'), makefile) if makefile
    scene.start
    scene.open('c-main')
    scene.open('m1')
    yield scene
  rescue StandardError
    puts(scene.screen) rescue nil
    raise
  ensure
    FileUtils.rm_f(File.join(scene.run_dir, 'wait')) if scene
    scene&.cleanup
  end

  # The words of a proof by `test` on lab1. Example: on_lab1('tasks') -> ["--run", "tasks", "--machine", "lab1"].
  def on_lab1(test)
    ['--run', test, '--machine', 'lab1']
  end
end
