#!/bin/sh
# NMK 一条意图线一个 M：gsdv 从文档读出变更的意图，按台账 `intents` 交给该意图的 M（第一次见到就新建），
# 没有意图的变更挂起等意图（每个锚点在锚点 N 的信箱里一条，N 自己起意图名写进文档）；在真实 TUI、私有 tmux server、隔离 HOME /
# GSDV_STORE_PATH 与桩 provider（nmk_provider.rb）下逐行论证。
#
# 夹具：仓库 shop-web（main），project app 没有意图，task「功能」六个 step：甲 乙 正文写 `意图：export-csv`，
# 丙 丁 写 `意图：dark-mode`（丁的正文提到 src/settings/theme.rs），戊 己 没写。锚点是 shop-web#p001（app）。
#
# 每一行打印 OBSERVED 与证据，再和 EXPECT 表比较（PASS rN）：
# r0  全新工作区（另一套现场）：第一条意图 dark-mode（丙提交）交给还空着的 m1（intents dark-mode → m1，
#     managers m1 = dark-mode，没有 manager_created），TUI 的 tab 显示「M1 · dark-…」；第二条意图 export-csv
#     （甲提交）才新建 m2。
# r1  旧账本：store 里 c1–c3（甲，m1，没有 intents）加载后逐个种入 export-csv → m1（intent_seeded × 3）；
#     乙提交 export-csv 的 c4 交给 m1（route by submit，没有 manager_created）。
# r2  丙提交 c5：新建 m2（managers m2 = dark-mode，intents dark-mode → m2），journal route + manager_created；
#     TUI 的 M tab 显示「M2 · dark-…」（窄列里意图名被截断）；m2 收到 submit c5 … intent=dark-mode。
# r3  m1 对 c5 的 dispatch / answer / block / tell / show 一律被拒：「c5 belongs to m2」。
# r4  m2 dispatch / tell m1 的 k1 被拒：「k1 belongs to m1」。
# r5  k1（m1，c3）的树改了 src/settings/theme.rs；丁提交 c6：m2 的 K 画像在途冲突行写「c3 … k1（属 m1：…）」。
# r6  戊提交 c7、己提交 c8：都没有 M（manager ""，Route 挂起，回复 held.anchor shop-web#p001）；app 的 N 被启动准备，
#     它的 `show` inbox 里一条「shop-web#p001 没有意图：c7、c8 在等」；用户的列表里没有它，戊 己 也不在。
# r6i app 的 N 是 gsdv 准备启动的（用户没打开），空闲过 park_after、信箱空了就停下（stop reason "idle"，会话保留）；
#     用户打开过的 乙 丙 丁 戊 己 的 N 一直在跑。m1 report 给 shop-web#p001：它的信箱有了新的一项，gsdv 以同一个
#     会话把它准备启动，它收到这条 report。
# r7  戊 N amend c7：立即生效（plan 1），没有信投给任何 M，c7 仍挂起。
# r8  重启：managers、intents、c7 c8 的 Route 挂起都还在，用户的列表里仍没有它。
# r9  app 的 N（用户没来）自己起意图名，`spec edit --why` 写 `意图：misc-fix`，立即提交（文档变更流多一行）：规格加载后
#     c7 c8 交给新建的 m3（route by load × 2 + manager_created），挂起消失，戊 己 被告知；m3 的 submit c7 是 plan 1
#     并带着 amend。
# r10 丙 丁取消 c5 c6：m2 没有未完成变更、空闲过 park_after 后停下（stop reason "no open change"，会话保留）；
#     丙再提交 c9：m2 续上同一个会话并收到 submit c9。
# r11 暂停工作区（M1 记为暂停的 M），切到 M2 的 tab：那里也有 [Confirm recovery]，点它恢复。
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
require File.expand_path('tests/e2e/fixtures/nmk_why.rb')
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')
require File.expand_path('tests/e2e/fixtures/nmk_attend.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')

