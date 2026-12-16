#!/bin/sh
# 三类事项共用一套等待：N 的待决问题（`depend ID... --decision dX`）与 gsdv 自己的阻塞项
# （`block CHANGE --hold suite|land|ready[:K] --wait ID...`）在等待期间都不是等用户的事项，目标全部
# 完成时回来（决策带着结果回到列表；被挡的动作重做一次）。真实 TUI、私有 tmux server、隔离 HOME /
# GSDV_STORE_PATH 与桩 provider（nmk_provider.rb）。
#
# 夹具：仓库 demo-app（main，起初没有 Makefile，即没有 nmk-catalog）的 task parties 九个 step：甲方（c1）、乙方、
# 丙方、门槛（c2）、目录（c3，交付里补上 Makefile 与 nmk-catalog）、复验（c4）、后续（c5）、收尾（c6）、旁支（c7）；
# 协同 task zz-coord 的 References 让后续与收尾以目录为前置。
#
# 每一行打印 OBSERVED 与证据，再和 EXPECT 表比较（PASS 行号）：
# s0  门槛、复验、后续的交付：仓库没有 nmk-catalog，门槛无效，Suite 阻塞项在 N 的回复列表里（等用户）。
# d0  M 在 c2 里 report 甲方的缺陷（d1）：d1 在甲方 N 的 awaiting_user 里。
# d1  甲方 N 把它转成给丙方 N 的 request（d2），`depend d2 --decision d1`：d1 离开回复列表与
#     awaiting_user，`show` 的 pending_decisions 写明「d1 等 d2 答复」。
# s1  M `block c2 --hold suite --wait c3`、`block c4 --hold suite --wait d2`：台账记下目标，离开回复列表，
#     标签「c2 Suite 等 c3 合入：<原因首行>」；带 REASON、没有的动作、等自己都被拒且不存。
# o0  收尾（c6）自带 catalog 交付、被接受，合入被前置挡住（Land 阻塞项）；M 让它与后续（c5）的 Suite 都等 c1。
# d2  旁支的 K `depend d1`；乙方收到 report d3，`depend c7 --decision d3`（d3 → c7 → d1 → d2，不是环，接受），
#     再 `depend c1 --decision d3`：整体替换为只等 c1。
# d3  拒绝且不存：不是被问的 N、等自己、互相等（丙方让 d2 等 d1：d2 → d1 → d2）。
# x1  一张等待图一个环检查：d1 等 c7 而 c7 的 K 等 d1（两跳）、d2 等 c7（d2 → c7 → d1 → d2，三跳、跨类别）都被拒
#     且写明环；旁支的 K 再 depend c2（c2 的门槛等 c3，回不到 c7）照常接受。
# x2  gsdv 阻塞项同在图里：c2 的门槛等 c7（c7 的 K 已等 c2）被拒，写明 c2 → c7 → c2。
# p1  重启：决策与阻塞项的等待原样持久化；等待中的事项不进回复列表、不触发预备启动。
# d4  丙方答复 d2、done 发出：d1 回到甲方的回复列表，gsdv 为不在跑的甲方 N 预备启动，它的 digest 里
#     d1 带着「[等待结束]」与 d2 的答复恰好一次；`show` 里 d1 不再 waiting。
# s2  d2 定下也是 c4 等的：gsdv 自动重做一次 c4 的 Suite（auto_continue），仍无效（还没有 catalog）：
#     等待清空、原因是新的、回到复验的回复列表，复验 N 收到「d2 已完成，gsdv 重做了一次，仍被挡…」。
# u1  预备启动（用户没来）的甲方 N `depend c1 --decision d1` 只起草「挂等待 d1：等 c1 合入」，d1 仍在列表；
#     用户一次 done 后挂上，d1 离开列表（c1 合入时再回来）。
# s3  c3（补上 nmk-catalog）合入：gsdv 自动重跑 c2 的门槛，通过，交付送验（reviews 有一轮），阻塞项消失。
# o1  单一所有者：c3 合入使后续、收尾的前置完成（journal released），但前置完成的重做跳过仍在等 c1 的 c5 门槛与
#     c6 合入：没有它们的 auto_continue，等待原样，c6 没合入。
# d5  c1 合入：d3 带着「c1 已合入目标分支」回到乙方（预备启动）。
# o2  c1 合入：c5 的门槛与 c6 的合入由各自的等待重做一次（why「c1 landed」），c5 通过并送验，c6 合入。
# d6  拒绝已完成的目标：甲方再 `depend d2 --decision d1`（d2 已答复）被拒。
# NMK_WI_KEEP=1 失败时保留现场。示例：sh tests/e2e/third_party/nmk_wait_items.sh [gsdv 二进制]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require File.expand_path('tests/e2e/fixtures/nmk_for_user.rb')
require 'shellwords'
require 'timeout'
require 'digest'
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')

