#!/bin/sh
# 三类事项共用一套等待：N 的待决问题（`depend ID... --decision dX`）与 gsdv 自己的阻塞项
# （`block CHANGE --hold land|ready[:K] --wait ID...`）在等待期间都不在 N 的信箱里，目标全部完成时回来
# （决策带着结果回到信箱；被挡的动作重做一次）。这些都是 N 的事，从不进用户的列表（用户只看问用户的问题）。
# 真实 TUI、私有 tmux server、隔离 HOME / GSDV_STORE_PATH 与桩 provider（nmk_provider.rb）。
#
# 夹具：仓库 demo-app（main）的 task parties 九个 step：甲方（c1）、乙方、丙方、门槛（c2）、目录（c3）、复验（c4）、
# 后续（c5）、收尾（c6）、旁支（c7）；协同 task zz-coord 的 References 让后续与收尾以目录为前置。一个意图一个 N：
# 每个 step 的正文写自己的意图（`意图：<step id>`），所以各有一个 N（n-i-alph01 …，回复列表标题「N · alph01」），
# 台账把这些意图都交给同一个 m1。每条 case 用
# `--cmd "test -f <K 提交的文件>"` 声明（验证 v2），通过的开发交付由 gsdv 自动验收。用户的检出 demo-app 里有未跟踪的
# gate.txt / recheck.txt，正是门槛、复验要合入的文件：它们的合入被挡（Land 阻塞项，等待为空）。
# 验证 v2 删掉了 Suite 阻塞项（`--hold suite` 被拒）：原来挂在「门槛无效的 Suite」上的等待与重做，
# 这里改挂在被未提交改动挡住的合入上（gsdv 仍有的 Land 阻塞项），覆盖的等待 / 放行 / 刷新 / 环检查不变。
#
# 每一行打印 OBSERVED 与证据，再和 EXPECT 表比较（PASS 行号）：
# s0  门槛、复验的交付自动验收后，合入被检出里未提交的改动挡住：Land 阻塞项（等待为空）进各自 N 的信箱
#     （gsdv 为它们预备启动），不进用户的列表；后续的合入被前置（目录）挡住。
# d0  M 在 c2 里 report 甲方的缺陷（d1）：d1 在甲方 N 的 `show` inbox 里。
# d1  M 在 c2 里也 report 丙方（d2，丙方的 N 来定）；甲方 N `depend d2 --decision d1`（立即生效）：d1 离开 inbox，
#     `show` 的 pending_decisions 写明「d1 等 d2 答复」。
# s1  M `block c2 --hold land --wait c3`、`block c4 --hold land --wait d2`：台账记下目标，标签「c2 合入 等 c3 合入：
#     <原因首行>」；带 REASON、gsdv 没挡的动作（ready）、已删的 suite、等自己都被拒且不存。
# o0  收尾（c6）交付、自动验收，合入被前置挡住（Land 阻塞项）；M 让它与后续（c5）被前置挡住的合入都等 c1。
# d2  旁支的 K `depend d1`；乙方收到 report d3，`depend c7 --decision d3`（d3 → c7 → d1 → d2，不是环，接受），
#     再 `depend c1 --decision d3`：整体替换为只等 c1。
# d3  拒绝且不存：不是被问的 N、等自己、互相等（丙方让 d2 等 d1：d2 → d1 → d2）。
# x1  一张等待图一个环检查：d1 等 c7 而 c7 的 K 等 d1（两跳）、d2 等 c7（d2 → c7 → d1 → d2，三跳、跨类别）都被拒
#     且写明环；旁支的 K 再 depend c2（c2 的合入等 c3，回不到 c7）照常接受。
# x2  gsdv 阻塞项同在图里：c2 的合入等 c7（c7 的 K 已等 c2）被拒，写明 c2 → c7 → c2。
# p1  重启：决策与阻塞项的等待原样持久化；等待中的事项不触发预备启动。
# d4  丙方答复 d2（立即生效）：d1 回到甲方的信箱，gsdv 为不在跑的甲方 N 预备启动，它的 digest 里 d1 带着
#     「[等待结束]」与 d2 的答复恰好一次；`show` 里 d1 不再 waiting；用户列表里没有它。
# s2  d2 定下也是 c4 等的：gsdv 自动重做一次 c4 的合入（auto_continue），仍被挡（检出里此时挡住它的是
#     recheck2.txt）：等待清空、原因是新的、回到复验 N 的信箱，复验 N 收到「d2 已完成，gsdv 重做了一次，仍被挡…」。
# u1  预备启动（用户没来）的甲方 N `depend c1 --decision d1` 立即挂上：d1 离开 inbox，台账没有草稿。
# s3  用户删掉检出里的 gate.txt；c3 自动验收、合入：gsdv 自动重做 c2 的合入，c2 合入，阻塞项消失。
# o1  单一所有者：c3 合入使后续、收尾的前置完成（journal released），但前置完成的重做跳过仍在等 c1 的 c5 与
#     c6 合入：没有它们的 auto_continue，等待原样，都没合入。
# d5  c1 自动验收并合入：d3 带着「c1 已合入目标分支」回到乙方的信箱（预备启动）。
# o2  c1 合入：c5 与 c6 的合入由各自的等待重做一次（why「c1 landed」），两者都合入。
# d6  拒绝已完成的目标：甲方再 `depend d2 --decision d1`（d2 已答复）被拒。
# NMK_WI_KEEP=1 失败时保留现场。示例：sh tests/e2e/third_party/nmk_wait_items.sh [gsdv 二进制]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require File.expand_path('tests/e2e/fixtures/lease_gate.rb')
require File.expand_path('tests/e2e/fixtures/nmk_why.rb')
require 'shellwords'
require 'timeout'
require 'digest'
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')