# 每一行的期望。键是该行观察到的事实。示例：EXPECT[:r2][:manager] -> 'm2'。
EXPECT = {
  r0: {first: 'm1', label: 'dark-mode', tab: true, intents: {'dark-mode' => 'm1', 'export-csv' => 'm2'},
       second: 'm2', created: ['m2']},
  r1: {intents: {'export-csv' => 'm1'}, seeded: %w[c1 c2 c3], c4_manager: 'm1', c4_intent: 'export-csv',
       route_by: 'submit', created_rows: 0},
  r2: {manager: 'm2', label: 'dark-mode', intents: {'dark-mode' => 'm2', 'export-csv' => 'm1'},
       route_row: true, created_row: true, tab: true, submit_to_m2: true},
  r3: {dispatch: true, answer: true, block: true, tell: true, show: true},
  r4: {dispatch: true, tell: true},
  r5: {conflict: true},
  r6: {managers: ['', ''], anchors: ['shop-web#p001', 'shop-web#p001'], reply_anchor: 'shop-web#p001',
       inbox_item: true, in_user_list: false, sources_listed: false, anchor_prepared: true},
  r7: {immediate: true, amended_plan: 1, mail_to_m: 0, still_held: true, continue_rows: 0},
  r6i: {stopped: true, reason: 'idle', dead: true, quiet: true, opened_alive: true, opened_stops: 0, restarted: true,
        resumed_session: true, report: true},
  r8: {intents: {'dark-mode' => 'm2', 'export-csv' => 'm1'}, managers: %w[m1 m2], held: %w[c7 c8], in_user_list: false},
  r9: {committed: true, feed_row: true, managers: %w[m3 m3], intents: %w[misc-fix misc-fix], load_routes: %w[c7 c8],
       created_m3: true, blocks: [[], []], told: true, submit_plan1_amend: true, label: 'misc-fix'},
  r10: {stopped: true, reason: 'no open change', dead: true, restarted: true, resumed_session: true, submit: true},
  r11: {paused_by: 'm1', recover_on_m2: true, resumed: true},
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

# 点屏幕上第一处 text。示例：click_text('M2 · dark-')。
def click_text(text)
  frame = until_true("missing #{text}") { now = screen; now if now.include?(text) }
  row = frame.lines.index { |line| line.include?(text) }
  click_at(row, column(frame.lines[row], text) + 2)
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

# fixture 记录的、ID 以 -<suffix> 结尾的 agent 环境。示例：agent_ending('misc01')。
def agent_ending(suffix, seconds = 30)
  until_true("agent -#{suffix} did not start", seconds) do
    Dir.glob(File.join(@log, '*.json')).filter_map { |f| JSON.parse(File.read(f)) rescue nil }
       .find { |env| env['GSDV_AGENT_ID'].to_s.end_with?("-#{suffix}") }
  end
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

# 在 step N 的终端里说一句话，fixture 在这一轮（用户开启）里跑 `gsdv nmk submit development TEXT`。
# 示例：submit_in_turn('dark01', '丙', '暗色开关') -> 回复 {"change_id"=>"c5", …}。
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
  JSON.parse(ran['out'])
end

# 启动一个 step 的 N（还没在跑时）并返回它的 ID。示例：start_n('戊', 'misc01') -> "n-…-misc01"。
def start_n(title, step)
  row_menu(title, 'Start agent')
  agent_ending(step).fetch('GSDV_AGENT_ID')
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

# 一个仓库：root.md 声明目标分支、一个 project、一个 task 文件、src/settings/theme.rs；根上是通用 Suite
# 夹具。示例：make_repo(dir, 'main', text, cases)。
def make_repo(dir, branch, task, cases)
  folder = File.join(dir, 'gsdv-spec', 'ps', 'p001.app')
  FileUtils.mkdir_p([folder, File.join(dir, 'src', 'settings')])
  File.write(File.join(dir, 'gsdv-spec', 'r001.root.md'), "# #{File.basename(dir)}\n\n目标分支：#{branch}\n")
  File.write(File.join(folder, 'root.md'), "# app\n\n项目说明。\n")
  File.write(File.join(folder, 't001.task-feature.md'), task)
  File.write(File.join(dir, 'src', 'settings', 'theme.rs'), "pub const THEME: &str = \"light\";\n")
  File.write(File.join(dir, 'Makefile'), ".PHONY: nmk-catalog nmk-run\nnmk-catalog:\n\t@exec ruby suite.rb catalog\nnmk-run:\n\t@exec ruby suite.rb run\n")
  File.write(File.join(dir, 'suite.rb'), <<~SUITE)
    require 'json'
    cases = #{cases.to_json}
    if ARGV.first == 'catalog'
      puts JSON.generate(suites: cases.map { |c| {name: "s" + c.split('/').first, cases: [c]} })
    else
      id = ENV.fetch('NMK_SUITE').delete_prefix('s')
      puts JSON.generate(cases: cases.select { |c| c.start_with?(id + '/') }.to_h { |c| [c, {status: 'passed'}] })
    end
  SUITE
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
  tmux('send-keys', '-t', 'nmk:0.0', 'C-q')
  until_true('gsdv did not quit', 30) do
    Process.kill(0, pid)
    false
  rescue Errno::ESRCH
    true
  end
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
  make_repo(shop, 'main', "# feature\n\n功能。\n\n" + steps.map { |id, info| step.(id, info) }.join,
            steps.keys.map { |id| "#{id}/c#{id[-3..]}" })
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

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
# 短路径：agent 的 Unix socket 路径有长度上限（SUN_LEN）。
@tmp = Dir.mktmpdir('gmm', '/tmp')
@socket = "gsdv-nmk-multi-#{Process.pid}"
@pane = 'nmk:0.0'
begin
  # r0. 全新工作区：第一条意图交给空着的 m1，第二条才新建 m2。
  site(File.join(@tmp, 'f'), binary, fixture)
  launch
  start_n('丙', 'dark01')
  first = submit_in_turn('dark01', '丙', '暗色开关').fetch('change_id')
  until_true("#{first} not saved") { registry.dig('changes', first, 'manager') }
  tab0 = until_true('M1 tab') { screen.include?('M1 · dark-') }
  start_n('甲', 'expo01')
  second = submit_in_turn('expo01', '甲', '导出 CSV').fetch('change_id')
  until_true("#{second} not saved") { registry.dig('changes', second, 'manager') }
  judge(:r0, {first: registry.dig('changes', first, 'manager'), label: registry.dig('managers', 'm1'), tab: tab0,
              intents: registry['intents'], second: registry.dig('changes', second, 'manager'),
              created: journal.select { |row| row['ev'] == 'manager_created' }.map { |row| row['manager'] }},
        ["managers: #{registry['managers'].to_json}", "routes: #{journal.select { |row| row['ev'] == 'route' }.to_json}",
         "screen tab row: #{screen.lines.find { |line| line.include?('M1 ·') }.to_s.strip[0, 160]}"])
  quit

  root = site(File.join(@tmp, 'r'), binary, fixture)
  launch

  # r1. 旧账本：c1–c3 由甲 N 提交、归 m1、没有 intents；重启后逐个种入，乙的新提交归 m1。
  n1 = start_n('甲', 'expo01')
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
  tab = until_true('M2 tab') { screen.include?('M2 · dark-') }
  judge(:r2, {manager: registry.dig('changes', c5, 'manager'), label: registry.dig('managers', 'm2'),
              intents: registry['intents'],
              route_row: route5.to_h.values_at('intent', 'manager', 'by') == %w[dark-mode m2 submit],
              created_row: created5.to_h.values_at('manager', 'intent', 'change') == ['m2', 'dark-mode', c5],
              tab: tab, submit_to_m2: submit5.include?('intent=dark-mode')},
        ["reply: #{reply5.to_json[0, 200]}", "route: #{route5.to_json}", "manager_created: #{created5.to_json}",
         "m2 digest: #{submit5.lines.first(2).map(&:strip).join(' ⏎ ')}",
         "screen tab row: #{screen.lines.find { |line| line.include?('M2 · dark-') }.to_s.strip[0, 160]}"])

  # m1 的 K（c3）与 m2 的 K（c5）；k2 问 m2 一个问题。
  m1 = identity('m1')
  k1 = cli(m1, 'dispatch', 'c3', '实现 c3', '--plan', '0', '--new').fetch('worker_id')
  received(k1, 'assignment c3 plan 0')
  k2 = cli(m2, 'dispatch', c5, '实现暗色开关', '--plan', '0', '--new').fetch('worker_id')
  received(k2, "assignment #{c5} plan 0")
  q1 = cli(identity(k2), 'ask', c5, '开关放在哪一栏？', '--plan', '0').fetch('question_id')

  # r3. m1 对 m2 的 c5 的命令一律被拒。
  belongs = "#{c5} belongs to m2"
  out = {dispatch: refused(m1, 'dispatch', c5, '我来做', '--plan', '0', '--new'),
         answer: refused(m1, 'answer', q1, '左栏'),
         block: refused(m1, 'block', c5, '等等', '--user'),
         tell: refused(m1, 'tell', k1, '顺便看看', '--change', c5),
         show: refused(m1, 'show', c5)}
  judge(:r3, out.transform_values { |text| text.include?(belongs) },
        out.map { |cmd, text| "m1 #{cmd}: #{text.strip.lines.first}" })

  # r4. m2 不能用 m1 的 K。
  out = {dispatch: refused(m2, 'dispatch', c5, '换人', '--plan', '0', '--to', k1),
         tell: refused(m2, 'tell', k1, '帮个忙')}
  judge(:r4, out.transform_values { |text| text.include?("#{k1} belongs to m1") },
        out.map { |cmd, text| "m2 #{cmd} #{k1}: #{text.strip.lines.first}" })

  # r5. k1 在 c3 的树里改 src/settings/theme.rs；丁提交 c6，m2 的 K 画像标出 m1 的 c3。
  tree1 = until_true('c3 tree') { t = registry.dig('worktrees', k1).to_h; t['path'] if t['change'] == 'c3' }
  File.write(File.join(tree1, 'src', 'settings', 'theme.rs'), "pub const THEME: &str = \"dark\";\n")
  git(tree1, 'commit', '-q', '-am', 'c3 theme')
  n4 = start_n('丁', 'dark02')
  c6 = submit_in_turn('dark02', '丁', '配色跟随系统').fetch('change_id')
  submit6 = received('m2', "submit #{c6} development plan 0")
  conflict = submit6.lines.find { |line| line.include?('c3 · ') }
  judge(:r5, {conflict: conflict.to_s.include?("#{k1}（属 m1：不能派给它的 K，合入按集成顺序等待）")},
        ["m2 portrait conflicts: #{submit6.lines.drop_while { |l| !l.start_with?('在途冲突') }.first(3).map(&:strip).join(' ⏎ ')}"])

  # r6. 戊、己（没有意图）提交：挂起，app 的 N 的信箱里一条，用户的列表里没有。
  n5 = start_n('戊', 'misc01')
  reply7 = submit_in_turn('misc01', '戊', '修一个小问题')
  c7 = reply7.fetch('change_id')
  n6 = start_n('己', 'misc02')
  reply8 = submit_in_turn('misc02', '己', '再修一个')
  c8 = reply8.fetch('change_id')
  until_true('holds not saved') { [c7, c8].all? { |c| registry.dig('changes', c, 'blocks').to_a.any? { |b| b.dig('action', 'route') } } }
  np = agent_ending('p001', 40).fetch('GSDV_AGENT_ID')
  line6 = "shop-web#p001 没有意图：#{c7}、#{c8} 在等"
  inbox6 = until_true('the intent item is not in the anchor N inbox') do
    items = cli(identity(np), 'show').fetch('inbox')
    items if items.any? { |item| item['description'] == line6 }
  end
  anchors = [c7, c8].map { |c| registry.dig('changes', c, 'blocks').to_a.map { |b| b.dig('action', 'route', 'anchor') }.first }
  judge(:r6, {managers: [c7, c8].map { |c| registry.dig('changes', c, 'manager') }, anchors: anchors,
              reply_anchor: reply8.dig('held', 'anchor'), inbox_item: !inbox6.nil?,
              in_user_list: screen.include?('没有意图'), sources_listed: in_reply_list?('戊') || in_reply_list?('己'),
              anchor_prepared: journal.any? { |row| row['ev'] == 'prepare' && row['agent'] == np && row['state'] == 'started' }},
        ["reply #{c8}: #{reply8.to_json[0, 400]}", "anchor inbox: #{inbox6.to_json[0, 300]}",
         "#{c7} blocks: #{registry.dig('changes', c7, 'blocks').to_json}", "anchor N #{np}"])

  # r6i. gsdv 准备启动的 app N 空闲后停下，用户打开过的 N 不停；它的信箱有新的一项时以同一个会话再准备启动。
  stop_np = until_true('the prepared app N did not stop', 60) { journal.find { |row| row['ev'] == 'stop' && row['agent'] == np } }
  until_true('the prepared app N is still alive') { !alive?(np) }
  dead_np = !alive?(np)
  sleep 2
  # Stopped means stopped: nothing prepares it again until its inbox has something new.
  quiet = journal.drop(journal.index(stop_np) + 1).none? { |row| row['ev'] == 'start' && row['agent'] == np }
  opened = [n2, n3, n4, n5, n6]
  rows = journal.size
  seen_np = digests(np).size
  sessions_np = File.readlines(prefix(np) + '.sessions').size
  File.delete(prefix(np) + '.json') rescue nil
  report = cli(m1, 'report', c4, 'shop-web#p001', '导出列名和 app 的术语表不一致').fetch('decision_id')
  got = received(np, "report #{report} from m1", 30, from: seen_np)
  start_np = journal.drop(rows).find { |row| row['ev'] == 'start' && row['agent'] == np }
  session_np = JSON.parse(File.readlines(prefix(np) + '.sessions').drop(sessions_np).first.to_s) rescue {}
  judge(:r6i, {stopped: !stop_np.nil?, reason: stop_np['reason'], dead: dead_np, quiet: quiet, opened_alive: opened.all? { |n| alive?(n) },
               opened_stops: journal.count { |row| row['ev'] == 'stop' && opened.include?(row['agent']) },
               restarted: !start_np.nil?, resumed_session: session_np['resumed'] == true, report: !got.nil?},
        ["stop row: #{stop_np.to_json}", "start row: #{start_np.to_json}", "session: #{session_np.to_json}",
         "digest: #{got.to_s.lines.first(3).map(&:strip).join(' ⏎ ')}"])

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

  # r9. app 的 N 自己起意图名并写进文档（立即提交）：c7 c8 交给 m3。重启后它读过那一条，不再被自动启动准备时，
  # 用户从菜单启动它。
  started = Timeout.timeout(15) { sleep 0.1 until Dir.glob(File.join(@log, '*.json')).any? { |f| (JSON.parse(File.read(f))['GSDV_AGENT_ID'].to_s.end_with?('-p001') rescue false) }; true } rescue false
  row_menu('app', 'Start agent') unless started
  np = agent_ending('p001', 40).fetch('GSDV_AGENT_ID')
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
  told = until_true('戊 己 were not told', 30) do
    [n5, n6].zip([c7, c8]).all? do |n, c|
      journal.drop(rows).any? { |row| row['ev'] == 'mail' && row['agent'] == n && row['head'].to_s.include?("#{c} 已按意图 misc-fix 交给 m3") }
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
  click_text('M2 ·')
  until_true('no recovery button on M2') { screen.include?('[Confirm recovery]') }
  on_m2 = screen.include?('[Confirm recovery]')
  click_text('[Confirm recovery]')
  resumed = until_true('not resumed') { registry['environment_pause'].nil? }
  judge(:r11, {paused_by: paused['manager'], recover_on_m2: on_m2, resumed: resumed},
        ["pause: #{paused.slice('manager', 'reported_by', 'reason').to_json}",
         "resume row: #{journal.reverse.find { |row| row['ev'] == 'resume' }.to_json}"])
  puts 'PASS all rows'
ensure
  unless @keep
    E2eCleanup.stop_tmux(@socket)
    E2eCleanup.remove_dir(@tmp)
  end
end
RUBY
