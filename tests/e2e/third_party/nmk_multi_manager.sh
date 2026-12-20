#!/bin/sh
# NMK 一条意图线一个 M：gsdv 从文档读出变更的意图，按台账 `intents` 交给该意图的 M（第一次见到就新建），
# 没有意图的变更挂起等意图（每个锚点在工作区 N 的信箱里一条，它起意图名写进文档）；在真实 TUI、私有 tmux server、隔离 HOME /
# GSDV_STORE_PATH 与桩 provider（nmk_provider.rb）下逐行论证。一个意图一个 N：从 step 行打开的是它的意图的 N。
#
# 夹具：仓库 shop-web（main），project app 没有意图，task「功能」六个 step：甲 乙 正文写 `意图：export-csv`
# （N 是 n-i-export-csv），丙 丁 写 `意图：dark-mode`（n-i-dark-mode；丁的正文提到 src/settings/theme.rs），戊 己 没写
# （归工作区 N n-ws）。锚点是 shop-web#p001（app）。
#
# 每一行打印 OBSERVED 与证据，再和 EXPECT 表比较（PASS rN）：
# r0  全新工作区（另一套现场）：第一条意图 dark-mode（丙提交）交给还空着的 m1（intents dark-mode → m1，
#     managers m1 = dark-mode，没有 manager_created）；第二条意图 export-csv
#     （甲提交）才新建 m2。
# r1  旧账本：store 里 c1–c3（甲的 N，m1，没有 intents）加载后逐个种入 export-csv → m1（intent_seeded × 3）；
#     乙提交 export-csv 的 c4 交给 m1（route by submit，没有 manager_created）。
# r2  丙提交 c5：新建 m2（managers m2 = dark-mode，intents dark-mode → m2），journal route + manager_created；
#     m2 收到 submit c5 … intent=dark-mode。
# r3  m1 对 c5 的 dispatch / answer / block / tell / show 一律被拒：「c5 belongs to m2」。
# r4  m2 tell m1 的 k1 被拒：「k1 belongs to m1」。
# r5  k1（m1，c3）的树改了 src/settings/theme.rs；丁提交 c6，m2 派工：gsdv 给它 m2 自己的 K，不用 m1 的 k1。
# r6  戊提交 c7、己提交 c8（工作区 N）：都没有 M（manager ""，Route 挂起，回复 held.anchor shop-web#p001）；工作区 N
#     的 `show` inbox 里一条「shop-web#p001 没有意图：c7、c8 在等」；用户的列表里没有它，戊 己 也不在。
# r6i 用户打开过的意图 N 与工作区 N 空闲过 park_after 也一直在跑；m1 report 给 shop-web#p001（没有意图）：它的
#     N 是工作区 N，收到这条 report。
# r7  工作区 N amend c7：立即生效（plan 1），没有信投给任何 M，c7 仍挂起。
# r8  重启：managers、intents、c7 c8 的 Route 挂起都还在，用户的列表里仍没有它。
# r9  工作区 N（重启后用户没来）自己起意图名，`spec edit --why` 写 `意图：misc-fix`，立即提交（文档变更流多一行）：规格
#     加载后 c7 c8 改属 n-i-misc-fix、交给新建的 m3（route by load × 2 + manager_created），挂起消失，n-i-misc-fix
#     被告知；m3 的 submit c7 是 plan 1 并带着 amend。
# r10 dark-mode 的 N 取消 c5 c6：m2 没有未完成变更、空闲过 park_after 后停下（stop reason "no open change"，会话保留）；
#     丙再提交 c9：m2 续上同一个会话并收到 submit c9。
# r11 暂停工作区（M1 记为暂停的 M），切到 M2 的 tab：那里也有 [Confirm recovery]，点它恢复。
# rl  （另一套现场，NMK_MR_ONLY=last 只跑它）意图 N 的最后一条命令失败后 gsdv 重启：它没被启动，M 的恢复摘要
#     列出它和 K 的最后一条命令与结果（「N n-i-dark-mode 最后：HH:MM branch … → 失败：…」「k1 最后：… ask … → ok」），
#     不列别的意图线的 N；M `tell` 自己意图线的 N：gsdv 为它准备启动，它收到这条 note；`tell` 别的意图线的 N 被拒。
# rq  （另一套现场）意图 N n-i-dark-mode 与它的变更的 K 各 `ask-user` 一个问题（K 的转给 n-i-dark-mode），gsdv
#     重启：N 再启动时收到「[NMK recovery for n-i-dark-mode]」，列出两个「- dN: 问题 (options: A / B)」和
#     「`withdraw dN <why>`」；K 的 worker 恢复摘要只有它的派工、不列转走的问题；没有未答问题的 n-i-export-csv
#     再启动时没有恢复摘要。重启前 store 给 m1 加一条意图线：m1 不带 --change 的 `ask-user` 被拒（列出两条意图线、
#     要 --change），带 --change c1 的交给 n-i-dark-mode。
# 用例（E2E_ONLY=<用例>[,…] 只跑这些，E2E_ONLY=list 列出；旧的 NMK_MR_ONLY=last 仍可用）：
# last-command-recovery（rl，自己的现场）、question-recovery（rq，自己的现场）、fresh-intents（r0，自己的现场）、
# intent-routing（r1–r11，后面的行依赖前面建好的台账，是一条序列）。
# NMK_MULTI_KEEP=1 失败时保留现场。示例：sh tests/e2e/third_party/nmk_multi_manager.sh [gsdv 二进制]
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
require File.expand_path('tests/e2e/fixtures/xxh3.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'last-command-recovery' => "rl: after an intent N's failed command and a restart, M's recovery lists each agent's last command and result; M tells its own line's N (prepared), another line's N refused",
  'question-recovery' => "rq: after a restart an N's recovery lists its open ask-user question and the K's relayed one (options, withdraw hint), the K's worker recovery does not; an N without one gets no recovery; an M with two intent lines needs --change",
  'fresh-intents' => 'r0: fresh workspace, the first intent takes the idle m1, the second creates m2',
  'intent-routing' => 'r1-r11: old ledger seeded per intent, new M per intent, cross-M refusals, own K, no-intent changes held for the workspace N, restart, intent written in the doc routes to m3, idle M parks and resumes, recovery on the M2 tab',
}, legacy: 'NMK_MR_ONLY', legacy_map: {'last' => 'last-command-recovery'})

