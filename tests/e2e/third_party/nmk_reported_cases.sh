#!/bin/sh
# NMK 验证 v2 的门槛与 case：K 交付时给 step 的每条 case 写一种验证方式（--cmd 由 gsdv 跑、--on 与
# --note 交 M 读 diff）。每一点打印 OBSERVED，并与 FIXED 表比较。旧的主题（`--case NAME=passed|failed` 报结论、
# Makefile Suite 判其余 case、`实测` 前缀、自测 run、Catalog 的 case 状态）已随 v2 删除，对应的点一起删掉；
# --on 交 M 读证据、只改测试/--note 交 M、--cmd 失败回 K 的基本路径见 nmk_env_verify.sh。
#
# 现场：多仓库工作区，没有 Makefile。仓库 webapp（规格分支 release/1.0.0）：step「打开页面」（c1，k1，case
# op01/du02/rf03）、联调 step「联调验证」（c5，k5，lk01/lk02）与「联调回归」（c6，k6，lk03），联调 K 不改代码。
# 仓库 service（main）：「回归」（c2，k2，bk01/ui01）、没有验证段的「接口说明」（c3，k3，提交被拒后补上 dc01）、
# 「排序修复」（c4，k4，so01）。测试机 lab1 只是 --on 写的机器名。
#
# 论证（每点打印 OBSERVED 与 PASS）：
# 1. case 的写法：--case 认 case ID、STEP/ID 与完整标题；未知名字、同一条 case 写两次、漏写 case、没有 --case 的
#    --cmd、没有 --evidence 的 --on 都在运行任何东西之前被拒（journal 没有 c1 的 verify 行，没有交付），各有清楚的
#    说明；三种写法混用的 result 被接受，--cmd 通过后自动验收并合入。
# 2. case 从仓库的规格分支（webapp 的 release/1.0.0）读，不从候选读：k1 的分支改了 step 文档（删 rf03、加 nw09），
#    按分支上的文档写 nw09 被拒「没有 case」；按规格分支写 rf03 过了 case 检查，再被分支检查以改了需求文档拒绝。
# 3. 没有验证段的 step：N 的 `submit development STEP` 被拒（不变）。
# 4. result 的身份是文字加 case 声明：c4 的 --cmd 等一个文件被删（停在运行中）时，同样的文字与声明是 duplicate，
#    换了声明被拒（still running）；自动验收之后的 result（同样的或换了声明）都被拒（已验收），不再开 verify。
# 5. --cmd 失败：c2 的 bk01 退出 1 -> 不记交付，k2 收到是哪条 case、什么命令、退出状态，verify_failures 记一次；
#    k2 补上文件再交付 -> 通过，自动验收并合入，合入后 verify_failures 清空。
# 6. 没有代码的交付（分支相对目标分支没有差异）：c5 用 --note -> recorded empty，交 M 读 diff（manager_review），
#    m1 accept 后只勾选；c6 用 --cmd true -> 跑过后自动验收，合入只在规格分支上勾选 step（land landed，[x]）。
# 7. 合入只重跑 --cmd case，且只在目标分支在它们可能读的路径上动过时：c4 的 --cmd 在 c2 合入前跑在旧 main 上，
#    c2 合入后 c4 合入时 journal 有 purpose land 的 verify 行（树与门槛时不同）；c2 在它测过的树上合入、没有 land
#    行；只用 --on 交付的 c3 交 M 读证据，m1 accept 后在 main 动过之后合入，从来没有 verify 行。
# 用例（E2E_ONLY=<用例>[,…] 只跑这些，E2E_ONLY=list 列出；现场每次都搭）：no-cases-step（第 3 点）、
# spec-branch-cases（第 2 点）、case-syntax（第 1 点，单独跑时 k1 自己先提交 src/page.rs）、gates-land（第 4、5、7 点：
# 第 7 点要 c2 已合入、c4 停在运行中，是一个序列）、no-code-delivery（第 6 点）。
# 运行在私有 tmux server 与隔离 HOME / GSDV_STORE_PATH 下，结束时清理（NMK_RC_KEEP=1 失败时保留现场）。
# 示例：sh tests/e2e/third_party/nmk_reported_cases.sh [gsdv 二进制]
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
  'no-cases-step' => 'p3: N submit development of a step without a verification section is refused',
  'spec-branch-cases' => "p2: result cases are read from the spec branch, not the K's branch; a branch editing the step doc is refused",
  'case-syntax' => 'p1: --case by ID / STEP/ID / title; unknown, twice, missing case, --cmd without --case, --on without --evidence refused; mixed result auto-accepts and lands',
  'gates-land' => 'p4/p5/p7: result identity while --cmd runs and after accept, --cmd failure then retry, land re-runs --cmd only when main moved, --on goes to M',
  'no-code-delivery' => 'p6: a delivery with no diff: --note goes to M review, --cmd true auto-accepts; landing only ticks the step',
})

