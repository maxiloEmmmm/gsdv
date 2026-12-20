#!/bin/sh
# NMK 取消变更：`gsdv nmk cancel CHANGE REASON`（变更所属的 N，立即生效）在真实 TUI、私有 tmux server、
# 隔离 HOME / GSDV_STORE_PATH 与桩 provider（nmk_provider.rb）下逐行论证。
#
# 夹具：仓库 demo-ui（main，root.md `意图：e2e`），task「功能」七个 step。一个意图一个 N：甲…己属于意图 e2e 的
# N（n-i-e2e，M 为 m1），庚的正文写 `意图：etaa01`，属于 n-i-etaa01（它的 M 是 m2）；各 step 由它的 N 在用户
# 开启的一轮里提交：甲 c1（k1 在做；M 问的 d1；M 在 c1 上 `block --user`，转成给 N 的问题 dU）、乙 c2（派工等 K：
# worktree 上限 3 已满、没有空闲 K）、丙 c3（k2 独做，树里有未提交改动）、丁 c4（k3 独做，树目录与分支被人手动
# 删掉）、戊 c5（派工同样等 K）、己 c6（没派工：M 自己的工作 `block --wait c1`；M 问的 d2，N `depend c1 --decision
# d2`）、庚 c7（重启后用户没来的 n-i-etaa01 取消，立即生效）。
#
# 每一行打印 OBSERVED 与证据，再和 EXPECT 表比较（PASS rN）：
# r0  （NMK_CANCEL_BASELINE=1，旧二进制）没有取消的办法：cancel 命令不认识；c1 照旧开放、k1 仍在做它。
# r1  戊 N 取消 c5：等 K 的派工作废（dispatch_dropped）；之后 c3 让出名额时也没有 K 拿到 c5。
# r2  甲 N 取消 c1（k1 正在做，c2 等 K）：k1 收到「c1 已取消：…，停止这项工作」，随即拿到 c2 的派工，
#     树切到 c2 的分支，k1 进程没被结束；c1 的阻塞项不见，d1 与转给用户的 dU 都撤回（原因「c1 已取消」），
#     「N · e2e」不在回复列表、信箱里没有 c1 的事项；M 收到一条 [NMK cancel]。
# r3  等 c1 的东西按已完成放行：M 在 c6 上的等待被放行（通知带「c1 已取消：…」）；d2 回到 N 的信箱，
#     「[等待结束]」里写「- c1 已取消：…」。
# r4  丙 N 取消 c3（k2 独做、树里有未提交文件）：k2 收到停止说明（信箱），树目录删除、台账不再有 k2 的树，
#     未提交文件以 wip (gsdv) 提交在 c3 的分支上（分支保留），k2 进程停下；N 的信箱里没有 c3 的事项。
# r5  丁 N 取消 c4，而 k3 的树目录与 c4 的分支已被人手动删掉：照样成功，没有 worktree_failed，台账不再有 k3 的树。
# r7  拒绝：别的意图的 N（n-i-e2e 取消 c7）、K、M 取消别人的变更；重复取消；已合入的变更（c2 交付、自动验收合入后）。
# r8  重启后用户没来的 n-i-etaa01 在 gsdv 启动的一轮里取消 c7：立即生效（cancelled by n-i-etaa01），台账没有草稿。
# r9  重启：c1 c3 c4 c5 c7 仍是 cancelled；k2 k3 没被接续、没收到任何派工；M 的恢复摘要不列它们。
# NMK_CANCEL_KEEP=1 失败时保留现场。示例：sh tests/e2e/third_party/nmk_cancel.sh [gsdv 二进制]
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
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')
require File.expand_path('tests/e2e/fixtures/nmk_attend.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')