# 每一行的期望。键是该行观察到的事实。示例：EXPECT[:r2][:manager] -> 'm2'。
EXPECT = {
  r0: {first: 'm1', label: 'dark-mode', intents: {'dark-mode' => 'm1', 'export-csv' => 'm2'},
       second: 'm2', created: ['m2']},
  r1: {intents: {'export-csv' => 'm1'}, seeded: %w[c1 c2 c3], c4_manager: 'm1', c4_intent: 'export-csv',
       route_by: 'submit', created_rows: 0},
  r2: {manager: 'm2', label: 'dark-mode', intents: {'dark-mode' => 'm2', 'export-csv' => 'm1'},
       route_row: true, created_row: true, submit_to_m2: true},
  r3: {dispatch: true, answer: true, block: true, tell: true, show: true},
  r4: {tell: true},
  r5: {own_k: true},
  r6: {managers: ['', ''], anchors: ['shop-web#p001', 'shop-web#p001'], reply_anchor: 'shop-web#p001',
       inbox_item: true, in_user_list: false, sources_listed: false, anchor_n: 'n-ws'},
  r7: {immediate: true, amended_plan: 1, mail_to_m: 0, still_held: true, continue_rows: 0},
  r6i: {opened_alive: true, opened_stops: 0, report: true},
  r8: {intents: {'dark-mode' => 'm2', 'export-csv' => 'm1'}, managers: %w[m1 m2], held: %w[c7 c8], in_user_list: false},
  r9: {committed: true, feed_row: true, managers: %w[m3 m3], intents: %w[misc-fix misc-fix], load_routes: %w[c7 c8],
       created_m3: true, blocks: [[], []], told: true, submit_plan1_amend: true, label: 'misc-fix'},
  r10: {stopped: true, reason: 'no open change', dead: true, restarted: true, resumed_session: true, submit: true},
  r11: {paused_by: 'm1', recover_on_m2: true, resumed: true},
  rl: {n_line: true, k_line: true, other_n_line: false, n_down: true, told: true, prepared: true, received: true,
       refused: true},
  rq: {n_recovery: true, n_question: true, n_relayed: true, n_withdraw: true, k_recovery: true, k_assignment: true,
       k_question: false, other_none: true, several_refused: true, named_to_n: true},
}.freeze

# 打印屏幕并结束（NMK_MULTI_KEEP=1 时保留 tmux 与临时目录）。示例：fail('x')。
def fail(message)
  text = (TmuxCapture.capture(@socket, 'nmk:0.0') rescue '')
  @keep = ENV['NMK_MULTI_KEEP'] == '1'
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

# 点屏幕上第一处 text：等它的位置停稳（隔 0.3 秒两次在同一行同一列）再点，重排中的一帧里的坐标会点偏。
# 示例：click_text('M2 ·')。
def click_text(text)
  last = nil
  row, x = until_true("missing #{text}") do
    lines = screen.lines
    at = lines.index { |line| line.include?(text) }
    now = at && [at, column(lines[at], text)]
    settled = now if now && now == last
    last = now
    sleep 0.3 unless settled
    settled
  end
  click_at(row, x + 2)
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

# 右键树上一行的标签并点菜单项。示例：row_menu('戊', 'Start agent')。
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
def identity(id, seconds = 30)
  until_true("provider #{id} did not start", seconds) { JSON.parse(File.read(prefix(id) + '.json')) if File.size?(prefix(id) + '.json') }
end

# 工作区 journal。示例：journal.select { |row| row['ev'] == 'route' }。
def journal
  path = File.join(@nmk_dir, 'events.jsonl')
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# agent 收到的 digest（跨重启累积）。示例：digests('m2').last。
def digests(id)
  path = prefix(id) + '.messages'
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# 等一条含 text 的 digest（从第 from 条起找）。示例：received('m2', 'submit c5')。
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

# 以 NMK agent 身份跑一条应被拒的 `gsdv nmk`，返回拒绝原因。示例：refused(m1, 'dispatch', …)。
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