# 每一行的期望。键是该行观察到的事实。示例：EXPECT[:s1][:stored_c2] -> [{'change' => 'c3'}]。
EXPECT = {
  s0: {c2_held: true, c4_held: true, c5_prereq: true, in_user_list: [], held_ns_prepared: true},
  s1: {stored_c2: [{'change' => 'c3'}], stored_c4: [{'decision' => 'd2'}], in_user_list: [],
       label: true, with_reason: true, no_ready: true, no_suite: true, itself: true, nothing_stored: true},
  d0: {d1_in_inbox: true},
  d1: {attached: true, stored: [{'decision' => 'd2'}], in_inbox: false, in_user_list: false, waiting: 'd1 等 d2 答复'},
  d2: {accepted: true, first_stored: [{'change' => 'c7'}], stored: [{'change' => 'c1'}], in_user_list: false},
  d3: {not_addressed: true, itself: true, cycle: true, nothing_stored: true},
  p1: {persisted: true, listed: [], prepared: []},
  d4: {in_user_list: false, prepared: true, notice_once: true, notice_has_answer: true, waiting_after: nil, in_inbox: true},
  d5: {in_user_list: false, prepared: true, notice_has_landing: true},
  s2: {auto_continue: true, waits_after: nil, reason_changed: true, in_user_list: false, notice: true},
  d6: {rejected: true},
  s3: {auto_continue: true, released: true, landed: true},
  o0: {land_held: true, auto_accepted: true, c6_waits: [{'change' => 'c1'}], c5_waits: [{'change' => 'c1'}], listed: []},
  x1: {two_hop: true, three_hop: true, non_cycle_k: true, unchanged: true},
  x2: {rejected: true, unchanged: true},
  o1: {released: true, redone: [], c5_waits: [{'change' => 'c1'}], c6_waits: [{'change' => 'c1'}], landed: []},
  o2: {redone_by_wait: [['c5', 'c1 landed'], ['c6', 'c1 landed']], c5_landed: true, c6_landed: true},
  u1: {immediate: true, after_waits: [{'change' => 'c1'}], in_inbox: false, no_drafts: true},
}.freeze

# 打印屏幕并结束（NMK_WI_KEEP=1 时保留 tmux 与临时目录）。示例：fail('x')。
def fail(message)
  screen = (TmuxCapture.capture(@socket, 'nmk:0.0') rescue '')
  @keep = ENV['NMK_WI_KEEP'] == '1'
  warn "kept: socket #{@socket}, dir #{@tmp}" if @keep
  abort "FAIL: #{message}\nscreen:\n#{screen}"
end

# 打印一行的观察结果与证据，并与 EXPECT 表比较。示例：judge(:s0, {c2_held: true}, ['block: …'])。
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

# 轮询直到块返回真值；超时返回 nil（不失败）。示例：poll(5) { overview(m1)[/c2 合入/] }。
def poll(seconds)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.2 } }
rescue Timeout::Error
  nil
end

# 台账由 store writer 合并写盘：反复取一行的事实（只取台账与屏幕；`show` 一轮里调多了 gsdv 会拒绝，在等到之后
# 再调一次），直到取到的键与 EXPECT 一致（最多 seconds 秒），返回最后一次的事实交给 judge，不靠固定 sleep。
# 示例：settle(:d1) { {stored: registry.dig('decisions', d1, 'waits_for')} } -> {stored: […]}。
def settle(row, seconds = 15)
  want = EXPECT.fetch(row)
  facts = nil
  poll(seconds) { facts = yield; facts.all? { |key, value| !want.key?(key) || want[key] == value } }
  facts
end

# 只对私有 tmux server 发命令。示例：tmux('send-keys', '-t', 'nmk:0.0', 'F7')。
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# 一个字符串在终端里占的列数（宽字符 2 列）。示例：column('中a', 'a') -> 2。
def column(line, text)
  line[0, line.index(text)].each_char.sum do |char|
    code = char.ord
    code.between?(0x1100, 0x115F) || code.between?(0x2E80, 0xA4CF) || code.between?(0xAC00, 0xD7A3) ||
      code.between?(0xF900, 0xFAFF) || code.between?(0xFE30, 0xFE4F) || code.between?(0xFF00, 0xFF60) ? 2 : 1
  end
end

# 左键点屏幕上第 row 行、第 x 列（1 起）。示例：click_at(3, 10)。
def click_at(row, x)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
end

# 树上标签为 label 的一行：返回 [行号, 标签起始列, 行文本]。示例：tree_row('甲方') -> [5, 40, "… 甲方 >_"]。
def tree_row(label)
  pattern = /(?:\A|[\s│])#{Regexp.escape(label)}[^ │]* >_/
  until_true("#{label} not in the tree") do
    lines = screen.lines
    row = lines.index { |line| line.match?(pattern) }
    next unless row
    start = lines[row].index(pattern)
    start += 1 unless lines[row][start..].start_with?(label)
    [row, column(lines[row], lines[row][start..]), lines[row]]
  end
end

# 右键树上一行的标签并点菜单项。示例：row_menu('甲方', 'Start agent')。
def row_menu(label, item)
  row, x, = tree_row(label)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<2;#{x + 2};#{row + 1}M\e[<2;#{x + 2};#{row + 1}m")
  entry = ->(line) { line.include?(item) && !line.include?("→ #{item}") }
  menu = until_true("menu lacks #{item}") { text = screen; text if text.lines.any?(&entry) }
  at = menu.lines.index(&entry)
  click_at(at, column(menu.lines[at], item) + item.length / 2 + 1)
end