# 每一点必须观察到的事实。示例：FIXED[:p5][:verdict] -> 'failed'。
FIXED = {
  p1: {unknown: true, twice: true, missing: true, cmd_without_case: true, on_without_evidence: true,
       nothing_ran: true, verify: 'running', verdict: 'passed', cases: %w[du02 op01 rf03],
       auto_accept: true, landed: true},
  p2: {branch_case_refused: true, spec_cases_accepted: true, refused_by_branch_check: true, nothing_ran: true},
  p3: {submit_refused: true,
       submit_error: 'gsdv nmk: step apdc01 has no committed verification cases; add them with spec edit'},
  p4: {verify: 'running', running_same: 'duplicate', running_changed: 'refused: still running',
       accepted_same: 'refused: settled', accepted_changed_refused: true, no_new_verify: true},
  p5: {verify: 'running', verdict: 'failed', case: 'bk01', k2_told: true, recorded: false, failures: 1,
       again: 'running', again_verdict: 'passed', auto_accept: true, landed: true, failures_after: 0},
  p6: {note_recorded: 'empty', note_review: true, m1_told: true, note_auto_accept: false, m1_accepted: true,
       note_landed: true, note_ticked: true,
       cmd_verify: 'running', cmd_verdict: 'passed', cmd_merge: 'empty', cmd_auto_accept: true,
       cmd_land: 'landed', cmd_ticked: true, cmd_land_run: false},
  p7: {land_run: true, land_verdict: 'passed', tree_moved: true, landed: true, landed_after_c2: true,
       c2_land_run: false, on_recorded: 'queued', on_review: true, on_auto_accept: false, on_m_accepted: true,
       on_landed_after_c2: true, on_verify_rows: 0},
}.freeze

# 打印屏幕并结束（NMK_RC_KEEP=1 时保留 tmux 与临时目录）。示例：fail('x')。
def fail(message)
  screen_text = (TmuxCapture.capture(@socket, 'nmk:0.0') rescue '')
  @keep = ENV['NMK_RC_KEEP'] == '1'
  warn "kept: socket #{@socket}, dir #{@tmp}" if @keep
  abort "FAIL: #{message}\nscreen:\n#{screen_text}"
end

# 打印一点的观察结果，并与 FIXED 表比较。示例：judge(:p1, {unknown: true, …}, evidence)。
def judge(point, facts, evidence)
  puts "OBSERVED #{point}: #{facts.to_json}"
  evidence.each { |line| puts "  #{line}" }
  want = FIXED.fetch(point)
  diff = want.reject { |key, value| facts[key] == value }
  fail("#{point} differs from FIXED: want #{diff.to_json}, got #{facts.slice(*diff.keys).to_json}") unless diff.empty?
  puts "PASS #{point}"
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
# 示例：tree_row('打开页面') -> [5, 40, "… 打开页面 >_"]。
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

# 右键树上一行的标签并点菜单项。示例：row_menu('打开页面', 'Start agent')。
def row_menu(label, item)
  row, x, = tree_row(label)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<2;#{x + 2};#{row + 1}M\e[<2;#{x + 2};#{row + 1}m")
  entry = ->(line) { line.include?(item) && !line.include?("→ #{item}") }
  # 「Start agent」的菜单却是「Stop agent」：这个 N 已在运行，用户打开它。
  running = ->(text) { item == 'Start agent' && text.include?('Quick actions') && text.include?('Stop agent') }
  menu = until_true("menu lacks #{item}") { text = screen; text if text.lines.any?(&entry) || running.(text) }
  unless menu.lines.any?(&entry)
    tmux('send-keys', '-t', 'nmk:0.0', 'Escape')
    until_true('quick actions did not close') { !screen.include?('Quick actions') }
    open_terminal(label)
    until_true("#{label} terminal did not open") { screen.include?('[F7 Back]') }
    tmux('send-keys', '-t', 'nmk:0.0', 'F7')
    until_true("#{label} terminal did not close") { !screen.include?('[F7 Back]') }
    return
  end
  at = menu.lines.index(&entry)
  click_at(at, column(menu.lines[at], item) + item.length / 2 + 1)
end

