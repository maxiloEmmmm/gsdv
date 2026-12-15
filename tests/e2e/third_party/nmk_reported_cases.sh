#!/bin/sh
# NMK 演示：前端 UI 的验收由 LLM 驱动运行中的应用完成（CDP、工作区 skill），没有测试脚本产物时，
# Suite 门槛怎么对待这些 case。复现用户机器上的现场，只观察并断言当前行为（CURRENT 表）；修复之后把
# CURRENT 表里对应的期望翻成新行为即可。
#
# 现场：多仓库工作区，仓库 app-download-ui（规格分支 release/1.0.0，没有 Makefile / nmk-catalog），
# step「独立入口」（c15，K k5）三个只能由 LLM 在界面上验收的 case：独立打开与重开、双入口与取消、账号与设备隔离。
# 陪衬仓库 app-api（main，有 Makefile，Suite `backend` 声明并通过后端 case）：混合 step「回归」（d5f1f4，
# 一个后端 case + 两个 UI case，c16，K k6）与没有验证段的 step「接口说明」（c17，K k7）。
# ID 对齐：台账预置已合入的历史变更 c1..c14 与空闲的 k1..k5（c15 用 `--to k5`，之后 `--new` 依次给 k6、k7）。
#
# 论证（每点打印 OBSERVED 与 PASS(CURRENT)）：
# 1. 仓库没有 Makefile：k5 `result c15` -> gate queued；nmk-catalog 不存在时的判定、阻塞项、谁收到什么。
# 2. k5 在分支里加了 Makefile，Catalog 不声明这三个 case：再 `result` -> 全部 missing，回到 k5。
# 3. 混合 step：后端 case 声明且通过、UI case 没人声明 -> 整体 missing，回到 k6（逐 case 判定）。
# 4. 没有验证段的 step：N 的 `submit development` 直接被拒；提交后规格分支上的验证段被删掉时，
#    k7 的门槛 -> missing（step has no committed verification cases），回到 k7。
# 5. K 今天没法逐 case 报结论：`result … --case X=passed` 被拒（未知选项）。
# 运行在私有 tmux server 与隔离 HOME / GSDV_STORE_PATH 下，结束时清理（NMK_LC_KEEP=1 失败时保留现场）。
# 示例：sh tests/e2e/third_party/nmk_llm_cases.sh [gsdv 二进制]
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

# 三个只能在界面上验收的 case（独立入口）。
UI_CASES = %w[dlen01/op01 dlen01/du02 dlen01/is03].freeze
# 「没有 Suite 声明」的判定说明。
NO_SUITE = 'no Suite in the Catalog declares this case'

# 每一点在当前 master 上的期望（修复后翻这张表）。键是各点观察到的事实，值是当前行为。
# 示例：CURRENT[:p2][:verdict] -> 'missing'（没有 Suite 声明的 UI case 挡住交付）。
CURRENT = {
  # 1. 没有 Makefile：nmk-catalog 跑不出结果 -> invalid（自动重跑一次），不逐 case 判定；
  #    run 被挂成阻塞项交给用户（c15 的 N 收到阻塞通知），k5 与 m1 收到「held」，k5 不收到失败回退；
  #    交付没有记录，N 收不到交付。
  p1: {gate: 'queued', verdict: 'invalid', attempts: 2, case_verdicts: {}, catalog_error: true,
       suite_block: true, k5_told_held: true, k5_told_failed: false, m1_told_held: true,
       n_told_block: true, pending_row: true, n_got_delivery: false, delivery_recorded: false, probe: 'invalid'},
  # 2. Makefile 在，Catalog 不声明这三个 case：全部 missing，回到 k5；阻塞项撤掉，N 收不到交付。
  p2: {gate: 'queued', verdict: 'missing', case_verdicts: UI_CASES.to_h { |c| [c, ['missing', NO_SUITE]] },
       k5_told_failed: true, suite_block: false, n_got_delivery: false, delivery_recorded: false},
  # 3. 混合 step：后端 passed，两个 UI case missing，整体 missing，回到 k6；自测 run 同样 missing。
  p3: {gate: 'queued', verdict: 'missing',
       case_verdicts: {'d5f1f4/bk01' => ['passed', ''], 'd5f1f4/ui01' => ['missing', NO_SUITE],
                       'd5f1f4/ui02' => ['missing', NO_SUITE]},
       k6_told_failed: true, n_got_delivery: false, delivery_recorded: false, probe: 'missing'},
  # 4. 没有验证段：N 提交开发就被拒；提交后验证段被删掉时门槛 missing（step has no committed
  #    verification cases），回到 k7。
  p4: {submit_refused: true,
       submit_error: 'gsdv nmk: step apdc01 has no committed verification cases; add them with spec edit',
       gate: 'queued', verdict: 'missing', detail: 'step has no committed verification cases', case_verdicts: {},
       k7_told_failed: true, n_got_delivery: false, delivery_recorded: false},
  # 5. result 不接受 --case：未知选项被拒，只认 --plan；run 同样。
  p5: {result_rejected: true, result_error: 'gsdv nmk: unexpected arguments ["--case", "dlen01/op01=passed"]; allowed flags: --plan',
       run_rejected: true},
}.freeze