# 每一行的期望。键是该行观察到的事实。示例：EXPECT[:r2][:k1_next] -> 'c2'。
EXPECT = {
  r0: {refused: true, c1_open: true, k1_active: 'c1'},
  r1: {queued_before: true, dropped: true, no_k_later: true, cancelled: true},
  r2: {k1_told: true, k1_next: 'c2', tree_on_c2: true, k1_same_process: true, user_hold_gone: true,
       d1_withdrawn: 'c1 已取消', user_question_withdrawn: 'c1 已取消', in_reply_list: false, inbox: [], m_note: true,
       m_open_lacks: true, m_cancelled_has: true, branch_kept: true},
  r3: {m_hold_released: true, m_note_reason: true, d2_back: true, d2_outcome: true},
  r4: {k2_told: true, tree_dir_gone: true, tree_entry_gone: true, wip_on_branch: true, k2_stopped: true,
       inbox: [], k2_free: true},
  r5: {ok: true, worktree_failed: 0, tree_entry_gone: true},
  r7: {non_source: true, k: true, m: true, again: true, landed: true},
  r8: {immediate: true, cancelled_by_n: true, no_drafts: true},
  r9: {still_cancelled: %w[c1 c3 c4 c5 c7], no_assignment: true, not_resumed: true, recovery_lacks: true},
}.freeze

# 打印屏幕并结束（NMK_CANCEL_KEEP=1 时保留 tmux 与临时目录）。示例：fail('x')。
def fail(message)
  text = (TmuxCapture.capture(@socket, 'nmk:0.0') rescue '')
  @keep = ENV['NMK_CANCEL_KEEP'] == '1'
  warn "kept: socket #{@socket}, dir #{@tmp}" if @keep
  abort "FAIL: #{message}\nscreen:\n#{text}"
end

# 打印一行的观察结果与证据，并与 EXPECT 表比较。示例：judge(:r1, {…}, ['…'])。
def judge(row, facts, evidence)
  puts "OBSERVED #{row}: #{facts.to_json}"
  evidence.each { |line| puts "  #{line}" }
  want = EXPECT.fetch(row)
  diff = want.reject { |key, value| facts[key] == value }
  fail("#{row} differs: want #{diff.to_json}, got #{facts.slice(*diff.keys).to_json}") unless diff.empty?
  puts "PASS #{row}"
end

# 轮询直到块返回真值；超时打印屏幕。示例：until_true('x') { File.exist?(path) }。
def until_true(label, seconds = 30)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  fail("timed out: #{label}")
end

# 只对私有 tmux server 发命令。示例：tmux('send-keys', '-t', 'nmk:0.0', 'F7')。
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# 一个字符串在终端里占的列数（宽字符 2 列）。示例：column('中a', 'a') -> 2。
def column(line, text)
  NmkAttend.cells(line[0, line.index(text)])
end

# 左键点屏幕上第 row 行、第 x 列（1 起）。示例：click_at(3, 10)。
def click_at(row, x)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
end

# 树上标签为 label 的一行：返回 [行号, 标签起始列, 行文本]。示例：tree_row('甲') -> [5, 40, "… 甲 >_"]。
def tree_row(label)
  until_true("#{label} not in the tree") do
    lines = screen.lines
    pattern = /(?:\A|[\s│])#{Regexp.escape(label)}[^ │]* >_/
    row = lines.index { |line| line.match?(pattern) }
    next unless row
    start = lines[row].index(pattern)
    start += 1 unless lines[row][start..].start_with?(label)
    [row, column(lines[row], lines[row][start..]), lines[row]]
  end
end

# 从树上一行的菜单启动它所属的 N（意图的 N）；它已在跑（菜单是 Stop agent）时关掉菜单即可。
# 示例：start_n('甲')。
def start_n(label)
  row, x, = tree_row(label)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<2;#{x + 2};#{row + 1}M\e[<2;#{x + 2};#{row + 1}m")
  menu = until_true("#{label}: no agent menu") do
    text = screen
    text if text.include?('Start agent') || text.include?('Stop agent')
  end
  at = menu.lines.index { |line| line.include?('Start agent') && !line.include?('→ Start agent') }
  if at
    click_at(at, column(menu.lines[at], 'Start agent') + 6)
  else
    tmux('send-keys', '-t', 'nmk:0.0', 'Escape')
  end
end

# 右键树上一行的标签并点菜单项。示例：row_menu('甲', 'Start agent')。
def row_menu(label, item)
  row, x, = tree_row(label)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<2;#{x + 2};#{row + 1}M\e[<2;#{x + 2};#{row + 1}m")
  entry = ->(line) { line.include?(item) && !line.include?("→ #{item}") }
  menu = until_true("menu lacks #{item}") { text = screen; text if text.lines.any?(&entry) }
  at = menu.lines.index(&entry)
  click_at(at, column(menu.lines[at], item) + item.length / 2 + 1)
end