# 每一行的期望。键是该行观察到的事实。示例：EXPECT[:s1][:stored_c2] -> [{'change' => 'c3'}]。
EXPECT = {
  s0: {c2_held: true, c4_held: true, gate_listed: true, recheck_listed: true},
  s1: {stored_c2: [{'change' => 'c3'}], stored_c4: [{'decision' => 'd2'}], gate_listed: false, recheck_listed: false,
       label: true, with_reason: true, no_land: true, itself: true, nothing_stored: true},
  d0: {d1_awaiting: true},
  d1: {attached: true, stored: [{'decision' => 'd2'}], in_awaiting: false, in_reply_list: false, waiting: 'd1 等 d2 答复'},
  d2: {accepted: true, first_stored: [{'change' => 'c7'}], stored: [{'change' => 'c1'}], in_reply_list: false},
  d3: {not_addressed: true, itself: true, cycle: true, nothing_stored: true},
  p1: {persisted: true, listed: [], prepared: []},
  d4: {in_reply_list: true, prepared: true, notice_once: true, notice_has_answer: true, waiting_after: nil, in_awaiting: true},
  d5: {in_reply_list: true, prepared: true, notice_has_landing: true},
  s2: {auto_continue: true, waits_after: nil, reason_changed: true, listed: true, notice: true},
  d6: {rejected: true},
  s3: {auto_continue: true, released: true, delivered: true},
  o0: {land_held: true, c6_waits: [{'change' => 'c1'}], c5_waits: [{'change' => 'c1'}], listed: []},
  x1: {two_hop: true, three_hop: true, non_cycle_k: true, unchanged: true},
  x2: {rejected: true, unchanged: true},
  o1: {released: true, redone: [], c5_waits: [{'change' => 'c1'}], c6_waits: [{'change' => 'c1'}], c6_landed: nil},
  o2: {redone_by_wait: [['c5', 'c1 landed'], ['c6', 'c1 landed']], c5_delivered: true, c6_landed: true},
  u1: {drafted: true, label: true, before_done: {waits: [{'decision' => 'd2'}], listed: true, awaiting: true},
       after_waits: [{'change' => 'c1'}], after_listed: false, drafts_left: 0},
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

# 轮询直到块返回真值；超时返回 nil（不失败）。示例：poll(5) { overview(m1)[/c2 Suite/] }。
def poll(seconds)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.2 } }
rescue Timeout::Error
  nil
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
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkForUser.args(args))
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

# 一个变更上 gsdv 的 Suite 阻塞项。示例：suite_block('c2') -> {"waits_for" => […], "reason" => "gate Suite …"}。
def suite_block(change)
  registry.dig('changes', change, 'blocks').to_a.find { |block| block['action'] == 'suite' }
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

# 回复列表里有没有这个节点的标签页。示例：in_reply_list?('甲方') -> false。
def in_reply_list?(node)
  screen.lines.any? { |line| reply_tab?(line, node) }
end

