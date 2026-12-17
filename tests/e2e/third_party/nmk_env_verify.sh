#!/bin/sh
# NMK verification v2 with the test environment object, end to end in the TUI with stub agents.
# Every point prints OBSERVED and compares it with the FIXED table.
#
# Scene: repository svc (main) with six steps, c1..c6 dispatched to k1..k6. The test machine lab1
# is a directory: what runs there is the commit in lab1/svc.rev. k1 registers svc once with a
# deploy script (run by gsdv in its checkout of the build; it writes {rev} to that file, fails
# while a flag file exists, and logs each run) and the probe `cat lab1/svc.rev`.
#
# Points:
# args     a missing case, an unknown case and `run` are refused before anything runs.
# stale    k1's result with `--on lab1` while lab1 runs main: refused with the exact next step.
# granted  k5 (no commits yet) `env use lab1`: main holds its candidate -> granted at once; its
#          uncommitted edit is named (gsdv deploys only what is committed).
# failure  k4 `env use lab1` inside a turn waits (its worktree goes when the turn ends); the
#          deploy fails: the failure goes to k1, who registered the commands; k1 `env use` too,
#          the retry fails again -> k1's own wait ends with the failure (it is the one to fix
#          it), k4 still waits: a stall line (deploy keeps failing), the Progress tab shows
#          Deploy failed (svc).
# merged   k1 fixes and re-registers: gsdv deploys ONE build for the waiting k4 merging c4 (and
#          k5's c5, using it); k1 `env use` again: one build merging c1, c4, c5 (the deploy script
#          sees the checkout of each commit); Progress shows lab1 ready with k5, k4, k1 using it.
# cmd      k1 delivers with --cmd + --on lab1: bound to the merged build, auto-accepted, landed.
# redeploy k6's branch conflicts with c4's; its `env use` deploys c6 alone: exactly k4 (whose
#          change the new build lacks) is told, k5 (still held) is not.
# testonly c2 changes only tests/: M reads the diff (not the N); m1 `accept c2 1` lands it.
# note     c3 has a --note case: M reads the diff; the N cannot decide it; m1 `return` reaches k3.
# cmdfail  c5's --cmd exits 3: not recorded, k5 hears which case failed.
# Runs on a private tmux server with an isolated HOME / GSDV_STORE_PATH, cleaned up at the end
# (NMK_EV_KEEP=1 keeps the scene on failure).
# Example: sh tests/e2e/third_party/nmk_env_verify.sh [gsdv binary]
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
  args: {missing_refused: true, run_refused: true, unknown_refused: true, need_refused: true},
  stale: {refused: true, exact: true, recorded: false},
  granted: {granted: true, deploys: 0, uncommitted: true},
  failure: {waiting: true, env_wait: true, tree_given_up: true, k1_told: true, retried: true,
            count: 2, k1_released: true, stall: true, tui_failed: true, tui_stall: true},
  merged: {deploys_ok: 2, first: %w[c4 c5], joint: %w[c1 c4 c5], checkout_is_rev: true, k4_released: true,
           k1_granted: true, tui_ready: true},
  cmd: {verify: 'running', bound: true, cmd_passed: true, auto_accept: true, landed: true,
        evidence_kept: true, n_got_delivery: false},
  redeploy: {alone: %w[c6], k4_told: true, k5_told: false, k6_released: true},
  testonly: {verify: 'running', manager_review: true, m1_told: true, n_got_delivery: false,
             auto_accept: false, accepted: true, landed: true},
  note: {recorded: 'queued', m1_told: true, n_refused: true, returned: true, k3_told: true},
  cmdfail: {verify: 'running', verdict: 'failed', k5_told: true, recorded: false},
}.freeze

# Print the screen and stop (NMK_EV_KEEP=1 keeps tmux and the directory). Example: fail('x').
def fail(message)
  screen_text = (TmuxCapture.capture(@socket, 'nmk:0.0') rescue '')
  @keep = ENV['NMK_EV_KEEP'] == '1'
  warn "kept: socket #{@socket}, dir #{@tmp}" if @keep
  abort "FAIL: #{message}\nscreen:\n#{screen_text}"