# 打开树上一行的终端（点它后面的 `>_`）。示例：open_terminal('打开页面')。
def open_terminal(label)
  row, _, line = tree_row(label)
  click_at(row, column(line, line[line.index('>_', line.index(label[0, 2]))..]) + 1)
end

# 在 NMK 画布顶部的仓库选择器里选中一个仓库。示例：select_repo('service')。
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

# 读私有台账。示例：registry['changes']['c1']。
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

# fixture 记录的、ID 以 -<suffix> 结尾的 agent 环境。示例：agent_ending('pgop01') -> {GSDV_AGENT_ID: n-…-pgop01}。
def agent_ending(suffix)
  until_true("agent -#{suffix} did not start") do
    Dir.glob(File.join(@log, '*.json')).filter_map { |f| JSON.parse(File.read(f)) rescue nil }
       .find { |env| env['GSDV_AGENT_ID'].to_s.end_with?("-#{suffix}") }
  end
end

# 工作区 journal。示例：journal.select { |row| row['ev'] == 'verify' }。
def journal
  path = File.join(@nmk_dir, 'events.jsonl')
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# 一个变更的 verify 行（可选只看某个 purpose）。示例：verify_rows('c4', 'land').size -> 3。
def verify_rows(change, purpose = nil)
  journal.select { |r| r['ev'] == 'verify' && r['change'] == change && (purpose.nil? || r['purpose'] == purpose) }
end

# agent 收到的 digest。示例：digests('m1').last。
def digests(id)
  path = prefix(id) + '.messages'
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# 等一条含 text 的 digest（跳过前 from 条）。示例：received('k1', 'assignment c1')。
def received(id, text, seconds = 30, from: 0)
  until_true("#{id} never received #{text.inspect}; got #{digests(id).last(3).inspect}", seconds) do
    digests(id).drop(from).find { |digest| digest.include?(text) }
  end
end

# 以 NMK agent 身份跑 `gsdv nmk`，返回 (成功?, 解析后的 stdout 或 stderr)。示例：nmk(k1, 'show')。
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

# `gsdv nmk` 必须失败且 stderr 含 text；返回 stderr。示例：refused(k1, '写了两次', 'result', …)。
def refused(scope, text, *args)
  ok, out = nmk(scope, *args)
  fail("nmk #{args.join(' ')} should be refused with #{text.inspect}, got #{ok ? out.to_json : out}") if ok || !out.include?(text)
  out.strip
end

# 在目录里跑 git（不读用户全局配置）。示例：git(dir, 'rev-parse', 'HEAD')。
def git(dir, *args)
  env = {'HOME' => @home, 'GIT_CONFIG_NOSYSTEM' => '1'}
  out, err, status = Open3.capture3(env, 'git', '-C', dir, *args)
  fail("git #{args.join(' ')} in #{dir}: #{err}") unless status.success?
  out.strip
end

# 一个仓库：root.md 声明目标分支、一个 project、一个 task 文件，提交在该分支上。
# 示例：make_repo(dir, 'r001', 'release/1.0.0', 'p001.web', {'t001.task-pages.md' => text})。
def make_repo(dir, root_id, branch, project, tasks)
  folder = File.join(dir, 'gsdv-spec', 'ps', project)
  FileUtils.mkdir_p(folder)
  # 仓库兜底意图 e2e（一条意图线一个 M），store 里这条线归 m1。
  File.write(File.join(dir, 'gsdv-spec', "#{root_id}.root.md"), "# #{File.basename(dir)}\n\n意图：e2e\n\n目标分支：#{branch}\n")
  File.write(File.join(folder, 'root.md'), "# #{project.split('.', 2).last}\n\n项目说明。\n")
  tasks.each { |file, text| File.write(File.join(folder, file), text) }
  git(dir, 'init', '-q', '-b', branch)
  git(dir, 'add', '-A')
  git(dir, 'commit', '-q', '-m', 'fixture')
end

