#!/bin/sh
# NMK test machines become ready before Ks hear of them, deploys that never come up and provider
# failures are stalls, `--note` cannot stand in for a machine case, and an accepted change takes
# no more `result`; end to end in the TUI with stub agents. Every point prints OBSERVED and
# compares it with the FIXED table; a differing point is reported and the run goes on, so one run
# on an older gsdv shows which points it misses (exit 1 if any).
#
# Scene: repository svc (main) with five steps, c1..c5 dispatched to k1..k5. Machines are
# directories: lab1 runs the commit in lab1/svc.rev (ready at once); lab2 (cold) answers "503"
# for 3 s after each deploy, like a service rebuilding its data on first start; lab3 (dead)
# never comes up. The root document's `## 测试环境` names lab1..lab3. gsdv runs with a readiness
# bound of 8 s (GSDV_NMK_READY_TIMEOUT_SECS) and a provider retry base of 1 s.
#
# Points:
# note      c3's case ln01 reads "在 lab1 上…": k3's `--note` for it is refused with `env use lab1`
#           and `--on lab1`; nothing is recorded.
# history   k4 verifies hv01 `--on lab1` (its text names no machine) and hv02 `--note`; m1 reads
#           the diff and returns it; on plan 1 k4's `--note` for hv01 is refused (verified on lab1
#           before).
# accepted  k5's `--cmd` delivery of c5 is auto-accepted; its landing waits for its prerequisite
#           冷启动 (a coordination task's References); k5's `result` again (other declarations)
#           is refused: the change is accepted.
# cold      k1 `env use lab2`: gsdv deploys, the probe answers 503 at least once, gsdv probes again
#           until it reports the build and only then releases k1 (released after the boot ended),
#           no failure.
# dead      k3 registers lab3, k2 `env use lab3`: the probe never comes up; after the bound one
#           failure (marked unready) goes to k3, k2 keeps waiting, and a stall line「lab3 · svc did
#           not come up after the deploy」 shows at once.
# self      k4 registers lab5 (never up) and waits there itself: the failure releases k4's own
#           wait with the failure text (it is the one to fix it), and lab5 is no stall.
# malformed k4 registers lab6 with a probe that succeeds printing "410" (no commit): after the
#           deploy that fails at once (a wrong probe, not a booting service), not after the bound.
# fix       k1 registers lab4 with a probe that can never succeed: `env use lab4` says the probe
#           fails now (probe_failing); k3 fixes it with `env set` while gsdv waits for readiness:
#           the running deploy is superseded and redone with the new probe, k1 is released, no
#           failure (nobody waits out the readiness bound for a wrong probe).
# provider  three turns of k3 in a row fail with "Concurrency limit exceeded": gsdv keeps
#           re-delivering; while it backs off after the third, a stall line names k3's provider;
#           once gsdv re-delivers the stall line goes.
# Runs on a private tmux server with an isolated HOME / GSDV_STORE_PATH, cleaned up at the end
# (NMK_ER_KEEP=1 keeps the scene).
# Example: sh tests/e2e/third_party/nmk_env_ready.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require 'shellwords'
require 'timeout'
require 'digest'
require File.expand_path('tests/e2e/fixtures/nmk_why.rb')
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')

# What each point must observe.
FIXED = {
  note: {refused: true, names_on: true, recorded: false},
  history: {first_review: true, returned: true, refused: true, names_on: true},
  accepted: {auto_accepted: true, landed: false, refused: true, says_accepted: true},
  cold: {waiting: true, probed_503: true, deployed: true, released_after_boot: true, failed: false,
         k1_told: true},
  dead: {waiting: true, failed: true, unready: true, count: 1, k3_told: true, k2_waits: true, stall: true,
         tui_line: true},
  self: {failed: true, released: true, use_dropped: true, stall: false},
  malformed: {failed: true, says_commit: true, fast: true},
  fix: {hint: true, superseded: true, deployed: true, failed: false, k1_told: true},
  provider: {retries: 3, stall: true, cleared: true},
}.freeze