# 在 step N 的终端里说一句话，fixture 在这一轮（用户开启）里跑 `gsdv nmk submit development TEXT`。
# 示例：submit_in_turn('alph01', '甲方', '甲方的实现') -> "c1"。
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
  fail("#{title} submit: #{ran}") unless ran['status'].zero?
  tmux('send-keys', '-t', 'nmk:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
  JSON.parse(ran['out']).fetch('change_id')
end

# K 在自己的 worktree 里写入文件、提交并交付。示例：commit_result(k1, 'c1', 'a.txt' => "x\n") -> {gate: queued}。
def commit_result(k, change, files)
  tree = until_true("#{change}: no worktree") { registry.dig('worktrees', k.fetch('GSDV_AGENT_ID'), 'path') }
  files.each { |name, text| File.write(File.join(tree, name), text) }
  git(tree, 'add', '--', *files.keys)
  git(tree, 'commit', '-q', '-m', "#{change} work")
  reply = cli(k, 'result', change, "#{change} 完成", '--plan', '0')
  fail("#{change} gate did not queue: #{reply}") unless reply['gate'] == 'queued'
  reply
end

# 交付并等门槛通过、送验。示例：deliver(k1, 'c1', 'a.txt' => "x\n")。
def deliver(k, change, files)
  commit_result(k, change, files)
  until_true("#{change} did not reach review", 90) { registry.dig('changes', change, 'reviews').to_a.any? }
end

# 点回复列表里某个 N 的标签页，打开它的回复面板。示例：open_reply('丙方')。
def open_reply(tab)
  4.times do
    frame = until_true("reply tab #{tab}") { text = screen; text if text.lines.any? { |line| reply_tab?(line, tab) } }
    row = frame.lines.index { |line| reply_tab?(line, tab) }
    click_at(row, column(frame.lines[row], frame.lines[row][/\S/]) + 2)
    return if (Timeout.timeout(5) { sleep 0.1 until yield(screen); true } rescue false)
    tmux('send-keys', '-t', 'nmk:0.0', 'Escape')
  end
  fail("reply pane of #{tab} did not open")
end

# 在某个 N 的回复面板输入 done，等它的待发出项执行。示例：confirm_done('丙方', 'n-…-gamm01')。
def confirm_done(tab, n_id)
  open_reply(tab) { |text| text.include?('Pending · type done to send') }
  identity(n_id)
  sleep 1
  receipts = digests(n_id).count { |digest| digest.include?('[NMK done]') }
  tmux('send-keys', '-l', '-t', 'nmk:0.0', 'done')
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  until_true("#{n_id} did not apply the drafts") { registry.dig('drafts', n_id).to_a.empty? }
  until_true("#{n_id} did not get the done receipt") { digests(n_id).count { |digest| digest.include?('[NMK done]') } > receipts }
  tmux('send-keys', '-t', 'nmk:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
end

# 用户打开一个 N 的终端再退回树（没在跑的 N 由此启动；准备中的 N 由此不再占准备名额；打开不算用户
# 在场，它的命令仍是草稿）。示例：user_opens('甲方')。
def user_opens(title)
  open_terminal(title)
  until_true("#{title} terminal did not open") { screen.include?('[F7 Back]') }
  tmux('send-keys', '-t', 'nmk:0.0', 'F7')
  until_true("#{title} terminal did not close") { !screen.include?('[F7 Back]') }
end

# 用户在一个 N 的终端里说一句话再退回树：说过话之后它的命令才立即生效。示例：talk('甲方', 'n-…-alph01')。
def talk(title, n_id)
  open_terminal(title)
  until_true("#{title} terminal did not open") { screen.include?('[F7 Back]') }
  input = prefix(n_id) + '.stdin'
  prior = File.size?(input).to_i
  tmux('send-keys', '-l', '-t', 'nmk:0.0', '看看')
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  until_true("#{n_id} did not get the line") { File.size?(input).to_i > prior && File.binread(input).byteslice(prior..).include?("看看\r".b) }
  tmux('send-keys', '-t', 'nmk:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
  until_true("#{title} terminal did not close") { !screen.include?('[F7 Back]') }
end

# N 接受交付并在它的回复面板 done，等变更合入。示例：land('c1', '甲方', n)。
def land(change, title, n_id)
  user_opens(title)
  drafted = cli(identity(n_id), 'accept', change, '1')
  fail("accept #{change}: #{drafted}") unless drafted['pending']
  confirm_done(title, n_id)
  until_true("#{change} did not land", 90) { registry.dig('changes', change, 'landed_at') }
end

# 一个仓库：root.md 声明目标分支、一个 project、一个 task 文件；没有 Makefile（没有 nmk-catalog）。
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

# Suite 契约的两个文件：nmk-* 入口只用 exec；每个 step 一个 Suite，全部通过。
# 示例：suite_files(['tool01/col01']) -> {'Makefile' => "…", 'suite.rb' => "…"}。
def suite_files(cases)
  {'Makefile' => ".PHONY: nmk-catalog nmk-run\nnmk-catalog:\n\t@exec ruby suite.rb catalog\nnmk-run:\n\t@exec ruby suite.rb run\n",
   'suite.rb' => <<~SUITE}
     require 'json'
     cases = #{cases.to_json}
     if ARGV.first == 'catalog'
       puts JSON.generate(suites: cases.map { |c| {name: "s" + c.split('/').first, cases: [c]} })
     else
       id = ENV.fetch('NMK_SUITE').delete_prefix('s')
       puts JSON.generate(cases: cases.select { |c| c.start_with?(id + '/') }.to_h { |c| [c, {status: 'passed'}] })
     end
   SUITE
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
  tmux('send-keys', '-t', 'nmk:0.0', 'C-q')
  until_true('gsdv did not quit', 30) do
    Process.kill(0, pid)
    false
  rescue Errno::ESRCH
    true
  end
  E2eCleanup.stop_tmux(@socket)
  Dir.glob(File.join(@log, '*.json')).each { |file| File.delete(file) }
  launch
end

# `nmk overview --markdown` 的文本（M 的身份）。示例：overview(m1).include?('c2 Suite')。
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

  step = ->(id, title) { "## [ ]#{id} #{title}\n#{title}的说明。\n\n### 需要验证如下\n#### #{title} case {#c#{id[-3..]}}\n\n" }
  case_of = ->(id) { "#{id}/c#{id[-3..]}" }
  steps = {'alph01' => '甲方', 'beta01' => '乙方', 'gamm01' => '丙方', 'gate01' => '门槛', 'catl01' => '目录', 'rchk01' => '复验',
           'aftr01' => '后续', 'fnsh01' => '收尾', 'side01' => '旁支'}
  # 协同 task：后续与收尾以目录为前置（前置只挡合入；前置完成时 gsdv 重做前置挡住的合入与门槛）。
  coord = "# coord\n\n后续与收尾都要等目录先完成。\n\n## References\n" \
          "[1] demo-app#catl01 — 目录\n[2] demo-app#aftr01 — 后续（前置：[1]）\n[3] demo-app#fnsh01 — 收尾（前置：[1]）\n"
  make_repo(File.join(@workspace, 'demo-app'), 'r001', 'p001.app',
            {'t001.task-parties.md' => "# parties\n\n各方与工具。\n\n" + steps.map { |id, t| step.(id, t) }.join,
             't002.task-zz-coord.md' => coord})
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: true, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}}}]}.to_json)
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
  puts 'PASS setup: demo-app without Makefile; c1 甲方, c2 门槛, c3 目录 (adds nmk-catalog), c4 复验, c5 后续, c6 收尾 (both after 目录), c7 旁支'

  # 重启一次：之后没人打开的 N 都不在运行。
  restart
  m1 = identity('m1')
  workers = changes.to_h { |c| [c, cli(m1, 'dispatch', c, "实现 #{c}", '--plan', '0', '--new').fetch('worker_id')] }
  workers.each { |change, worker| received(worker, "assignment #{change} plan 0") }
  k = workers.transform_values { |id| identity(id) }

  # s0. 门槛、复验、后续交付：仓库没有 nmk-catalog，门槛无效（自动重试一次后）成为 Suite 阻塞项，等用户。
  commit_result(k['c2'], 'c2', 'gate.txt' => "gate work\n")
  commit_result(k['c4'], 'c4', 'recheck.txt' => "recheck work\n")
  commit_result(k['c5'], 'c5', 'after.txt' => "after work\n")
  held = %w[c2 c4 c5].to_h { |c| [c, until_true("#{c} Suite not held", 90) { suite_block(c) }] }
  gate_listed = until_true('门槛 not in the reply list', 15) { in_reply_list?('门槛') }
  recheck_listed = until_true('复验 not in the reply list', 15) { in_reply_list?('复验') }
  judge(:s0, {c2_held: held['c2']['waits_for'].nil?, c4_held: held['c4']['waits_for'].nil?,
              gate_listed: gate_listed, recheck_listed: recheck_listed},
        ["c2 hold: #{held['c2'].to_json[0, 300]}", "c4 hold: #{held['c4'].to_json[0, 300]}"])

  # d0. 甲方 N 由用户打开并和它说了话（只打开不算在场）；M 在 c2 里 report 甲方的缺陷：d1。
  row_menu('甲方', 'Start agent')
  alpha = identity(sources['alph01'])
  talk('甲方', sources['alph01'])
  d1 = cli(m1, 'report', 'c2', 'alph01', '甲方的接口少一个字段，门槛工具读不到').fetch('decision_id')
  received(sources['alph01'], "report #{d1}")
  before = cli(alpha, 'show').fetch('awaiting_user')
  judge(:d0, {d1_awaiting: before.any? { |item| item['id'] == d1 }}, ["awaiting_user: #{before.to_json[0, 300]}"])

  # d1. 甲方把它转给丙方（request d2），再让 d1 等 d2。
  d2 = cli(alpha, 'request', sources['gamm01'], '契约里给接口加一个字段（来自 d1）').fetch('decision_id')
  attach = nmk(alpha, 'depend', d2, '--decision', d1)
  sleep 1.5
  shown = cli(alpha, 'show')
  judge(:d1, {attached: attach[0], stored: registry.dig('decisions', d1, 'waits_for'),
              in_awaiting: shown['awaiting_user'].any? { |item| item['id'] == d1 }, in_reply_list: in_reply_list?('甲方'),
              waiting: shown.dig('pending_decisions', d1, 'waiting')},
        ["depend #{d2} --decision #{d1}: #{attach[1].to_json[0, 400]}", "show awaiting_user: #{shown['awaiting_user'].to_json[0, 200]}",
         "pending_decisions.#{d1}: #{shown.dig('pending_decisions', d1).to_json[0, 300]}"])

  # s1. M 给两条 Suite 阻塞项挂上目标（c2 等补 catalog 的 c3，c4 等 d2）；先试三种被拒的写法。
  with_reason = nmk(m1, 'block', 'c2', '等目录补上 catalog', '--hold', 'suite', '--wait', 'c3')
  no_land = nmk(m1, 'block', 'c2', '--hold', 'land', '--wait', 'c3')
  itself = nmk(m1, 'block', 'c2', '--hold', 'suite', '--wait', 'c2')
  untouched = suite_block('c2')['waits_for'].nil?
  gate_reply = nmk(m1, 'block', 'c2', '--hold', 'suite', '--wait', 'c3')
  recheck_reply = nmk(m1, 'block', 'c4', '--hold', 'suite', '--wait', d2)
  sleep 2
  label = gate_reply[0] ? gate_reply[1]['label'].to_s : ''
  row = poll(15) { overview(m1).lines.find { |line| line.include?('等 c3 合入：gate Suite') } }
  judge(:s1, {stored_c2: suite_block('c2')['waits_for'], stored_c4: suite_block('c4')['waits_for'],
              gate_listed: in_reply_list?('门槛'), recheck_listed: in_reply_list?('复验'),
              label: label == "c2 Suite 等 c3 合入：#{held['c2']['reason'].lines.first.strip}" && !row.nil?,
              with_reason: !with_reason[0] && with_reason[1].include?('takes no REASON'),
              no_land: !no_land[0] && no_land[1].include?('gsdv holds no such action on c2'),
              itself: !itself[0] && itself[1].include?('cannot wait for itself'), nothing_stored: untouched},
        ["block c2 --hold suite --wait c3: #{gate_reply.to_json[0, 400]}", "block c4 --hold suite --wait #{d2}: #{recheck_reply.to_json[0, 200]}",
         "label: #{label}", "overview row: #{row.to_s.strip[0, 200]}", "with REASON: #{with_reason[1].to_s.strip.lines.first}",
         "--hold land: #{no_land[1].to_s.strip.lines.first.to_s[0, 160]}", "--wait c2: #{itself[1].to_s.strip.lines.first.to_s[0, 160]}"])

  # o0. 收尾（c6）自带 catalog 交付、门槛通过，用户接受：合入被前置（目录未完成）挡住；后续（c5）的门槛无效。
  # M 让这两条 gsdv 阻塞项都等 c1。
  deliver(k['c6'], 'c6', suite_files(steps.keys.map(&case_of)).merge('finish.txt' => "finish work\n"))
  user_opens('收尾')
  drafted6 = cli(identity(sources['fnsh01']), 'accept', 'c6', '1')
  fail("accept c6: #{drafted6}") unless drafted6['pending']
  confirm_done('收尾', sources['fnsh01'])
  land6 = until_true('c6 landing not held by its prerequisite', 60) do
    registry.dig('changes', 'c6', 'blocks').to_a.find { |b| b['action'] == 'land' && b['reason'].start_with?('前置未完成') }
  end
  land_reply = nmk(m1, 'block', 'c6', '--hold', 'land', '--wait', 'c1')
  after_reply = nmk(m1, 'block', 'c5', '--hold', 'suite', '--wait', 'c1')
  sleep 1.5
  land_block = ->(c) { registry.dig('changes', c, 'blocks').to_a.find { |b| b['action'] == 'land' } }
  judge(:o0, {land_held: !land6.nil?, c6_waits: land_block.('c6')['waits_for'], c5_waits: suite_block('c5')['waits_for'],
              listed: %w[后续 收尾].select { |t| in_reply_list?(t) }},
        ["c6 land hold: #{land6.to_json[0, 200]}", "block c6 --hold land: #{land_reply.to_json[0, 200]}",
         "block c5 --hold suite: #{after_reply.to_json[0, 200]}"])

  # d2. 旁支的 K 先 depend d1（c7 的工作等 d1）。乙方由用户打开；M 在 c1 里 report 乙方：d3。
  # 乙方先让 d3 等 c7（d3 → c7 → d1 → d2，不回到 d3：不是环，接受），再整体替换为只等 c1。
  side_hold = cli(k['c7'], 'depend', d1, '--change', 'c7', '--plan', '0')
  row_menu('乙方', 'Start agent')
  beta = identity(sources['beta01'])
  talk('乙方', sources['beta01'])
  d3 = cli(m1, 'report', 'c1', 'beta01', '乙方的配置项与甲方不一致').fetch('decision_id')
  received(sources['beta01'], "report #{d3}")
  first = nmk(beta, 'depend', 'c7', '--decision', d3)
  first_stored = first[0] ? first[1]['waits_for'] : nil
  replaced = nmk(beta, 'depend', 'c1', '--decision', d3)
  sleep 1.5
  judge(:d2, {accepted: first[0], first_stored: first_stored, stored: registry.dig('decisions', d3, 'waits_for'),
              in_reply_list: in_reply_list?('乙方')},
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
  # M 让 c2 的门槛等 c7 不成环，但 c7 被挡着永远不合入：先挂上再换回 c3，证明不是环的照常接受。
  two_hop = nmk(alpha, 'depend', 'c7', '--decision', d1)
  three_hop = nmk(gamma, 'depend', 'c7', '--decision', d2)
  hold_cycle = nmk(k['c7'], 'depend', 'c2', '--change', 'c7', '--plan', '0')
  sleep 1
  judge(:x1, {two_hop: !two_hop[0] && two_hop[1].include?("#{d1} → c7 → #{d1} would wait in a circle"),
              three_hop: !three_hop[0] && three_hop[1].include?("#{d2} → c7 → #{d1} → #{d2} would wait in a circle"),
              non_cycle_k: hold_cycle[0],
              unchanged: registry.dig('decisions', d1, 'waits_for') == [{'decision' => d2}] && registry.dig('decisions', d2, 'waits_for').nil?},
        ["甲方 depend c7 --decision #{d1}: #{two_hop[1].to_s.strip.lines.first.to_s[0, 200]}",
         "丙方 depend c7 --decision #{d2}: #{three_hop[1].to_s.strip.lines.first.to_s[0, 200]}",
         "k7 depend c2 (c2's Suite waits c3; no path back to c7): #{hold_cycle.to_json[0, 200]}"])

  # x2. gsdv 阻塞项也在同一张图里：c2 的门槛等 c7，而 c7 的 K 已 depend c2 -> 拒（c2 → c7 → c2）。
  hold_back = nmk(m1, 'block', 'c2', '--hold', 'suite', '--wait', 'c7')
  judge(:x2, {rejected: !hold_back[0] && hold_back[1].include?('c2 → c7 → c2 would wait in a circle'),
              unchanged: suite_block('c2')['waits_for'] == [{'change' => 'c3'}]},
        ["block c2 --hold suite --wait c7: #{hold_back[1].to_s.strip.lines.first.to_s[0, 200]}"])

  # p1. 重启：等待原样持久化；等待中的事项不进回复列表、不触发预备启动。
  saved = {d1 => registry.dig('decisions', d1, 'waits_for'), d3 => registry.dig('decisions', d3, 'waits_for'),
           'c2' => suite_block('c2')['waits_for'], 'c4' => suite_block('c4')['waits_for'],
           'c5' => suite_block('c5')['waits_for'], 'c6' => land_block.('c6')['waits_for']}
  restart
  rows = journal.size
  m1 = identity('m1')
  sleep 5
  after = {d1 => registry.dig('decisions', d1, 'waits_for'), d3 => registry.dig('decisions', d3, 'waits_for'),
           'c2' => suite_block('c2')['waits_for'], 'c4' => suite_block('c4')['waits_for'],
           'c5' => suite_block('c5')['waits_for'], 'c6' => land_block.('c6')['waits_for']}
  quiet = %w[alph01 beta01 gate01 rchk01 aftr01].map { |id| sources[id] }
  prepared = journal.drop(rows).select { |row| row['ev'] == 'prepare' && quiet.include?(row['agent']) }.map { |row| row['agent'] }
  judge(:p1, {persisted: after == saved && saved.values.none?(&:nil?), listed: %w[甲方 乙方 门槛 复验 后续].select { |t| in_reply_list?(t) },
              prepared: prepared},
        ["before restart: #{saved.to_json}", "after restart:  #{after.to_json}"])

  # d4 / s2. 丙方（用户打开）答复 d2 并 done：d1 回到甲方（不在跑，gsdv 为它预备启动），带着 d2 的答复；
  # c4 的 Suite 等的 d2 也定下了：gsdv 自动重做一次，仍无效（还没有 catalog），回到复验的列表。
  answer = '契约已加字段 source_id'
  reason_before = suite_block('c4')['reason']
  recheck_seen = digests(sources['rchk01']).size
  user_opens('丙方')
  gamma = identity(sources['gamm01'])
  drafted = cli(gamma, 'answer', d2, answer)
  fail("answer #{d2} did not draft: #{drafted}") unless drafted['pending']
  rows = journal.size
  confirm_done('丙方', sources['gamm01'])
  until_true("#{d2} not answered") { registry.dig('decisions', d2, 'answer') }
  prepared4 = until_true('甲方 N was not prepared for d1', 60) do
    journal.drop(rows).find { |row| row['ev'] == 'prepare' && row['agent'] == sources['alph01'] && row['state'] == 'started' }
  end
  notice = received(sources['alph01'], "[等待结束] #{d1}", 60)
  sleep 3
  seen = digests(sources['alph01']).sum { |digest| digest.scan("[等待结束] #{d1}").size }
  listed4 = until_true('甲方 not back in the reply list', 15) { in_reply_list?('甲方') }
  alpha = identity(sources['alph01'])
  shown4 = cli(alpha, 'show')
  judge(:d4, {in_reply_list: listed4, prepared: !prepared4.nil?, notice_once: seen == 1,
              notice_has_answer: notice.include?("#{d2} 已答复（#{sources['gamm01']}）：#{answer}"),
              waiting_after: shown4.dig('pending_decisions', d1, 'waiting'),
              in_awaiting: shown4['awaiting_user'].any? { |item| item['id'] == d1 }},
        ["prepare row: #{prepared4.to_json}", "digest: #{notice.gsub("\n", ' ⏎ ')[0, 500]}", "times seen: #{seen}"])

  auto4 = until_true('c4 Suite was not redone', 60) { journal.drop(rows).find { |row| row['ev'] == 'auto_continue' && row['change'] == 'c4' } }
  again = until_true('c4 Suite not held again', 90) { b = suite_block('c4'); b if b && b['waits_for'].nil? && b['reason'] != reason_before }
  notice4 = received_after(sources['rchk01'], recheck_seen, "#{d2} 已完成，gsdv 重做了一次")
  judge(:s2, {auto_continue: !auto4.nil?, waits_after: again['waits_for'], reason_changed: again['reason'] != reason_before,
              listed: until_true('复验 not back', 15) { in_reply_list?('复验') }, notice: notice4.include?("#{d2} 已完成，gsdv 重做了一次，仍被挡")},
        ["auto_continue: #{auto4.to_json}", "hold now: #{again.to_json[0, 300]}", "复验 N: #{notice4.lines.first.to_s.strip[0, 200]}"])

  # u1. 甲方 N 还是 gsdv 预备启动的（用户没来）：它让 d1 等 c1 只起草「挂等待 d1：等 c1 合入」，d1 仍在
  # 回复列表与 awaiting_user；用户在甲方输入一次 done 后才挂上，d1 离开列表。
  unattended = nmk(alpha, 'depend', 'c1', '--decision', d1)
  sleep 1.5
  shown_u = cli(alpha, 'show')
  draft_rows = registry.dig('drafts', sources['alph01']).to_a
  before_done = {waits: registry.dig('decisions', d1, 'waits_for'), listed: in_reply_list?('甲方'),
                 awaiting: shown_u['awaiting_user'].any? { |item| item['id'] == d1 }}
  confirm_done('甲方', sources['alph01'])
  until_true("#{d1} was not attached by done", 30) { registry.dig('decisions', d1, 'waits_for') == [{'change' => 'c1'}] }
  sleep 1.5
  judge(:u1, {drafted: unattended[0] && unattended[1]['pending'] == true,
              label: unattended[0] && unattended[1]['draft'].to_s.include?("挂等待 #{d1}：等 c1 合入"),
              before_done: before_done, after_waits: registry.dig('decisions', d1, 'waits_for'),
              after_listed: in_reply_list?('甲方'), drafts_left: registry.dig('drafts', sources['alph01']).to_a.size},
        ["depend c1 --decision #{d1} (unattended): #{unattended.to_json[0, 300]}", "drafts: #{draft_rows.to_json[0, 300]}",
         "show drafts: #{shown_u['drafts'].to_json[0, 200]}"])

  # s3 / o1. c3 补上 nmk-catalog（全部 step 的 case）并合入（目录勾选，后续与收尾的前置完成）：gsdv 自动重跑 c2
  # 的门槛，通过并送验；前置完成的重做（[前置完成]、前置挡住的合入）跳过仍在等 c1 的 c5 门槛与 c6 合入。
  deliver(identity(workers['c3']), 'c3', suite_files(steps.keys.map(&case_of)))
  rows = journal.size
  land('c3', '目录', sources['catl01'])
  auto2 = until_true('c2 Suite was not redone', 60) { journal.drop(rows).find { |row| row['ev'] == 'auto_continue' && row['change'] == 'c2' } }
  delivered = until_true('c2 was not delivered after its gate passed', 90) { registry.dig('changes', 'c2', 'reviews').to_a.first }
  judge(:s3, {auto_continue: !auto2.nil?, released: suite_block('c2').nil?, delivered: !delivered.nil?},
        ["auto_continue: #{auto2.to_json}", "c2 review: #{delivered.to_json[0, 200]}"])
  released = until_true('prerequisites of 后续 / 收尾 were not released', 60) { journal.drop(rows).find { |row| row['ev'] == 'released' } }
  sleep 5
  others = journal.drop(rows).select { |row| row['ev'] == 'auto_continue' && %w[c5 c6].include?(row['change']) }
  judge(:o1, {released: !released.nil?, redone: others, c5_waits: suite_block('c5')['waits_for'],
              c6_waits: land_block.('c6')['waits_for'], c6_landed: registry.dig('changes', 'c6', 'landed_at')},
        ["released row: #{released.to_json[0, 300]}", "c6 land hold: #{land_block.('c6').to_json[0, 200]}"])

  # d5 / o2. c1 交付（catalog 已在目标分支上）并合入：d3 带着「c1 已合入目标分支」回到乙方（预备启动）；
  # c5 的门槛与 c6 的合入由它们的等待各重做一次：c5 通过并送验，c6 合入。
  deliver(identity(workers['c1']), 'c1', 'alpha.txt' => "alpha work\n")
  rows = journal.size
  land('c1', '甲方', sources['alph01'])
  prepared5 = until_true('乙方 N was not prepared for d3', 60) do
    journal.drop(rows).find { |row| row['ev'] == 'prepare' && row['agent'] == sources['beta01'] && row['state'] == 'started' }
  end
  notice5 = received(sources['beta01'], "[等待结束] #{d3}", 60)
  judge(:d5, {in_reply_list: until_true('乙方 not back', 15) { in_reply_list?('乙方') }, prepared: !prepared5.nil?,
              notice_has_landing: notice5.include?('c1 已合入目标分支')},
        ["digest: #{notice5.gsub("\n", ' ⏎ ')[0, 400]}"])
  c6_landed = until_true('c6 did not land after c1', 90) { registry.dig('changes', 'c6', 'landed_at') }
  c5_review = until_true('c5 was not delivered after c1', 90) { registry.dig('changes', 'c5', 'reviews').to_a.first }
  by_wait = journal.drop(rows).select { |row| row['ev'] == 'auto_continue' && %w[c5 c6].include?(row['change']) }
  judge(:o2, {redone_by_wait: by_wait.map { |row| [row['change'], row['why']] }.sort, c5_delivered: !c5_review.nil?, c6_landed: !c6_landed.nil?},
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