# 打开树上一行的终端（点它后面的 `>_`）。示例：open_terminal('甲方')。
def open_terminal(label)
  row, _, line = tree_row(label)
  click_at(row, column(line, line[line.index('>_', line.index(label))..]) + 1)
end

# 读私有台账。示例：registry['changes']['c2']。
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# fixture 文件前缀。示例：prefix('m1') + '.messages'。
def prefix(id)
  File.join(@log, Digest::SHA256.hexdigest(id))
end

# fixture 记录的 agent 环境（重启前删掉旧文件，这里等新进程写的）。示例：identity('m1') -> {GSDV_NMK_TOKEN: …}。
def identity(id, seconds = 30)
  until_true("provider #{id} did not start", seconds) { JSON.parse(File.read(prefix(id) + '.json')) if File.size?(prefix(id) + '.json') }
end

# fixture 记录的、ID 以 -<suffix> 结尾的 agent 环境。示例：agent_ending('alph01') -> {GSDV_AGENT_ID: n-…-alph01}。
def agent_ending(suffix)
  until_true("agent -#{suffix} did not start") do
    Dir.glob(File.join(@log, '*.json')).filter_map { |f| JSON.parse(File.read(f)) rescue nil }
       .find { |env| env['GSDV_AGENT_ID'].to_s.end_with?("-#{suffix}") }
  end
end

# 工作区 journal。示例：journal.select { |row| row['ev'] == 'auto_continue' }。
def journal
  path = File.join(@nmk_dir, 'events.jsonl')
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# agent 收到的 digest（跨重启累积）。示例：digests('m1').last。
def digests(id)
  path = prefix(id) + '.messages'
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# 第 skip 条之后的 digest 里第一条含 text 的。示例：received_after('k1', 3, 'assignment c1')。
def received_after(id, skip, text, seconds = 60)
  until_true("#{id} never received #{text.inspect} after #{skip}; got #{digests(id).last(3).inspect}", seconds) do
    digests(id).drop(skip).find { |digest| digest.include?(text) }
  end
end

# 等一条含 text 的 digest。示例：received('k1', 'assignment c1')。
def received(id, text, seconds = 30)
  until_true("#{id} never received #{text.inspect}; got #{digests(id).last(3).inspect}", seconds) do
    digests(id).find { |digest| digest.include?(text) }
  end
end

# 以 NMK agent 身份跑 `gsdv nmk`，返回 (成功?, 解析后的 stdout 或 stderr)。示例：nmk(m1, 'show')。
def nmk(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkWhy.args(args))
  status.success? ? [true, JSON.parse(out)] : [false, err]
end

# 以 NMK agent 身份跑 `gsdv nmk`，失败即结束。示例：cli(m1, 'show')。
def cli(scope, *args)
  ok, out = nmk(scope, *args)
  fail("nmk #{args.join(' ')} as #{scope['GSDV_AGENT_ID']}: #{out}") unless ok
  out
end

# 在目录里跑 git（不读用户全局配置）。示例：git(dir, 'rev-parse', 'HEAD')。
def git(dir, *args)
  env = {'HOME' => @home, 'GIT_CONFIG_NOSYSTEM' => '1'}
  out, err, status = Open3.capture3(env, 'git', '-C', dir, *args)
  fail("git #{args.join(' ')} in #{dir}: #{err}") unless status.success?
  out
end

# 一个变更上 gsdv 的 Land 阻塞项（被挡的合入）。
# 示例：land_block('c2') -> {"waits_for" => […], "reason" => "uncommitted edits in … touch gate.txt. …"}。
def land_block(change)
  registry.dig('changes', change, 'blocks').to_a.find { |block| block['action'] == 'land' }
end

# 「Awaiting reply」列表里某个节点的标题行（节点名，或 `仓库 / … / 节点`，或截断后的 `…节点`，后跟计数）。
# 示例：reply_tab?("甲方   1│…", '甲方') -> true。
def reply_tab?(line, node)
  line.split('│').any? do |cell|
    title = cell.strip.sub(/\s+\d+\z/, '').sub(/\s+(?:waited|已等) .*\z/, '')
    next false if title == cell.strip
    title == node || title.end_with?(" / #{node}") || (title.start_with?('…') && node.end_with?(title.delete_prefix('…')))
  end
end

# 回复列表里有没有这个 step 的 N 的标签页（标题「N · <意图>」）。示例：in_reply_list?('甲方') -> false。
def in_reply_list?(node)
  title = @tabs.fetch(node, node)
  screen.lines.any? { |line| reply_tab?(line, title) }
end

# 在 step 的 N（它的意图的 N）的终端里说一句话，fixture 在这一轮（用户开启）里跑
# `gsdv nmk submit development STEP TEXT`。示例：submit_in_turn('alph01', '甲方', '甲方的实现') -> "c1"。
def submit_in_turn(step, title, text)
  run = File.join(@log, "line-run-#{step}")
  File.write(run, ['submit', 'development', step, text].to_json)
  n = agent_ending(step).fetch('GSDV_AGENT_ID')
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

# K 在自己的 worktree 里写入文件、提交并交付：step 唯一的 case 用 `--cmd "test -f <第一个文件>"` 验证。
# 示例：commit_result(k1, 'c1', 'calp01', 'a.txt' => "x\n") -> {verify: running}。
def commit_result(k, change, case_id, files)
  tree = until_true("#{change}: no worktree") { registry.dig('worktrees', k.fetch('GSDV_AGENT_ID'), 'path') }
  files.each { |name, text| File.write(File.join(tree, name), text) }
  git(tree, 'add', '--', *files.keys)
  git(tree, 'commit', '-q', '-m', "#{change} work")
  reply = cli(k, 'result', change, "#{change} 完成", '--plan', '0', '--case', case_id, '--cmd', "test -f #{files.keys.first}")
  fail("#{change} --cmd did not start: #{reply}") unless reply['verify'] == 'running'
  reply