# Stop at a setup failure (NMK_ER_KEEP=1 keeps tmux and the directory). Example: fail('x').
def fail(message)
  screen_text = (TmuxCapture.capture(@socket, 'nmk:0.0') rescue '')
  @keep = ENV['NMK_ER_KEEP'] == '1'
  warn "kept: socket #{@socket}, dir #{@tmp}" if @keep
  abort "FAIL: #{message}\nscreen:\n#{screen_text}"
end

# Print a point's facts and compare them with FIXED; a difference is counted, not fatal.
# Example: judge(:note, {refused: true}, []).
def judge(point, facts, evidence)
  puts "OBSERVED #{point}: #{facts.to_json}"
  evidence.each { |line| puts "  #{line}" }
  want = FIXED.fetch(point)
  diff = want.reject { |key, value| facts[key] == value }
  if diff.empty?
    puts "PASS #{point}"
  else
    @failed << point
    puts "FAIL #{point}: want #{diff.to_json}, got #{facts.slice(*diff.keys).to_json}"
  end
end

# Poll until the block returns a truthy value. Example: until_true('x') { File.exist?(p) }.
def until_true(label, seconds = 30)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  fail("timed out: #{label}")
end

# Poll like until_true, but give nil on timeout (a point that may not happen on an older gsdv).
# Example: maybe(5) { journal.find { … } }.
def maybe(seconds)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  nil
end

# Talk to the private tmux server only. Example: tmux('send-keys', '-t', 'nmk:0.0', 'F7').
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# Terminal column of `text` in a captured line (wide characters take 2). Example: column('中a', 'a') -> 2.
def column(line, text)
  line[0, line.index(text)].each_char.sum do |char|
    code = char.ord
    code.between?(0x1100, 0x115F) || code.between?(0x2E80, 0xA4CF) || code.between?(0xAC00, 0xD7A3) ||
      code.between?(0xF900, 0xFAFF) || code.between?(0xFE30, 0xFE4F) || code.between?(0xFF00, 0xFF60) ? 2 : 1
  end
end

# Left-click row `row`, column `x` (1-based). Example: click_at(3, 10).
def click_at(row, x)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
end

# The tree row labelled `label`: [row, label column, text]. Example: tree_row('冷启动').
def tree_row(label)
  prefixes = label.length.downto([2, label.length].min).map { |n| label[0, n] }
  until_true("#{label} not in the tree") do
    lines = screen.lines
    prefixes.lazy.filter_map do |prefix|
      pattern = /(?:\A|[\s│])#{Regexp.escape(prefix)}[^ │]* >_/
      row = lines.index { |line| line.match?(pattern) }
      next unless row
      start = lines[row].index(pattern)
      start += 1 unless lines[row][start..].start_with?(prefix)
      [row, column(lines[row], lines[row][start..]), lines[row]]
    end.first
  end
end

# Right-click a tree row and click a menu item. Example: row_menu('冷启动', 'Start agent').
def row_menu(label, item)
  row, x, = tree_row(label)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<2;#{x + 2};#{row + 1}M\e[<2;#{x + 2};#{row + 1}m")
  entry = ->(line) { line.include?(item) && !line.include?("→ #{item}") }
  running = ->(text) { item == 'Start agent' && text.include?('Quick actions') && text.include?('Stop agent') }
  menu = until_true("menu lacks #{item}") { text = screen; text if text.lines.any?(&entry) || running.(text) }
  unless menu.lines.any?(&entry)
    tmux('send-keys', '-t', 'nmk:0.0', 'Escape')
    until_true('quick actions did not close') { !screen.include?('Quick actions') }
    return
  end
  at = menu.lines.index(&entry)
  click_at(at, column(menu.lines[at], item) + item.length / 2 + 1)
end

# Open a tree row's terminal (its `>_`). Example: open_terminal('冷启动').
def open_terminal(label)
  row, _, line = tree_row(label)
  click_at(row, column(line, line[line.index('>_', line.index(label[0, 2]))..]) + 1)
end