# 从 step 那一行打开它的 N（两个仓库都在意图 e2e 下：n-i-e2e）说一句话，fixture 在这一轮里跑
# `gsdv nmk submit development STEP TEXT`；返回 fixture 记录的 {status, out, err}。
# 示例：submit_turn('pgop01', '打开页面', '打开页面：…') -> {"status" => 0, …}。
def submit_turn(step, title, text)
  run = File.join(@log, 'line-run-e2e')
  File.write(run, ['submit', 'development', step, text].to_json)
  n = agent_ending('e2e').fetch('GSDV_AGENT_ID')
  File.delete(prefix(n) + '.ran') rescue nil
  open_terminal(title)
  # Type once the N's terminal is open (keys sent before it are lost).
  until_true("#{title} terminal did not open") { screen.include?('[F7 Back]') }
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "提交开发：#{text}")
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  ran = until_true("#{title} submit did not run") { JSON.parse(File.read(prefix(n) + '.ran')) if File.size?(prefix(n) + '.ran') }
  File.delete(run)
  tmux('send-keys', '-t', 'nmk:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
  ran
end

# submit_turn 且必须成功，返回新变更号。示例：submit_in_turn('pgop01', '打开页面', '打开页面：…') -> "c1"。
def submit_in_turn(step, title, text)
  ran = submit_turn(step, title, text)
  fail("#{title} submit: #{ran}") unless ran['status'].zero?
  JSON.parse(ran['out']).fetch('change_id')
end

# 把 service 规格分支（main）上「接口说明」补上验证段并提交，模拟 spec edit（它是文档里最后一个 step）。
# 示例：add_apdc01_cases -> main 上多一个提交。
def add_apdc01_cases
  repo = File.join(@workspace, 'service')
  path = File.join(repo, 'gsdv-spec', 'ps', 'p001.api', 't001.task-regress.md')
  head, = File.read(path).split(/(?=## \[ \]apdc01)/, 2)
  File.write(path, head + "## [ ]apdc01 接口说明\n补充接口的说明文档。\n\n### 需要验证如下\n#### 文档可读 case {#dc01}\n接口文档描述了分片与校验和。\n")
  git(repo, 'commit', '-q', '-am', 'apdc01: add verification')
end

# K 在自己的 worktree 里提交文件（path => 内容），返回新的 head。示例：commit_in('k1', 'c1', 'src/page.rs' => "x\n")。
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

# K 交付一个变更的 `result` 参数：每次同样的文字，cases 是 [名字, 验证方式参数…]。
# 示例：result_args('c1', [['op01', '--cmd', 'true']]) -> ["result", "c1", "c1 完成", "--plan", "0", "--case", "op01", "--cmd", "true"]。
def result_args(change, cases)
  ['result', change, "#{change} 完成", '--plan', '0', *cases.flat_map { |name, *how| ['--case', name, *how] }]
end

# 一次 result 的回复归类：duplicate、verify running、recorded 或被拒的原因。示例：answer(nmk(k, …)) -> "duplicate"。
def answer((ok, out))
  return "refused: #{out.include?('still running') ? 'still running' : out.include?('已验收') ? 'settled' : out.strip}" unless ok
  return 'duplicate' if out['duplicate']
  out['verify'] || out['recorded'] || out.to_json
end

# 等 journal 里一个变更在第 from 行之后的 verify 结论行。示例：verify_verdict('c2', rows)['verdict'] -> "failed"。
def verify_verdict(change, from, purpose = 'gate')
  until_true("#{change} #{purpose} --cmd run did not finish", 90) do
    journal.drop(from).find { |r| r['ev'] == 'verify' && r['change'] == change && r['purpose'] == purpose && r.key?('verdict') }
  end
end

# 自动验收与合入：journal 有 auto_accept，台账 landed_at 有值（等合入跑完）。示例：auto_landed('c1') -> [true, true]。
def auto_landed(change, seconds = 60)
  accepted = (Timeout.timeout(seconds) { sleep 0.2 until journal.any? { |r| r['ev'] == 'auto_accept' && r['change'] == change }; true } rescue false)
  landed = (Timeout.timeout(seconds) { sleep 0.2 until registry.dig('changes', change, 'landed_at'); true } rescue false)
  [accepted, landed]
end

# 某个分支上 task 文档里一个 step 是否已勾选。示例：ticked?('webapp', 'release/1.0.0', 'p001.web/t001.task-pages.md', 'jtrg01')。
def ticked?(repo, branch, document, step)
  git(File.join(@workspace, repo), 'show', "#{branch}:gsdv-spec/ps/#{document}").include?("## [x]#{step}")
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
# 短路径：agent 的 Unix socket 路径有长度上限（SUN_LEN）。
@tmp = Dir.mktmpdir('grc', '/tmp')
@socket = "gsdv-nmk-reported-cases-#{Process.pid}"
@pane = 'nmk:0.0'
# 存在时 c4 的 --cmd 一直等（门槛停在运行中）。
@hold = File.join(@tmp, 'hold-c4')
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
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = RC Fixture\n\temail = rc@example.test\n")

  # webapp：「打开页面」三个 case；两个联调 step 的 K 在测试机上验证、不改代码。
  pages = <<~MD
    # pages

    页面功能。

    ## [ ]pgop01 打开页面
    从入口打开页面。

    ### 需要验证如下
    #### 打开与重开 case {#op01}
    从入口打开页面，关闭后再次打开，状态正确恢复。
    #### 双入口 case {#du02}
    两个入口同时打开时只有一个窗口。
    #### 刷新保持 case {#rf03}
    刷新后页面保持上次的筛选条件。

    ## [ ]jtrg01 联调验证
    在测试机上联调整条链路。

    ### 需要验证如下
    #### 链路联通 case {#lk01}
    测试机上从入口到后端的整条链路联通。
    #### 数据一致 case {#lk02}
    联调后两端的数据一致。

    ## [ ]jtrg02 联调回归
    联调后回归一遍。

    ### 需要验证如下
    #### 回归通过 case {#lk03}
    联调后的回归脚本通过。

  MD
  make_repo(File.join(@workspace, 'webapp'), 'r001', 'release/1.0.0', 'p001.web', {'t001.task-pages.md' => pages})
  # service：「接口说明」没有验证段（第 3 点），放在文档最后，之后补上。
  regress = <<~MD
    # regress

    回归、排序与接口说明。

    ## [ ]d5f1f4 回归
    主链路的回归。

    ### 需要验证如下
    #### 接口回归 case {#bk01}
    接口返回的分片与校验和正确。
    #### 弹窗回归 case {#ui01}
    新建弹窗的校验提示正确。

    ## [ ]srtf01 排序修复
    按列排序后翻页仍保持排序。

    ### 需要验证如下
    #### 排序保持 case {#so01}
    按列排序后翻页仍保持排序。

    ## [ ]apdc01 接口说明
    补充接口的说明文档。

  MD
  make_repo(File.join(@workspace, 'service'), 'a001', 'main', 'p001.api', {'t001.task-regress.md' => regress})

  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: true, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}}}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1',
         'GSDV_NMK_PARK_AFTER_SECS=600', 'GSDV_NMK_MAX_WORKTREES=8']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '220', '-y', '56', '-c', @workspace, '-s', 'nmk', "exec #{command}")
  @nmk_dir = until_true('NMK folder missing') do
    Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'spec')).map { |f| File.dirname(f) }.first
  end
  until_true('NMK canvas not shown') { screen.include?('[ ▤ ]') }
  until_true('git check still running') { !screen.include?('Checking git') }

  # 意图 e2e 的 N 在用户说了一句话的轮次里逐个提交六个 step（顺序决定 ID）；从哪个 step 行打开的都是它。
  sources = {}
  changes = []
  apdc01_refused = nil
  [['webapp', 'pgop01', '打开页面', '打开页面：从入口打开页面'],
   ['service', 'd5f1f4', '回归', '回归：接口与界面'],
   ['service', 'apdc01', '接口说明', '接口说明：补充接口文档'],
   ['service', 'srtf01', '排序修复', '排序修复：翻页保持排序'],
   ['webapp', 'jtrg01', '联调验证', '联调验证：测试机上联调'],
   ['webapp', 'jtrg02', '联调回归', '联调回归：联调后回归']].each do |repo, id, title, text|
    select_repo(repo)
    row_menu(title, 'Start agent')
    sources[id] = agent_ending('e2e').fetch('GSDV_AGENT_ID')
    if id == 'apdc01'
      # 第 3 点：没有验证段的 step 连开发都提交不了；补上一个 case 再提交。
      apdc01_refused = submit_turn(id, title, text)
      add_apdc01_cases
    end
    changes << submit_in_turn(id, title, text)
  end
  fail("change IDs #{changes}") unless changes == %w[c1 c2 c3 c4 c5 c6]
  m1 = identity('m1')
  workers = changes.to_h { |change| [change, cli(m1, 'dispatch', change, "实现 #{change}", '--plan', '0').fetch('worker_id')] }
  # The K gsdv gave each change (six different Ks), found by the change it holds.
  fail("changes share a K: #{workers}") unless workers.values.uniq.size == changes.size
  k1, k2, k3, k4, k5, k6 = workers.values_at(*changes)
  k = {}
  workers.each do |change, id|
    received(id, "assignment #{change} plan 0")
    k[id] = identity(id)
    until_true("#{id} has no worktree") { registry.dig('worktrees', id, 'path') }
  end
  puts 'PASS setup: webapp (release/1.0.0) c1 打开页面, c5 联调验证, c6 联调回归; service (main) c2 回归, c3 接口说明, c4 排序修复'

  # 3. 没有验证段的 step 提交被拒（见上）。
  if E2eCases.run?('no-cases-step')
    judge(:p3, {submit_refused: !apdc01_refused['status'].zero?, submit_error: apdc01_refused['err'].to_s.strip},
          ["first submit (no verification section): #{apdc01_refused.to_json}"])
  end

  if E2eCases.run?('spec-branch-cases')
    # 2. k1 的分支改了 step 文档：删掉 rf03、加上 nw09。
    page_doc = 'gsdv-spec/ps/p001.web/t001.task-pages.md'
    k1_tree = registry.dig('worktrees', k1, 'path')
    edited = File.read(File.join(k1_tree, page_doc))
                 .sub(/#### 刷新保持 case \{#rf03\}\n[^\n]*\n/, "#### 新入口 case {#nw09}\n新入口能打开页面。\n")
    fail('the branch edit did not replace rf03') unless edited.include?('{#nw09}') && !edited.include?('{#rf03}')
    commit_in(k1, 'c1', 'src/page.rs' => "pub fn open() {}\n", page_doc => edited)
    branch_named = refused(k[k1], '没有 case「nw09」',
                           *result_args('c1', [['op01', '--cmd', 'true'], ['du02', '--cmd', 'true'], ['nw09', '--cmd', 'true']]))
    ok_spec, spec_named = nmk(k[k1], *result_args('c1', [['op01', '--cmd', 'true'], ['du02', '--cmd', 'true'], ['rf03', '--cmd', 'true']]))
    judge(:p2, {branch_case_refused: branch_named.include?('rf03 刷新保持 case') && !branch_named.include?('nw09 新入口'),
                spec_cases_accepted: !ok_spec && !spec_named.include?('没有 case') && !spec_named.include?('的验证方式'),
                refused_by_branch_check: !ok_spec && spec_named.include?('would change requirement documents'),
                nothing_ran: verify_rows('c1').empty? && registry.dig('changes', 'c1', 'deliveries', k1).nil?},
          ["claims as in the branch's document: #{branch_named}",
           "claims as on release/1.0.0: #{ok_spec ? spec_named.to_json : spec_named.strip}"])
    # k1 把文档改回去：分支只剩代码。
    git(k1_tree, 'checkout', 'HEAD~1', '--', page_doc)
    git(k1_tree, 'commit', '-q', '-m', 'c1: take the spec branch document back')
  
  else
    # 单独跑第 1 点：k1 的分支只要有 --cmd 检查的代码文件。
    commit_in(k1, 'c1', 'src/page.rs' => "pub fn open() {}\n") if E2eCases.run?('case-syntax')
  end

  if E2eCases.run?('case-syntax')
    # 1. case 的写法。
    ok_cmds = [['op01', '--cmd', 'test -f src/page.rs'], ['pgop01/du02', '--cmd', 'true'], ['刷新保持 case', '--cmd', 'true']]
    unknown = refused(k[k1], '这个 step 没有 case「zz99」', *result_args('c1', [*ok_cmds, ['zz99', '--note', 'x']]))
    twice = refused(k[k1], 'case op01 写了两次', *result_args('c1', [*ok_cmds, ['pgop01/op01', '--cmd', 'true']]))
    missing = refused(k[k1], '缺 rf03 的验证方式', *result_args('c1', ok_cmds.first(2)))
    cmd_alone = refused(k[k1], '--cmd goes after --case ID', 'result', 'c1', 'c1 完成', '--plan', '0', '--cmd', 'true')
    on_alone = refused(k[k1], '--on lab1 needs --evidence', *result_args('c1', [['op01', '--on', 'lab1'], *ok_cmds.drop(1)]))
    nothing_ran = verify_rows('c1').empty? && registry.dig('changes', 'c1', 'deliveries', k1).nil?
    rows = journal.size
    reply = cli(k[k1], *result_args('c1', ok_cmds))
    row = verify_verdict('c1', rows)
    accepted, landed = auto_landed('c1')
    judge(:p1, {unknown: !unknown.empty?, twice: !twice.empty?, missing: !missing.empty?,
                cmd_without_case: !cmd_alone.empty?, on_without_evidence: !on_alone.empty?, nothing_ran: nothing_ran,
                verify: reply['verify'], verdict: row['verdict'],
                cases: registry.dig('changes', 'c1', 'deliveries', k1, 'verified', 'cases').to_h.keys.sort,
                auto_accept: accepted, landed: landed},
          ["unknown: #{unknown[0, 200]}", "twice: #{twice}", "missing: #{missing[0, 200]}", "--cmd without --case: #{cmd_alone}",
           "--on without --evidence: #{on_alone}", "ID + STEP/ID + title: #{reply.to_json}", "journal: #{row.to_json}"])
  
  end

  if E2eCases.run?('gates-land')
    # 4（前半）：c4 的 --cmd 等 @hold 被删，门槛停在运行中。
    File.write(@hold, '')
    hold_cmd = "while [ -e #{@hold} ]; do sleep 0.1; done; test -f src/sort.rs"
    commit_in(k4, 'c4', 'src/sort.rs' => "pub fn keep_order() {}\n")
    c4_claims = [['so01', '--cmd', hold_cmd]]
    c4_rows = journal.size
    c4_reply = cli(k[k4], *result_args('c4', c4_claims))
    until_true('c4 gate did not start') { journal.drop(c4_rows).find { |r| r['ev'] == 'verify' && r['change'] == 'c4' && r['state'] == 'running' } }
    running_same = nmk(k[k4], *result_args('c4', c4_claims))
    running_changed = nmk(k[k4], *result_args('c4', [['so01', '--note', '读代码确认排序保持']]))
  
    # 5. c2 的 bk01 失败，k2 补上再交付。
    commit_in(k2, 'c2', 'src/regress.rs' => "pub fn regress() {}\n")
    c2_claims = [['bk01', '--cmd', 'test -f src/regress_fixed.rs'], ['ui01', '--cmd', 'true']]
    k2_before = digests(k2).size
    rows = journal.size
    first = cli(k[k2], *result_args('c2', c2_claims))
    failed = verify_verdict('c2', rows)
    told = received(k2, 'case bk01 的 --cmd 没有通过', from: k2_before)
    recorded = !registry.dig('changes', 'c2', 'deliveries', k2).nil?
    failures = registry.dig('changes', 'c2', 'verify_failures').to_a.size
    commit_in(k2, 'c2', 'src/regress_fixed.rs' => "pub fn fixed() {}\n")
    rows = journal.size
    again = cli(k[k2], *result_args('c2', c2_claims))
    passed = verify_verdict('c2', rows)
    accepted, landed = auto_landed('c2')
    judge(:p5, {verify: first['verify'], verdict: failed['verdict'], case: failed['case'],
                k2_told: told.include?('test -f src/regress_fixed.rs') && told.include?('exit status: 1'),
                recorded: recorded, failures: failures, again: again['verify'], again_verdict: passed['verdict'],
                auto_accept: accepted, landed: landed,
                failures_after: registry.dig('changes', 'c2', 'verify_failures').to_a.size},
          ["first result: #{first.to_json}", "journal: #{failed.to_json}", "k2 digest: #{told.lines.first(2).join.strip}",
           "again: #{again.to_json}", "journal: #{passed.to_json}"])
  
    # 7（--on）：k3 在 lab1 上验过，只用 --on 交付；这时 main 已经因 c2 动过。gsdv 不看机器，交 M 读证据。
    commit_in(k3, 'c3', 'src/api.rs' => "pub fn describe() {}\n")
    shot = File.join(root, 'dc01.png')
    File.write(shot, "screenshot\n")
    c3_manager = registry.dig('changes', 'c3', 'manager')
    m_before = digests(c3_manager).size
    on_reply = cli(k[k3], *result_args('c3', [['dc01', '--on', 'lab1', '--evidence', shot]]))
    on_review = received(c3_manager, '[看 diff] c3 第 1 轮', from: m_before)
    on_m_accept = cli(identity(c3_manager), 'accept', 'c3', '1')
    on_landed = (Timeout.timeout(60) { sleep 0.2 until registry.dig('changes', 'c3', 'landed_at'); true } rescue false)
    fail('c3 did not land') unless on_landed
    on_accepted = journal.any? { |r| r['ev'] == 'auto_accept' && r['change'] == 'c3' }
  
    # 7（--cmd）：c2 已合入，放开 c4：门槛在旧 main 上通过，合入时 main 动过 -> land 重跑。
    File.delete(@hold)
    gate = verify_verdict('c4', c4_rows)
    _, c4_landed = auto_landed('c4', 90)
    land = verify_rows('c4', 'land').find { |r| r.key?('verdict') }
    landed_at = ->(change) { registry.dig('changes', change, 'landed_at').to_i }
    judge(:p7, {land_run: !land.nil?, land_verdict: land&.fetch('verdict'),
                tree_moved: !land.nil? && land['tree'] != gate['tree'], landed: c4_landed,
                landed_after_c2: landed_at.('c4') > landed_at.('c2'), c2_land_run: !verify_rows('c2', 'land').empty?,
                on_recorded: on_reply['recorded'], on_review: on_review.include?('有 --on 的 case：dc01（lab1，证据'),
                on_auto_accept: on_accepted, on_m_accepted: on_m_accept['accepted'] == true,
                on_landed_after_c2: landed_at.('c3') > landed_at.('c2'), on_verify_rows: verify_rows('c3').size},
          ["c4 gate: #{gate.to_json}", "c4 land rows: #{verify_rows('c4', 'land').to_json}",
           "c2 verify rows: #{verify_rows('c2').map { |r| r.slice('purpose', 'state', 'verdict') }.to_json}",
           "c3 result: #{on_reply.to_json}", "c3 review: #{on_review.lines.grep(/看 diff/).first.to_s.strip[0, 160]}",
           "landed_at c2 #{landed_at.('c2')} c3 #{landed_at.('c3')} c4 #{landed_at.('c4')}"])
  
    # 4（后半）：自动验收之后再发。
    rows = journal.size
    accepted_same = nmk(k[k4], *result_args('c4', c4_claims))
    accepted_changed = nmk(k[k4], *result_args('c4', [['so01', '--note', '读代码确认排序保持']]))
    sleep 2
    judge(:p4, {verify: c4_reply['verify'], running_same: answer(running_same), running_changed: answer(running_changed),
                accepted_same: answer(accepted_same), accepted_changed_refused: !accepted_changed.first,
                no_new_verify: journal.drop(rows).none? { |r| r['ev'] == 'verify' && r['change'] == 'c4' }},
          ["first: #{c4_reply.to_json}", "running, same: #{running_same.to_json}",
           "running, --note instead: #{running_changed.to_json}",
           "auto-accepted, same: #{accepted_same.to_json}", "auto-accepted, --note instead: #{accepted_changed.to_json}"])
  
  end

  if E2eCases.run?('no-code-delivery')
    # 6. 没有代码的交付：c5 用 --note，c6 用 --cmd true。
    pages_doc = 'p001.web/t001.task-pages.md'
    m1_before = digests('m1').size
    note_reply = cli(k[k5], *result_args('c5', [['lk01', '--note', '测试机上走通了整条链路'], ['lk02', '--note', '两端数据比对一致']]))
    review = received('m1', '[看 diff] c5 第 1 轮', from: m1_before)
    sent_to_m = until_true('no manager_review row for c5') { journal.find { |r| r['ev'] == 'manager_review' && r['change'] == 'c5' } }
    note_auto = journal.any? { |r| r['ev'] == 'auto_accept' && r['change'] == 'c5' }
    m1_accept = cli(m1, 'accept', 'c5', '1')
    note_landed = (Timeout.timeout(60) { sleep 0.2 until registry.dig('changes', 'c5', 'landed_at'); true } rescue false)
    rows = journal.size
    cmd_reply = cli(k[k6], *result_args('c6', [['lk03', '--cmd', 'true']]))
    cmd_row = verify_verdict('c6', rows)
    cmd_accepted, cmd_landed = auto_landed('c6')
    fail('c6 did not land') unless cmd_landed
    merge = journal.find { |r| r['ev'] == 'merge' && r['change'] == 'c6' && r['agent'] == k6 }
    c6_land = journal.find { |r| r['ev'] == 'land' && r['change'] == 'c6' }
    judge(:p6, {note_recorded: note_reply['recorded'], note_review: !sent_to_m.nil?,
                m1_told: review.include?('有 --note 的 case：lk01、lk02'), note_auto_accept: note_auto,
                m1_accepted: m1_accept['accepted'] == true, note_landed: note_landed,
                note_ticked: ticked?('webapp', 'release/1.0.0', pages_doc, 'jtrg01'),
                cmd_verify: cmd_reply['verify'], cmd_verdict: cmd_row['verdict'], cmd_merge: merge&.fetch('outcome'),
                cmd_auto_accept: cmd_accepted, cmd_land: c6_land&.fetch('outcome'),
                cmd_ticked: ticked?('webapp', 'release/1.0.0', pages_doc, 'jtrg02'),
                cmd_land_run: !verify_rows('c6', 'land').empty?},
          ["c5 result: #{note_reply.to_json}", "m1 digest: #{review.lines.grep(/看 diff/).first.to_s.strip[0, 160]}",
           "m1 accept: #{m1_accept.to_json}", "c6 result: #{cmd_reply.to_json}", "c6 journal verify: #{cmd_row.to_json}",
           "c6 merge: #{merge.to_json}", "c6 land: #{c6_land.to_json}"])
  
  end

  puts 'PASS all points match FIXED'
ensure
  unless @keep
    E2eCleanup.stop_tmux(@socket)
    E2eCleanup.remove_dir(@tmp)
  end
end
RUBY