# 打开树上一行的终端（点它后面的 `>_`）。示例：open_terminal('甲')。
def open_terminal(label)
  row, _, line = tree_row(label)
  click_at(row, column(line, line[line.index('>_', line.index(label))..]) + 1)
end

# 读私有台账。示例：registry['changes']['c1']。
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# fixture 文件前缀。示例：prefix('m1') + '.messages'。
def prefix(id)
  File.join(@log, Digest::SHA256.hexdigest(id))
end

# fixture 记录的 agent 环境（重启前删掉旧文件，这里等新进程写的）。示例：identity('m1')。
def identity(id)
  until_true("provider #{id} did not start") { JSON.parse(File.read(prefix(id) + '.json')) if File.size?(prefix(id) + '.json') }
end

# fixture 记录的、ID 以 -<suffix> 结尾的 agent 环境。示例：agent_ending('alph01')。
def agent_ending(suffix)
  until_true("agent -#{suffix} did not start") do
    Dir.glob(File.join(@log, '*.json')).filter_map { |f| JSON.parse(File.read(f)) rescue nil }
       .find { |env| env['GSDV_AGENT_ID'].to_s.end_with?("-#{suffix}") }
  end
end

# 工作区 journal。示例：journal.select { |row| row['ev'] == 'change_cancelled' }。
def journal
  path = File.join(@nmk_dir, 'events.jsonl')
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# agent 收到的 digest（跨重启累积）。示例：digests('m1').last。
def digests(id)
  path = prefix(id) + '.messages'
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# 等一条含 text 的 digest（从第 from 条起找）。示例：received('k1', 'assignment c1')。
def received(id, text, seconds = 30, from: 0)
  until_true("#{id} never received #{text.inspect}; got #{digests(id).last(3).inspect}", seconds) do
    digests(id).drop(from).find { |digest| digest.include?(text) }
  end
end

# 以 NMK agent 身份跑 `gsdv nmk`，返回 (成功?, 解析后的 stdout 或 stderr)。示例：nmk(m1, 'show')。
def nmk(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkWhy.args(args))
  status.success? ? [true, JSON.parse(out)] : [false, err + out]
end

# 以 NMK agent 身份跑 `gsdv nmk`，失败即结束。示例：cli(m1, 'show')。
def cli(scope, *args)
  ok, out = nmk(scope, *args)
  fail("nmk #{args.join(' ')} as #{scope['GSDV_AGENT_ID']}: #{out}") unless ok
  out
end

# 以 NMK agent 身份跑一条应被拒的 `gsdv nmk`，返回拒绝原因。示例：refused(m1, 'cancel', 'c2', 'x')。
def refused(scope, *args)
  ok, out = nmk(scope, *args)
  fail("nmk #{args.join(' ')} as #{scope['GSDV_AGENT_ID']} was accepted: #{out}") if ok
  out
end

# 在目录里跑 git（不读用户全局配置）。示例：git(dir, 'rev-parse', 'HEAD')。
def git(dir, *args)
  env = {'HOME' => @home, 'GIT_CONFIG_NOSYSTEM' => '1'}
  out, err, status = Open3.capture3(env, 'git', '-C', dir, *args)
  fail("git #{args.join(' ')} in #{dir}: #{err}") unless status.success?
  out
end

# 「Awaiting reply」列表里某个节点的标题行。示例：reply_tab?("甲   3│…", '甲') -> true。
def reply_tab?(line, node)
  line.split('│').any? do |cell|
    title = cell.strip.sub(/\s+\d+\z/, '').sub(/\s+(?:waited|已等) .*\z/, '')
    next false if title == cell.strip
    title == node || title.end_with?(" / #{node}")
  end
end

# 回复列表里有没有这个节点的标签页。示例：in_reply_list?('甲') -> false。
def in_reply_list?(node)
  screen.lines.any? { |line| reply_tab?(line, node) }
end

# step 所属的 N 的 ID 结尾（庚自己的意图 etaa01，其余意图 e2e）。示例：owner_suffix('alph01') -> "e2e"。
def owner_suffix(step)
  step == 'etaa01' ? 'etaa01' : 'e2e'
end