# 打印屏幕并结束（NMK_LC_KEEP=1 时保留 tmux 与临时目录）。示例：fail('x')。
def fail(message)
  screen = (Open3.capture2('tmux', '-L', @socket, 'capture-pane', '-p', '-t', 'nmk:0.0').first rescue '')
  @keep = ENV['NMK_LC_KEEP'] == '1'
  warn "kept: socket #{@socket}, dir #{@tmp}" if @keep
  abort "FAIL: #{message}\nscreen:\n#{screen}"
end

# 打印一点的观察结果，并与 CURRENT 表比较。示例：judge(:p1, {verdict: 'invalid', …}, evidence)。
def judge(point, facts, evidence)
  puts "OBSERVED #{point}: #{facts.to_json}"
  evidence.each { |line| puts "  #{line}" }
  want = CURRENT.fetch(point)
  diff = want.reject { |key, value| facts[key] == value }
  fail("#{point} differs from CURRENT: want #{diff.to_json}, got #{facts.slice(*diff.keys).to_json}") unless diff.empty?
  puts "PASS #{point} (CURRENT)"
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

# 当前屏幕文本。示例：screen.include?('[ ▤ ]')。
def screen
  tmux('capture-pane', '-p', '-t', 'nmk:0.0')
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

# 树上标签为 label 的一行（窄列里标题会被截断）：返回 [行号, 标签起始列, 行文本]。
# 示例：tree_row('独立入口') -> [5, 40, "… 独立入口 >_"]。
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

# 右键树上一行的标签并点菜单项。示例：row_menu('独立入口', 'Start agent')。
def row_menu(label, item)
  row, x, = tree_row(label)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<2;#{x + 2};#{row + 1}M\e[<2;#{x + 2};#{row + 1}m")
  entry = ->(line) { line.include?(item) && !line.include?("→ #{item}") }
  menu = until_true("menu lacks #{item}") { text = screen; text if text.lines.any?(&entry) }
  at = menu.lines.index(&entry)
  click_at(at, column(menu.lines[at], item) + item.length / 2 + 1)
end

# 打开树上一行的终端（点它后面的 `>_`）。示例：open_terminal('独立入口')。
def open_terminal(label)
  row, _, line = tree_row(label)
  click_at(row, column(line, line[line.index('>_', line.index(label[0, 2]))..]) + 1)
end

# 在 NMK 画布顶部的仓库选择器里选中一个仓库。示例：select_repo('app-api')。
def select_repo(name)
  frame = screen
  return if frame.lines.any? { |line| line.include?("[ ▤ ] #{name}") }
  top = frame.lines.index { |line| line.include?('[ ▤ ]') }
  click_at(top, column(frame.lines[top], '▾') + 1)
  option = until_true('repository picker') do
    lines = screen.lines
    lines.each_index.find { |i| i > top && lines[i].split('│', 2).first.to_s.lstrip.start_with?(name) }
  end
  click_at(option, column(screen.lines[option], name) + 1)
  until_true("#{name} not selected") { screen.include?("[ ▤ ] #{name}") }
end

# 读私有台账。示例：registry['changes']['c15']。
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# fixture 文件前缀。示例：prefix('m1') + '.messages'。
def prefix(id)
  File.join(@log, Digest::SHA256.hexdigest(id))
end