# 「Awaiting reply」列表里某个节点的标题行。示例：reply_tab?("app   1│…", 'app') -> true。
def reply_tab?(line, node)
  line.split('│').any? do |cell|
    title = cell.strip.sub(/\s+\d+\z/, '').sub(/\s+(?:waited|已等) .*\z/, '')
    next false if title == cell.strip
    title == node || title.end_with?(" / #{node}")
  end
end

# 回复列表里有没有这个节点的标签页。示例：in_reply_list?('戊') -> false。
def in_reply_list?(node)
  screen.lines.any? { |line| reply_tab?(line, node) }
end

# 一个 step 的 N：它的意图的 N，没有意图时工作区 N。示例：n_of('dark01') -> "n-i-dark-mode"。
def n_of(step)
  {'expo' => 'n-i-export-csv', 'dark' => 'n-i-dark-mode', 'misc' => 'n-ws'}.fetch(step[0, 4])
end

# 在 step 行打开的 N（它的意图的 N）的终端里说一句话，fixture 在这一轮（用户开启）里跑
# `gsdv nmk submit development STEP TEXT`。示例：submit_in_turn('dark01', '丙', '暗色开关') -> 回复 {"change_id"=>"c5", …}。
def submit_in_turn(step, title, text)
  n = n_of(step)
  run = File.join(@log, "line-run-#{n.delete_prefix('n-')}")
  File.write(run, ['submit', 'development', step, text].to_json)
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
  JSON.parse(ran['out'])
end

# 从 step 行启动它的 N（还没在跑时）并返回它的 ID。示例：start_n('戊', 'misc01') -> "n-ws"。
def start_n(title, step)
  n = n_of(step)
  row_menu(title, 'Start agent') unless File.size?(prefix(n) + '.json') && alive?(n)
  identity(n).fetch('GSDV_AGENT_ID')
end

# 用户打开树上一行的 N、说一句话再回到树（N 的命令本来就立即生效）。示例：present('丙', n3)。
def present(title, n_id)
  talk_to_n(title, @log, n_id)
end

# 一个 agent 的进程是否还活着（fixture 记下的最后一个 pid）。示例：alive?('m2') -> true。
def alive?(id)
  pid = File.readlines(prefix(id) + '.pids').last.to_i
  Process.kill(0, pid)
  true
rescue Errno::ESRCH, Errno::ENOENT
  false
end

# 一个仓库：root.md 声明目标分支、一个 project、一个 task 文件、src/settings/theme.rs。
# 示例：make_repo(dir, 'main', text)。
def make_repo(dir, branch, task)
  folder = File.join(dir, 'gsdv-spec', 'ps', 'p001.app')
  FileUtils.mkdir_p([folder, File.join(dir, 'src', 'settings')])
  File.write(File.join(dir, 'gsdv-spec', 'r001.root.md'), "# #{File.basename(dir)}\n\n目标分支：#{branch}\n")
  File.write(File.join(folder, 'root.md'), "# app\n\n项目说明。\n")
  File.write(File.join(folder, 't001.task-feature.md'), task)
  File.write(File.join(dir, 'src', 'settings', 'theme.rs'), "pub const THEME: &str = \"light\";\n")
  git(dir, 'init', '-q', '-b', branch)
  git(dir, 'add', '-A')
  git(dir, 'commit', '-q', '-m', 'fixture')
end

# 启动 gsdv TUI，等画布与 git 检查。示例：launch。
def launch
  tmux('new-session', '-d', '-x', '220', '-y', '60', '-c', @workspace, '-s', 'nmk', "exec #{@command}")
  @nmk_dir ||= until_true('NMK folder missing') do
    Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'spec')).map { |f| File.dirname(f) }.first
  end
  until_true('NMK canvas not shown') { screen.include?('[ ▤ ]') }
  until_true('git check still running') { !screen.include?('Checking git') }
end

# 用 Ctrl+Q 退出 gsdv（台账落盘）并删掉旧的 agent 环境记录。示例：quit。
def quit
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
end

# 退出再启动。示例：restart。
def restart
  quit
  launch
end

# 一套隔离的现场：工作区里的仓库 shop-web（六个 step）、只有 m1 的 store、provider 记录目录和启动命令；
# 之后的 launch / journal / registry 都指向它。示例：site(File.join(@tmp, 'r'), binary, fixture)。
def site(root, binary, fixture)
  @nmk_dir = nil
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
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = MM Fixture\n\temail = mm@example.test\n")

  steps = {'expo01' => ['甲', 'export-csv'], 'expo02' => ['乙', 'export-csv'], 'dark01' => ['丙', 'dark-mode'],
           'dark02' => ['丁', 'dark-mode'], 'misc01' => ['戊', nil], 'misc02' => ['己', nil]}
  step = lambda do |id, (title, intent)|
    decl = intent ? "意图：#{intent}\n" : ''
    touch = id == 'dark02' ? "改 src/settings/theme.rs 的配色。\n" : ''
    "## [ ]#{id} #{title}\n#{decl}#{title}的说明。\n#{touch}\n### 需要验证如下\n#### #{title} case {#c#{id[-3..]}}\n\n"
  end
  shop = File.join(@workspace, 'shop-web')
  make_repo(shop, 'main', "# feature\n\n功能。\n\n" + steps.map { |id, info| step.(id, info) }.join)
  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: true, managers: {m1: 'M1'}}}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1',
         'GSDV_NMK_PARK_AFTER_SECS=6', 'GSDV_NMK_MAX_WORKTREES=6', 'GSDV_NMK_EVICT_IDLE_SECS=600']
  @command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  root