end

# Print a point's facts and compare them with FIXED. Example: judge(:stale, {refused: true}, []).
def judge(point, facts, evidence)
  puts "OBSERVED #{point}: #{facts.to_json}"
  evidence.each { |line| puts "  #{line}" }
  want = FIXED.fetch(point)
  diff = want.reject { |key, value| facts[key] == value }
  fail("#{point} differs from FIXED: want #{diff.to_json}, got #{facts.slice(*diff.keys).to_json}") unless diff.empty?
  puts "PASS #{point}"
end

# Poll until the block returns a truthy value. Example: until_true('x') { File.exist?(p) }.
def until_true(label, seconds = 30)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  fail("timed out: #{label}")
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

# The tree row labelled `label`: [row, label column, text]. Example: tree_row('路径修复').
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

# Right-click a tree row and click a menu item. Example: row_menu('路径修复', 'Start agent').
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

# Open a tree row's terminal (its `>_`). Example: open_terminal('路径修复').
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

# Wait for a digest containing `text`, after the first `from` digests. Example: received('k1', '[部署请求]').
def received(id, text, seconds = 30, from: 0)
  until_true("#{id} never received #{text.inspect}; got #{digests(id).last(3).inspect}", seconds) do
    digests(id).drop(from).find { |digest| digest.include?(text) }
  end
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
  tree = registry.dig('worktrees', k, 'path') || fail("#{change}: #{k} has no worktree")
  files.each do |file, text|
    FileUtils.mkdir_p(File.dirname(File.join(tree, file)))
    File.write(File.join(tree, file), text)
  end
  git(tree, 'add', '--', *files.keys)
  git(tree, 'commit', '-q', '-m', "#{change} work")
  git(tree, 'rev-parse', 'HEAD')
end

# The head of a K's branch on a change. Example: branch_head('c1', 'k1') -> "9eba316…".
def branch_head(change, k)
  git(@svc, 'rev-parse', "refs/heads/#{registry.dig('changes', change, 'branches', k)}")
end

# "Deploy" a build to lab1: the machine's svc now reports this commit.
def deploy(commit)
  File.write(@rev_file, "#{commit}\n")
end

# Run `gsdv nmk ARGV` inside one turn of agent `id` and return what it printed.
# Example: in_turn('k4', ['env', 'need', 'lab1', 'svc⊇HEAD']) -> {"status" => 0, "out" => …}.
def in_turn(id, args)
  File.delete(prefix(id) + '.ran') rescue nil
  publish_trigger(prefix(id) + '.run', args.to_json)
  until_true("#{id} turn did not run #{args.first(2).join(' ')}") do
    JSON.parse(File.read(prefix(id) + '.ran')) if File.size?(prefix(id) + '.ran')
  end
end

# In the N's terminal, say one line; the fixture runs `submit development TEXT` in that turn.
# Example: submit_in_turn('sva001', '路径修复', '路径修复') -> "c1".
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

# Click the Progress tab of the reply area and return its rows (text below the header).
def progress_rows
  frame = until_true('reply header') { text = screen; text if text.lines.any? { |l| l.include?('Awaiting reply') && l.include?('Progress') } }
  row = frame.lines.index { |l| l.include?('Awaiting reply') && l.include?('Progress') }
  click_at(row, column(frame.lines[row], 'Progress') + 2)
  sleep 0.5
  screen.lines.drop(row + 1)
end

# Wait until the Progress tab shows a line matching every pattern; returns the matching lines.
def progress_shows(label, *patterns)
  until_true("Progress does not show #{label}", 20) do
    rows = progress_rows
    found = patterns.map { |pattern| rows.find { |line| line.match?(pattern) } }
    found.all? ? found.map(&:strip) : nil
  end
end