# fixture 记录的 agent 环境。示例：identity('m1') -> {GSDV_NMK_TOKEN: …}。
def identity(id)
  until_true("provider #{id} did not start") { JSON.parse(File.read(prefix(id) + '.json')) if File.size?(prefix(id) + '.json') }
end

# fixture 记录的、ID 以 -<suffix> 结尾的 agent 环境。示例：agent_ending('dlen01') -> {GSDV_AGENT_ID: n-…-dlen01}。
def agent_ending(suffix)
  until_true("agent -#{suffix} did not start") do
    Dir.glob(File.join(@log, '*.json')).filter_map { |f| JSON.parse(File.read(f)) rescue nil }
       .find { |env| env['GSDV_AGENT_ID'].to_s.end_with?("-#{suffix}") }
  end
end

# 工作区 journal。示例：journal.select { |row| row['ev'] == 'suite' }。
def journal
  path = File.join(@nmk_dir, 'events.jsonl')
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# agent 收到的 digest。示例：digests('m1').last。
def digests(id)
  path = prefix(id) + '.messages'
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# 等一条含 text 的 digest。示例：received('k5', 'assignment c15').
def received(id, text, seconds = 30)
  until_true("#{id} never received #{text.inspect}; got #{digests(id).last(3).inspect}", seconds) do
    digests(id).find { |digest| digest.include?(text) }
  end
end

# 以 NMK agent 身份跑 `gsdv nmk`，返回 (成功?, 解析后的 stdout 或 stderr)。示例：nmk(k5, 'show')。
def nmk(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *args)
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

