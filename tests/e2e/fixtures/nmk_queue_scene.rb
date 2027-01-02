# A scene for the queue for the test machines: four machines that do not exist (lab1–lab4) in a lease
# service of the workspace's own (fixtures/fake_leases.rb), and tests that only say where they run,
# wait as long as they are told and notice themselves when they meet another on a machine they may
# not share. Example: QueueScene.run('queue', ms: %w[m1], ks: 4) { |s| s.tests('k1', 'small') }
require File.expand_path('tests/e2e/fixtures/nmk_v2_scene.rb')
require File.expand_path('tests/e2e/fixtures/fake_leases.rb')

class QueueScene < NmkScene
  LABS = %w[lab1 lab2 lab3 lab4].freeze
  # What the machines are; `tags` changes it.
  TAGS = {'lab1' => %w[x86 ui], 'lab2' => %w[x86], 'lab3' => %w[x86 disk big]}.freeze
  # Each test: what it takes of a machine; "" is the whole one.
  TESTS = {'small' => 'svc-a:shared', 'alone' => 'svc-a', 'other' => 'svc-b', 'whole' => ''}.freeze

  # The code is put on the machines once per run; `uses('deploy')` tells how often.
  DEPLOY = %(# resources: code:shared\necho "deploy $MACHINE $HOLDER" >> "$WORKSPACE/../uses.log"\n)

  # The script of a test. It waits `<run_dir>/secs` seconds (0.2), and while `<run_dir>/wait` or
  # `<run_dir>/wait.<name>` is there; it fails while `<run_dir>/fail` is there; `uses/<machine>/<pid>` is there while it runs.
  # `needs` is what it asks of the machine, e.g. 'ui'.
  def self.script(name, takes, needs = '')
    mode = takes.empty? ? 'x' : takes
    <<~SH
      #{takes.empty? ? '' : "# resources: #{takes}"}
      #{needs.empty? ? '' : "# needs: #{needs}"}
      # minutes: 5
      base="$WORKSPACE/.."
      echo '{"test": "走一遍", "step": "开始"}'
      for machine in $(echo "$MACHINE,$PEERS" | tr ',' ' '); do
        mkdir -p "$base/uses/$machine"
        echo "#{mode}" > "$base/uses/$machine/$$.#{name}"
        for other in "$base/uses/$machine"/*; do
          pid=$(basename "$other"); pid=${pid%%.*}
          [ "$pid" != $$ ] && kill -0 "$pid" 2>/dev/null || continue
          theirs=$(cat "$other" 2>/dev/null)
          case "$theirs/#{mode}" in
            /*|svc-a:shared/svc-a:shared|svc-a*/svc-b|svc-b/svc-a*) ;;
            *) echo "$machine $HOLDER #{name} meets $theirs" >> "$base/clashes" ;;
          esac
        done
      done
      trap 'rm -f "$base"/uses/*/$$.#{name}' EXIT
      trap 'exit 1' TERM
      echo "begin $MACHINE $HOLDER #{name} $$ $PEERS" >> "$base/uses.log"
      sleep "$(cat "$base/secs" 2>/dev/null || echo 0.2)"
      while [ -f "$base/wait" ] || [ -f "$base/wait.#{name}" ]; do sleep 0.1; done
      echo "end $MACHINE $HOLDER #{name} $$" >> "$base/uses.log"
      if [ -f "$base/fail" ]; then echo '{"test": "走一遍", "result": "fail", "reason": "任务少了 3 个"}'
      else echo '{"test": "走一遍", "result": "pass"}'; fi
    SH
  end

  # The workspace's own targets. `verify-prepare` builds what the tests `a`, `b` and `c` need: a file for each that holds
  # the commit. It waits while `<run_dir>/wait.build` is there and fails while `<run_dir>/fail.build` is there; what
  # `<run_dir>/for.build` names, e.g. ["lab2"], is what it is built for, else each machine. A run that does not find
  # what it needs says so in `uses('unbuilt')`. The tests fail on code that has `src/broken.txt`; `uses('ran')` has the commits.
  OWN = <<~'MAKE'
    LOG := $(CURDIR)/..
    HEAD = $$(git -C "$(DIR)" rev-parse HEAD)
    EACH = for t in $$(echo "$(TESTS)" | tr , ' '); do
    verify-list:
    	@echo "list" >> "$(LOG)/uses.log"
    verify-prepare:
    	@echo "build $(TESTS) $(MACHINES)" >> "$(LOG)/uses.log"
    	@echo '{"stage": "compile"}'
    	@while [ -f "$(LOG)/wait.build" ]; do sleep 0.1; done
    	@if [ -f "$(LOG)/fail.build" ]; then echo 'error: no such symbol'; exit 2; fi
    	@$(EACH) echo "$(HEAD)" > "$(PREPARED)/$$t"; done
    	@if [ -f "$(LOG)/for.build" ]; then echo "{\"machines\": $$(cat "$(LOG)/for.build")}"; fi
    verify-run:
    	@$(EACH) \
    	  if [ "$$(cat "$(PREPARED)/$$t")" != "$(HEAD)" ]; then echo "unbuilt $$t" >> "$(LOG)/uses.log"; fi; \
    	  echo "begin $(MACHINE) $(HOLDER) $$t $(TAKES)" >> "$(LOG)/uses.log"; \
    	  echo "ran $(HEAD) $(MACHINE)" >> "$(LOG)/uses.log"; \
    	  while [ -f "$(LOG)/wait" ]; do sleep 0.1; done; \
    	  if [ -f "$(DIR)/src/broken.txt" ]; then r=fail; else r=pass; fi; \
    	  echo "{\"test\": \"$$t\", \"result\": \"$$r\"}"; done
    	@echo '{"end": true, "run": "r1"}'
    verify-show:
    	@echo "$(RUN)"
  MAKE

  attr_reader :leases, :changes

  # `ks` K's, each with a change of its own: changes['k1'] is its ID once `begin_all` ran. They are shared out
  # among `ms` in turn. `own`: the workspace runs its tests itself (OWN).
  def initialize(name, ks:, ms: %w[m1], own: false)
    @ks = (1..ks).map { |at| "k#{at}" }
    @of = @ks.each_with_index.to_h { |k, at| [k, ms[at % ms.size]] }
    steps = (1..ks).to_h { |at| [format('sa%04d', at), "Alpha#{at}"] }
    files = TESTS.to_h { |test, takes| ["tests/e2e/#{test}.sh", self.class.script(test, takes)] }
    files['tests/e2e/deploy.sh'] = DEPLOY
    super(name, ms: ms, steps: steps, files: files, env: {'GSDV_NMK_MACHINE_RETRY_SECS' => '1'})
    @leases = File.join(@run_dir, 'leases')
    FileUtils.mkdir_p(@leases)
    File.write(File.join(@leases, 'state.json'), LABS.to_h { |lab| [lab, {}] }.to_json)
    tags(TAGS)
    service = File.expand_path('tests/e2e/fixtures/fake_leases.rb')
    targets = %w[list acquire release take].map { |one| "lease-#{one}:\n\t@#{RbConfig.ruby} #{service} #{@leases} #{one}\n" }
    File.write(File.join(@workspace, 'Makefile'), targets.join + (own ? OWN : ''))
    verify = own ? '反复验证：工作区 Makefile（自带）' : LeaseGate::VERIFY_LINE
    File.write(File.join(@workspace, '.git', 'info', 'exclude'), "/AGENTS.md\n/Makefile\n")
    File.write(File.join(@workspace, 'AGENTS.md'), "# Rules\n\n## gsdv\n\n测试机租约：工作区 Makefile（自带）\n#{verify}\n")
    @changes = {}
  end

  # What the machines are from now on. Example: tags('lab1' => ['ui']).
  def tags(all)
    File.write(File.join(@leases, 'tags.json.tmp'), all.to_json)
    File.rename(File.join(@leases, 'tags.json.tmp'), File.join(@leases, 'tags.json'))
  end

  # Start a change for every K, with a commit in its worktree.
  def begin_all
    @ks.each_with_index do |k, at|
      change = json(@of[k], ['start', node(format('sa%04d', at + 1))])['change']
      json(@of[k], ['declare', k, change])
      @changes[k] = change
      work(k)
    end
  end

  # The worktree of a K's change.
  def tree(k)
    File.join(@nmk_dir, 'worktrees', @changes.fetch(k))
  end

  # A new commit of K `k`, so that its tests run again.
  def work(k)
    @works = @works.to_i + 1
    commit(tree(k), "src/#{k}.txt", "#{@works}\n")
  end

  # `gsdv verify --as k ARGS`, as the K runs it in its worktree. Example: verify('k1', 'return', 't1').
  def verify(k, *args)
    run(@of.fetch(k), {argv: args, as: k, tool: 'verify', dir: tree(k)})
  end

  # The flags for machines, one entry each; a run on a named one says why.
  # Example: on(%w[x86 any]) -> ["--machine", "x86", "--machine", "any"].
  def on(machines)
    machines = Array(machines)
    machines.flat_map { |one| ['--machine', one] } + (machines.any?(/^lab/) ? ['--why', '只装在这里'] : [])
  end

  # Borrow machines and return the job's ID. Example: borrow('k1', 'lab1', minutes: 30) -> "t1".
  def borrow(k, machines, minutes:, tests: [])
    flags = Array(machines).flat_map { |one| ['--machine', one] } + ['--takes', 'all', '--minutes', minutes.to_s]
    row = verify(k, 'borrow', *flags, *tests.flat_map { |one| ['--test', one] }, '改一下配置')
    row['out'][/t\d+/] || check(false, "#{k} borrows", row)
  end

  # Hand in tests and return the job's ID. Example: tests('k1', 'small', on: 'x86') -> "t1".
  def tests(k, *names, on: 'lab1', more: [])
    row = verify(k, 'run', *names, *on(on), *more)
    check(row['status'].zero?, "#{k} hands in #{names.join(' ')}", row)
    row['out'][/^(t\d+) /, 1] || check(false, 'the reply names the job', row)
  end

  # Commit `text` as `path`, hand tests in as broken on purpose and take the commit back at once; the job's ID.
  # Example: broken('k1', 'small', path: 'src/broken.txt') -> "t1".
  def broken(k, *names, path:, text: "broken\n", on: 'lab1', more: [])
    commit(tree(k), path, text)
    id = tests(k, *names, on: on, more: ['--broken', *more])
    git('reset', '-q', '--hard', 'HEAD~1', dir: tree(k))
    id
  end

  # The file at `<run_dir>/NAME`. Example: flag('wait').
  def flag(name)
    File.join(@run_dir, name)
  end

  # How the lease service fails from now on. Example: fault(down: true); fault.
  def fault(how = {})
    File.write(File.join(@leases, 'fault.json.tmp'), how.to_json)
    File.rename(File.join(@leases, 'fault.json.tmp'), File.join(@leases, 'fault.json'))
  end

  # Ask the lease service itself. Example: lease('acquire', 'lab1', 'ws/else', 'svc-a').
  def lease(what, machine, holder, resources = '')
    env = {'MACHINE' => machine, 'HOLDER' => holder, 'RESOURCES' => resources, 'INFO' => '{}'}
    system(env, RbConfig.ruby, File.expand_path('tests/e2e/fixtures/fake_leases.rb'), @leases, what, out: File::NULL, err: File::NULL)
  end

  # Who holds what. Example: held -> {"lab1" => ["workspace/gsdv/t1"]}; nothing -> {}.
  def held
    state = JSON.parse(File.read(File.join(@leases, 'state.json')))
    state.transform_values(&:keys).reject { |_, holders| holders.empty? }
  end

  # The jobs in the ledger by ID. Example: jobs['t1']['state'].
  def jobs
    ledger['queue'].to_a.to_h { |job| [job['id'], job] }
  end

  # The state of a job. Example: state('t1') -> "waiting", "held", "returning" or nil.
  def state(id)
    state = jobs.dig(id, 'state')
    state.is_a?(Hash) ? state.keys.first : state
  end

  # The lines the tests wrote. Example: uses('begin') -> [["lab1", "workspace/gsdv/t1", "small", "4711"]];
  # of a test on lab1+lab2 -> [["lab1", "workspace/gsdv/t4", "small", "4712", "lab2"]].
  def uses(what)
    File.file?(flag('uses.log')) ? File.readlines(flag('uses.log')).map(&:split).select { |row| row[0] == what }.map { |row| row.drop(1) } : []
  end

  # The mail about a job, read or not; it may name others further down. Example: mail('t1') -> [{"kind" => "tests_done", …}].
  def mail(id)
    ledger['mail'].to_a.select { |one| %w[tests_done machine].include?(one['kind']) && one['text'][/\bt\d+\b/] == id }
  end

  # Wait for the one result of each job, or the two of broken code. Example: done('t1', 't2'); done('t3', mails: 2).
  def done(*ids, seconds: 30, mails: 1)
    wait_for("the results of #{ids.join(' ')}", seconds) { ids.all? { |id| mail(id).any? } && ids.none? { |id| jobs.key?(id) } }
    ids.each { |id| check(mail(id).size == mails, "#{mails} mail for #{id}", mail(id)) }
  end

  # Have m1 run again after a restart: opened, unless gsdv woke it for its mail before.
  def back
    wait_for('m1 runs again', 60) do
      pid = File.readlines(peer('m1', '.pids')).last.to_i
      next true if (Process.kill(0, pid) rescue false)
      show('m1')
      sleep 0.5
      false
    end
  end

  # Kill gsdv with SIGKILL, now.
  def kill
    gsdv = Integer(IO.popen(['tmux', '-L', @socket, 'display-message', '-p', '-t', @pane, '#{pane_pid}'], &:read))
    Process.kill('KILL', gsdv)
    stop
  end

  # Nothing may be left: no machine held, no two at once, no folder of a job, no checkout.
  def clean
    wait_for('the machines are free') { held.empty? }
    wait_for('no job is left') { jobs.empty? && Dir.glob(File.join(@nmk_dir, 'queue', '*')).empty? }
    wait_for('nothing that was built is left') { Dir.glob(File.join(@nmk_dir, 'builds', '*')).empty? }
    wait_for('no checkout is left') { Dir.glob(File.join(@nmk_dir, 'runs', '*', 'r*')).empty? }
    check(!File.exist?(flag('clashes')), 'nobody met another on a machine', (File.read(flag('clashes')) rescue nil))
  end

  # Run the block with the started scene, its M's open and a change for each K; always clean up.
  def self.run(name, ks:, ms: %w[m1], own: false)
    scene = new(name, ks: ks, ms: ms, own: own)
    scene.start
    scene.open('c-main')
    ms.each { |m| scene.open(m) }
    scene.begin_all
    yield scene
  rescue StandardError
    puts(scene.screen) rescue nil
    raise
  ensure
    FileUtils.rm_f(Dir.glob(scene.flag('wait*'))) if scene
    scene&.cleanup
  end
end