# The private ledger. Example: registry['changes']['c1'].
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# Fixture file prefix of an agent. Example: prefix('m1') + '.messages'.
def prefix(id)
  File.join(@log, Digest::SHA256.hexdigest(id))
end

# The environment the fixture recorded for an agent. Example: identity('k1').
def identity(id)
  until_true("provider #{id} did not start") { JSON.parse(File.read(prefix(id) + '.json')) if File.size?(prefix(id) + '.json') }
end

# Wait until `id` runs again after gsdv may have lent its worktree away while it waited (its
# last start/stop is a start and it holds a worktree), then re-read its identity.
# Example: k['k4'] = live('k4').
def live(id)
  until_true("#{id} not running again", 30) do
    last = journal.reverse.find { |r| r['agent'] == id && %w[start stop].include?(r['ev']) }
    last && last['ev'] == 'start' && registry.dig('worktrees', id, 'path')
  end
  # The restarted agent's identity is the one gsdv accepts (a read-only `env` answers).
  until_true("#{id} identity not accepted", 30) do
    scope = identity(id)
    scope if nmk(scope, 'env').first
  end
end

# The environment of the agent whose ID ends with -<suffix>. Example: agent_ending('sva001').
def agent_ending(suffix)
  until_true("agent -#{suffix} did not start") do
    Dir.glob(File.join(@log, '*.json')).filter_map { |f| JSON.parse(File.read(f)) rescue nil }
       .find { |env| env['GSDV_AGENT_ID'].to_s.end_with?("-#{suffix}") }
  end
end

# The workspace journal. Example: journal.select { |row| row['ev'] == 'env' }.
def journal
  path = File.join(@nmk_dir, 'events.jsonl')
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Digests an agent received. Example: digests('k1').last.
def digests(id)
  path = prefix(id) + '.messages'
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# The first digest of `id` after the first `from` containing `text`, or nil after `seconds`.
# Example: received('k1', 'lab2 已部署', from: 3).
def received(id, text, seconds = 30, from: 0)
  maybe(seconds) { digests(id).drop(from).find { |digest| digest.include?(text) } }
end

# Run `gsdv nmk` as an agent: [ok, parsed stdout or stderr]. Example: nmk(k1, 'env').
def nmk(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkWhy.args(args))
  status.success? ? [true, JSON.parse(out)] : [false, err]
end

# `gsdv nmk` that must succeed. Example: cli(m1, 'show').
def cli(scope, *args)
  ok, out = nmk(scope, *args)
  fail("nmk #{args.join(' ')} as #{scope['GSDV_AGENT_ID']}: #{out}") unless ok
  out
end

# git in a directory with the test HOME. Example: git(dir, 'rev-parse', 'HEAD').
def git(dir, *args)
  env = {'HOME' => @home, 'GIT_CONFIG_NOSYSTEM' => '1'}
  out, err, status = Open3.capture3(env, 'git', '-C', dir, *args)
  fail("git #{args.join(' ')} in #{dir}: #{err}") unless status.success?
  out.strip
end

# A K commits files in its worktree; returns the new head. Example: commit_in('k1', 'c1', 'src/a.rs' => "x\n").
def commit_in(k, change, files)
  tree = until_true("#{change}: #{k} has no worktree") { registry.dig('worktrees', k, 'path') }
  files.each do |file, text|
    FileUtils.mkdir_p(File.dirname(File.join(tree, file)))
    File.write(File.join(tree, file), text)
  end
  git(tree, 'add', '--', *files.keys)
  git(tree, 'commit', '-q', '-m', "#{change} work")
  git(tree, 'rev-parse', 'HEAD')
end