# 写一个通用 Suite 夹具：Makefile 的 nmk-* 入口只用 exec；Catalog 是 suites 原样，
# nmk-run 把该 Suite 声明的 case 都报 passed。示例：write_suite(dir, [{name: 'backend', cases: ['d5f1f4/bk01']}])。
def write_suite(dir, suites)
  File.write(File.join(dir, 'Makefile'), ".PHONY: nmk-catalog nmk-run\nnmk-catalog:\n\t@exec ruby suite.rb catalog\nnmk-run:\n\t@exec ruby suite.rb run\n")
  File.write(File.join(dir, 'suite.rb'), <<~SUITE)
    require 'json'
    suites = JSON.parse(#{suites.to_json.inspect})
    if ARGV.first == 'catalog'
      puts JSON.generate(suites: suites)
    else
      suite = suites.find { |s| s['name'] == ENV.fetch('NMK_SUITE') }
      puts JSON.generate(cases: suite.fetch('cases').to_h { |c| [c, {status: 'passed'}] })
    end
  SUITE
end

# 一个仓库：root.md 声明目标分支、一个 project、一个 task 文件，提交在该分支上；suites 不为 nil 时根上有 Suite 夹具。
# 示例：make_repo(dir, 'r001', 'release/1.0.0', 'p001.app', {'t001.task-download.md' => text}, nil)。
def make_repo(dir, root_id, branch, project, tasks, suites)
  folder = File.join(dir, 'gsdv-spec', 'ps', project)
  FileUtils.mkdir_p(folder)
  File.write(File.join(dir, 'gsdv-spec', "#{root_id}.root.md"), "# #{File.basename(dir)}\n\n目标分支：#{branch}\n")
  File.write(File.join(folder, 'root.md'), "# #{project.split('.', 2).last}\n\n项目说明。\n")
  tasks.each { |file, text| File.write(File.join(folder, file), text) }
  write_suite(dir, suites) if suites
  git(dir, 'init', '-q', '-b', branch)
  git(dir, 'add', '-A')
  git(dir, 'commit', '-q', '-m', 'fixture')
end

# 在 step N 的终端里说一句话，fixture 在这一轮（用户开启）里跑 `gsdv nmk submit development TEXT`；
# 返回 fixture 记录的 {status, out, err}。示例：submit_turn('dlen01', '独立入口', '独立入口：…') -> {"status" => 0, …}。
def submit_turn(step, title, text)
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
  ran
end

# submit_turn 且必须成功，返回新变更号。示例：submit_in_turn('dlen01', '独立入口', '独立入口：…') -> "c15"。
def submit_in_turn(step, title, text)
  ran = submit_turn(step, title, text)
  fail("#{title} submit: #{ran}") unless ran['status'].zero?
  JSON.parse(ran['out']).fetch('change_id')
end

# 把 app-api 规格分支（main）上「接口说明」的验证段换成 section（nil 时删掉整段）并提交，模拟 spec edit。
# 示例：set_apdc01_cases("### 需要验证如下\n#### 文档可读 case {#dc01}\n") -> 提交一次。
def set_apdc01_cases(section)
  repo = File.join(@workspace, 'app-api')
  path = File.join(repo, 'gsdv-spec', 'ps', 'p001.api', 't001.task-regress.md')
  head, = File.read(path).split(/(?=## \[ \]apdc01)/, 2)
  File.write(path, head + "## [ ]apdc01 接口说明\n补充下载接口的说明文档。\n\n#{section}\n")
  git(repo, 'commit', '-q', '-am', section ? 'apdc01: add verification' : 'apdc01: drop verification')
end

# K 在自己的 worktree 里提交文件（path => 内容）。示例：commit_in(k5, 'c15', 'entry.txt' => "x\n")。
def commit_in(k, change, files)
  tree = registry.dig('worktrees', k.fetch('GSDV_AGENT_ID'), 'path') || fail("#{change}: no worktree")
  files.each { |file, text| File.write(File.join(tree, file), text) }
  git(tree, 'add', '--', *files.keys)
  git(tree, 'commit', '-q', '-m', "#{change} work")
  tree
end

# K 交付并等门槛跑完：返回 [result 回复, journal 的 suite 行, 证据 meta.json 列表（新的在后）]。
# 示例：gate(k5, 'c15') -> [{"gate" => "queued"}, {"verdict" => "invalid"}, [{assessment…}]]。
def gate(k, change)
  rows = journal.size
  before = evidence(change).size
  reply = cli(k, 'result', change, "#{change} 完成：界面已由 LLM 在运行中的应用里验收", '--plan', '0')
  row = until_true("#{change} gate did not finish", 90) do
    journal.drop(rows).find { |r| r['ev'] == 'suite' && r['change'] == change && r.key?('verdict') }
  end
  sleep 1
  [reply, row, evidence(change).drop(before)]
end

# 一个变更所有门槛尝试的 meta.json（按修改时间）。示例：evidence('c15').last['assessment']['verdict']。
def evidence(change)
  Dir.glob(File.join(@nmk_dir, 'evidence', change, '*', 'meta.json')).sort_by { |f| File.mtime(f) }
     .map { |f| JSON.parse(File.read(f)).merge('dir' => File.dirname(f)) }
end

# 判定里每个 case 的 [verdict, detail]。示例：case_verdicts(meta) -> {"dlen01/op01" => ["missing", "no Suite …"]}。
def case_verdicts(assessment)
  assessment.fetch('cases', {}).transform_values { |c| [c['verdict'], c['detail'].to_s] }
end

# 交付有没有记录（台账 deliveries / results 里有这个 K）。示例：delivered?('c15', 'k5') -> false。
def delivered?(change, k)
  entry = registry.dig('changes', change)
  !entry.fetch('deliveries', {})[k].nil? || !entry.fetch('results', {})[k].nil?
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
# 短路径：agent 的 Unix socket 路径有长度上限（SUN_LEN）。
@tmp = Dir.mktmpdir('glc', '/tmp')
@socket = "gsdv-nmk-llm-cases-#{Process.pid}"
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
  # gsdv 以用户身份提交合入：测试 HOME 的全局 git 配置要有身份。
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = LC Fixture\n\temail = lc@example.test\n")

  # app-download-ui：没有 Makefile。「独立入口」三个 UI case；「下载列表」一个 case（第 2 点的 Catalog 声明它）。
  ui = File.join(@workspace, 'app-download-ui')
  download = <<~MD
    # download

    下载功能：列表、独立入口。

    ## [ ]dlli01 下载列表
    下载列表的说明。

    ### 需要验证如下
    #### 列表展示 case {#cl01}

    ## [ ]dlen01 独立入口
    下载组件可以从独立入口打开。

    ### 需要验证如下
    #### 独立打开与重开 case {#op01}
    从独立入口打开下载窗口，关闭后再次打开，状态正确恢复。
    #### 双入口与取消 case {#du02}
    主界面入口与独立入口同时打开时只有一个窗口，取消下载后两处同步。
    #### 账号与设备隔离 case {#is03}
    切换账号或设备后看不到上一个账号的下载记录。

  MD
  make_repo(ui, 'r001', 'release/1.0.0', 'p001.app', {'t001.task-download.md' => download}, nil)
  # app-api：Makefile 里 Suite backend 声明并通过后端 case d5f1f4/bk01。
  regress = <<~MD
    # regress

    回归与接口说明。

    ## [ ]d5f1f4 回归
    下载链路的回归。

    ### 需要验证如下
    #### 下载接口回归 case {#bk01}
    下载接口返回的分片与校验和正确。
    #### 下载弹窗回归 case {#ui01}
    新建下载弹窗的校验提示正确。
    #### 列表刷新回归 case {#ui02}
    下载完成后列表即时刷新。

    ## [ ]apdc01 接口说明
    补充下载接口的说明文档。

  MD
  make_repo(File.join(@workspace, 'app-api'), 'a001', 'main', 'p001.api', {'t001.task-regress.md' => regress},
            [{name: 'backend', cases: ['d5f1f4/bk01']}])

  # 台账：历史变更 c1..c14 已合入，空闲 K k1..k5（见文件头的 ID 对齐）。
  history = (1..14).to_h do |i|
    ["c#{i}", {source_n: 'n-ws', manager: 'm1', kind: 'development', text: "历史变更 c#{i}", workers: [], results: {},
               reviews: [{round: 1, summary: 'done', results: {}, status: 'accepted'}], landed_at: 1}]
  end
  workers = (1..5).to_h { |i| ["k#{i}", {manager: 'm1', label: "K#{i}"}] }
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: true, managers: {m1: 'M1'}, workers: workers, changes: history}}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1',
         'GSDV_NMK_PARK_AFTER_SECS=600', 'GSDV_NMK_MAX_WORKTREES=5']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '220', '-y', '56', '-c', @workspace, '-s', 'nmk', "exec #{command}")
  @nmk_dir = until_true('NMK folder missing') do
    Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'spec')).map { |f| File.dirname(f) }.first
  end
  until_true('NMK canvas not shown') { screen.include?('[ ▤ ]') }
  until_true('git check still running') { !screen.include?('Checking git') }

  # 三个 step 的 N 各自在用户开启的一轮里提交开发（顺序决定 ID）。
  sources = {}
  changes = []
  [['app-download-ui', 'dlen01', '独立入口', '独立入口：从独立入口打开下载组件'],
   ['app-api', 'd5f1f4', '回归', '回归：下载接口与界面'],
   ['app-api', 'apdc01', '接口说明', '接口说明：补充下载接口文档']].each do |repo, id, title, text|
    select_repo(repo)
    row_menu(title, 'Start agent')
    sources[id] = agent_ending(id).fetch('GSDV_AGENT_ID')
    if id == 'apdc01'
      # 第 4 点前半：没有验证段的 step 连开发都提交不了；补上一个 case 再提交（之后在 K 交付前删掉）。
      @apdc01_refused = submit_turn(id, title, text)
      set_apdc01_cases("### 需要验证如下\n#### 文档可读 case {#dc01}\n接口文档描述了分片与校验和。\n")
    end
    changes << submit_in_turn(id, title, text)
  end
  fail("change IDs #{changes}") unless changes == %w[c15 c16 c17]
  m1 = identity('m1')
  ks = {}
  ks['c15'] = cli(m1, 'dispatch', 'c15', '实现独立入口', '--plan', '0', '--to', 'k5').fetch('worker_id')
  ks['c16'] = cli(m1, 'dispatch', 'c16', '实现回归', '--plan', '0', '--new').fetch('worker_id')
  ks['c17'] = cli(m1, 'dispatch', 'c17', '补充接口说明', '--plan', '0', '--new').fetch('worker_id')
  fail("workers #{ks}") unless ks == {'c15' => 'k5', 'c16' => 'k6', 'c17' => 'k7'}
  ks.each { |change, k| received(k, "assignment #{change} plan 0") }
  k = ks.transform_values { |id| identity(id) }
  entry_n = sources['dlen01']
  puts "PASS setup: app-download-ui (release/1.0.0, no Makefile) c15/k5 独立入口; app-api (main, Suite backend) c16/k6 回归, c17/k7 接口说明"

  # 1. 没有 Makefile：k5 交付 c15。
  commit_in(k['c15'], 'c15', 'entry.txt' => "independent entry\n")
  n_before = digests(entry_n).size
  m1_before = digests('m1').size
  k5_before = digests('k5').size
  reply, row, metas = gate(k['c15'], 'c15')
  held = until_true('k5 was not told', 15) { digests('k5').drop(k5_before).find { |d| d.include?('c15') } }
  block = registry.dig('changes', 'c15', 'blocks').to_a.find { |b| b['action'] == 'suite' }
  n_new = digests(entry_n).drop(n_before)
  m1_new = digests('m1').drop(m1_before).select { |d| d.include?('c15') }
  # 用户那边：「Awaiting reply」列表里 c15 的 N 下多了一条 Blocked … [Continue]。
  pending = until_true('no pending row for the held gate', 15) do
    screen.lines.map(&:rstrip).find { |line| line.include?('c15 Suite') && line.include?('[Continue]') }
  end
  probe_ok, probe = nmk(k['c15'], 'run', 'c15', '--plan', '0')
  last = metas.last || {}
  judge(:p1, {gate: reply['gate'], verdict: row['verdict'], attempts: metas.size,
              case_verdicts: case_verdicts(last.fetch('assessment', {})),
              catalog_error: last.dig('assessment', 'detail').to_s.include?('nmk-catalog'),
              suite_block: !block.nil?, k5_told_held: held.include?('Suite is held'),
              k5_told_failed: digests('k5').drop(k5_before).any? { |d| d.include?('Suite gate of your result c15') },
              m1_told_held: m1_new.any? { |d| d.include?('Suite is held') },
              n_told_block: n_new.any? { |d| d.include?('c15') }, pending_row: !pending.nil?, n_got_delivery: n_new.any? { |d| d.include?('delivery c15') },
              delivery_recorded: delivered?('c15', 'k5'), probe: probe_ok ? probe['probe'] : "error: #{probe}"},
        ["result reply: #{reply.to_json}", "journal: #{row.to_json}",
         *metas.map { |m| "evidence #{File.basename(m['dir'])}: assessment #{m['assessment'].to_json}; catalog.stderr.log: #{File.read(File.join(m['dir'], 'catalog.stderr.log')).strip.inspect}" },
         "ledger c15 blocks: #{registry.dig('changes', 'c15', 'blocks').to_json}",
         "ledger c15 suite: #{registry.dig('changes', 'c15', 'suite').to_json}",
         "k5 digest: #{held.strip}",
         *m1_new.map { |d| "m1 digest: #{d.strip}" },
         *n_new.map { |d| "c15's N digest: #{d.strip}" },
         "user pending list row: #{pending.split('│').first.strip}",
         "k5 `nmk run c15 --plan 0`: #{probe_ok ? probe.to_json : probe.strip}"])

  # 2. k5 在分支里加 Makefile，Catalog 只声明「下载列表」的 case；再交付。
  tree = registry.dig('worktrees', 'k5', 'path')
  write_suite(tree, [{name: 'list', cases: ['dlli01/cl01']}])
  git(tree, 'add', '--', 'Makefile', 'suite.rb')
  git(tree, 'commit', '-q', '-m', 'c15 Makefile without the entry cases')
  n_before = digests(entry_n).size
  k5_before = digests('k5').size
  reply, row, metas = gate(k['c15'], 'c15')
  failed = until_true('k5 got no gate failure', 15) { digests('k5').drop(k5_before).find { |d| d.include?('Suite gate of your result c15') } }
  last = metas.last
  judge(:p2, {gate: reply['gate'], verdict: row['verdict'], case_verdicts: case_verdicts(last['assessment']),
              k5_told_failed: !failed.nil?,
              suite_block: registry.dig('changes', 'c15', 'blocks').to_a.any? { |b| b['action'].to_s.include?('suite') },
              n_got_delivery: digests(entry_n).drop(n_before).any? { |d| d.include?('delivery c15') },
              delivery_recorded: delivered?('c15', 'k5')},
        ["result reply: #{reply.to_json}", "journal: #{row.to_json}", "catalog.json: #{File.read(File.join(last['dir'], 'catalog.json')).strip}",
         "assessment: #{last['assessment'].to_json}", "k5 digest: #{failed.strip}",
         "c15's N digests since: #{digests(entry_n).drop(n_before).to_json}",
         "ledger c15 suite_failures: #{registry.dig('changes', 'c15', 'suite_failures').to_json}"])

  # 3. 混合 step：k6 交付 c16（后端 case 由 Suite backend 声明并通过，两个 UI case 没人声明）。
  commit_in(k['c16'], 'c16', 'regress.txt' => "regression\n")
  n_before = digests(sources['d5f1f4']).size
  k6_before = digests('k6').size
  reply, row, metas = gate(k['c16'], 'c16')
  failed = until_true('k6 got no gate failure', 15) { digests('k6').drop(k6_before).find { |d| d.include?('Suite gate of your result c16') } }
  probe_ok, probe = nmk(k['c16'], 'run', 'c16', '--plan', '0')
  last = metas.last
  judge(:p3, {gate: reply['gate'], verdict: row['verdict'], case_verdicts: case_verdicts(last['assessment']),
              k6_told_failed: !failed.nil?,
              n_got_delivery: digests(sources['d5f1f4']).drop(n_before).any? { |d| d.include?('delivery c16') },
              delivery_recorded: delivered?('c16', 'k6'), probe: probe_ok ? probe['probe'] : "error: #{probe}"},
        ["result reply: #{reply.to_json}", "journal: #{row.to_json}", "catalog.json: #{File.read(File.join(last['dir'], 'catalog.json')).strip}",
         "backend.stdout.json: #{File.read(File.join(last['dir'], 'backend.stdout.json')).strip rescue 'none'}",
         "assessment: #{last['assessment'].to_json}", "k6 digest: #{failed.strip}",
         "k6 `nmk run c16 --plan 0`: #{probe_ok ? probe.slice('probe', 'assessment').to_json : probe.strip}"])

  # 4. 没有验证段的 step：提交被拒（见上）；提交之后规格分支上的验证段又被删掉，k7 交付 c17。
  set_apdc01_cases(nil)
  commit_in(k['c17'], 'c17', 'api.md' => "# 下载接口\n")
  n_before = digests(sources['apdc01']).size
  k7_before = digests('k7').size
  reply, row, metas = gate(k['c17'], 'c17')
  failed = until_true('k7 got no gate failure', 15) { digests('k7').drop(k7_before).find { |d| d.include?('Suite gate of your result c17') } }
  last = metas.last
  judge(:p4, {submit_refused: !@apdc01_refused['status'].zero?, submit_error: @apdc01_refused['err'].to_s.strip,
              gate: reply['gate'], verdict: row['verdict'], detail: last.dig('assessment', 'detail'),
              case_verdicts: case_verdicts(last['assessment']), k7_told_failed: !failed.nil?,
              n_got_delivery: digests(sources['apdc01']).drop(n_before).any? { |d| d.include?('delivery c17') },
              delivery_recorded: delivered?('c17', 'k7')},
        ["first submit (no verification section): #{@apdc01_refused.to_json}",
         "result reply: #{reply.to_json}", "journal: #{row.to_json}", "assessment: #{last['assessment'].to_json}",
         "k7 digest: #{failed.strip}"])

  # 5. K 想逐 case 报结论：result / run 都不认 --case。
  result_ok, result_err = nmk(k['c15'], 'result', 'c15', '界面已验收', '--plan', '0', '--case', 'dlen01/op01=passed')
  run_ok, run_err = nmk(k['c15'], 'run', 'c15', '--plan', '0', '--case', 'dlen01/op01=passed')
  judge(:p5, {result_rejected: !result_ok, result_error: result_err.to_s.strip, run_rejected: !run_ok},
        ["result stderr: #{result_err.to_s.strip}", "run stderr: #{run_err.to_s.strip}"])
  puts 'PASS all points match CURRENT'
ensure
  unless @keep
    system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL)
    Timeout.timeout(8) do
      begin
        FileUtils.remove_entry_secure(@tmp) if File.exist?(@tmp)
      rescue Errno::ENOTEMPTY
        sleep 0.1
        retry
      end
    end
  end
end
RUBY