# Whether the change was auto-accepted and landed (waits for the landing).
def auto_landed(change, seconds = 60)
  accepted = (Timeout.timeout(seconds) { sleep 0.2 until journal.any? { |r| r['ev'] == 'auto_accept' && r['change'] == change }; true } rescue false)
  landed = (Timeout.timeout(seconds) { sleep 0.2 until registry.dig('changes', change, 'landed_at'); true } rescue false)
  [accepted, landed]
end

# A K's result arguments: every case as `[id, how...]`. Example: result_args('c1', [['pt01', '--cmd', 'true']]).
def result_args(change, cases)
  ['result', change, "#{change} done", '--plan', '0', *cases.flat_map { |id, *how| ['--case', id, *how] }]
end

# Wait for the journal's verify verdict row of a change after `from` rows.
def verify_verdict(change, from)
  until_true("#{change} --cmd run did not finish", 90) do
    journal.drop(from).find { |r| r['ev'] == 'verify' && r['change'] == change && r.key?('verdict') }
  end
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
@tmp = Dir.mktmpdir('gev', '/tmp')
@socket = "gsdv-nmk-env-verify-#{Process.pid}"
@pane = 'nmk:0.0'
begin
  root = File.join(@tmp, 'r')
  @workspace = File.join(root, 'ws')
  @log = File.join(root, 'providers')
  @store = File.join(root, 'store', 'store.json')
  @home = File.join(root, 'home')
  @binary = File.join(root, 'gsdv')
  lab = File.join(root, 'lab1')
  @rev_file = File.join(lab, 'svc.rev')
  bin = File.join(root, 'bin')
  FileUtils.mkdir_p([@workspace, @log, File.dirname(@store), @home, bin, lab], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = EV Fixture\n\temail = ev@example.test\n")

  # svc: one task, six steps; cases have only an ID and a body.
  @svc = File.join(@workspace, 'svc')
  folder = File.join(@svc, 'gsdv-spec', 'ps', 'p001.dl')
  FileUtils.mkdir_p(folder)
  File.write(File.join(@svc, 'gsdv-spec', 's001.root.md'), "# svc\n\n意图：e2e\n\n目标分支：main\n\n## 测试环境\n\nlab1：下载服务的测试机。\n")
  File.write(File.join(folder, 'root.md'), "# dl\n\n下载服务。\n")
  steps = {
    'sva001' => ['路径修复', 'pt01 路径 case', 'ui01 下载页 case'],
    'sva002' => ['迁移测试', 'mg01 迁移 case'],
    'sva003' => ['清理说明', 'nt01 清理 case'],
    'sva004' => ['分享入口', 'sh01 分享 case'],
    'sva005' => ['限速设置', 'lm01 限速 case'],
    'sva006' => ['分享改版', 'sv01 改版 case'],
  }
  task = +"# dl\n\n下载服务的改动。\n\n"
  steps.each do |id, (title, *cases)|
    task << "## [ ]#{id} #{title}\n#{title}的行为。\n\n### 需要验证如下\n"
    cases.each do |line|
      case_id, name = line.split(' ', 2)
      task << "#### #{name} {##{case_id}}\n打开页面，看到#{name.delete_suffix(' case')}的结果。\n"
    end
    task << "\n"
  end
  File.write(File.join(folder, 't001.task-dl.md'), task)
  File.write(File.join(@svc, 'README.md'), "svc\n")
  git(@svc, 'init', '-q', '-b', 'main')
  git(@svc, 'add', '-A')
  git(@svc, 'commit', '-q', '-m', 'fixture')
  main = git(@svc, 'rev-parse', 'HEAD')

  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: true, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}}}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1',
         'GSDV_NMK_PARK_AFTER_SECS=600', 'GSDV_NMK_MAX_WORKTREES=8']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '230', '-y', '60', '-c', @workspace, '-s', 'nmk', "exec #{command}")
  @nmk_dir = until_true('NMK folder missing') do
    Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'spec')).map { |f| File.dirname(f) }.first
  end
  until_true('NMK canvas not shown') { screen.include?('[ ▤ ]') }
  until_true('git check still running') { !screen.include?('Checking git') }

  sources = {}
  changes = steps.map do |id, (title, *)|
    row_menu(title, 'Start agent')
    sources[id] = agent_ending(id).fetch('GSDV_AGENT_ID')
    submit_in_turn(id, title, title)
  end
  fail("change IDs #{changes}") unless changes == %w[c1 c2 c3 c4 c5 c6]
  m1 = identity('m1')
  changes.each_with_index do |change, i|
    worker = cli(m1, 'dispatch', change, "实现 #{change}", '--plan', '0', '--new').fetch('worker_id')
    fail("#{change} went to #{worker}") unless worker == "k#{i + 1}"
  end
  k = {}
  changes.each_with_index do |change, i|
    id = "k#{i + 1}"
    received(id, "assignment #{change} plan 0")
    k[id] = identity(id)
    until_true("#{id} has no worktree") { registry.dig('worktrees', id, 'path') }
  end
  probe = "cat #{@rev_file}"
  evidence = File.join(root, 'ui01.png')
  File.write(evidence, "screenshot\n")
  puts 'PASS setup: svc main, c1..c6 on k1..k6, lab1 probe file'

  # args: a missing case, an unknown one and `run` are refused before anything runs.
  c1_head = commit_in('k1', 'c1', 'src/paths.rs' => "pub fn root() -> &'static str { \"/data\" }\n")
  ok_missing, missing = nmk(k['k1'], *result_args('c1', [['pt01', '--cmd', 'test -f src/paths.rs']]))
  ok_run, run_err = nmk(k['k1'], 'run', 'c1', '--plan', '0')
  ok_unknown, unknown = nmk(k['k1'], *result_args('c1', [['zz99', '--note', 'x'], ['pt01', '--cmd', 'true'], ['ui01', '--note', 'y']]))
  ok_need, need_err = nmk(k['k1'], 'env', 'need', 'lab1', 'svc⊇HEAD')
  judge(:args, {missing_refused: !ok_missing && missing.include?('缺 ui01 的验证方式'),
                run_refused: !ok_run && run_err.include?('`run` was removed'),
                unknown_refused: !ok_unknown && unknown.include?('没有 case「zz99」'),
                need_refused: !ok_need && need_err.include?('`env use MACHINE`')},
        ["missing ui01: #{missing.strip}", "run: #{run_err.strip}", "unknown: #{unknown.strip}",
         "env need: #{need_err.strip}"])

  # Register svc on lab1 once; lab1 runs main.
  deploy_log = File.join(root, 'deploys.log')
  fail_flag = File.join(root, 'deploy-fails')
  script = File.join(root, 'deploy.sh')
  File.write(script, <<~SH)
    #!/bin/sh
    # deploy.sh REV: the build is the current directory, gsdv's checkout of REV named like the repository.
    echo "$1 $(git rev-parse HEAD) $(basename "$PWD")" >> #{deploy_log}
    if [ -e #{fail_flag} ]; then echo "lab1 拒绝了构建：磁盘满" >&2; exit 2; fi
    test "$(git rev-parse HEAD)" = "$1" || { echo "checkout is not $1" >&2; exit 3; }
    echo "$1" > #{@rev_file}
  SH
  deploy(main)
  set = cli(k['k1'], 'env', 'set', 'lab1', 'svc', '--deploy', "sh #{script} {rev}", '--probe', probe)
  deploys = -> { File.file?(deploy_log) ? File.readlines(deploy_log).map(&:split) : [] }

  # stale: lab1 runs main, which lacks c1.
  ok, stale = nmk(k['k1'], *result_args('c1', [['pt01', '--cmd', 'test -f src/paths.rs'],
                                               ['ui01', '--on', 'lab1', '--evidence', evidence]]))
  exact = "lab1 上是 #{main[0, 8]}，不含你的改动：先 `env use lab1`，部署好后在上面重新验证，再 result"
  judge(:stale, {refused: !ok, exact: stale.strip == "gsdv nmk: #{exact}",
                 recorded: !registry.dig('changes', 'c1', 'deliveries', 'k1').nil?},
        ["env set: #{set.to_json}", "result: #{stale.strip}"])

  # granted: k5 has no commits; main holds its candidate.
  # It has an uncommitted edit: the reply says gsdv deploys only what is committed.
  tree5 = registry.dig('worktrees', 'k5', 'path')
  File.write(File.join(tree5, 'README.md'), "svc (k5 editing)\n")
  byst = cli(k['k5'], 'env', 'use', 'lab1')
  git(tree5, 'checkout', '--', 'README.md')
  judge(:granted, {granted: byst['granted'] == true, deploys: deploys.().size,
                   uncommitted: byst['uncommitted'].to_s.include?('只部署提交过的分支')},
        ["k5 env use: #{byst.to_json}"])

  # failure: k4 waits inside a turn, the deploy fails and goes to k1; k1 waits too, the retry fails.
  c4_head = commit_in('k4', 'c4', 'src/share.rs' => "pub fn share() {}\n")
  File.write(fail_flag, "on\n")
  k1_before = digests('k1').size
  ran = in_turn('k4', ['env', 'use', 'lab1'])
  use4 = ran['status'].zero? ? JSON.parse(ran['out']) : {}
  hold = until_true('k4 hold') do
    registry.dig('changes', 'c4', 'blocks').to_a.find { |b| b.dig('action', 'work', 'agent') == 'k4' }
  end
  told = received('k1', '[部署失败] gsdv 在 lab1 上部署 svc 失败（第 1 次', from: k1_before)
  gave_up = until_true('k4 kept its worktree', 30) do
    journal.find { |r| r['ev'] == 'worktree_yield' && r['agent'] == 'k4' && r['for'] == 'env' }
  end
  (Timeout.timeout(10) { sleep 0.2 until registry.dig('worktrees', 'k4').nil? } rescue nil)
  use1 = cli(k['k1'], 'env', 'use', 'lab1')
  second = until_true('no second failure') do
    journal.find { |r| r['ev'] == 'env' && r['op'] == 'failed' && r['count'] == 2 }
  end
  k1_released = received('k1', '你自己也在等 lab1', from: k1_before)
  stall = until_true('no deploy stall', 30) do
    journal.reverse.find { |r| r['ev'] == 'stall' && r['stalls'].to_a.any? { |st| st['cause'] == 'deploy' } }
  end
  failed_line = progress_shows('lab1 failed', /Deploy failed \(svc\) · for /, /lab1 · svc deploy keeps failing/)
  judge(:failure, {waiting: use4['waiting'] == true,
                   env_wait: hold['waits_for'] == [{'env' => {'machine' => 'lab1', 'agent' => 'k4'}}],
                   tree_given_up: !gave_up.nil? && registry.dig('worktrees', 'k4').nil?,
                   k1_told: told.include?('磁盘满'), retried: use1['waiting'] == true,
                   count: second['count'], k1_released: k1_released.include?('gsdv released the hold on c1'),
                   stall: !stall.nil?, tui_failed: !failed_line[0].nil?,
                   tui_stall: !failed_line[1].nil?},
        ["k4 env use: #{ran.to_json}", "k1 digest: #{told.lines.grep(/部署失败/).first.to_s.strip}",
         "stall: #{stall['stalls'].to_json}", "TUI: #{failed_line.join(' | ')}"])

  # merged: k1 fixes its command (re-registers): one deploy for the waiting k4; then k1 asks again.
  File.delete(fail_flag)
  k4_before = digests('k4').size
  ok_runs = deploys.().size
  fixed = cli(k['k1'], 'env', 'set', 'lab1', 'svc', '--deploy', "sh #{script} {rev}")
  done = until_true('no deployed row', 60) { journal.find { |r| r['ev'] == 'env' && r['op'] == 'deployed' } }
  released = received('k4', 'gsdv released the hold on c4', from: k4_before)
  use1 = cli(k['k1'], 'env', 'use', 'lab1')
  again = until_true('no second deployed row', 60) do
    journal.select { |r| r['ev'] == 'env' && r['op'] == 'deployed' }[1]
  end
  joint = again['rev']
  until_true('k1 not granted') { registry.dig('envs', 'machines', 'lab1', 'uses').to_a.any? { |u| u['agent'] == 'k1' && u['granted'] } }
  ready = progress_shows('lab1 ready', /lab1 · svc #{joint[0, 7]}/, /Ready · k5、k4、k1 using/)
  run_rows = deploys.().drop(ok_runs)
  judge(:merged, {deploys_ok: run_rows.size, first: done['changes'], joint: again['changes'].sort,
                  checkout_is_rev: run_rows.all? { |rev, head, dir| rev == head && dir == 'svc' } && run_rows.last[0] == joint,
                  k4_released: released.include?("lab1 已部署 #{done['rev'][0, 8]}（含你的改动），可以在上面验证"),
                  k1_granted: registry.dig('envs', 'machines', 'lab1', 'uses').to_a.any? { |u| u['agent'] == 'k1' && u['granted'] },
                  tui_ready: !ready[1].nil?},
        ["env set (fix): #{fixed.to_json}", "journal deployed: #{done.to_json}",
         "k1 env use: #{use1.to_json}", "journal deployed again: #{again.to_json}",
         "deploy runs: #{run_rows.inspect}", "k4: #{released.lines.grep(/released/).first.to_s.strip}",
         "TUI: #{ready.join(' | ')}"])

  # cmd: k1 delivers with --cmd and --on lab1 on the merged build.
  n1 = sources['sva001']
  n1_before = digests(n1).size
  rows = journal.size
  reply = cli(k['k1'], *result_args('c1', [['pt01', '--cmd', 'test -f src/paths.rs'],
                                           ['ui01', '--on', 'lab1', '--evidence', evidence]]))
  row = verify_verdict('c1', rows)
  accepted, landed = auto_landed('c1')
  proof = registry.dig('changes', 'c1', 'deliveries', 'k1', 'verified', 'cases', 'ui01', 'on') || {}
  judge(:cmd, {verify: reply['verify'], bound: proof['builds'] == [['svc', joint]],
               cmd_passed: row['verdict'] == 'passed', auto_accept: accepted, landed: landed,
               evidence_kept: proof['evidence'].to_a.any? { |path| File.read(path) == "screenshot\n" },
               n_got_delivery: digests(n1).drop(n1_before).any? { |d| d.include?('delivery c1 round') }},
        ["result: #{reply.to_json}", "journal verify: #{row.to_json}", "proof ui01: #{proof.to_json}"])

  # redeploy: c6 rewrites src/share.rs, so it does not merge with c4; it is deployed alone.
  until_true('k4 has no worktree back') { registry.dig('worktrees', 'k4', 'path') }
  commit_in('k6', 'c6', 'src/share.rs' => "pub fn share_v2() {}\n")
  k4_before = digests('k4').size
  k5_before = digests('k5').size
  rows = journal.size
  use6 = cli(k['k6'], 'env', 'use', 'lab1')
  alone = until_true('no deploy for c6', 60) do
    journal.drop(rows).find { |r| r['ev'] == 'env' && r['op'] == 'deployed' }
  end
  told = received('k4', 'lab1 重新部署为', from: k4_before)
  six = until_true('k6 not granted') { registry.dig('envs', 'machines', 'lab1', 'uses').to_a.find { |u| u['agent'] == 'k6' && u['granted'] } }
  sleep 2
  judge(:redeploy, {alone: alone['changes'], k4_told: told.include?('不再含你的改动'),
                    k5_told: digests('k5').drop(k5_before).any? { |d| d.include?('重新部署') },
                    k6_released: !six.nil?},
        ["k6 env use: #{use6.to_json}", "journal deployed: #{alone.to_json}",
         "k4 digest: #{told.lines.grep(/重新部署/).first.to_s.strip}"])

  # testonly: c2 changes only tests/.
  commit_in('k2', 'c2', 'tests/migrate_test.sh' => "test 1 -eq 1\n")
  n2 = sources['sva002']
  n2_before = digests(n2).size
  m1_before = digests('m1').size
  rows = journal.size
  reply = cli(k['k2'], *result_args('c2', [['mg01', '--cmd', 'sh tests/migrate_test.sh']]))
  verify_verdict('c2', rows)
  review = received('m1', '[看 diff] c2 第 1 轮', from: m1_before)
  sent_to_m = until_true('no manager_review row') { journal.find { |r| r['ev'] == 'manager_review' && r['change'] == 'c2' } }
  accept = cli(m1, 'accept', 'c2', '1')
  landed = (Timeout.timeout(60) { sleep 0.2 until registry.dig('changes', 'c2', 'landed_at'); true } rescue false)
  judge(:testonly, {verify: reply['verify'], manager_review: !sent_to_m.nil?, m1_told: review.include?('改动全在测试路径'),
                    n_got_delivery: digests(n2).drop(n2_before).any? { |d| d.include?('delivery c2 round') },
                    auto_accept: journal.any? { |r| r['ev'] == 'auto_accept' && r['change'] == 'c2' },
                    accepted: accept['accepted'] == true, landed: landed},
        ["result: #{reply.to_json}", "m1 digest: #{review.lines.grep(/看 diff/).first.to_s.strip}", "accept: #{accept.to_json}"])

  # note: c3 with a --note case.
  commit_in('k3', 'c3', 'src/cleanup.rs' => "pub fn cleanup() {}\n")
  m1_before = digests('m1').size
  k3_before = digests('k3').size
  reply = cli(k['k3'], *result_args('c3', [['nt01', '--note', '读代码确认只删下载产生的文件']]))
  review = received('m1', '[看 diff] c3 第 1 轮', from: m1_before)
  n3 = agent_ending('sva003')
  ok_n, n_err = nmk(n3, 'accept', 'c3', '1')
  back = cli(m1, 'return', 'c3', '1', '上传中的文件也会被删')
  told = received('k3', 'Returned by m1 after reading the diff', from: k3_before)
  judge(:note, {recorded: reply['recorded'], m1_told: review.include?('有 --note 的 case：nt01'),
                n_refused: !ok_n && n_err.include?('decided by m1'), returned: back['returned'] == true,
                k3_told: told.include?('上传中的文件也会被删')},
        ["result: #{reply.to_json}", "N accept: #{n_err.strip}", "return: #{back.to_json}"])

  # cmdfail: c5's command exits 3.
  commit_in('k5', 'c5', 'src/limit.rs' => "pub const MAX: u32 = 3;\n")
  k5_before = digests('k5').size
  rows = journal.size
  reply = cli(k['k5'], *result_args('c5', [['lm01', '--cmd', 'echo 限速没生效; exit 3']]))
  row = verify_verdict('c5', rows)
  told = received('k5', 'case lm01 的 --cmd 没有通过', from: k5_before)
  judge(:cmdfail, {verify: reply['verify'], verdict: row['verdict'], k5_told: told.include?('限速没生效'),
                   recorded: !registry.dig('changes', 'c5', 'deliveries', 'k5').nil?},
        ["result: #{reply.to_json}", "journal: #{row.to_json}", "k5 digest: #{told.lines.first(3).join.strip}"])

  puts 'PASS all points match FIXED'
ensure
  unless @keep
    E2eCleanup.stop_tmux(@socket)
    E2eCleanup.remove_dir(@tmp)
  end
end
RUBY