end

# 交付并等 --cmd 通过、送验。示例：deliver(k1, 'c1', 'calp01', 'a.txt' => "x\n")。
def deliver(k, change, case_id, files)
  commit_result(k, change, case_id, files)
  until_true("#{change} did not reach review", 90) { registry.dig('changes', change, 'reviews').to_a.any? }
end

# 用户打开一个 N 的终端再退回树（没在跑的 N 由此启动；准备中的 N 由此不再占准备名额）。
# 示例：user_opens('甲方')。
def user_opens(title)
  open_terminal(title)
  until_true("#{title} terminal did not open") { screen.include?('[F7 Back]') }
  tmux('send-keys', '-t', 'nmk:0.0', 'F7')
  until_true("#{title} terminal did not close") { !screen.include?('[F7 Back]') }
end

# 交付后 gsdv 自动验收，等变更合入。示例：landed('c1')。
def landed(change)
  until_true("#{change} did not land", 90) { registry.dig('changes', change, 'landed_at') }
end

# N 的 `show` inbox 里有没有这一项。示例：in_inbox?(alpha, 'd1') -> true。
def in_inbox?(n, id)
  cli(n, 'show').fetch('inbox').any? { |item| item['id'] == id }
end

# 一个仓库：root.md 声明目标分支、一个 project、若干 task 文件。
# 示例：make_repo(dir, 'r001', 'p001.app', 't001.task-x.md' => text)。
def make_repo(dir, root_id, project, tasks)
  folder = File.join(dir, 'gsdv-spec', 'ps', project)
  FileUtils.mkdir_p(folder)
  File.write(File.join(dir, 'gsdv-spec', "#{root_id}.root.md"), "# #{File.basename(dir)}\n\n目标分支：main\n意图：e2e\n")
  File.write(File.join(folder, 'root.md'), "# #{project.split('.', 2).last}\n\n项目说明。\n")
  tasks.each { |file, text| File.write(File.join(folder, file), text) }
  File.write(File.join(dir, 'README.md'), "#{File.basename(dir)}\n")
  git(dir, 'init', '-q', '-b', 'main')
  git(dir, 'add', '-A')
  git(dir, 'commit', '-q', '-m', 'fixture')
end

# 启动（或重启后再启动）gsdv TUI，等画布与 git 检查。示例：launch。
def launch
  tmux('new-session', '-d', '-x', '220', '-y', '56', '-c', @workspace, '-s', 'nmk', "exec #{@command}")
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

