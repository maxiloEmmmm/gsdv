#!/bin/sh
# NMK verification v2 with test machines, end to end in the TUI with stub agents. gsdv never
# takes, deploys or checks a machine: a K deploys its own branch and tests it like a developer,
# then delivers `--on MACHINE --evidence FILE`, and M reads that evidence with the diff.
# Every point prints OBSERVED and compares it with the FIXED table.
#
# Scene: repository svc (main, `意图：e2e`) with four steps, c1..c4 submitted by the intent's N
# (n-i-e2e, opened from each step row) and dispatched to four Ks gsdv picks. lab1 is only the machine name the
# K writes after `--on`; nothing on disk stands for it.
#
# Points:
# args     a missing case, an unknown case, `run`, `env use` and the old probe registration
#          `env set lab1 svc --probe …` are refused before anything runs, the last two with the
#          one-line "`env` was removed" reply.
# on       k1 delivers --cmd + --on lab1 with no probe anywhere: the --cmd passes, the --on case
#          is recorded as machine + kept evidence (no build), the round goes to m1 to read the
#          diff and evidence (not auto-accepted, the N gets nothing), m1 accepts and it lands;
#          gsdv ran nothing on the machine (no `env` journal rows, no deploy refs or dirs); an
#          older ledger's `envs` (lab9 with a probe, a lease and a deploy) is dropped on load.
# testonly c2 changes only tests/: M reads the diff (not the N); m1 `accept c2 1` lands it.
# note     c3 has a --note case: M reads the diff; the N cannot decide it; m1 `return` reaches k3.
# cmdfail  c4's --cmd exits 3: not recorded, k4 hears which case failed.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; one scene per run, each
# point on its own change and K): args-refused (args), on-machine-evidence (on), test-only-review
# (testonly), note-review (note), cmd-fail (cmdfail).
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
require File.expand_path('tests/e2e/fixtures/lease_gate.rb')
require File.expand_path('tests/e2e/fixtures/nmk_why.rb')
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'args-refused' => 'missing / unknown case, run, env use and env set --probe are refused before anything runs (env was removed)',
  'on-machine-evidence' => '--cmd + --on lab1: cmd passes, machine + evidence kept, M reads the diff (no auto-accept), accepts, lands; gsdv runs nothing on the machine; old envs dropped',
  'test-only-review' => 'a change only under tests/ goes to M review (not the N); m1 accept lands it',
  'note-review' => 'a --note case goes to M; the N cannot decide it; m1 return reaches the K',
  'cmd-fail' => 'a failing --cmd (exit 3) is not recorded; the K hears which case failed',
})