# 从 step 那一行打开它的 N 说一句话，fixture 在这一轮（用户开启）里跑
# `gsdv nmk submit development STEP TEXT`。示例：submit_in_turn('alph01', '甲', '甲的实现') -> "c1"。
def submit_in_turn(step, title, text)
  run = File.join(@log, "line-run-#{owner_suffix(step)}")
  File.write(run, ['submit', 'development', step, text].to_json)
  n = agent_ending(owner_suffix(step)).fetch('GSDV_AGENT_ID')
  File.delete(prefix(n) + '.ran') rescue nil
  open_terminal(title)
  # Type once the N's terminal is open (keys sent before it are lost).
  until_true("#{title} terminal did not open") { screen.include?('[F7 Back]') }
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "提交开发：#{text}")
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  ran = until_true("#{title} submit did not run") { JSON.parse(File.read(prefix(n) + '.ran')) if File.size?(prefix(n) + '.ran') }
  File.delete(run)
  fail("#{title} submit: #{ran}") unless ran['status'].zero?
  tmux('send-keys', '-t', 'nmk:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
  JSON.parse(ran['out']).fetch('change_id')
end

# 用户打开树上一行的 N、说一句话再回到树（N 的命令本来就立即生效；这里只是用户来过）。示例：present('甲', n1)。
def present(title, n_id)
  talk_to_n(title, @log, n_id)
end

# K 在自己的 worktree 里提交一个文件并交付（step 唯一的 case 用 `--cmd "test -f 文件"` 验证），等 --cmd 通过、
# 交付记下。示例：deliver(k1, 'c2', 'b.txt', 'ca01')。
def deliver(k, change, file, case_id)
  tree = until_true("#{change}: no worktree") do
    entry = registry.dig('worktrees', k.fetch('GSDV_AGENT_ID')).to_h
    entry['path'] if entry['change'] == change
  end
  File.write(File.join(tree, file), "#{change} work\n")
  git(tree, 'add', '--', file)
  git(tree, 'commit', '-q', '-m', "#{change} work")
  reply = cli(k, 'result', change, "#{change} 完成", '--plan', '0', '--case', case_id, '--cmd', "test -f #{file}")
  fail("#{change} --cmd did not run: #{reply}") unless reply['verify'] == 'running'
  until_true("#{change} delivery not recorded", 60) do
    registry.dig('changes', change, 'deliveries', k.fetch('GSDV_AGENT_ID'), 'verified') || registry.dig('changes', change, 'landed_at')
  end
end

# 一个 agent 的进程是否还活着（fixture 记下的最后一个 pid）。示例：alive?('k1') -> true。
def alive?(id)
  pid = File.readlines(prefix(id) + '.pids').last.to_i
  Process.kill(0, pid)
  true
rescue Errno::ESRCH, Errno::ENOENT
  false
end

# 一个仓库：root.md 声明目标分支、一个 project、一个 task 文件。
# 示例：make_repo(dir, 'main', 't001.task-x.md' => text)。
def make_repo(dir, branch, tasks)
  folder = File.join(dir, 'gsdv-spec', 'ps', 'p001.app')
  FileUtils.mkdir_p(folder)
  File.write(File.join(dir, 'gsdv-spec', 'r001.root.md'), "# #{File.basename(dir)}\n\n目标分支：#{branch}\n意图：e2e\n")
  File.write(File.join(folder, 'root.md'), "# app\n\n项目说明。\n")
  tasks.each { |file, text| File.write(File.join(folder, file), text) }
  git(dir, 'init', '-q', '-b', branch)
  git(dir, 'add', '-A')
  git(dir, 'commit', '-q', '-m', 'fixture')
end

# 启动（或重启后再启动）gsdv TUI，等画布与 git 检查。示例：launch。
def launch
  tmux('new-session', '-d', '-x', '220', '-y', '60', '-c', @workspace, '-s', 'nmk', "exec #{@command}")
  @nmk_dir ||= until_true('NMK folder missing') do
    Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'spec')).map { |f| File.dirname(f) }.first
  end
  until_true('NMK canvas not shown') { screen.include?('[ ▤ ]') }
  until_true('git check still running') { !screen.include?('Checking git') }
end