end

# rl. 意图 N 的最后一条命令失败、gsdv 随即重启：M 的恢复摘要列出各 agent 的最后一条命令，M `tell` 它接着做。
# 示例：round_last(binary, fixture)。
def round_last(binary, fixture)
  site(File.join(@tmp, 'l'), binary, fixture)
  launch
  n = start_n('丙', 'dark01')
  change = submit_in_turn('dark01', '丙', '暗色开关').fetch('change_id')
  other = start_n('甲', 'expo01')
  submit_in_turn('expo01', '甲', '导出 CSV')
  until_true('two intent lines') { registry['intents'] == {'dark-mode' => 'm1', 'export-csv' => 'm2'} }
  m1 = identity('m1')
  k = cli(m1, 'dispatch', change, '实现暗色开关', '--plan', '0').fetch('worker_id')
  received(k, "assignment #{change} plan 0")
  cli(identity(k), 'ask', change, '开关放在哪一栏？', '--plan', '0')
  failed = refused(identity(n), 'branch', 'shop-web', 'feat/x')
  until_true('last commands not saved') { registry.fetch('last_commands', {}).key?(n) && registry['last_commands'].key?(k) }
  seen = digests('m1').size
  restart
  recovery = received('m1', '[NMK recovery for m1]', 60, from: seen)
  sleep 2
  n_down = !File.size?(prefix(n) + '.json')
  lines = recovery.lines.map(&:chomp)
  n_line = lines.find { |line| line.start_with?("N #{n} 最后：") }
  k_line = lines.find { |line| line.start_with?("#{k} 最后：") }
  rows = journal.size
  told = cli(identity('m1'), 'tell', n, '分支 feat/x 不存在：用 `branch shop-web feat/x --from main` 新开再继续')
  got = received(n, 'note from m1', 60)
  prepared = journal.drop(rows).any? { |row| row['ev'] == 'prepare' && row['agent'] == n && row['state'] == 'started' }
  denied = refused(identity('m1'), 'tell', other, '顺便看看')
  judge(:rl, {n_line: n_line.to_s.match?(/ 最后：\d\d:\d\d branch .*→ 失败：shop-web 里本地和 origin 都没有分支 feat\/x/),
              k_line: k_line.to_s.match?(/ 最后：\d\d:\d\d ask .*→ ok\z/),
              other_n_line: lines.any? { |line| line.include?(other) }, n_down: n_down, told: told['to'] == n,
              prepared: prepared, received: got.include?('feat/x 不存在'),
              refused: denied.include?('tell goes from M to its own K or the N of its own intent line')},
        ["#{n} branch: #{failed.strip.lines.first}", "recovery: #{lines.last(4).join(' ⏎ ')}",
         "#{n} digest: #{got.to_s.lines.first(3).map(&:strip).join(' ⏎ ')}", "m1 tell #{other}: #{denied.strip.lines.first}"])
  quit
end

# 让 step 行的 N 在跑并返回它的 ID：菜单是 Start agent 就点它；gsdv 已在准备启动它（菜单是 Stop agent）时关掉菜单。
# 示例：ensure_n('丙', 'dark01') -> "n-i-dark-mode"。
def ensure_n(title, step)
  row, x, = tree_row(title)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<2;#{x + 2};#{row + 1}M\e[<2;#{x + 2};#{row + 1}m")
  menu = until_true("#{title}: no agent menu") do
    text = screen
    text if text.include?('Start agent') || text.include?('Stop agent')
  end
  at = menu.lines.index { |line| line.include?('Start agent') && !line.include?('→ Start agent') }
  if at
    click_at(at, column(menu.lines[at], 'Start agent') + 6)
  else
    tmux('send-keys', '-t', 'nmk:0.0', 'Escape')
  end
  identity(n_of(step)).fetch('GSDV_AGENT_ID')
end

