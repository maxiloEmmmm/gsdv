#!/bin/sh
# NMK verification guards around test machines and acceptance, end to end in the TUI with stub
# agents: `--note` cannot stand in for a machine case, an accepted change takes no more
# `result`, and provider failures are stalls. Every point prints OBSERVED and compares it with
# the FIXED table; a differing point is reported and the run goes on (exit 1 if any).
#
# Scene: repository svc (main) with four steps, c1..c4 dispatched to four Ks gsdv picks. The root document's
# `## 测试环境` names lab1.
#
# Points:
# note      c2's case ln01 reads "在 lab1 上…": its K's `--note` for it is refused, naming
#           `--on lab1`; nothing is recorded.
# history   c3's K verifies hv01 `--on lab1` (its text names no machine) and hv02 `--note`; m1 reads the diff and returns it; on plan 1 the K's `--note`
#           for hv01 is refused (verified on lab1 before).
# accepted  c4's K's `--cmd` delivery is auto-accepted; its landing waits for its prerequisite
#           前置工作 (a coordination task's References); that K's `result` again (other declarations)
#           is refused: the change is accepted.
# provider  three turns of c2's K in a row fail with "Concurrency limit exceeded": gsdv keeps
#           re-delivering; while it backs off after the third, a stall line names k2's provider;
#           once gsdv re-delivers the stall line goes.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; one scene per run, each
# point uses its own change and K): note-machine-case (note), note-after-machine (history),
# accepted-no-result (accepted), provider-stall (provider).
# Runs on a private tmux server with an isolated HOME / GSDV_STORE_PATH, cleaned up at the end
# (NMK_VG_KEEP=1 keeps the scene).
# Example: sh tests/e2e/third_party/nmk_verify_guards.sh [gsdv binary]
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
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'note-machine-case' => "a case whose text names lab1: the K's --note for it is refused, naming --on lab1; nothing recorded",
  'note-after-machine' => "hv01 verified --on lab1, M returns it; on plan 1 the K's --note for hv01 is refused",
  'accepted-no-result' => '--cmd delivery auto-accepted, landing waits for its prerequisite; a later result for the accepted change is refused',
  'provider-stall' => 'three failed provider turns (Concurrency limit): gsdv re-delivers, a provider stall line names the K, then clears',
})

# What each point must observe.
FIXED = {
  note: {refused: true, names_on: true, recorded: false},
  history: {first_review: true, returned: true, refused: true, names_on: true},
  accepted: {auto_accepted: true, landed: false, refused: true, says_accepted: true},
  provider: {retries: 3, stall: true, cleared: true},
}.freeze

# Stop at a setup failure (NMK_VG_KEEP=1 keeps tmux and the directory). Example: fail('x').
def fail(message)
  screen_text = (TmuxCapture.capture(@socket, 'nmk:0.0') rescue '')
  @keep = ENV['NMK_VG_KEEP'] == '1'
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

# The tree row labelled `label`: [row, label column, text]. Example: tree_row('前置工作').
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

# Right-click a tree row and click a menu item. Example: row_menu('前置工作', 'Start agent').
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

# Open a tree row's terminal (its `>_`). Example: open_terminal('前置工作').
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

# The first digest of `id` after the first `from` containing `text`, or nil after `seconds`.
# Example: received('m1', '[看 diff] c3 第 1 轮', from: 3).
def received(id, text, seconds = 30, from: 0)
  maybe(seconds) { digests(id).drop(from).find { |digest| digest.include?(text) } }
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
  tree = until_true("#{change}: #{k} has no worktree") { registry.dig('worktrees', k, 'path') }
  files.each do |file, text|
    FileUtils.mkdir_p(File.dirname(File.join(tree, file)))
    File.write(File.join(tree, file), text)
  end
  git(tree, 'add', '--', *files.keys)
  git(tree, 'commit', '-q', '-m', "#{change} work")
  git(tree, 'rev-parse', 'HEAD')
end