# 用 Ctrl+Q 退出 gsdv（台账落盘），删掉旧的 agent 环境记录，再启动。示例：restart。
def restart
  pid = tmux('display-message', '-p', '-t', 'nmk:0.0', '#{pane_pid}').to_i
  # gsdv and every agent it started exit before anything else happens: a stub still alive
  # would take a trigger meant for its successor.
  procs = E2eCleanup.tree(pid)
  tmux('send-keys', '-t', 'nmk:0.0', 'C-q')
  until_true('gsdv did not quit', 30) do
    Process.kill(0, pid)
    false
  rescue Errno::ESRCH
    true
  end
  E2eCleanup.wait_exited(procs)
  E2eCleanup.stop_tmux(@socket)
  Dir.glob(File.join(@log, '*.json')).each { |file| File.delete(file) }
  launch
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
# 短路径：agent 的 Unix socket 路径有长度上限（SUN_LEN）。
@tmp = Dir.mktmpdir('gcx', '/tmp')
@socket = "gsdv-nmk-cancel-#{Process.pid}"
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
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = CX Fixture\n\temail = cx@example.test\n")

  # 庚有自己的意图（它的 N 是 n-i-etaa01）；其余 step 用 root.md 的意图 e2e。
  step = lambda do |id, title|
    intent = id == 'etaa01' ? "意图：etaa01\n\n" : ''
    "## [ ]#{id} #{title}\n#{intent}#{title}的说明。\n\n### 需要验证如下\n#### #{title} case {#c#{id[-3..]}}\n\n"
  end
  steps = {'alph01' => '甲', 'beta01' => '乙', 'gamm01' => '丙', 'delt01' => '丁', 'epsi01' => '戊',
           'zeta01' => '己', 'etaa01' => '庚'}
  ui = File.join(@workspace, 'demo-ui')
  make_repo(ui, 'main', {'t001.task-feature.md' => "# feature\n\n功能。\n\n" + steps.map { |id, title| step.(id, title) }.join})
  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: true, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}}}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1',
         'GSDV_NMK_PARK_AFTER_SECS=600', 'GSDV_NMK_MAX_WORKTREES=3', 'GSDV_NMK_EVICT_IDLE_SECS=600']
  @command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  launch

  # r0. 旧二进制：只做到 c1 派给 k1，然后试着取消。
  if ENV['NMK_CANCEL_BASELINE'] == '1'
    row_menu('甲', 'Start agent')
    n1 = agent_ending('alph01').fetch('GSDV_AGENT_ID')
    submit_in_turn('alph01', '甲', '甲的实现')
    m1 = identity('m1')
    k1 = cli(m1, 'dispatch', 'c1', '实现 c1', '--plan', '0').fetch('worker_id')
    received(k1, 'assignment c1 plan 0')
    present('甲', n1)
    ok, out = nmk(identity(n1), 'cancel', 'c1', '用户不要了')
    shown = cli(m1, 'show')
    judge(:r0, {refused: !ok, c1_open: shown['changes'].key?('c1') && registry.dig('changes', 'c1', 'cancelled').nil?,
                k1_active: shown.dig('workers', k1, 'active')},
          ["cancel as #{n1}: #{out.strip.lines.first(2).join(' ')}", "m1 show changes: #{shown['changes'].keys}",
           "#{k1} active: #{shown.dig('workers', k1, 'active')}"])
    puts 'PASS baseline'
    exit 0
  end

  # 每个 step 所属的 N 在用户开启的一轮里提交开发（顺序决定 ID）。
  sources = {}
  steps.each do |id, title|
    start_n(title)
    sources[id] = agent_ending(owner_suffix(id)).fetch('GSDV_AGENT_ID')
    submit_in_turn(id, title, "#{title}的实现")
  end
  until_true("changes #{registry['changes'].to_h.keys}") { registry['changes'].to_h.size == 7 }
  n1, n2, n3, n4, n5, n6, n7 = steps.keys.map { |id| sources[id] }
  puts 'PASS setup: c1 甲 … c7 庚'
  # 重启：之后没人打开的 N 都不在运行（用户也都不在场）。
  restart
  m1 = identity('m1')
  k1 = cli(m1, 'dispatch', 'c1', '实现 c1', '--plan', '0').fetch('worker_id')
  received(k1, 'assignment c1 plan 0')
  k2 = cli(m1, 'dispatch', 'c3', '实现 c3', '--plan', '0').fetch('worker_id')
  received(k2, 'assignment c3 plan 0')
  k3 = cli(m1, 'dispatch', 'c4', '实现 c4', '--plan', '0').fetch('worker_id')
  received(k3, 'assignment c4 plan 0')
  until_true('three trees') { %w[c1 c3 c4].all? { |c| registry['worktrees'].to_h.values.any? { |t| t['change'] == c } } }
  # The cap is reached and no K is free: c2 and c5 wait for a K (gsdv holds the dispatch).
  queued = cli(m1, 'dispatch', 'c2', '实现 c2', '--plan', '0')
  fail("c2 not waiting for a K: #{queued}") unless queued['queued'] && queued['worker_id'].nil?
  queued5 = cli(m1, 'dispatch', 'c5', '实现 c5', '--plan', '0')
  # The journal row is written a moment after the reply.
  queued_row = queued5['worker_id'].nil? && (Timeout.timeout(10) do
    loop do
      found = journal.find { |row| row['ev'] == 'dispatch_queued' && row['change'] == 'c5' }
      break found if found
      sleep 0.1
    end
  end rescue nil)
  k4 = 'k4'
  kid = {k1 => identity(k1), k2 => identity(k2), k3 => identity(k3)}

  # 甲 c1 周围的东西：M 问甲 N 的 d1、M 在 c1 上的 --user 阻塞（转给甲 N 的问题 dU）。
  d1 = cli(m1, 'escalate', 'c1', '甲的设备型号？').fetch('decision_id')
  du = cli(m1, 'block', 'c1', '用户确认设备', '--user').fetch('waits_for').first.fetch('decision')
  # 己 c6：M 自己的工作等 c1；M 问己 N 的 d2，己 N 让 d2 等 c1。
  cli(m1, 'block', 'c6', '等甲的接口', '--wait', 'c1')
  d2 = cli(m1, 'escalate', 'c6', '己的接口名？').fetch('decision_id')
  present('己', n6)
  cli(identity(n6), 'depend', 'c1', '--decision', d2)
  until_true('d2 does not wait for c1') { registry.dig('decisions', d2, 'waits_for') == [{'change' => 'c1'}] }
  # k2 树里一个未提交的文件；k3 的树目录与 c4 的分支被人手动删掉（gsdv 之外）。
  tree2 = registry.dig('worktrees', k2, 'path')
  File.write(File.join(tree2, 'half.txt'), "c3 half done\n")
  branch3 = until_true('c3 branch') { registry.dig('changes', 'c3', 'branches', k2) }
  tree3 = registry.dig('worktrees', k3, 'path')
  branch4 = registry.dig('changes', 'c4', 'branches', k3)
  FileUtils.rm_rf(tree3)
  git(ui, 'worktree', 'prune')
  git(ui, 'branch', '-D', branch4)
  puts "PASS fixture: d1 #{d1}, dU #{du}, d2 #{d2}, #{k2} half.txt, #{k3} tree and #{branch4} removed by hand"

  # r1. 戊 N 取消 c5：k4 在 worktree 排队。
  present('戊', n5)
  reply5 = cli(identity(n5), 'cancel', 'c5', '戊不做了')
  shown = cli(m1, 'show')
  facts1 = {queued_before: !!queued_row, cancelled: reply5.dig('cancelled', 'reason') == '戊不做了'}

  # r2 / r3. 甲 N 取消 c1。
  present('甲', n1)
  k1_digests = digests(k1).size
  m_digests = digests('m1').size
  n6_digests = digests(n6).size
  pids_before = File.readlines(prefix(k1) + '.pids').size
  reply1 = cli(identity(n1), 'cancel', 'c1', '用户改主意了')
  stop = received(k1, 'c1 已取消：用户改主意了，停止这项工作', 30, from: k1_digests)
  next_assignment = received(k1, 'assignment c2 plan 0', 30, from: k1_digests)
  tree1 = until_true("#{k1} tree not on c2") { t = registry.dig('worktrees', k1).to_h; t if t['change'] == 'c2' }
  head1 = git(tree1['path'], 'rev-parse', '--abbrev-ref', 'HEAD').strip
  note = received('m1', '[NMK cancel] c1', 30, from: m_digests)
  shown = cli(m1, 'show')
  inbox1 = cli(identity(n1), 'show').fetch('inbox')
  c1 = registry.dig('changes', 'c1')
  branch1 = c1.dig('branches', k1)
  judge(:r2, {k1_told: !stop.nil?, k1_next: next_assignment[/assignment (c\d+) plan/, 1], tree_on_c2: head1 == registry.dig('changes', 'c2', 'branches', k1),
              k1_same_process: alive?(k1) && File.readlines(prefix(k1) + '.pids').size == pids_before,
              user_hold_gone: c1['blocks'].to_a.empty?,
              d1_withdrawn: registry.dig('decisions', d1, 'withdrawal_reason'),
              user_question_withdrawn: registry.dig('decisions', du, 'withdrawal_reason'), in_reply_list: in_reply_list?('N · e2e'),
              inbox: inbox1.select { |item| item['change'] == 'c1' }, m_note: note.include?("撤回：#{d1}") && note.include?("#{k1} → c2"),
              m_open_lacks: !shown['changes'].key?('c1'), m_cancelled_has: shown.dig('cancelled', 'c1', 'reason') == '用户改主意了',
              branch_kept: !git(ui, 'branch', '--list', branch1).strip.empty?},
        ["reply: #{reply1.to_json[0, 300]}", "#{k1} digest: #{stop.gsub("\n", ' ⏎ ')[0, 300]}",
         "#{k1} tree: #{tree1.to_json} HEAD #{head1}", "m1 note: #{note[note.index('[NMK cancel] c1')..].lines.first(8).map(&:strip).join(' ⏎ ')}",
         "c1 ledger: cancelled=#{c1['cancelled'].to_json} blocks=#{c1['blocks'].to_json}", "#{n1} inbox: #{inbox1}"])

  hold_note = received('m1', 'gsdv released the hold on c6', 30, from: m_digests)
  back = received(n6, '[等待结束]', 30, from: n6_digests)
  judge(:r3, {m_hold_released: registry.dig('changes', 'c6', 'blocks').to_a.empty?,
              m_note_reason: hold_note.include?('c1 已取消：用户改主意了'),
              d2_back: cli(identity(n6), 'show').fetch('inbox').any? { |item| item['id'] == d2 },
              d2_outcome: back.include?('- c1 已取消：用户改主意了')},
        ["m1: #{hold_note.lines.grep(/c6/).first.to_s.strip[0, 200]}", "#{n6}: #{back.gsub("\n", ' ⏎ ')[0, 300]}"])

  # r4. 丙 N 取消 c3：k2 独做、树里有未提交文件。
  present('丙', n3)
  rows = journal.size
  reply3 = cli(identity(n3), 'cancel', 'c3', '丙换方案')
  until_true("#{k2} tree not released") { registry.dig('worktrees', k2).nil? && !File.exist?(tree2) }
  until_true("#{k2} still running") { !alive?(k2) }
  told = journal.drop(rows).find { |row| row['ev'] == 'mail' && row['agent'] == k2 && row['head'].to_s.include?('c3 已取消：丙换方案') }
  wip = git(ui, 'log', '-1', '--format=%s', branch3).strip
  files = git(ui, 'show', '--name-only', '--format=', branch3).split
  shown = cli(m1, 'show')
  judge(:r4, {k2_told: !told.nil?, tree_dir_gone: !File.exist?(tree2), tree_entry_gone: registry.dig('worktrees', k2).nil?,
              wip_on_branch: wip == 'wip (gsdv)' && files.include?('half.txt'), k2_stopped: !alive?(k2),
              inbox: cli(identity(n3), 'show').fetch('inbox').select { |item| item['change'] == 'c3' },
              k2_free: shown.dig('workers', k2, 'free')},
        ["reply: #{reply3.slice('workers', 'released').to_json}", "mail row: #{told.to_json[0, 200]}",
         "#{branch3}: #{wip} #{files}"])
  # r1 的后半：c5 等 K 的派工已作废，k2 让出名额后也没有 K 拿到 c5。
  sleep 2
  facts1[:dropped] = registry.dig('changes', 'c5', 'queued').nil? &&
                     journal.any? { |row| row['ev'] == 'dispatch_dropped' && row['change'] == 'c5' }
  facts1[:no_k_later] = registry.dig('changes', 'c5', 'workers').to_a.empty? && registry.dig('workers', k4).nil?
  judge(:r1, facts1, ["reply: #{reply5.slice('change_id', 'cancelled', 'workers').to_json}", "queued row: #{queued_row.to_json}"])

  # r5. 丁 N 取消 c4：k3 的树目录与分支都已不在。
  present('丁', n4)
  rows = journal.size
  ok4, out4 = nmk(identity(n4), 'cancel', 'c4', '丁撤了')
  until_true("#{k3} tree entry not dropped") { registry.dig('worktrees', k3).nil? }
  sleep 2
  failed = journal.drop(rows).count { |row| row['ev'] == 'worktree_failed' }
  judge(:r5, {ok: ok4, worktree_failed: failed, tree_entry_gone: registry.dig('worktrees', k3).nil?},
        ["reply: #{out4.is_a?(Hash) ? out4.slice('workers').to_json : out4}",
         "journal after: #{journal.drop(rows).map { |row| row['ev'] }.uniq}"])

  # r7. 拒绝。c2 由 k1 交付、gsdv 自动验收合入后再试取消。
  present('乙', n2)
  non_source = refused(identity(n2), 'cancel', 'c7', '乙替庚取消')
  as_k = refused(kid[k1], 'cancel', 'c2', 'K 取消')
  as_m = refused(m1, 'cancel', 'c2', 'M 取消')
  again = refused(identity(n1), 'cancel', 'c1', '再取消一次')
  deliver(kid[k1], 'c2', 'b.txt', 'ca01')
  until_true('c2 did not land', 60) { registry.dig('changes', 'c2', 'landed_at') }
  landed = refused(identity(n2), 'cancel', 'c2', '已合入还想取消')
  judge(:r7, {non_source: non_source.include?("Only c7's source N (#{n7})"), k: as_k.include?("Only c2's source N"),
              m: as_m.include?("Only c2's source N"), again: again.include?('c1 was already cancelled'),
              landed: landed.include?('c2 has already landed')},
        ["#{n2} on c7: #{non_source.strip.lines.first}", "K: #{as_k.strip.lines.first}", "M: #{as_m.strip.lines.first}",
         "again: #{again.strip.lines.first}", "landed: #{landed.strip.lines.first}"])

  # r8. 重启后用户没来的庚 N 在 gsdv 启动的一轮里取消 c7：立即生效。
  m_seen = digests('m1').size
  restart
  m1 = identity('m1')
  # 这次重启的恢复摘要（c7 还开着）先送到：r9 读的才一定是 r9 重启的那份。
  received('m1', '[NMK recovery for m1]', 60, from: m_seen)
  start_n('庚')
  identity(n7)
  File.delete(prefix(n7) + '.ran') rescue nil
  publish_trigger(prefix(n7) + '.run', %w[cancel c7 用户不要庚了].to_json)
  ran = until_true('庚 cancel did not run') { JSON.parse(File.read(prefix(n7) + '.ran')) if File.size?(prefix(n7) + '.ran') }
  reply7 = JSON.parse(ran['out']) rescue {}
  # The store writer catches up with the cancel.
  until_true('c7 cancel not saved') { registry.dig('changes', 'c7', 'cancelled') }
  judge(:r8, {immediate: ran['status'].zero? && reply7.dig('cancelled', 'reason') == '用户不要庚了',
              cancelled_by_n: registry.dig('changes', 'c7', 'cancelled', 'by') == n7,
              no_drafts: registry['drafts'].nil?},
        ["reply: #{ran['out'].to_s.strip[0, 300]}"])

  # r9. 再重启：取消的仍是取消，k2 k3 不接续（k4 从未有过）、不收派工；M 的恢复摘要不列它们。
  seen = {k2 => digests(k2).size, k3 => digests(k3).size, k4 => digests(k4).size}
  rows = journal.size
  m_seen = digests('m1').size
  restart
  recovery = received('m1', '[NMK recovery for m1]', 60, from: m_seen)
  sleep 3
  ledger = registry['changes']
  judge(:r9, {still_cancelled: ledger.select { |_, c| c['cancelled'] }.keys.sort_by { |c| c[1..].to_i },
              no_assignment: seen.all? { |k, n| digests(k).drop(n).none? { |d| d.include?('assignment c') } },
              not_resumed: journal.drop(rows).none? { |row| %w[start worktree_prepare].include?(row['ev']) && seen.key?(row['agent']) },
              recovery_lacks: %w[c1 c3 c4 c5 c7].none? { |c| recovery.match?(/^- #{c} /) }},
        ["recovery: #{recovery.lines.first(6).map(&:strip).join(' ⏎ ')}"])
  puts 'PASS all rows'
ensure
  unless @keep
    E2eCleanup.stop_tmux(@socket)
    E2eCleanup.remove_dir(@tmp)
  end
end
RUBY