# `nmk overview --markdown` 的文本（M 的身份）。示例：overview(m1).include?('c2 合入')。
def overview(scope)
  out, _, status = Open3.capture3(scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN'),
                                  @binary, 'nmk', 'overview', '--markdown')
  status.success? ? out : ''
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
# 短路径：agent 的 Unix socket 路径有长度上限（SUN_LEN）。
@tmp = Dir.mktmpdir('gwi', '/tmp')
@socket = "gsdv-nmk-wait-items-#{Process.pid}"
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
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = WI Fixture\n\temail = wi@example.test\n")

  # 每个 step 一条 case，ID 由 case_of 给出。
  case_of = ->(id) { "c#{id[-3..]}" }
  # 每个 step 一个意图（ID 同 step），所以各有自己的 N：n-i-<step id>。
  step = ->(id, title) { "## [ ]#{id} #{title}\n意图：#{id}\n\n#{title}的说明。\n\n### 需要验证如下\n#### #{title} case {##{case_of.(id)}}\n\n" }
  steps = {'alph01' => '甲方', 'beta01' => '乙方', 'gamm01' => '丙方', 'gate01' => '门槛', 'catl01' => '目录', 'rchk01' => '复验',
           'aftr01' => '后续', 'fnsh01' => '收尾', 'side01' => '旁支'}
  @tabs = steps.to_h { |id, title| [title, "N · #{id}"] }
  # 协同 task：后续与收尾以目录为前置（前置只挡合入；前置完成时 gsdv 重做前置挡住的合入与门槛）。
  coord = "# coord\n\n后续与收尾都要等目录先完成。\n\n## References\n" \
          "[1] demo-app#catl01 — 目录\n[2] demo-app#aftr01 — 后续（前置：[1]）\n[3] demo-app#fnsh01 — 收尾（前置：[1]）\n"
  app = File.join(@workspace, 'demo-app')
  make_repo(app, 'r001', 'p001.app',
            {'t001.task-parties.md' => "# parties\n\n各方与工具。\n\n" + steps.map { |id, t| step.(id, t) }.join,
             't002.task-zz-coord.md' => coord})
  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: true, managers: {m1: 'M1'},
                                          intents: {'e2e' => 'm1'}.merge(steps.keys.to_h { |id| [id, 'm1'] })}}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1',
         'GSDV_NMK_PARK_AFTER_SECS=600', 'GSDV_NMK_MAX_WORKTREES=7', 'GSDV_NMK_EVICT_IDLE_SECS=1']
  @command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  launch

  # 提交开发的 N 各在用户开启的一轮里提交（顺序决定 ID）；乙方、丙方的 N 只启动。
  sources = {}
  submitters = %w[alph01 gate01 catl01 rchk01 aftr01 fnsh01 side01]
  submitters.each do |id|
    row_menu(steps[id], 'Start agent')
    sources[id] = agent_ending(id).fetch('GSDV_AGENT_ID')
    submit_in_turn(id, steps[id], "#{steps[id]}的实现")
  end
  %w[beta01 gamm01].each { |id| row_menu(steps[id], 'Start agent'); sources[id] = agent_ending(id).fetch('GSDV_AGENT_ID') }
  changes = (1..7).map { |i| "c#{i}" }
  until_true("changes #{registry['changes'].to_h.keys}") { registry['changes'].to_h.keys.sort == changes.sort }
  puts 'PASS setup: demo-app; c1 甲方, c2 门槛, c3 目录, c4 复验, c5 后续, c6 收尾 (both after 目录), c7 旁支'

  # 重启一次：之后没人打开的 N 都不在运行。
  restart
  m1 = identity('m1')
  workers = changes.to_h { |c| [c, cli(m1, 'dispatch', c, "实现 #{c}", '--plan', '0').fetch('worker_id')] }
  workers.each { |change, worker| received(worker, "assignment #{change} plan 0") }
  k = workers.transform_values { |id| identity(id) }

  # s0. 用户的检出里有未跟踪的 gate.txt、recheck.txt；门槛、复验、后续交付（--cmd 通过、自动验收）：门槛与复验的
  # 合入被这两个文件挡住（Land 阻塞项，等待为空，进 N 的信箱）；后续的合入被前置（目录）挡住。
  File.write(File.join(app, 'gate.txt'), "user's local gate notes\n")
  File.write(File.join(app, 'recheck.txt'), "user's local recheck notes\n")
  rows0 = journal.size
  commit_result(k['c2'], 'c2', case_of.('gate01'), 'gate.txt' => "gate work\n")
  commit_result(k['c4'], 'c4', case_of.('rchk01'), 'recheck.txt' => "recheck work\n", 'recheck2.txt' => "recheck part 2\n")
  commit_result(k['c5'], 'c5', case_of.('aftr01'), 'after.txt' => "after work\n")
  held = %w[c2 c4 c5].to_h { |c| [c, until_true("#{c} landing not held", 90) { land_block(c) }] }
  held_ns = [sources['gate01'], sources['rchk01']]
  prepared0 = until_true('门槛 / 复验 N were not prepared for their holds', 30) do
    started = journal.drop(rows0).select { |row| row['ev'] == 'prepare' && row['state'] == 'started' }.map { |row| row['agent'] }
    started if held_ns.all? { |id| started.include?(id) }
  end
  judge(:s0, {c2_held: held['c2']['waits_for'].nil? && held['c2']['reason'].include?('touch gate.txt'),
              c4_held: held['c4']['waits_for'].nil? && held['c4']['reason'].include?('touch recheck.txt'),
              c5_prereq: held['c5']['reason'].start_with?('前置未完成'),
              in_user_list: %w[门槛 复验 后续].select { |t| in_reply_list?(t) }, held_ns_prepared: !prepared0.nil?},
        ["c2 hold: #{held['c2'].to_json[0, 300]}", "c4 hold: #{held['c4'].to_json[0, 300]}", "c5 hold: #{held['c5'].to_json[0, 300]}"])

  # d0. 甲方 N 由用户打开；M 在 c2 里 report 甲方的缺陷：d1，在甲方 N 的信箱里。
  row_menu('甲方', 'Start agent')
  alpha = identity(sources['alph01'])
  d1 = cli(m1, 'report', 'c2', 'alph01', '甲方的接口少一个字段，门槛工具读不到').fetch('decision_id')
  received(sources['alph01'], "report #{d1}")
  before = cli(alpha, 'show').fetch('inbox')
  judge(:d0, {d1_in_inbox: before.any? { |item| item['id'] == d1 }}, ["inbox: #{before.to_json[0, 300]}"])

  # d1. 字段要在丙方的契约里加：M 在 c2 里 report 丙方（d2，丙方的 N 来定），甲方让 d1 等 d2。
  d2 = cli(m1, 'report', 'c2', 'gamm01', '契约里给接口加一个字段（来自 d1）').fetch('decision_id')
  attach = nmk(alpha, 'depend', d2, '--decision', d1)
  shown = nil
  facts = settle(:d1) do
    {attached: attach[0], stored: registry.dig('decisions', d1, 'waits_for'), in_user_list: in_reply_list?('甲方')}
  end
  shown = cli(alpha, 'show')
  facts.merge!(in_inbox: shown['inbox'].any? { |item| item['id'] == d1 }, waiting: shown.dig('pending_decisions', d1, 'waiting'))
  judge(:d1, facts,
        ["depend #{d2} --decision #{d1}: #{attach[1].to_json[0, 400]}", "show inbox: #{shown['inbox'].to_json[0, 200]}",
         "pending_decisions.#{d1}: #{shown.dig('pending_decisions', d1).to_json[0, 300]}"])

  # s1. M 给两条被挡的合入挂上目标（c2 等 c3，c4 等 d2）；先试四种被拒的写法。
  with_reason = nmk(m1, 'block', 'c2', '等目录先合入', '--hold', 'land', '--wait', 'c3')
  no_ready = nmk(m1, 'block', 'c2', '--hold', 'ready', '--wait', 'c3')
  no_suite = nmk(m1, 'block', 'c2', '--hold', 'suite', '--wait', 'c3')
  itself = nmk(m1, 'block', 'c2', '--hold', 'land', '--wait', 'c2')
  untouched = land_block('c2')['waits_for'].nil?
  gate_reply = nmk(m1, 'block', 'c2', '--hold', 'land', '--wait', 'c3')
  recheck_reply = nmk(m1, 'block', 'c4', '--hold', 'land', '--wait', d2)
  label = gate_reply[0] ? gate_reply[1]['label'].to_s : ''
  reason_line = held['c2']['reason'].lines.first.strip
  row = poll(15) { overview(m1).lines.find { |line| line.include?("等 c3 合入：#{reason_line[0, 20]}") } }
  stored = settle(:s1) { {stored_c2: land_block('c2')['waits_for'], stored_c4: land_block('c4')['waits_for']} }
  judge(:s1, {**stored,
              in_user_list: %w[门槛 复验].select { |t| in_reply_list?(t) },
              label: label == "c2 合入 等 c3 合入：#{reason_line}" && !row.nil?,
              with_reason: !with_reason[0] && with_reason[1].include?('takes no REASON'),
              no_ready: !no_ready[0] && no_ready[1].include?('gsdv holds no such action on c2'),
              no_suite: !no_suite[0] && no_suite[1].include?('gsdv holds only land or ready[:K]'),
              itself: !itself[0] && itself[1].include?('cannot wait for itself'), nothing_stored: untouched},
        ["block c2 --hold land --wait c3: #{gate_reply.to_json[0, 400]}", "block c4 --hold land --wait #{d2}: #{recheck_reply.to_json[0, 200]}",
         "label: #{label}", "overview row: #{row.to_s.strip[0, 200]}", "with REASON: #{with_reason[1].to_s.strip.lines.first}",
         "--hold ready: #{no_ready[1].to_s.strip.lines.first.to_s[0, 160]}", "--hold suite: #{no_suite[1].to_s.strip.lines.first.to_s[0, 160]}",
         "--wait c2: #{itself[1].to_s.strip.lines.first.to_s[0, 160]}"])

  # o0. 收尾（c6）交付、--cmd 通过，gsdv 自动验收：合入被前置（目录未完成）挡住；后续（c5）的合入同样被前置挡着。
  # M 让这两条 gsdv 阻塞项都等 c1。
  rows6 = journal.size
  deliver(k['c6'], 'c6', case_of.('fnsh01'), 'finish.txt' => "finish work\n")
  auto_accepted6 = until_true('c6 was not auto-accepted', 30) { journal.drop(rows6).find { |row| row['ev'] == 'auto_accept' && row['change'] == 'c6' } }
  land6 = until_true('c6 landing not held by its prerequisite', 60) do
    registry.dig('changes', 'c6', 'blocks').to_a.find { |b| b['action'] == 'land' && b['reason'].start_with?('前置未完成') }
  end
  land_reply = nmk(m1, 'block', 'c6', '--hold', 'land', '--wait', 'c1')
  after_reply = nmk(m1, 'block', 'c5', '--hold', 'land', '--wait', 'c1')
  facts = settle(:o0) do
    {land_held: !land6.nil?, auto_accepted: !auto_accepted6.nil?, c6_waits: land_block('c6')['waits_for'], c5_waits: land_block('c5')['waits_for'],
     listed: %w[后续 收尾].select { |t| in_reply_list?(t) }}
  end
  judge(:o0, facts,
        ["c6 land hold: #{land6.to_json[0, 200]}", "block c6 --hold land: #{land_reply.to_json[0, 200]}",
         "block c5 --hold land: #{after_reply.to_json[0, 200]}"])

  # d2. 旁支的 K 先 depend d1（c7 的工作等 d1）。乙方由用户打开；M 在 c1 里 report 乙方：d3。
  # 乙方先让 d3 等 c7（d3 → c7 → d1 → d2，不回到 d3：不是环，接受），再整体替换为只等 c1。
  side_hold = cli(k['c7'], 'depend', d1)
  row_menu('乙方', 'Start agent')
  beta = identity(sources['beta01'])
  d3 = cli(m1, 'report', 'c1', 'beta01', '乙方的配置项与甲方不一致').fetch('decision_id')
  received(sources['beta01'], "report #{d3}")
  first = nmk(beta, 'depend', 'c7', '--decision', d3)
  first_stored = first[0] ? first[1]['waits_for'] : nil
  replaced = nmk(beta, 'depend', 'c1', '--decision', d3)
  facts = settle(:d2) do
    {accepted: first[0], first_stored: first_stored, stored: registry.dig('decisions', d3, 'waits_for'),
     in_user_list: in_reply_list?('乙方')}
  end
  judge(:d2, facts,
        ["k7 depend #{d1} --change c7: #{side_hold.to_json[0, 200]}", "depend c7 --decision #{d3}: #{first.to_json[0, 300]}",
         "then depend c1 --decision #{d3}: #{replaced.to_json[0, 300]}"])

  # d3. 拒绝：甲方动乙方的 d3、乙方让 d3 等自己、丙方（用户打开）让 d2 等 d1（d1 已在等 d2）。
  user_opens('丙方')
  gamma = identity(sources['gamm01'])
  not_addressed = nmk(alpha, 'depend', 'c1', '--decision', d3)
  self_wait = nmk(beta, 'depend', d3, '--decision', d3)
  cycle = nmk(gamma, 'depend', d1, '--decision', d2)
  judge(:d3, {not_addressed: !not_addressed[0] && not_addressed[1].include?("addressed to #{sources['beta01']}"),
              itself: !self_wait[0] && self_wait[1].include?('cannot wait for itself'),
              cycle: !cycle[0] && cycle[1].include?("#{d2} → #{d1} → #{d2} would wait in a circle"),
              nothing_stored: registry.dig('decisions', d3, 'waits_for') == [{'change' => 'c1'}] && registry.dig('decisions', d2, 'waits_for').nil?},
        ["甲方 on #{d3}: #{not_addressed[1].to_s.strip.lines.first.to_s[0, 160]}", "乙方 #{d3} on itself: #{self_wait[1].to_s.strip.lines.first.to_s[0, 160]}",
         "丙方 #{d2} on #{d1}: #{cycle[1].to_s.strip.lines.first.to_s[0, 160]}"])

  # x1. 跨类别的环：d1 等 c7，而 c7 上 K 的工作等 d1 -> 拒（两跳）；d2 等 c7 -> c7 的 K 等 d1 -> d1 等 d2 -> 拒（三跳）；
  # 旁支的 K 再 depend c2：c2 的合入等 c3，回不到 c7，不是环，照常接受。
  two_hop = nmk(alpha, 'depend', 'c7', '--decision', d1)
  three_hop = nmk(gamma, 'depend', 'c7', '--decision', d2)
  hold_cycle = nmk(k['c7'], 'depend', 'c2')
  sleep 1
  judge(:x1, {two_hop: !two_hop[0] && two_hop[1].include?("#{d1} → c7 → #{d1} would wait in a circle"),
              three_hop: !three_hop[0] && three_hop[1].include?("#{d2} → c7 → #{d1} → #{d2} would wait in a circle"),
              non_cycle_k: hold_cycle[0],
              unchanged: registry.dig('decisions', d1, 'waits_for') == [{'decision' => d2}] && registry.dig('decisions', d2, 'waits_for').nil?},
        ["甲方 depend c7 --decision #{d1}: #{two_hop[1].to_s.strip.lines.first.to_s[0, 200]}",
         "丙方 depend c7 --decision #{d2}: #{three_hop[1].to_s.strip.lines.first.to_s[0, 200]}",
         "k7 depend c2 (c2's landing waits c3; no path back to c7): #{hold_cycle.to_json[0, 200]}"])

  # x2. gsdv 阻塞项也在同一张图里：c2 的合入等 c7，而 c7 的 K 已 depend c2 -> 拒（c2 → c7 → c2）。
  hold_back = nmk(m1, 'block', 'c2', '--hold', 'land', '--wait', 'c7')
  judge(:x2, {rejected: !hold_back[0] && hold_back[1].include?('c2 → c7 → c2 would wait in a circle'),
              unchanged: land_block('c2')['waits_for'] == [{'change' => 'c3'}]},
        ["block c2 --hold land --wait c7: #{hold_back[1].to_s.strip.lines.first.to_s[0, 200]}"])

  # p1. 重启：等待原样持久化；等待中的事项不触发预备启动（也从不进用户的列表）。
  saved = {d1 => registry.dig('decisions', d1, 'waits_for'), d3 => registry.dig('decisions', d3, 'waits_for'),
           'c2' => land_block('c2')['waits_for'], 'c4' => land_block('c4')['waits_for'],
           'c5' => land_block('c5')['waits_for'], 'c6' => land_block('c6')['waits_for']}
  rows = journal.size
  restart
  m1 = identity('m1')
  sleep 5
  after = {d1 => registry.dig('decisions', d1, 'waits_for'), d3 => registry.dig('decisions', d3, 'waits_for'),
           'c2' => land_block('c2')['waits_for'], 'c4' => land_block('c4')['waits_for'],
           'c5' => land_block('c5')['waits_for'], 'c6' => land_block('c6')['waits_for']}
  quiet = %w[alph01 beta01 gate01 rchk01 aftr01].map { |id| sources[id] }
  prepared = journal.drop(rows).select { |row| row['ev'] == 'prepare' && quiet.include?(row['agent']) }.map { |row| row['agent'] }
  judge(:p1, {persisted: after == saved && saved.values.none?(&:nil?), listed: %w[甲方 乙方 门槛 复验 后续].select { |t| in_reply_list?(t) },
              prepared: prepared},
        ["before restart: #{saved.to_json}", "after restart:  #{after.to_json}"])

  # d4 / s2. 丙方（用户打开）答复 d2，立即生效：d1 回到甲方的信箱（不在跑，gsdv 为它预备启动），带着 d2 的
  # 答复；c4 的合入等的 d2 也定下了：gsdv 自动重做一次，仍被挡（用户此时把 recheck.txt 换成了同样挡路的
  # recheck2.txt），回到复验 N 的信箱，原因是新的。
  answer = '契约已加字段 source_id'
  reason_before = land_block('c4')['reason']
  File.delete(File.join(app, 'recheck.txt'))
  File.write(File.join(app, 'recheck2.txt'), "user's local recheck notes, part 2\n")
  recheck_seen = digests(sources['rchk01']).size
  user_opens('丙方')
  gamma = identity(sources['gamm01'])
  rows = journal.size
  answered = cli(gamma, 'answer', d2, answer)
  fail("answer #{d2}: #{answered}") unless answered['answered']
  until_true("#{d2} not answered") { registry.dig('decisions', d2, 'answer') }
  prepared4 = until_true('甲方 N was not prepared for d1', 60) do
    journal.drop(rows).find { |row| row['ev'] == 'prepare' && row['agent'] == sources['alph01'] && row['state'] == 'started' }
  end
  notice = received(sources['alph01'], "[等待结束] #{d1}", 60)
  sleep 3
  seen = digests(sources['alph01']).sum { |digest| digest.scan("[等待结束] #{d1}").size }
  alpha = identity(sources['alph01'])
  shown4 = cli(alpha, 'show')
  judge(:d4, {in_user_list: in_reply_list?('甲方'), prepared: !prepared4.nil?, notice_once: seen == 1,
              notice_has_answer: notice.include?("#{d2} 已答复（#{sources['gamm01']}）：#{answer}"),
              waiting_after: shown4.dig('pending_decisions', d1, 'waiting'),
              in_inbox: shown4['inbox'].any? { |item| item['id'] == d1 }},
        ["prepare row: #{prepared4.to_json}", "digest: #{notice.gsub("\n", ' ⏎ ')[0, 500]}", "times seen: #{seen}"])

  auto4 = until_true('c4 landing was not redone', 60) { journal.drop(rows).find { |row| row['ev'] == 'auto_continue' && row['change'] == 'c4' } }
  again = until_true('c4 landing not held again', 90) { b = land_block('c4'); b if b && b['waits_for'].nil? && b['reason'] != reason_before }
  notice4 = received_after(sources['rchk01'], recheck_seen, "#{d2} 已完成，gsdv 重做了一次")
  judge(:s2, {auto_continue: !auto4.nil?, waits_after: again['waits_for'], reason_changed: again['reason'] != reason_before,
              in_user_list: in_reply_list?('复验'), notice: notice4.include?("#{d2} 已完成，gsdv 重做了一次，仍被挡")},
        ["auto_continue: #{auto4.to_json}", "hold now: #{again.to_json[0, 300]}", "复验 N: #{notice4.lines.first.to_s.strip[0, 200]}"])

  # u1. 甲方 N 还是 gsdv 预备启动的（用户没来）：它让 d1 等 c1，立即挂上，d1 离开 inbox，没有草稿。
  immediate = nmk(alpha, 'depend', 'c1', '--decision', d1)
  facts = settle(:u1) do
    {immediate: immediate[0] && immediate[1]['waits_for'] == [{'change' => 'c1'}],
     after_waits: registry.dig('decisions', d1, 'waits_for'), no_drafts: registry['drafts'].nil?}
  end
  facts[:in_inbox] = in_inbox?(alpha, d1)
  judge(:u1, facts,
        ["depend c1 --decision #{d1} (prepared N): #{immediate.to_json[0, 300]}"])

  # s3 / o1. 用户删掉检出里的 gate.txt；c3 交付并合入（目录勾选，后续与收尾的前置完成）：gsdv 自动重做 c2 的合入，
  # c2 合入；前置完成的重做（[前置完成]、前置挡住的合入）跳过仍在等 c1 的 c5、c6 合入。
  File.delete(File.join(app, 'gate.txt'))
  rows = journal.size
  deliver(identity(workers['c3']), 'c3', case_of.('catl01'), 'catalog.txt' => "catalog work\n")
  landed('c3')
  auto2 = until_true('c2 landing was not redone', 60) { journal.drop(rows).find { |row| row['ev'] == 'auto_continue' && row['change'] == 'c2' } }
  c2_landed = until_true('c2 did not land after its redo', 90) { registry.dig('changes', 'c2', 'landed_at') }
  judge(:s3, {auto_continue: !auto2.nil?, released: land_block('c2').nil?, landed: !c2_landed.nil?},
        ["auto_continue: #{auto2.to_json}", "c2 landed_at: #{c2_landed}"])
  released = until_true('prerequisites of 后续 / 收尾 were not released', 60) do
    journal.drop(rows).find { |row| row['ev'] == 'released' && row['waited'].to_json.include?('catl01') }
  end
  sleep 5
  others = journal.drop(rows).select { |row| row['ev'] == 'auto_continue' && %w[c5 c6].include?(row['change']) }
  judge(:o1, {released: !released.nil?, redone: others, c5_waits: land_block('c5')['waits_for'],
              c6_waits: land_block('c6')['waits_for'], landed: %w[c5 c6].select { |c| registry.dig('changes', c, 'landed_at') }},
        ["released row: #{released.to_json[0, 300]}", "c5 land hold: #{land_block('c5').to_json[0, 200]}",
         "c6 land hold: #{land_block('c6').to_json[0, 200]}"])

  # d5 / o2. c1 交付并合入：d3 带着「c1 已合入目标分支」回到乙方（预备启动）；
  # c5 与 c6 的合入由它们的等待各重做一次：两者都合入。
  rows = journal.size
  deliver(identity(workers['c1']), 'c1', case_of.('alph01'), 'alpha.txt' => "alpha work\n")
  landed('c1')
  prepared5 = until_true('乙方 N was not prepared for d3', 60) do
    journal.drop(rows).find { |row| row['ev'] == 'prepare' && row['agent'] == sources['beta01'] && row['state'] == 'started' }
  end
  notice5 = received(sources['beta01'], "[等待结束] #{d3}", 60)
  judge(:d5, {in_user_list: in_reply_list?('乙方'), prepared: !prepared5.nil?,
              notice_has_landing: notice5.include?('c1 已合入目标分支')},
        ["digest: #{notice5.gsub("\n", ' ⏎ ')[0, 400]}"])
  c6_landed = until_true('c6 did not land after c1', 90) { registry.dig('changes', 'c6', 'landed_at') }
  c5_landed = until_true('c5 did not land after c1', 90) { registry.dig('changes', 'c5', 'landed_at') }
  by_wait = journal.drop(rows).select { |row| row['ev'] == 'auto_continue' && %w[c5 c6].include?(row['change']) }
  judge(:o2, {redone_by_wait: by_wait.map { |row| [row['change'], row['why']] }.sort, c5_landed: !c5_landed.nil?, c6_landed: !c6_landed.nil?},
        ["auto_continue: #{by_wait.to_json[0, 400]}"])

  # d6. d2 已答复：甲方（用户打开过）再让 d1 等它被拒。
  done_target = nmk(identity(sources['alph01']), 'depend', d2, '--decision', d1)
  judge(:d6, {rejected: !done_target[0] && done_target[1].include?("#{d2} is already answered")},
        ["depend #{d2} --decision #{d1}: #{done_target[1].to_s.strip.lines.first.to_s[0, 200]}"])
  puts 'PASS all rows'
ensure
  unless @keep
    E2eCleanup.stop_tmux(@socket)
    E2eCleanup.remove_dir(@tmp)
  end
end
RUBY