# rq. N 与 K 各问用户一个问题（K 的转给意图的 N）、gsdv 重启：N 的恢复摘要列出这两个问题，K 的恢复摘要不列；
# 没有问题的 N 没有恢复摘要。重启前给 m1 记上第二条意图线：m1 不带 --change 问用户被拒，带 --change 交给变更的 N。
# 示例：round_questions(binary, fixture)。
def round_questions(binary, fixture)
  site(File.join(@tmp, 'q'), binary, fixture)
  launch
  n = start_n('丙', 'dark01')
  change = submit_in_turn('dark01', '丙', '暗色开关').fetch('change_id')
  other = start_n('甲', 'expo01')
  submit_in_turn('expo01', '甲', '导出 CSV')
  m1 = identity('m1')
  k = cli(m1, 'dispatch', change, '实现暗色开关', '--plan', '0').fetch('worker_id')
  received(k, "assignment #{change} plan 0")
  dn = cli(identity(n), 'ask-user', '暗色要不要跟随系统？', '--option', '跟随系统', '--option', '只手动',
           '--recommend', '跟随系统').fetch('decision_id')
  dk = cli(identity(k), 'ask-user', '开关放在哪一栏？', '--option', '外观', '--option', '通用').fetch('decision_id')
  until_true('questions not saved') { [dn, dk].all? { |d| registry.dig('decisions', d) } }
  seen = {n => digests(n).size, k => digests(k).size, other => digests(other).size}
  quit
  # m1 also owns an intent line of an older ledger (no document names it).
  store = JSON.parse(File.read(@store))
  store['workspaces'][0]['nmk']['intents']['legacy-line'] = 'm1'
  File.write(@store, store.to_json)
  launch
  k_recovery = received(k, "[NMK recovery for #{k}]", 60, from: seen[k])
  ensure_n('丙', 'dark01')
  n_recovery = received(n, "[NMK recovery for #{n}]", 60, from: seen[n])
  ensure_n('甲', 'expo01')
  # The other N's start-up mail (if any) is out once it has run a turn; give it time to arrive.
  sleep 5
  other_got = digests(other).drop(seen[other])
  several = refused(identity('m1'), 'ask-user', '示例数据要不要带上？')
  named = cli(identity('m1'), 'ask-user', '示例数据要不要带上？', '--change', change)
  # The store writer saves the question a moment after the reply.
  until_true('the named question is not saved') { registry.dig('decisions', named['decision_id']) }
  judge(:rq, {n_recovery: true, n_question: n_recovery.include?("- #{dn}: 暗色要不要跟随系统？ (options: 跟随系统 / 只手动)"),
              n_relayed: n_recovery.include?("- #{dk}: 开关放在哪一栏？ (options: 外观 / 通用)"),
              n_withdraw: n_recovery.include?("`withdraw dN <why>`"), k_recovery: true,
              k_assignment: k_recovery.include?("- #{change} plan 0"), k_question: k_recovery.include?("- #{dk}: "),
              other_none: other_got.none? { |digest| digest.include?('[NMK recovery for') },
              several_refused: several.include?('m1 owns several intent lines (dark-mode, legacy-line): add --change cN'),
              named_to_n: registry.dig('decisions', named['decision_id'], 'answerer') == n &&
                registry.dig('decisions', named['decision_id'], 'change_id') == change},
        ["#{n}: #{n_recovery.lines.map(&:strip).join(' ⏎ ')[0, 600]}",
         "#{k}: #{k_recovery.lines.last(3).map(&:strip).join(' ⏎ ')[0, 400]}",
         "#{other} after the restart: #{other_got.map { |d| d[0, 80] }.inspect}",
         "m1 without --change: #{several.strip.lines.first}", "m1 --change #{change}: #{named.to_json}"])
  quit
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
# 短路径：agent 的 Unix socket 路径有长度上限（SUN_LEN）。
@tmp = Dir.mktmpdir('gmm', '/tmp')
@socket = "gsdv-nmk-multi-#{Process.pid}"
@pane = 'nmk:0.0'
begin
  round_last(binary, fixture) if E2eCases.run?('last-command-recovery')
  round_questions(binary, fixture) if E2eCases.run?('question-recovery')
  if E2eCases.run?('fresh-intents')
    # r0. 全新工作区：第一条意图交给空着的 m1，第二条才新建 m2。
    site(File.join(@tmp, 'f'), binary, fixture)
    launch
    start_n('丙', 'dark01')
    first = submit_in_turn('dark01', '丙', '暗色开关').fetch('change_id')
    until_true("#{first} not saved") { registry.dig('changes', first, 'manager') }
    start_n('甲', 'expo01')
    second = submit_in_turn('expo01', '甲', '导出 CSV').fetch('change_id')
    until_true("#{second} not saved") { registry.dig('changes', second, 'manager') }
    judge(:r0, {first: registry.dig('changes', first, 'manager'), label: registry.dig('managers', 'm1'),
                intents: registry['intents'], second: registry.dig('changes', second, 'manager'),
                created: journal.select { |row| row['ev'] == 'manager_created' }.map { |row| row['manager'] }},
          ["managers: #{registry['managers'].to_json}", "routes: #{journal.select { |row| row['ev'] == 'route' }.to_json}"])
    quit
  end

  if E2eCases.run?('intent-routing')
    root = site(File.join(@tmp, 'r'), binary, fixture)
    launch

    # r1. 旧账本（按 step 分 N 的时代）：c1–c3 由甲的 step N 提交、归 m1、没有 intents；重启后逐个种入，乙的新提交归 m1。
    start_n('甲', 'expo01')
    n1 = "n-#{Xxh3.hex('shop-web')}-r001-p001-t001-expo01"
    quit
    store = JSON.parse(File.read(@store))
    nmk = store['workspaces'][0]['nmk']
    nmk.delete('intents')
    nmk['changes'] = (1..3).to_h do |i|
      ["c#{i}", {source_n: n1, manager: 'm1', kind: 'development', text: "旧的导出 #{i}", workers: [], results: {}}]
    end
    File.write(@store, store.to_json)
    launch
    until_true('intents not seeded') { registry['intents'] == {'export-csv' => 'm1'} }
    seeded = journal.select { |row| row['ev'] == 'intent_seeded' }
    rows = journal.size
    n2 = start_n('乙', 'expo02')
    c4 = submit_in_turn('expo02', '乙', '导出加列').fetch('change_id')
    route4 = until_true('route c4') { journal.drop(rows).find { |row| row['ev'] == 'route' && row['change'] == c4 } }
    until_true("#{c4} not saved") { registry.dig('changes', c4, 'intent') }
    judge(:r1, {intents: registry['intents'], seeded: seeded.map { |row| row['change'] }.sort,
                c4_manager: registry.dig('changes', c4, 'manager'), c4_intent: registry.dig('changes', c4, 'intent'),
                route_by: route4['by'], created_rows: journal.drop(rows).count { |row| row['ev'] == 'manager_created' }},
          ["intent_seeded rows: #{seeded.to_json}", "route #{c4}: #{route4.to_json}",
           "c1 ledger: #{registry.dig('changes', 'c1').slice('manager', 'intent').to_json}"])

    # r2. 丙提交 dark-mode 的 c5：新建 m2。
    n3 = start_n('丙', 'dark01')
    rows = journal.size
    reply5 = submit_in_turn('dark01', '丙', '暗色开关')
    c5 = reply5.fetch('change_id')
    m2 = identity('m2')
    submit5 = received('m2', "submit #{c5} development plan 0")
    until_true("#{c5} not saved") { registry.dig('managers', 'm2') && registry.dig('changes', c5, 'manager') }
    route5 = journal.drop(rows).find { |row| row['ev'] == 'route' && row['change'] == c5 }
    created5 = journal.drop(rows).find { |row| row['ev'] == 'manager_created' }
    judge(:r2, {manager: registry.dig('changes', c5, 'manager'), label: registry.dig('managers', 'm2'),
                intents: registry['intents'],
                route_row: route5.to_h.values_at('intent', 'manager', 'by') == %w[dark-mode m2 submit],
                created_row: created5.to_h.values_at('manager', 'intent', 'change') == ['m2', 'dark-mode', c5],
                submit_to_m2: submit5.include?('intent=dark-mode')},
          ["reply: #{reply5.to_json[0, 200]}", "route: #{route5.to_json}", "manager_created: #{created5.to_json}",
           "m2 digest: #{submit5.lines.first(2).map(&:strip).join(' ⏎ ')}"])

    # m1 的 K（c3）与 m2 的 K（c5）；k2 问 m2 一个问题。
    m1 = identity('m1')
    k1 = cli(m1, 'dispatch', 'c3', '实现 c3', '--plan', '0').fetch('worker_id')
    received(k1, 'assignment c3 plan 0')
    k2 = cli(m2, 'dispatch', c5, '实现暗色开关', '--plan', '0').fetch('worker_id')
    received(k2, "assignment #{c5} plan 0")
    q1 = cli(identity(k2), 'ask', c5, '开关放在哪一栏？', '--plan', '0').fetch('question_id')

    # r3. m1 对 m2 的 c5 的命令一律被拒。
    belongs = "#{c5} belongs to m2"
    out = {dispatch: refused(m1, 'dispatch', c5, '我来做', '--plan', '0'),
           answer: refused(m1, 'answer', q1, '左栏'),
           block: refused(m1, 'block', c5, '等等', '--user'),
           tell: refused(m1, 'tell', k1, '顺便看看', '--change', c5),
           show: refused(m1, 'show', c5)}
    judge(:r3, out.transform_values { |text| text.include?(belongs) },
          out.map { |cmd, text| "m1 #{cmd}: #{text.strip.lines.first}" })

    # r4. m2 不能用 m1 的 K。
    out = {tell: refused(m2, 'tell', k1, '帮个忙')}
    judge(:r4, out.transform_values { |text| text.include?("#{k1} belongs to m1") },
          out.map { |cmd, text| "m2 #{cmd} #{k1}: #{text.strip.lines.first}" })

    # r5. k1 在 c3 的树里改 src/settings/theme.rs；丁提交 c6，m2 派工时 gsdv 只用 m2 的 K。
    tree1 = until_true('c3 tree') { t = registry.dig('worktrees', k1).to_h; t['path'] if t['change'] == 'c3' }
    File.write(File.join(tree1, 'src', 'settings', 'theme.rs'), "pub const THEME: &str = \"dark\";\n")
    git(tree1, 'commit', '-q', '-am', 'c3 theme')
    n4 = start_n('丁', 'dark02')
    c6 = submit_in_turn('dark02', '丁', '配色跟随系统').fetch('change_id')
    submit6 = received('m2', "submit #{c6} development plan 0")
    reply6 = cli(m2, 'dispatch', c6, '配色跟随系统', '--plan', '0')
    k6 = reply6['worker_id']
    own = !k6.nil? && k6 != k1 && until_true("#{k6} not in the ledger") { registry.dig('workers', k6) } &&
          registry.dig('workers', k6, 'manager') == 'm2'
    judge(:r5, {own_k: !!own},
          ["m2 dispatch c6: #{reply6.to_json[0, 200]}", "workers: #{registry['workers'].transform_values { |k| k['manager'] }}"])

    # r6. 戊、己（没有意图）提交：挂起，app 的 N 的信箱里一条，用户的列表里没有。
    n5 = start_n('戊', 'misc01')
    reply7 = submit_in_turn('misc01', '戊', '修一个小问题')
    c7 = reply7.fetch('change_id')
    n6 = start_n('己', 'misc02')
    reply8 = submit_in_turn('misc02', '己', '再修一个')
    c8 = reply8.fetch('change_id')
    until_true('holds not saved') { [c7, c8].all? { |c| registry.dig('changes', c, 'blocks').to_a.any? { |b| b.dig('action', 'route') } } }
    # The anchor has no intent: its N is the workspace N.
    np = identity('n-ws', 40).fetch('GSDV_AGENT_ID')
    line6 = "shop-web#p001 没有意图：#{c7}、#{c8} 在等"
    inbox6 = until_true('the intent item is not in the anchor N inbox') do
      items = cli(identity(np), 'show').fetch('inbox')
      items if items.any? { |item| item['description'] == line6 }
    end
    anchors = [c7, c8].map { |c| registry.dig('changes', c, 'blocks').to_a.map { |b| b.dig('action', 'route', 'anchor') }.first }
    judge(:r6, {managers: [c7, c8].map { |c| registry.dig('changes', c, 'manager') }, anchors: anchors,
                reply_anchor: reply8.dig('held', 'anchor'), inbox_item: !inbox6.nil?,
                in_user_list: screen.include?('没有意图'), sources_listed: in_reply_list?('戊') || in_reply_list?('己'),
                anchor_n: np},
          ["reply #{c8}: #{reply8.to_json[0, 400]}", "anchor inbox: #{inbox6.to_json[0, 300]}",
           "#{c7} blocks: #{registry.dig('changes', c7, 'blocks').to_json}", "anchor N #{np}"])

    # r6i. 用户打开过的 N 空闲过 park_after 也不停；没有意图的 app 收到的 report 进工作区 N。
    sleep 8
    opened = [n2, n3, n5].uniq
    seen_np = digests(np).size
    report = cli(m1, 'report', c4, 'shop-web#p001', '导出列名和 app 的术语表不一致').fetch('decision_id')
    got = received(np, "report #{report} from m1", 30, from: seen_np)
    judge(:r6i, {opened_alive: opened.all? { |n| alive?(n) },
                 opened_stops: journal.count { |row| row['ev'] == 'stop' && opened.include?(row['agent']) },
                 report: !got.nil?},
          ["opened: #{opened}", "digest: #{got.to_s.lines.first(3).map(&:strip).join(' ⏎ ')}"])

    # r7. 戊 N amend c7：立即生效，没有 M 收到，c7 仍挂起。
    rows = journal.size
    amended = cli(identity(n5), 'amend', c7, '--invalidates', '戊 case', '补充：顺手把日志级别调低')
    until_true("#{c7} not amended") { registry.dig('changes', c7, 'amendments').to_a.size == 1 }
    sleep 1
    judge(:r7, {immediate: !amended.key?('pending'), amended_plan: registry.dig('changes', c7, 'amendments').to_a.size,
                mail_to_m: journal.drop(rows).count { |row| row['ev'] == 'mail' && row['agent'].to_s.match?(/\A(m\d+)?\z/) && row['head'].to_s.include?(c7) },
                still_held: registry.dig('changes', c7, 'manager') == '' && registry.dig('changes', c7, 'blocks').to_a.any? { |b| b.dig('action', 'route') },
                continue_rows: journal.drop(rows).count { |row| %w[continue auto_continue].include?(row['ev']) }},
          ["amend reply: #{amended.to_json[0, 200]}"])

    # r8. 重启：路由、意图、挂起都还在，用户的列表里仍没有它。
    restart
    sleep 3
    judge(:r8, {intents: registry['intents'], managers: registry['managers'].keys.sort,
                held: registry['changes'].select { |_, c| c['blocks'].to_a.any? { |b| b.dig('action', 'route') } }.keys,
                in_user_list: screen.include?('没有意图')},
          ["managers: #{registry['managers'].to_json}"])

    # r9. 工作区 N 自己起意图名并写进文档（立即提交）：c7 c8 交给 m3。重启后它读过那一条、不再被自动启动准备时，
    # 用户从菜单启动它。
    started = Timeout.timeout(15) { sleep 0.1 until File.size?(prefix('n-ws') + '.json'); true } rescue false
    row_menu('戊', 'Start agent') unless started
    np = identity('n-ws', 40).fetch('GSDV_AGENT_ID')
    old_file = File.join(root, 'edit-old.md')
    new_file = File.join(root, 'edit-new.md')
    File.write(old_file, '项目说明。')
    File.write(new_file, "意图：misc-fix\n项目说明。")
    File.delete(prefix(np) + '.ran') rescue nil
    rows = journal.size
    publish_trigger(prefix(np) + '.run', ['spec', 'edit', 'shop-web#p001', '--old-file', old_file, '--new-file', new_file,
                                          '--why', '没有意图的小修归到 misc-fix'].to_json)
    ran = until_true('spec edit did not run') { JSON.parse(File.read(prefix(np) + '.ran')) if File.size?(prefix(np) + '.ran') }
    committed = (JSON.parse(ran['out']) rescue {})
    until_true("#{c7} not routed") { registry.dig('changes', c7, 'manager') == 'm3' && registry.dig('changes', c8, 'manager') == 'm3' }
    submit7 = received('m3', "submit #{c7} development plan 1")
    told = until_true('the misc-fix N was not told', 30) do
      [c7, c8].all? do |c|
        journal.drop(rows).any? { |row| row['ev'] == 'mail' && row['agent'] == 'n-i-misc-fix' && row['head'].to_s.include?("#{c} 已按意图 misc-fix 交给 m3") }
      end
    end
    routes = journal.drop(rows).select { |row| row['ev'] == 'route' && row['by'] == 'load' }
    feed = registry['doc_changes'].to_a.last.to_h
    judge(:r9, {committed: ran['status'].zero? && committed['commit'].is_a?(String),
                feed_row: feed['n'] == np && feed['why'] == '没有意图的小修归到 misc-fix' && feed['commit'] == committed['commit'],
                managers: [c7, c8].map { |c| registry.dig('changes', c, 'manager') },
                intents: [c7, c8].map { |c| registry.dig('changes', c, 'intent') }, load_routes: routes.map { |row| row['change'] },
                created_m3: journal.drop(rows).any? { |row| row['ev'] == 'manager_created' && row['manager'] == 'm3' },
                blocks: [c7, c8].map { |c| registry.dig('changes', c, 'blocks').to_a }, told: told,
                submit_plan1_amend: submit7.include?('intent=misc-fix') && submit7.include?('补充：顺手把日志级别调低'),
                label: registry.dig('managers', 'm3')},
          ["spec edit: #{ran['out'].to_s.strip[0, 200]}", "feed row: #{feed.to_json[0, 300]}",
           "routes: #{routes.to_json}", "m3 digest: #{submit7.lines.first(5).map(&:strip).join(' ⏎ ')}"])

    # r10. 丙 丁取消 c5 c6：m2 空闲后停下；丙再提交，m2 续上。
    present('丙', n3)
    cli(identity(n3), 'cancel', c5, '换方案')
    present('丁', n4)
    cli(identity(n4), 'cancel', c6, '不做了')
    stop = until_true('m2 did not stop', 60) { journal.find { |row| row['ev'] == 'stop' && row['agent'] == 'm2' && row['reason'] } }
    until_true('m2 process still alive') { !alive?('m2') }
    dead = !alive?('m2')
    rows = journal.size
    seen = digests('m2').size
    sessions = File.readlines(prefix('m2') + '.sessions').size
    File.delete(prefix('m2') + '.json') rescue nil
    c9 = submit_in_turn('dark01', '丙', '暗色开关第二版').fetch('change_id')
    submit9 = received('m2', "submit #{c9} development plan 0", 30, from: seen)
    start = journal.drop(rows).find { |row| row['ev'] == 'start' && row['agent'] == 'm2' }
    session = JSON.parse(File.readlines(prefix('m2') + '.sessions').drop(sessions).first.to_s) rescue {}
    judge(:r10, {stopped: !stop.nil?, reason: stop['reason'], dead: dead, restarted: !start.nil?,
                 resumed_session: session['resumed'] == true, submit: submit9.include?('intent=dark-mode')},
          ["stop row: #{stop.to_json}", "start row: #{start.to_json}", "session: #{session.to_json}"])

    # r11. 暂停（M1 记为暂停的 M），在 M2 的 tab 上确认恢复。
    row_menu('甲', 'Pause workspace')
    paused = until_true('not paused') { registry['environment_pause'] }
    # The pause clears the stall rows above the M tabs (K2 / K3 [Restart]) and moves the tabs up:
    # click once the paused view is drawn, or the click lands on the row a K card moved into.
    until_true('the paused view was not drawn') { t = screen; t.include?('[Confirm recovery]') && !t.include?('[Restart]') }
    click_text('M2 ·')
    # M1's tab shows the same button: wait until the M2 tab is the one open (its Ks listed, M1's
    # gone), so the click below confirms on M2.
    ks = registry['workers'].to_h.group_by { |_, w| w['manager'] }.transform_values { |list| list.map { |id, _| "· #{id.upcase}" } }
    listed = ->(text, cards) { cards.to_a.any? { |card| text.lines.any? { |line| line.start_with?(card + ' ') || line.strip == card } } }
    until_true('no recovery button on M2') do
      t = screen
      t.include?('[Confirm recovery]') && listed.(t, ks['m2']) && !listed.(t, ks['m1'])
    end
    on_m2 = screen.include?('[Confirm recovery]')
    click_text('[Confirm recovery]')
    resumed = until_true('not resumed') { registry['environment_pause'].nil? }
    judge(:r11, {paused_by: paused['manager'], recover_on_m2: on_m2, resumed: resumed},
          ["pause: #{paused.slice('manager', 'reported_by', 'reason').to_json}",
           "resume row: #{journal.reverse.find { |row| row['ev'] == 'resume' }.to_json}"])
  end
  puts 'PASS all rows'
ensure
  unless @keep
    E2eCleanup.stop_tmux(@socket)
    E2eCleanup.remove_dir(@tmp)
  end
end
RUBY