# What each point must observe.
FIXED = {
  args: {missing_refused: true, run_refused: true, unknown_refused: true, use_refused: true,
         probe_refused: true, one_line: true},
  on: {verify: 'running', cmd_passed: true, proof: %w[evidence machine], machine: 'lab1', evidence_kept: true,
       manager_review: true, m1_told: true, auto_accept: false, n_got_delivery: false, accepted: true,
       landed: true, env_rows: 0, deploy_refs: 0, deploy_dirs: false, legacy_dropped: true},
  testonly: {verify: 'running', manager_review: true, m1_told: true, n_got_delivery: false,
             auto_accept: false, accepted: true, landed: true},
  note: {recorded: 'queued', m1_told: true, n_refused: true, returned: true, k3_told: true},
  cmdfail: {verify: 'running', verdict: 'failed', k4_told: true, recorded: false},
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

# The one N of the scene: every step's intent is e2e.
INTENT_N = 'n-i-e2e'

# The workspace journal. Example: journal.select { |row| row['ev'] == 'verify' }.
def journal
  path = File.join(@nmk_dir, 'events.jsonl')
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Digests an agent received. Example: digests('k1').last.
def digests(id)
  path = prefix(id) + '.messages'
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Wait for a digest containing `text`, after the first `from` digests. Example: received('k3', 'Returned').
def received(id, text, seconds = 30, from: 0)
  until_true("#{id} never received #{text.inspect}; got #{digests(id).last(3).inspect}", seconds) do
    digests(id).drop(from).find { |digest| digest.include?(text) }
  end
end

# Run `gsdv nmk` as an agent: [ok, parsed stdout or stderr]. Example: nmk(k1, 'show').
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

# In the intent N's terminal (opened from the step row), say one line; the fixture runs
# `submit development STEP TEXT` in that turn.
# Example: submit_in_turn('sva001', '路径修复', '路径修复') -> "c1".
def submit_in_turn(step, title, text)
  run = File.join(@log, 'line-run-e2e')
  File.write(run, ['submit', 'development', step, text].to_json)
  n = INTENT_N
  File.delete(prefix(n) + '.ran') rescue nil
  open_terminal(title)
  # Type once the N's terminal is open (keys sent before it are lost).
  until_true("#{title} terminal did not open") { screen.include?('[F7 Back]') }
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "提交开发：#{text}")
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  ran = until_true("#{title} submit did not run") { JSON.parse(File.read(prefix(n) + '.ran')) if File.size?(prefix(n) + '.ran') }
  File.delete(run)
  tmux('send-keys', '-t', 'nmk:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
  fail("#{title} submit: #{ran}") unless ran['status'].zero?
  JSON.parse(ran['out']).fetch('change_id')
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
  bin = File.join(root, 'bin')
  FileUtils.mkdir_p([@workspace, @log, File.dirname(@store), @home, bin], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = EV Fixture\n\temail = ev@example.test\n")

  # svc: one task, four steps; cases have only an ID and a body.
  @svc = File.join(@workspace, 'svc')
  folder = File.join(@svc, 'gsdv-spec', 'ps', 'p001.dl')
  FileUtils.mkdir_p(folder)
  File.write(File.join(@svc, 'gsdv-spec', 's001.root.md'), "# svc\n\n意图：e2e\n\n目标分支：main\n\n## 测试环境\n\nlab1：下载服务的测试机。\n")
  File.write(File.join(folder, 'root.md'), "# dl\n\n下载服务。\n")
  steps = {
    'sva001' => ['路径修复', 'pt01 路径 case', 'ui01 下载页 case'],
    'sva002' => ['迁移测试', 'mg01 迁移 case'],
    'sva003' => ['清理说明', 'nt01 清理 case'],
    'sva004' => ['限速设置', 'lm01 限速 case'],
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

  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: true, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'},
                                          # An older ledger's machine: a probe, a lease and a deploy.
                                          envs: {machines: {lab9: {
                                            components: {svc: {repo: 'svc', deploy: 'make deploy', probe: 'cat /nonexistent', by: 'k9'}},
                                            uses: [{agent: 'k9', change: 'c9', plan: 0, granted: false, since: 1}],
                                            deploy: {repo: 'svc', changes: ['c9'], since: 1, attempt: 7}}}}}}]}.to_json)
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
    sources[id] = identity(INTENT_N).fetch('GSDV_AGENT_ID')
    submit_in_turn(id, title, title)
  end
  fail("change IDs #{changes}") unless changes == %w[c1 c2 c3 c4]
  m1 = identity('m1')
  # The K gsdv gave each change (four different Ks), found by the change it holds.
  kid = changes.to_h { |change| [change, cli(m1, 'dispatch', change, "实现 #{change}", '--plan', '0').fetch('worker_id')] }
  fail("changes share a K: #{kid}") unless kid.values.uniq.size == changes.size
  k = {}
  kid.each do |change, id|
    received(id, "assignment #{change} plan 0")
    k[id] = identity(id)
    until_true("#{id} has no worktree") { registry.dig('worktrees', id, 'path') }
  end
  k1, k2, k3, k4 = kid.values_at(*changes)
  evidence = File.join(root, 'ui01.png')
  File.write(evidence, "screenshot\n")
  puts "PASS setup: svc main, c1..c4 on #{kid.values.join(', ')}"

  # k1's code commit, which args-refused and on-machine-evidence both deliver.
  if E2eCases.any?('args-refused', 'on-machine-evidence')
    commit_in(k1, 'c1', 'src/paths.rs' => "pub fn root() -> &'static str { \"/data\" }\n")
  end

  if E2eCases.run?('args-refused')
    # args: a missing case, an unknown one, `run`, `env use` and an old probe registration are refused.
    ok_missing, missing = nmk(k[k1], *result_args('c1', [['pt01', '--cmd', 'test -f src/paths.rs']]))
    ok_run, run_err = nmk(k[k1], 'run', 'c1', '--plan', '0')
    ok_unknown, unknown = nmk(k[k1], *result_args('c1', [['zz99', '--note', 'x'], ['pt01', '--cmd', 'true'], ['ui01', '--note', 'y']]))
    ok_use, use_err = nmk(k[k1], 'env', 'use', 'lab1')
    ok_probe, probe_err = nmk(k[k1], 'env', 'set', 'lab1', 'svc', '--probe', 'git rev-parse HEAD')
    judge(:args, {missing_refused: !ok_missing && missing.include?('缺 ui01 的验证方式'),
                  run_refused: !ok_run && run_err.include?('`run` was removed'),
                  unknown_refused: !ok_unknown && unknown.include?('没有 case「zz99」'),
                  use_refused: !ok_use && use_err.include?('`env` was removed'),
                  probe_refused: !ok_probe && probe_err.include?('`env` was removed: gsdv does not check test machines'),
                  one_line: probe_err.strip.lines.size == 1},
          ["missing ui01: #{missing.strip}", "run: #{run_err.strip}", "unknown: #{unknown.strip}",
           "env use: #{use_err.strip}", "env set --probe: #{probe_err.strip}"])
  end

  if E2eCases.run?('on-machine-evidence')
    # on: k1 tested its branch on lab1 itself and delivers --cmd + --on lab1; no probe exists.
    on_c1 = result_args('c1', [['pt01', '--cmd', 'test -f src/paths.rs'], ['ui01', '--on', 'lab1', '--evidence', evidence]])
    n1 = sources['sva001']
    n1_before = digests(n1).size
    m1_before = digests('m1').size
    rows = journal.size
    reply = cli(k[k1], *on_c1)
    row = verify_verdict('c1', rows)
    review = received('m1', '[看 diff] c1 第 1 轮', from: m1_before)
    sent_to_m = until_true('no manager_review row for c1') { journal.find { |r| r['ev'] == 'manager_review' && r['change'] == 'c1' } }
    proof = registry.dig('changes', 'c1', 'deliveries', k1, 'verified', 'cases', 'ui01', 'on') || {}
    accept = cli(m1, 'accept', 'c1', '1')
    landed = (Timeout.timeout(60) { sleep 0.2 until registry.dig('changes', 'c1', 'landed_at'); true } rescue false)
    judge(:on, {verify: reply['verify'], cmd_passed: row['verdict'] == 'passed', proof: proof.keys.sort,
                machine: proof['machine'],
                evidence_kept: proof['evidence'].to_a.any? { |path| File.read(path) == "screenshot\n" },
                manager_review: !sent_to_m.nil?, m1_told: review.include?('有 --on 的 case：ui01（lab1，证据'),
                auto_accept: journal.any? { |r| r['ev'] == 'auto_accept' && r['change'] == 'c1' },
                n_got_delivery: digests(n1).drop(n1_before).any? { |d| d.include?('delivery c1 round') },
                accepted: accept['accepted'] == true, landed: landed,
                env_rows: journal.count { |r| r['ev'] == 'env' },
                deploy_refs: git(@svc, 'for-each-ref', 'refs/nmk/deploy').lines.size,
                deploy_dirs: Dir.exist?(File.join(@nmk_dir, 'deploys')),
                legacy_dropped: !registry.key?('envs')},
          ["result: #{reply.to_json}", "journal verify: #{row.to_json}", "proof ui01: #{proof.to_json}",
           "m1 digest: #{review.lines.grep(/看 diff/).first.to_s.strip[0, 200]}", "accept: #{accept.to_json}"])
  end

  if E2eCases.run?('test-only-review')
    # testonly: c2 changes only tests/.
    commit_in(k2, 'c2', 'tests/migrate_test.sh' => "test 1 -eq 1\n")
    n2 = sources['sva002']
    n2_before = digests(n2).size
    m1_before = digests('m1').size
    rows = journal.size
    reply = cli(k[k2], *result_args('c2', [['mg01', '--cmd', 'sh tests/migrate_test.sh']]))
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
  end

  if E2eCases.run?('note-review')
    # note: c3 with a --note case.
    commit_in(k3, 'c3', 'src/cleanup.rs' => "pub fn cleanup() {}\n")
    m1_before = digests('m1').size
    k3_before = digests(k3).size
    reply = cli(k[k3], *result_args('c3', [['nt01', '--note', '读代码确认只删下载产生的文件']]))
    review = received('m1', '[看 diff] c3 第 1 轮', from: m1_before)
    n3 = identity(INTENT_N)
    ok_n, n_err = nmk(n3, 'accept', 'c3', '1')
    back = cli(m1, 'return', 'c3', '1', '上传中的文件也会被删')
    told = received(k3, 'Returned by m1 after reading the diff', from: k3_before)
    judge(:note, {recorded: reply['recorded'], m1_told: review.include?('有 --note 的 case：nt01'),
                  n_refused: !ok_n && n_err.include?('decided by m1'), returned: back['returned'] == true,
                  k3_told: told.include?('上传中的文件也会被删')},
          ["result: #{reply.to_json}", "N accept: #{n_err.strip}", "return: #{back.to_json}"])
  end

  if E2eCases.run?('cmd-fail')
    # cmdfail: c4's command exits 3.
    commit_in(k4, 'c4', 'src/limit.rs' => "pub const MAX: u32 = 3;\n")
    k4_before = digests(k4).size
    rows = journal.size
    reply = cli(k[k4], *result_args('c4', [['lm01', '--cmd', 'echo 限速没生效; exit 3']]))
    row = verify_verdict('c4', rows)
    told = received(k4, 'case lm01 的 --cmd 没有通过', from: k4_before)
    judge(:cmdfail, {verify: reply['verify'], verdict: row['verdict'], k4_told: told.include?('限速没生效'),
                     recorded: !registry.dig('changes', 'c4', 'deliveries', k4).nil?},
          ["result: #{reply.to_json}", "journal: #{row.to_json}", "k4 digest: #{told.lines.first(3).join.strip}"])
  end

  puts 'PASS all points match FIXED'
ensure
  unless @keep
    E2eCleanup.stop_tmux(@socket)
    E2eCleanup.remove_dir(@tmp)
  end
end
RUBY