# In the N's terminal, say one line; the fixture runs `submit development TEXT` in that turn.
# Example: submit_in_turn('sva001', '冷启动', '冷启动') -> "c1".
def submit_in_turn(step, title, text)
  run = File.join(@log, "line-run-#{step}")
  File.write(run, ['submit', 'development', text].to_json)
  n = agent_ending(step).fetch('GSDV_AGENT_ID')
  File.delete(prefix(n) + '.ran') rescue nil
  open_terminal(title)
  sleep 0.5
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "提交开发：#{text}")
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  ran = until_true("#{title} submit did not run") { JSON.parse(File.read(prefix(n) + '.ran')) if File.size?(prefix(n) + '.ran') }
  File.delete(run)
  tmux('send-keys', '-t', 'nmk:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
  fail("#{title} submit: #{ran}") unless ran['status'].zero?
  JSON.parse(ran['out']).fetch('change_id')
end

# A K's result arguments: every case as `[id, how...]`.
# Example: result_args('c5', 0, [['ac01', '--cmd', 'true']]).
def result_args(change, plan, cases)
  ['result', change, "#{change} done", '--plan', plan.to_s, *cases.flat_map { |id, *how| ['--case', id, *how] }]
end

# A deploy script for a machine directory: logs the run, writes {rev} to svc.rev and, for a
# cold machine, the second the service is up again. Example: deploy_script('lab2', 3).
def deploy_script(machine, boot)
  dir = File.join(@root, machine)
  script = File.join(@root, "deploy-#{machine}.sh")
  File.write(script, <<~SH)
    #!/bin/sh
    # deploy-#{machine}.sh REV: the build is gsdv's checkout of REV.
    echo "$1 $(date +%s)" >> #{dir}/deploys.log
    echo $(( $(date +%s) + #{boot} )) > #{dir}/up-at
    echo "$1" > #{dir}/svc.rev
  SH
  script
end

# A probe for a machine directory: 503 (exit 1) before up-at or while `dead` exists, else the
# deployed commit; every answer is logged. Example: probe_script('lab2').
def probe_script(machine)
  dir = File.join(@root, machine)
  script = File.join(@root, "probe-#{machine}.sh")
  File.write(script, <<~SH)
    #!/bin/sh
    # probe-#{machine}.sh: the readiness check.
    if [ -e #{dir}/dead ] || [ "$(date +%s)" -lt "$(cat #{dir}/up-at 2>/dev/null || echo 0)" ]; then
      echo "503 $(date +%s)" >> #{dir}/probes.log
      echo "503 首次启动中" >&2
      exit 1
    fi
    echo "ok $(date +%s)" >> #{dir}/probes.log
    cat #{dir}/svc.rev
  SH
  "sh #{script}"
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
# The real path: git names worktrees by it (/tmp is a symlink on macOS).
@tmp = File.realpath(Dir.mktmpdir('ger', '/tmp'))
@socket = "gsdv-nmk-env-ready-#{Process.pid}"
@pane = 'nmk:0.0'
@failed = []
begin
  @root = File.join(@tmp, 'r')
  @workspace = File.join(@root, 'ws')
  @log = File.join(@root, 'providers')
  @store = File.join(@root, 'store', 'store.json')
  @home = File.join(@root, 'home')
  @binary = File.join(@root, 'gsdv')
  bin = File.join(@root, 'bin')
  FileUtils.mkdir_p([@workspace, @log, File.dirname(@store), @home, bin], mode: 0o700)
  %w[lab1 lab2 lab3 lab4 lab5 lab6].each { |lab| FileUtils.mkdir_p(File.join(@root, lab)) }
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = ER Fixture\n\temail = er@example.test\n")

  # svc: one task, five steps; the root document names the machines.
  @svc = File.join(@workspace, 'svc')
  folder = File.join(@svc, 'gsdv-spec', 'ps', 'p001.dl')
  FileUtils.mkdir_p(folder)
  File.write(File.join(@svc, 'gsdv-spec', 's001.root.md'),
             "# svc\n\n意图：e2e\n\n目标分支：main\n\n## 测试环境\n\n- lab1：主测试机。\n- lab2：冷启动的测试机。\n- lab3：坏掉的测试机。\n")
  File.write(File.join(folder, 'root.md'), "# dl\n\n下载服务。\n")
  steps = {
    'sva001' => ['冷启动', ['cb01', '冷启动 case', '打开页面，看到冷启动的结果。']],
    'sva002' => ['不就绪', ['nr01', '不就绪 case', '打开页面，看到不就绪的结果。']],
    'sva003' => ['机器说明', ['ln01', '机器说明 case', '在 lab1 上打开页面，看到机器说明的结果。']],
    'sva004' => ['历史验证', ['hv01', '历史页面 case', '打开页面，看到历史的结果。'],
                 ['hv02', '历史代码 case', '读代码，历史只写一次。']],
    'sva005' => ['验收之后', ['ac01', '验收 case', '跑脚本，看到验收的结果。']],
  }
  task = +"# dl\n\n下载服务的改动。\n\n"
  steps.each do |id, (title, *cases)|
    task << "## [ ]#{id} #{title}\n#{title}的行为。\n\n### 需要验证如下\n"
    cases.each { |case_id, name, body| task << "#### #{name} {##{case_id}}\n#{body}\n" }
    task << "\n"
  end
  File.write(File.join(folder, 't001.task-dl.md'), task)
  # The coordination task makes 冷启动 (never landed here) a prerequisite of 验收之后: c5's
  # landing waits after its acceptance, which keeps the accepted-but-not-landed window open.
  File.write(File.join(folder, 't002.task-zz-coord.md'),
             "# coord\n\n验收之后要等冷启动先完成。\n\n## References\n" \
             "[1] svc#sva001 — 冷启动\n[2] svc#sva005 — 验收之后（前置：[1]）\n")
  File.write(File.join(@svc, 'README.md'), "svc\n")
  git(@svc, 'init', '-q', '-b', 'main')
  git(@svc, 'add', '-A')
  git(@svc, 'commit', '-q', '-m', 'fixture')
  main = git(@svc, 'rev-parse', 'HEAD')
  %w[lab1 lab2 lab3 lab4 lab5].each { |lab| File.write(File.join(@root, lab, 'svc.rev'), "#{main}\n") }

  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: true, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}}}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{@root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1',
         'GSDV_NMK_PARK_AFTER_SECS=600', 'GSDV_NMK_MAX_WORKTREES=8', 'GSDV_NMK_READY_TIMEOUT_SECS=8',
         'GSDV_NMK_PROVIDER_RETRY_SECS=1']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '230', '-y', '60', '-c', @workspace, '-s', 'nmk', "exec #{command}")
  @nmk_dir = until_true('NMK folder missing') do
    Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'spec')).map { |f| File.dirname(f) }.first
  end
  until_true('NMK canvas not shown') { screen.include?('[ ▤ ]') }
  until_true('git check still running') { !screen.include?('Checking git') }

  changes = steps.map do |id, (title, *)|
    row_menu(title, 'Start agent')
    agent_ending(id)
    submit_in_turn(id, title, title)
  end
  fail("change IDs #{changes}") unless changes == %w[c1 c2 c3 c4 c5]
  m1 = identity('m1')
  changes.each_with_index do |change, i|
    worker = cli(m1, 'dispatch', change, "实现 #{change}", '--plan', '0', '--new').fetch('worker_id')
    fail("#{change} went to #{worker}") unless worker == "k#{i + 1}"
  end
  k = {}
  changes.each_with_index do |change, i|
    id = "k#{i + 1}"
    until_true("#{id} got no assignment") { digests(id).find { |d| d.include?("assignment #{change} plan 0") } }
    k[id] = identity(id)
    until_true("#{id} has no worktree") { registry.dig('worktrees', id, 'path') }
  end
  evidence = File.join(@root, 'hv01.png')
  File.write(evidence, "screenshot\n")
  puts 'PASS setup: svc main, c1..c5 on k1..k5, lab1 (ready), lab2 (cold), lab3 (dead)'

  # note: ln01 names lab1.
  commit_in('k3', 'c3', 'src/note.rs' => "pub fn note() {}\n")
  ok, note = nmk(k['k3'], *result_args('c3', 0, [['ln01', '--note', '读代码确认页面会显示说明']]))
  judge(:note, {refused: !ok, names_on: !ok && note.include?('env use lab1') && note.include?('--on lab1'),
                recorded: !registry.dig('changes', 'c3', 'deliveries', 'k3').nil?},
        ["k3 result --note ln01: #{note.to_s.strip}"])

  # history: hv01 verified --on lab1 (ready at once), returned by m1, then --note on plan 1.
  cli(k['k4'], 'env', 'set', 'lab1', 'svc', '--deploy', "sh #{deploy_script('lab1', 0)} {rev}",
      '--probe', probe_script('lab1'))
  commit_in('k4', 'c4', 'src/history.rs' => "pub fn history() {}\n")
  use4 = cli(k['k4'], 'env', 'use', 'lab1')
  granted4 = until_true('k4 never got lab1', 40) do
    registry.dig('envs', 'machines', 'lab1', 'uses').to_a.find { |u| u['agent'] == 'k4' && u['granted'] }
  end
  k['k4'] = live('k4')
  m1_before = digests('m1').size
  first = cli(k['k4'], *result_args('c4', 0, [['hv01', '--on', 'lab1', '--evidence', evidence],
                                              ['hv02', '--note', '读代码确认只写一次']]))
  review = received('m1', '[看 diff] c4 第 1 轮', from: m1_before)
  back = cli(m1, 'return', 'c4', '1', '历史页面还要再看一遍')
  until_true('c4 plan 1 not handed to k4') { digests('k4').find { |d| d.include?('assignment c4 plan 1') } }
  until_true('k4 tree not brought to plan 1') { registry.dig('worktrees', 'k4', 'plan') == 1 }
  ok, again = nmk(k['k4'], *result_args('c4', 1, [['hv01', '--note', '读代码确认页面没变'],
                                                  ['hv02', '--note', '读代码确认只写一次']]))
  judge(:history, {first_review: !review.nil?, returned: back['returned'] == true, refused: !ok,
                   names_on: !ok && again.include?('env use lab1') && again.include?('--on lab1')},
        ["k4 env use lab1: #{use4.to_json} -> #{granted4.to_json}", "first result: #{first.to_json}",
         "plan 1 result --note hv01: #{again.to_s.strip}"])

  # accepted: c5 is accepted by gsdv and waits to land (its prerequisite 冷启动 is open), then k5
  # delivers again with other declarations.
  commit_in('k5', 'c5', 'src/accept.rs' => "pub fn accept() {}\n")
  cli(k['k5'], *result_args('c5', 0, [['ac01', '--cmd', 'test -f src/accept.rs']]))
  accepted = maybe(60) { journal.find { |r| r['ev'] == 'auto_accept' && r['change'] == 'c5' } }
  sleep 1
  ok, late = nmk(k['k5'], *result_args('c5', 0, [['ac01', '--note', '读代码确认']]))
  judge(:accepted, {auto_accepted: !accepted.nil?, landed: !registry.dig('changes', 'c5', 'landed_at').nil?,
                    refused: !ok, says_accepted: !ok && late.include?('c5 已验收')},
        ["k5 result after acceptance: #{ok ? late.to_json : late.to_s.strip}"])

  # cold: lab2 answers 503 for 3 s after a deploy.
  cli(k['k1'], 'env', 'set', 'lab2', 'svc', '--deploy', "sh #{deploy_script('lab2', 3)} {rev}",
      '--probe', probe_script('lab2'))
  commit_in('k1', 'c1', 'src/cold.rs' => "pub fn cold() {}\n")
  k1_before = digests('k1').size
  rows = journal.size
  use1 = cli(k['k1'], 'env', 'use', 'lab2')
  outcome = maybe(40) do
    journal.drop(rows).find { |r| r['ev'] == 'env' && r['machine'] == 'lab2' && %w[deployed failed].include?(r['op']) }
  end
  up_at = File.read(File.join(@root, 'lab2', 'up-at')).to_i rescue 0
  probes = File.readlines(File.join(@root, 'lab2', 'probes.log')).map(&:split) rescue []
  told = received('k1', 'lab2 已部署', 10, from: k1_before)
  judge(:cold, {waiting: use1['waiting'] == true, probed_503: probes.any? { |answer, _| answer == '503' },
                deployed: outcome&.dig('op') == 'deployed',
                released_after_boot: outcome&.dig('op') == 'deployed' && outcome['at'].to_i >= up_at * 1000,
                failed: outcome&.dig('op') == 'failed', k1_told: !told.nil?},
        ["k1 env use lab2: #{use1.to_json}", "journal: #{outcome.to_json}", "up at #{up_at}",
         "probes: #{probes.map { |a| a.join('@') }.join(' ')}", "k1: #{told.to_s.lines.grep(/lab2/).first.to_s.strip}"])

  # dead: lab3 never comes up.
  FileUtils.touch(File.join(@root, 'lab3', 'dead'))
  nmk(k['k3'], 'env', 'set', 'lab3', 'svc', '--deploy', "sh #{deploy_script('lab3', 0)} {rev}",
      '--probe', probe_script('lab3'))
  commit_in('k2', 'c2', 'src/dead.rs' => "pub fn dead() {}\n")
  k3_before = digests('k3').size
  rows = journal.size
  ok2, use2 = nmk(k['k2'], 'env', 'use', 'lab3')
  use2 = {} unless ok2
  failed = maybe(40) { journal.drop(rows).find { |r| r['ev'] == 'env' && r['machine'] == 'lab3' && r['op'] == 'failed' } }
  told = received('k3', '[部署失败]', 10, from: k3_before)
  stall = maybe(10) do
    journal.drop(rows).reverse.find do |r|
      r['ev'] == 'stall' && r['stalls'].to_a.any? { |s| s['cause'] == 'unready' && s['label'].to_s.start_with?('lab3') }
    end
  end
  judge(:dead, {waiting: use2['waiting'] == true, failed: !failed.nil?, unready: failed&.dig('unready') == true,
                count: failed&.dig('count'), k3_told: told.to_s.include?('没有就绪'),
                k2_waits: registry.dig('envs', 'machines', 'lab3', 'uses').to_a.any? { |u| u['agent'] == 'k2' && !u['granted'] },
                stall: !stall.nil?,
                tui_line: !maybe(10) { screen.include?('lab3 · svc did not come up after the deploy') }.nil?},
        ["k2 env use lab3: #{use2.to_json}", "journal: #{failed.to_json}",
         "k3: #{told.to_s.lines.first(2).join.strip}", "stall: #{stall&.dig('stalls').to_json}"])

  # self: k4 registers lab5, which never comes up, and waits there itself.
  k['k4'] = live('k4')
  FileUtils.touch(File.join(@root, 'lab5', 'dead'))
  nmk(k['k4'], 'env', 'set', 'lab5', 'svc', '--deploy', "sh #{deploy_script('lab5', 0)} {rev}",
      '--probe', probe_script('lab5'))
  k4_before = digests('k4').size
  rows = journal.size
  nmk(k['k4'], 'env', 'use', 'lab5')
  failed = maybe(40) { journal.drop(rows).find { |r| r['ev'] == 'env' && r['machine'] == 'lab5' && r['op'] == 'failed' } }
  released = received('k4', 'gsdv released the hold', 15, from: k4_before)
  sleep 1
  judge(:self, {failed: !failed.nil?, released: released.to_s.include?('没有就绪'),
                use_dropped: registry.dig('envs', 'machines', 'lab5', 'uses').to_a.none? { |u| u['agent'] == 'k4' },
                stall: journal.drop(rows).any? { |r| r['ev'] == 'stall' && r['stalls'].to_a.any? { |s| s['label'].to_s.start_with?('lab5') } }},
        ["journal: #{failed.to_json}", "k4: #{released.to_s.lines.first(2).join.strip}"])

  # malformed: lab6's probe succeeds but prints a status code.
  k['k4'] = live('k4')
  nmk(k['k4'], 'env', 'set', 'lab6', 'svc', '--deploy', "sh #{deploy_script('lab6', 0)} {rev}",
      '--probe', 'echo 410')
  rows = journal.size
  nmk(k['k4'], 'env', 'use', 'lab6')
  started = maybe(20) { journal.drop(rows).find { |r| r['ev'] == 'env' && r['machine'] == 'lab6' && r['op'] == 'deploy' } }
  failed = maybe(20) { journal.drop(rows).find { |r| r['ev'] == 'env' && r['machine'] == 'lab6' && r['op'] == 'failed' } }
  judge(:malformed, {failed: !failed.nil?, says_commit: failed.to_h['error'].to_s.include?('410 不是仓库里的提交'),
                     fast: !failed.nil? && !started.nil? && failed['at'] - started['at'] < 5000},
        ["journal: #{failed.to_json}"])

  # fix: a wrong probe on lab4, fixed (by k3, while k1 waits) while gsdv waits for it.
  k['k1'] = live('k1')
  cli(k['k1'], 'env', 'set', 'lab4', 'svc', '--deploy', "sh #{deploy_script('lab4', 0)} {rev}",
      '--probe', "cat #{File.join(@root, 'lab4', 'no-such.rev')}")
  k1_before = digests('k1').size
  rows = journal.size
  use4 = cli(k['k1'], 'env', 'use', 'lab4')
  until_true('lab4 deploy did not run', 20) { File.exist?(File.join(@root, 'lab4', 'deploys.log')) }
  _, fixed = nmk(k['k3'], 'env', 'set', 'lab4', 'svc', '--probe', probe_script('lab4'))
  outcome = maybe(40) do
    journal.drop(rows).find { |r| r['ev'] == 'env' && r['machine'] == 'lab4' && %w[deployed failed].include?(r['op']) }
  end
  superseded = journal.drop(rows).find { |r| r['ev'] == 'env' && r['machine'] == 'lab4' && r['op'] == 'superseded' }
  told = received('k1', 'lab4 已部署', 10, from: k1_before)
  judge(:fix, {hint: use4['probe_failing'].to_s.include?('env set lab4'), superseded: !superseded.nil?,
               deployed: outcome&.dig('op') == 'deployed', failed: outcome&.dig('op') == 'failed', k1_told: !told.nil?},
        ["k1 env use lab4: #{use4.to_json}", "env set (fix): #{fixed.to_json}", "journal: #{outcome.to_json}"])

  # provider: three failed turns of k3 in a row, then one that works.
  rows = journal.size
  error = 'stream disconnected before completion: Concurrency limit exceeded for account, please retry later'
  File.delete(prefix('k3') + '.failed') rescue nil
  publish_trigger(prefix('k3') + '.fail-next', error)
  cli(m1, 'tell', 'k3', 'provider probe', '--change', 'c3')
  3.times do |turn|
    until_true("failing turn #{turn + 1} did not run") { File.exist?(prefix('k3') + '.failed') }
    File.delete(prefix('k3') + '.failed')
    publish_trigger(prefix('k3') + '.fail-next', error) if turn < 2
  end
  retries = until_true('no third provider_retry', 30) do
    found = journal.drop(rows).select { |r| r['ev'] == 'provider_retry' && r['agent'] == 'k3' }
    found if found.size >= 3
  end
  stall = maybe(10) do
    journal.drop(rows).find { |r| r['ev'] == 'stall' && r['stalls'].to_a.any? { |s| s['cause'] == 'provider' && s['agent'] == 'k3' } }
  end
  cleared = maybe(30) do
    journal.drop(rows).reverse.find { |r| r['ev'] == 'stall' }&.then { |r| r['stalls'].to_a.none? { |s| s['cause'] == 'provider' } }
  end
  judge(:provider, {retries: retries.size, stall: !stall.nil?, cleared: stall.nil? ? false : cleared == true},
        ["retries: #{retries.map { |r| r['failures'] }.inspect}", "stall: #{stall&.dig('stalls').to_json}"])

  if @failed.empty?
    puts 'PASS all points match FIXED'
  else
    puts "FAILED points: #{@failed.join(', ')}"
    exit 1
  end
ensure
  unless @keep
    E2eCleanup.stop_tmux(@socket)
    E2eCleanup.remove_dir(@tmp)
  end
end
RUBY