# Open the step's row (its intent's N, n-i-e2e, comes) and say one line; the fixture runs
# `submit development STEP TEXT` in that turn.
# Example: submit_in_turn('sva001', '前置工作', '前置工作') -> "c1".
def submit_in_turn(step, title, text)
  run = File.join(@log, 'line-run-e2e')
  File.write(run, ['submit', 'development', step, text].to_json)
  n = agent_ending('e2e').fetch('GSDV_AGENT_ID')
  File.delete(prefix(n) + '.ran') rescue nil
  open_terminal(title)
  until_true("#{title}: the N terminal did not open") { screen.include?('[F7 Back]') }
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "提交开发：#{text}")
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  ran = until_true("#{title} submit did not run") { JSON.parse(File.read(prefix(n) + '.ran')) if File.size?(prefix(n) + '.ran') }
  File.delete(run)
  tmux('send-keys', '-t', 'nmk:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
  fail("#{title} submit: #{ran}") unless ran['status'].zero?
  JSON.parse(ran['out']).fetch('change_id')
end

# A K's result arguments: every case as `[id, how...]`.
# Example: result_args('c4', 0, [['ac01', '--cmd', 'true']]).
def result_args(change, plan, cases)
  ['result', change, "#{change} done", '--plan', plan.to_s, *cases.flat_map { |id, *how| ['--case', id, *how] }]
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
# The real path: git names worktrees by it (/tmp is a symlink on macOS).
@tmp = File.realpath(Dir.mktmpdir('ger', '/tmp'))
@socket = "gsdv-nmk-verify-guards-#{Process.pid}"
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
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = ER Fixture\n\temail = er@example.test\n")

  # svc: one task, four steps; the root document names the machine.
  @svc = File.join(@workspace, 'svc')
  folder = File.join(@svc, 'gsdv-spec', 'ps', 'p001.dl')
  FileUtils.mkdir_p(folder)
  File.write(File.join(@svc, 'gsdv-spec', 's001.root.md'),
             "# svc\n\n意图：e2e\n\n目标分支：main\n\n## 测试环境\n\n- lab1：主测试机。\n")
  File.write(File.join(folder, 'root.md'), "# dl\n\n下载服务。\n")
  steps = {
    'sva001' => ['前置工作', ['pw01', '前置 case', '打开页面，看到前置工作的结果。']],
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
  # The coordination task makes 前置工作 (never landed here) a prerequisite of 验收之后: c4's
  # landing waits after its acceptance, which keeps the accepted-but-not-landed window open.
  File.write(File.join(folder, 't002.task-zz-coord.md'),
             "# coord\n\n验收之后要等前置工作先完成。\n\n## References\n" \
             "[1] svc#sva001 — 前置工作\n[2] svc#sva005 — 验收之后（前置：[1]）\n")
  File.write(File.join(@svc, 'README.md'), "svc\n")
  git(@svc, 'init', '-q', '-b', 'main')
  git(@svc, 'add', '-A')
  git(@svc, 'commit', '-q', '-m', 'fixture')

  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: true, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}}}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{@root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1',
         'GSDV_NMK_PARK_AFTER_SECS=600', 'GSDV_NMK_MAX_WORKTREES=8', 'GSDV_NMK_PROVIDER_RETRY_SECS=1']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '230', '-y', '60', '-c', @workspace, '-s', 'nmk', "exec #{command}")
  @nmk_dir = until_true('NMK folder missing') do
    Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'spec')).map { |f| File.dirname(f) }.first
  end
  until_true('NMK canvas not shown') { screen.include?('[ ▤ ]') }
  until_true('git check still running') { !screen.include?('Checking git') }

  changes = steps.map do |id, (title, *)|
    row_menu(title, 'Start agent')
    agent_ending('e2e')
    submit_in_turn(id, title, title)
  end
  fail("change IDs #{changes}") unless changes == %w[c1 c2 c3 c4]
  m1 = identity('m1')
  # The K gsdv gave each change (four different Ks), found by the change it holds.
  kid = changes.to_h { |change| [change, cli(m1, 'dispatch', change, "实现 #{change}", '--plan', '0').fetch('worker_id')] }
  fail("changes share a K: #{kid}") unless kid.values.uniq.size == changes.size
  k = {}
  kid.each do |change, id|
    until_true("#{id} got no assignment") { digests(id).find { |d| d.include?("assignment #{change} plan 0") } }
    k[id] = identity(id)
    until_true("#{id} has no worktree") { registry.dig('worktrees', id, 'path') }
  end
  k2, k3, k4 = kid.values_at('c2', 'c3', 'c4')
  evidence = File.join(@root, 'hv01.png')
  File.write(evidence, "screenshot\n")
  puts "PASS setup: svc main, c1..c4 on #{kid.values.join(', ')}, lab1"

  if E2eCases.run?('note-machine-case')
    # note: ln01 names lab1.
    commit_in(k2, 'c2', 'src/note.rs' => "pub fn note() {}\n")
    ok, note = nmk(k[k2], *result_args('c2', 0, [['ln01', '--note', '读代码确认页面会显示说明']]))
    judge(:note, {refused: !ok, names_on: !ok && note.include?('ln01') && note.include?('--on lab1'),
                  recorded: !registry.dig('changes', 'c2', 'deliveries', k2).nil?},
          ["#{k2} result --note ln01: #{note.to_s.strip}"])
  end

  if E2eCases.run?('note-after-machine')
    # history: k3 verifies hv01 --on lab1, is returned by m1, then tries --note on plan 1.
    commit_in(k3, 'c3', 'src/history.rs' => "pub fn history() {}\n")
    m1_before = digests('m1').size
    first = cli(k[k3], *result_args('c3', 0, [['hv01', '--on', 'lab1', '--evidence', evidence],
                                                ['hv02', '--note', '读代码确认只写一次']]))
    review = received('m1', '[看 diff] c3 第 1 轮', from: m1_before)
    back = cli(m1, 'return', 'c3', '1', '历史页面还要再看一遍')
    until_true("c3 plan 1 not handed to #{k3}") { digests(k3).find { |d| d.include?('assignment c3 plan 1') } }
    until_true("#{k3} tree not brought to plan 1") { registry.dig('worktrees', k3, 'plan') == 1 }
    ok, again = nmk(k[k3], *result_args('c3', 1, [['hv01', '--note', '读代码确认页面没变'],
                                                    ['hv02', '--note', '读代码确认只写一次']]))
    judge(:history, {first_review: !review.nil?, returned: back['returned'] == true, refused: !ok,
                     names_on: !ok && again.include?('hv01') && again.include?('--on lab1')},
          ["first result: #{first.to_json}", "plan 1 result --note hv01: #{again.to_s.strip}"])
  end

  if E2eCases.run?('accepted-no-result')
    # accepted: c4 is accepted by gsdv and waits to land (its prerequisite 前置工作 is open), then k4
    # delivers again with other declarations.
    commit_in(k4, 'c4', 'src/accept.rs' => "pub fn accept() {}\n")
    cli(k[k4], *result_args('c4', 0, [['ac01', '--cmd', 'test -f src/accept.rs']]))
    accepted = maybe(60) { journal.find { |r| r['ev'] == 'auto_accept' && r['change'] == 'c4' } }
    verifies = journal.count { |r| r['ev'] == 'verify' && r['change'] == 'c4' }
    ok, late = nmk(k[k4], *result_args('c4', 0, [['ac01', '--note', '读代码确认']]))
    # Refused as accepted: it names c4 and starts no new verification.
    judge(:accepted, {auto_accepted: !accepted.nil?, landed: !registry.dig('changes', 'c4', 'landed_at').nil?,
                      refused: !ok, says_accepted: !ok && late.include?('c4') && late.include?('验收') &&
                        journal.count { |r| r['ev'] == 'verify' && r['change'] == 'c4' } == verifies},
          ["#{k4} result after acceptance: #{ok ? late.to_json : late.to_s.strip}"])
  end

  if E2eCases.run?('provider-stall')
    # provider: three failed turns of c2's K in a row (the stub fails the next three queued
    # messages: the tell and gsdv's two re-deliveries), then one that works.
    rows = journal.size
    error = 'stream disconnected before completion: Concurrency limit exceeded for account, please retry later'
    publish_trigger(prefix(k2) + '.fail-queued', {times: 3, error: error}.to_json)
    cli(m1, 'tell', k2, 'provider probe', '--change', 'c2')
    retries = until_true('no third provider_retry', 30) do
      found = journal.drop(rows).select { |r| r['ev'] == 'provider_retry' && r['agent'] == k2 }
      found if found.size >= 3
    end
    stall = maybe(10) do
      journal.drop(rows).find { |r| r['ev'] == 'stall' && r['stalls'].to_a.any? { |s| s['cause'] == 'provider' && s['agent'] == k2 } }
    end
    cleared = maybe(30) do
      journal.drop(rows).reverse.find { |r| r['ev'] == 'stall' }&.then { |r| r['stalls'].to_a.none? { |s| s['cause'] == 'provider' } }
    end
    judge(:provider, {retries: retries.size, stall: !stall.nil?, cleared: stall.nil? ? false : cleared == true},
          ["retries: #{retries.map { |r| r['failures'] }.inspect}", "stall: #{stall&.dig('stalls').to_json}"])
  end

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
