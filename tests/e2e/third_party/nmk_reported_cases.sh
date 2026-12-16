#!/bin/sh
# NMK 实测 case：没有 Suite 脚本，K 实际操作运行中的系统验证，`result --case NAME=passed|failed[:原因]`
# 报告结论，Suite 门槛按报告判定。每一点打印 OBSERVED，并与 FIXED 表比较；表里每项注释写明修复前
# （所有 case 都要 Suite）的行为。
#
# 现场：多仓库工作区。仓库 webapp（规格分支 release/1.0.0，没有 Makefile）的 step「打开页面」（c1，K k1）
# 三个 case 全是实测；仓库 service（main，Makefile 里 Suite `backend` 声明并通过后端 case）的混合 step
# 「回归」（c2，K k2：一个 Suite case + 两个实测 case）与没有验证段的 step「接口说明」（c3，K k3）。
#
# 论证（每点打印 OBSERVED 与 PASS(FIXED)）：
# 1. 全实测、无 Makefile：k1 报一个 failed -> 门槛 failed，原因回到 k1；不调用 make；自测 run -> missing。
# 2. k1 漏报一个 case -> missing（the K did not report a verdict for this 实测 case），回到 k1。
# 3. k1 三个都报 passed -> 门槛通过，交付记录，c1 的 N 收到交付。
# 4. 混合 step：把 Suite case 写进 --case 被拒；Suite 判两个后端 case、三个实测 case（全名与 case ID 都有）报
#    passed -> 通过，交付到 N。
# 5. 没有验证段的 step：N 的 `submit development` 被拒；提交后验证段被删掉时门槛 missing，回到 k3（不变）。
# 6. 参数：未知 case 与非法结论被拒；`run` 不接受 --case。
# 7. result 的身份是文字加结论：门槛运行中同样的文字与结论是 duplicate，换了结论不是（等门槛结论）；
#    门槛通过后同样的文字换了结论是新的 result，新门槛按新结论判。
# 8. 旧台账里一个变更有两份交付（k2 合入、k9 没合入）：验收后的复跑只用 k2 的结论，通过后合入。
# 9. 门槛通过后规格分支上实测 case 的正文改了：验收后的复跑判这个 case missing（case 改过），不合入。
# 10. `实测`后跟全角空格是实测 case；`实测数据统计 case`（紧跟文字）是普通 case，由 Suite 判。
# 11. 全实测的 step 没有 Catalog，M 收到的 K 画像也给出「case 状态：3/3 已实现」。
# 运行在私有 tmux server 与隔离 HOME / GSDV_STORE_PATH 下，结束时清理（NMK_RC_KEEP=1 失败时保留现场）。
# 示例：sh tests/e2e/third_party/nmk_reported_cases.sh [gsdv 二进制]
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
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require 'digest'

# 「打开页面」的三个实测 case。
PAGE_CASES = %w[pgop01/op01 pgop01/du02 pgop01/rf03].freeze
# 漏报的实测 case 的判定说明。
UNREPORTED = 'the K did not report a verdict for this 实测 case'
# 第 1 点 k1 报告的失败原因。
REASON = '两个入口各开了一个窗口'
# 第 7 点门槛通过后 k2 改报的失败原因。
RECHECK = '复核时发现列表没有立即刷新'
# 第 10 点 k2 对全角空格实测 case 的说明（Suite 判的话说明是空的）。
FULL_WIDTH_NOTE = '全角空格的实测 case 已验证'
# 第 8 点注入的旧 K（没合入）的结论说明。
LEGACY_NOTE = '没合入的旧 K 的结论'
# 第 9 点复跑对改过的实测 case 的说明。
CHANGED = 'the case changed after the K verified it; it needs a new verdict'

# 每一点修复后的期望。键是各点观察到的事实；注释写修复前的行为。
# 示例：FIXED[:p1][:verdict] -> 'failed'（K 报告的 failed 挡住交付）。
FIXED = {
  # 1. 修复前：没有 Makefile 时 nmk-catalog 跑不出结果 -> invalid，自动重跑后挂成用户阻塞项。
  #    现在：不调用 make，逐 case 采用 K 的结论；failed 的原因回到 k1；没有阻塞项、没有交付；
  #    自测 run（不带结论）-> missing。
  p1: {gate: 'queued', verdict: 'failed', attempts: 1, make_called: false,
       case_verdicts: {'pgop01/op01' => ['passed', ''], 'pgop01/du02' => ['failed', REASON],
                       'pgop01/rf03' => ['passed', '']},
       k1_told_reason: true, suite_block: false, n_got_delivery: false, delivery_recorded: false,
       probe: 'missing'},
  # 2. 修复前：没有 Suite 声明 -> missing（no Suite in the Catalog declares this case）。
  #    现在：漏报的实测 case missing，回到 k1。
  p2: {gate: 'queued', verdict: 'missing',
       case_verdicts: {'pgop01/op01' => ['passed', ''], 'pgop01/du02' => ['passed', ''],
                       'pgop01/rf03' => ['missing', UNREPORTED]},
       k1_told_failed: true, n_got_delivery: false, delivery_recorded: false},
  # 3. 修复前：做不到。现在：全部 passed -> 通过，交付记录并到达 c1 的 N。
  p3: {gate: 'queued', verdict: 'passed', make_called: false,
       case_verdicts: PAGE_CASES.to_h { |c| [c, ['passed', '']] },
       delivery_recorded: true, n_got_delivery: true},
  # 4. 修复前：两个 UI case 没有 Suite 声明 -> missing。现在：Suite case 不能报（被拒）；Suite 只跑
  #    backend，两个实测 case 用报告的结论 -> 通过，交付到 N。
  p4: {suite_case_rejected: true, gate: 'queued', verdict: 'passed', suites_run: ['backend'],
       case_verdicts: {'d5f1f4/bk01' => ['passed', ''], 'd5f1f4/bk02' => ['passed', ''],
                       'd5f1f4/ui01' => ['passed', ''], 'd5f1f4/ui02' => ['passed', ''],
                       'd5f1f4/ui03' => ['passed', FULL_WIDTH_NOTE]},
       delivery_recorded: true, n_got_delivery: true},
  # 5. 没有验证段：不变。
  p5: {submit_refused: true,
       submit_error: 'gsdv nmk: step apdc01 has no committed verification cases; add them with spec edit',
       gate: 'queued', verdict: 'missing', detail: 'step has no committed verification cases', case_verdicts: {},
       k3_told_failed: true, n_got_delivery: false, delivery_recorded: false},
  # 6. 修复前：result 不认 --case（未知选项）。现在：result 认 --case，但未知 case、非法结论被拒；
  #    run 仍不认 --case。
  p6: {unknown_rejected: true, bad_verdict_rejected: true, run_rejected: true},
  # 7. 修复前：只比文字，换了结论也答 duplicate，新结论被丢掉（门槛运行中、门槛通过后都是）。
  #    现在：同样的文字与结论仍是 duplicate；门槛运行中换了结论 -> 被拒，等这次门槛的结论（和换了文字一样）；
  #    门槛通过后换了结论 -> 新门槛按新结论判 failed，原因回到 k2；再发通过时的结论 -> duplicate。
  p7: {running_same: 'duplicate', running_changed: 'refused: still running',
       passed_same: 'duplicate', passed_changed: 'queued', passed_changed_verdict: 'failed',
       passed_changed_ui02: ['failed', RECHECK], k2_told_reason: true},
  # 8. 修复前：复跑合并本轮所有交付的结论（后面的 K 覆盖前面的），ui01 取到没合入的 k9 的说明；而且
  #    「测过的树」也按本轮所有交付算，两份交付永远算没测过，复跑通过后又复跑（Merge recheck 不停）。
  #    现在：heads、结论、测过的树都出自同一组合入的交付，ui01 是 k2 报的（说明为空）；复跑通过，c2 合入。
  p8: {land_verdict: 'passed', land_ui01: ['passed', ''], landed: true},
  # 9. 修复前：结论只按 case 名记，case 改过后复跑照用旧的 passed，c1 合入。
  #    现在：结论记着它判定的 case 文本，改过的 op01 判 missing（case 改过），复跑不通过，c1 不合入。
  p9: {land_verdict: 'missing', land_op01: ['missing', CHANGED], land_du02: ['passed', ''], landed: false},
  # 10. 修复前：只认 `实测` 加半角空格，全角空格的 ui03 进不了 --case（被拒）、门槛判 missing。
  #     现在：全角空格是实测 case，按 k2 报的结论判；`实测数据统计 case` 仍是普通 case：--case 被拒、Suite 判。
  p10: {full_width_reported: ['passed', FULL_WIDTH_NOTE], no_space_rejected: true, no_space_by_suite: ['passed', '']},
  # 11. 修复前：没有缓存的 Catalog 时整项「未知」。现在：实测 case 总算已实现，全实测不需要 Catalog。
  p11: {case_status: 'case 状态：3/3 已实现'},
}.freeze

# 打印屏幕并结束（NMK_RC_KEEP=1 时保留 tmux 与临时目录）。示例：fail('x')。
def fail(message)
  screen = (TmuxCapture.capture(@socket, 'nmk:0.0') rescue '')
  @keep = ENV['NMK_RC_KEEP'] == '1'
  warn "kept: socket #{@socket}, dir #{@tmp}" if @keep
  abort "FAIL: #{message}\nscreen:\n#{screen}"
end

# 打印一点的观察结果，并与 FIXED 表比较。示例：judge(:p1, {verdict: 'failed', …}, evidence)。
def judge(point, facts, evidence)
  puts "OBSERVED #{point}: #{facts.to_json}"
  evidence.each { |line| puts "  #{line}" }
  want = FIXED.fetch(point)
  diff = want.reject { |key, value| facts[key] == value }
  fail("#{point} differs from FIXED: want #{diff.to_json}, got #{facts.slice(*diff.keys).to_json}") unless diff.empty?
  puts "PASS #{point} (FIXED)"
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
  # 「Start agent」的菜单却是「Stop agent」：这个 N 已在运行（gsdv 重启后恢复或准备启动），用户打开它。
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

# 「Awaiting reply」列表里某个 N 的一格：节点名（同名时带上级、放不下时只留结尾），后面是计数。
# 返回该格标题，不是这个 N 时 nil。示例：reply_cell("回归   2│…", '回归') -> "回归"。
def reply_cell(line, node)
  line.split('│').each do |cell|
    title = cell.strip.sub(/\s+\d+\z/, '').sub(/\s+(?:waited|已等) .*\z/, '')
    next if title == cell.strip
    return title if title == node || title.end_with?(" / #{node}") ||
                    (title.start_with?('…') && node.end_with?(title.delete_prefix('…')))
  end
  nil
end

# 在 N 的回复区（「Awaiting reply」列表里该节点的一格）输入 done，等它的待发出项执行。
# 示例：confirm_done('回归', 'n-…-d5f1f4')。
def confirm_done(node, n_id)
  until_true("#{n_id} drafts were not persisted") { registry.dig('drafts', n_id).to_a.any? }
  tmux('send-keys', '-t', 'nmk:0.0', 'F7') if screen.include?('[F7 Back]')
  # 列表在重排时一次点击可能落空：Escape 后重点，最多 4 次。
  focused = 4.times.any? do
    frame = until_true("reply cell #{node}") { text = screen; text if text.lines.any? { |line| reply_cell(line, node) } }
    row = frame.lines.index { |line| reply_cell(line, node) }
    click_at(row, column(frame.lines[row], reply_cell(frame.lines[row], node)) + 1)
    hit = (Timeout.timeout(5) { sleep 0.1 until screen.include?('Pending · type done to send'); true } rescue false)
    tmux('send-keys', '-t', 'nmk:0.0', 'Escape') unless hit
    hit
  end
  fail("reply cell of #{node} not focused") unless focused
  tmux('send-keys', '-l', '-t', 'nmk:0.0', 'done')
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  until_true("#{n_id} did not apply the drafts after done") { registry.dig('drafts', n_id).to_a.empty? }
  tmux('send-keys', '-t', 'nmk:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
end

# N 验收一轮交付并在回复区确认 done，等这一轮的合入出结果：返回落地 Suite 复跑的 journal 行与证据 meta。
# 示例：accept_round(n, '回归', 'c2') -> [{"purpose" => "land", "verdict" => "passed"}, {assessment…}]。
def accept_round(n, node, change)
  rows = journal.size
  before = evidence(change).size
  drafted = cli(n, 'accept', change, '1')
  fail("accept did not draft for #{change}: #{drafted}") unless drafted['pending']
  confirm_done(node, n.fetch('GSDV_AGENT_ID'))
  row = until_true("#{change} landing Suite did not finish", 90) do
    journal.drop(rows).find { |r| r['ev'] == 'suite' && r['change'] == change && r['purpose'] == 'land' && r.key?('verdict') }
  end
  sleep 1
  [row, evidence(change).drop(before).last || {}]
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

# 等一条含 text 的 digest。示例：received('k1', 'assignment c1')。
def received(id, text, seconds = 30)
  until_true("#{id} never received #{text.inspect}; got #{digests(id).last(3).inspect}", seconds) do
    digests(id).find { |digest| digest.include?(text) }
  end
end

# 以 NMK agent 身份跑 `gsdv nmk`，返回 (成功?, 解析后的 stdout 或 stderr)。示例：nmk(k1, 'show')。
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

# `gsdv nmk` 必须失败且 stderr 含 text；返回 stderr。示例：refused(k1, 'no such case', 'result', …)。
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
  out
end

# 写一个通用 Suite 夹具：Makefile 的 nmk-* 入口只用 exec；Catalog 是 suites 原样，
# nmk-run 把该 Suite 声明的 case 都报 passed；@hold 文件存在时 nmk-run 等它被删掉（门槛停在运行中）。
# 示例：write_suite(dir, [{name: 'backend', cases: ['d5f1f4/bk01']}])。
def write_suite(dir, suites)
  File.write(File.join(dir, 'Makefile'), ".PHONY: nmk-catalog nmk-run\nnmk-catalog:\n\t@exec ruby suite.rb catalog\nnmk-run:\n\t@exec ruby suite.rb run\n")
  File.write(File.join(dir, 'suite.rb'), <<~SUITE)
    require 'json'
    suites = JSON.parse(#{suites.to_json.inspect})
    if ARGV.first == 'catalog'
      puts JSON.generate(suites: suites)
    else
      sleep 0.1 while File.exist?(#{@hold.inspect})
      suite = suites.find { |s| s['name'] == ENV.fetch('NMK_SUITE') }
      puts JSON.generate(cases: suite.fetch('cases').to_h { |c| [c, {status: 'passed'}] })
    end
  SUITE
end

# 一个仓库：root.md 声明目标分支、一个 project、一个 task 文件，提交在该分支上；suites 不为 nil 时根上有 Suite 夹具。
# 示例：make_repo(dir, 'r001', 'release/1.0.0', 'p001.web', {'t001.task-pages.md' => text}, nil)。
def make_repo(dir, root_id, branch, project, tasks, suites)
  folder = File.join(dir, 'gsdv-spec', 'ps', project)
  FileUtils.mkdir_p(folder)
  # 仓库兜底意图 e2e（一条意图线一个 M：没有意图的提交会挂起），store 里这条线归 m1。
  File.write(File.join(dir, 'gsdv-spec', "#{root_id}.root.md"), "# #{File.basename(dir)}\n\n意图：e2e\n\n目标分支：#{branch}\n")
  File.write(File.join(folder, 'root.md'), "# #{project.split('.', 2).last}\n\n项目说明。\n")
  tasks.each { |file, text| File.write(File.join(folder, file), text) }
  write_suite(dir, suites) if suites
  git(dir, 'init', '-q', '-b', branch)
  git(dir, 'add', '-A')
  git(dir, 'commit', '-q', '-m', 'fixture')
end

# 在 step N 的终端里说一句话，fixture 在这一轮（用户开启）里跑 `gsdv nmk submit development TEXT`；
# 返回 fixture 记录的 {status, out, err}。示例：submit_turn('pgop01', '打开页面', '打开页面：…') -> {"status" => 0, …}。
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

# submit_turn 且必须成功，返回新变更号。示例：submit_in_turn('pgop01', '打开页面', '打开页面：…') -> "c1"。
def submit_in_turn(step, title, text)
  ran = submit_turn(step, title, text)
  fail("#{title} submit: #{ran}") unless ran['status'].zero?
  JSON.parse(ran['out']).fetch('change_id')
end

# 把 service 规格分支（main）上「接口说明」的验证段换成 section（nil 时删掉整段）并提交，模拟 spec edit。
# 示例：set_apdc01_cases("### 需要验证如下\n#### 文档可读 case {#dc01}\n") -> 提交一次。
def set_apdc01_cases(section)
  repo = File.join(@workspace, 'service')
  path = File.join(repo, 'gsdv-spec', 'ps', 'p001.api', 't001.task-regress.md')
  head, = File.read(path).split(/(?=## \[ \]apdc01)/, 2)
  File.write(path, head + "## [ ]apdc01 接口说明\n补充接口的说明文档。\n\n#{section}\n")
  git(repo, 'commit', '-q', '-am', section ? 'apdc01: add verification' : 'apdc01: drop verification')
end

# K 在自己的 worktree 里提交文件（path => 内容）。示例：commit_in(k1, 'c1', 'page.txt' => "x\n")。
def commit_in(k, change, files)
  tree = registry.dig('worktrees', k.fetch('GSDV_AGENT_ID'), 'path') || fail("#{change}: no worktree")
  files.each { |file, text| File.write(File.join(tree, file), text) }
  git(tree, 'add', '--', *files.keys)
  git(tree, 'commit', '-q', '-m', "#{change} work")
  tree
end

# K 交付一个变更的 `result` 参数：每次同样的文字，cases 是 --case 的值。
# 示例：result_args('c1', ['op01=passed']) -> ["result", "c1", "c1 完成：…", "--plan", "0", "--case", "op01=passed"]。
def result_args(change, cases)
  ['result', change, "#{change} 完成：实测 case 已在运行中的系统上验证", '--plan', '0',
   *cases.flat_map { |value| ['--case', value] }]
end

# 一次 result 的回复归类：duplicate、queued（门槛排队）或被拒的原因。示例：answer(nmk(k, …)) -> "duplicate"。
def answer((ok, out))
  return "refused: #{out.include?('still running') ? 'still running' : out.strip}" unless ok
  out['duplicate'] ? 'duplicate' : out['gate'].to_s
end

# K 交付（cases 是 --case 的值）并等门槛跑完：返回 [result 回复, journal 的 suite 行, 证据 meta.json 列表（新的在后）]。
# 示例：gate(k1, 'c1', ['op01=passed']) -> [{"gate" => "queued"}, {"verdict" => "missing"}, [{assessment…}]]。
def gate(k, change, cases = [])
  rows = journal.size
  before = evidence(change).size
  reply = cli(k, *result_args(change, cases))
  row = until_true("#{change} gate did not finish", 90) do
    journal.drop(rows).find { |r| r['ev'] == 'suite' && r['change'] == change && r.key?('verdict') }
  end
  sleep 1
  [reply, row, evidence(change).drop(before)]
end

# 一个变更所有门槛尝试的 meta.json（按修改时间）。示例：evidence('c1').last['assessment']['verdict']。
def evidence(change)
  Dir.glob(File.join(@nmk_dir, 'evidence', change, '*', 'meta.json')).sort_by { |f| File.mtime(f) }
     .map { |f| JSON.parse(File.read(f)).merge('dir' => File.dirname(f)) }
end

# 判定里每个 case 的 [verdict, detail]。示例：case_verdicts(meta) -> {"pgop01/rf03" => ["missing", "the K …"]}。
def case_verdicts(assessment)
  assessment.fetch('cases', {}).transform_values { |c| [c['verdict'], c['detail'].to_s] }
end

# 一次门槛尝试里跑过的 Suite（按 <suite>.stdout.json）。示例：suites_run(meta) -> ["backend"]。
def suites_run(meta)
  Dir.glob(File.join(meta['dir'], '*.stdout.json')).map { |f| File.basename(f, '.stdout.json') }.sort
end

# 交付有没有记录（台账 deliveries / results 里有这个 K）。示例：delivered?('c1', 'k1') -> false。
def delivered?(change, k)
  entry = registry.dig('changes', change)
  !entry.fetch('deliveries', {})[k].nil? || !entry.fetch('results', {})[k].nil?
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
# 短路径：agent 的 Unix socket 路径有长度上限（SUN_LEN）。
@tmp = Dir.mktmpdir('grc', '/tmp')
@socket = "gsdv-nmk-reported-cases-#{Process.pid}"
@pane = 'nmk:0.0'
@hold = File.join(@tmp, 'hold-suite')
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

  # webapp：没有 Makefile。「打开页面」三个实测 case。
  pages = <<~MD
    # pages

    页面功能。

    ## [ ]pgop01 打开页面
    从入口打开页面。

    ### 需要验证如下
    #### 实测 打开与重开 case {#op01}
    从入口打开页面，关闭后再次打开，状态正确恢复。
    #### 实测 双入口 case {#du02}
    两个入口同时打开时只有一个窗口。
    #### 实测 刷新保持 case {#rf03}
    刷新后页面保持上次的筛选条件。

  MD
  make_repo(File.join(@workspace, 'webapp'), 'r001', 'release/1.0.0', 'p001.web', {'t001.task-pages.md' => pages}, nil)
  # service：Makefile 里 Suite backend 声明并通过后端 case bk01 与 bk02（`实测数据统计`，紧跟文字，不是实测）；
  # 三个界面 case 是实测（ui03 的 `实测` 后是全角空格）。
  regress = <<~MD
    # regress

    回归与接口说明。

    ## [ ]d5f1f4 回归
    主链路的回归。

    ### 需要验证如下
    #### 接口回归 case {#bk01}
    接口返回的分片与校验和正确。
    #### 实测 弹窗回归 case {#ui01}
    新建弹窗的校验提示正确。
    #### 实测 列表刷新回归 case {#ui02}
    操作完成后列表即时刷新。
    #### 实测　列表排序回归 case {#ui03}
    按列排序后翻页仍保持排序。
    #### 实测数据统计 case {#bk02}
    统计接口返回的条数与明细一致。

    ## [ ]apdc01 接口说明
    补充接口的说明文档。

  MD
  make_repo(File.join(@workspace, 'service'), 'a001', 'main', 'p001.api', {'t001.task-regress.md' => regress},
            [{name: 'backend', cases: ['d5f1f4/bk01', 'd5f1f4/bk02']}])

  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: true, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}}}]}.to_json)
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
  [['webapp', 'pgop01', '打开页面', '打开页面：从入口打开页面'],
   ['service', 'd5f1f4', '回归', '回归：接口与界面'],
   ['service', 'apdc01', '接口说明', '接口说明：补充接口文档']].each do |repo, id, title, text|
    select_repo(repo)
    row_menu(title, 'Start agent')
    sources[id] = agent_ending(id).fetch('GSDV_AGENT_ID')
    if id == 'apdc01'
      # 第 5 点前半：没有验证段的 step 连开发都提交不了；补上一个 case 再提交（之后在 K 交付前删掉）。
      @apdc01_refused = submit_turn(id, title, text)
      set_apdc01_cases("### 需要验证如下\n#### 文档可读 case {#dc01}\n接口文档描述了分片与校验和。\n")
    end
    changes << submit_in_turn(id, title, text)
  end
  fail("change IDs #{changes}") unless changes == %w[c1 c2 c3]
  m1 = identity('m1')
  ks = %w[c1 c2 c3].to_h { |change| [change, cli(m1, 'dispatch', change, "实现 #{change}", '--plan', '0', '--new').fetch('worker_id')] }
  fail("workers #{ks}") unless ks == {'c1' => 'k1', 'c2' => 'k2', 'c3' => 'k3'}
  ks.each { |change, k| received(k, "assignment #{change} plan 0") }
  k = ks.transform_values { |id| identity(id) }
  page_n = sources['pgop01']
  puts 'PASS setup: webapp (release/1.0.0, no Makefile) c1/k1 打开页面; service (main, Suite backend) c2/k2 回归, c3/k3 接口说明'

  # 11. c1 提交时 M 收到的 K 画像：webapp 从没跑过 Catalog。
  submitted = received('m1', 'submit c1 development')
  judge(:p11, {case_status: submitted[/case 状态：[^\n]*/]},
        ["m1 digest (submit c1): #{submitted[/K 画像.*/m].to_s.lines.first(3).map(&:strip).join(' | ')} … #{submitted[/case 状态：[^\n]*/]}"])

  # 6（前半）：参数错误在门槛之前被拒，台账不动。
  unknown = refused(k['c1'], 'has no such case', 'result', 'c1', '未知 case', '--plan', '0', '--case', 'zz99=passed')
  bad = refused(k['c1'], 'is not passed or failed', 'result', 'c1', '非法结论', '--plan', '0', '--case', 'op01=ok')
  run_err = refused(k['c1'], 'unexpected arguments', 'run', 'c1', '--plan', '0', '--case', 'op01=passed')
  judge(:p6, {unknown_rejected: !unknown.empty?, bad_verdict_rejected: !bad.empty?, run_rejected: !run_err.empty?},
        ["unknown case: #{unknown}", "bad verdict: #{bad}", "run --case: #{run_err}"])

  # 1. 全实测、无 Makefile：k1 报一个 failed。
  commit_in(k['c1'], 'c1', 'page.txt' => "page entry\n")
  n_before = digests(page_n).size
  k1_before = digests('k1').size
  reply, row, metas = gate(k['c1'], 'c1', ['op01=passed', "pgop01/du02=failed:#{REASON}", 'rf03=passed'])
  told = until_true('k1 got no gate failure', 15) { digests('k1').drop(k1_before).find { |d| d.include?('Suite gate of your result c1') } }
  probe_ok, probe = nmk(k['c1'], 'run', 'c1', '--plan', '0')
  last = metas.last || {}
  judge(:p1, {gate: reply['gate'], verdict: row['verdict'], attempts: metas.size,
              make_called: File.exist?(File.join(last['dir'].to_s, 'catalog.json')),
              case_verdicts: case_verdicts(last.fetch('assessment', {})),
              k1_told_reason: told.include?(REASON),
              suite_block: registry.dig('changes', 'c1', 'blocks').to_a.any? { |b| b['action'].to_s.include?('suite') },
              n_got_delivery: digests(page_n).drop(n_before).any? { |d| d.include?('delivery c1') },
              delivery_recorded: delivered?('c1', 'k1'), probe: probe_ok ? probe['probe'] : "error: #{probe}"},
        ["result reply: #{reply.to_json}", "journal: #{row.to_json}", "assessment: #{last['assessment'].to_json}",
         "evidence files: #{Dir.children(last['dir'].to_s).sort rescue []}", "k1 digest: #{told.strip}",
         "k1 `nmk run c1 --plan 0`: #{probe_ok ? probe.slice('probe', 'assessment').to_json : probe.strip}"])

  # 2. k1 漏报 rf03。
  k1_before = digests('k1').size
  reply, row, metas = gate(k['c1'], 'c1', ['op01=passed', 'du02=passed'])
  told = until_true('k1 got no gate failure', 15) { digests('k1').drop(k1_before).find { |d| d.include?('Suite gate of your result c1') } }
  last = metas.last
  judge(:p2, {gate: reply['gate'], verdict: row['verdict'], case_verdicts: case_verdicts(last['assessment']),
              k1_told_failed: told.include?(UNREPORTED),
              n_got_delivery: digests(page_n).drop(n_before).any? { |d| d.include?('delivery c1') },
              delivery_recorded: delivered?('c1', 'k1')},
        ["result reply: #{reply.to_json}", "journal: #{row.to_json}", "assessment: #{last['assessment'].to_json}",
         "k1 digest: #{told.strip}"])

  # 3. k1 三个都报 passed。
  reply, row, metas = gate(k['c1'], 'c1', ['op01=passed', 'du02=passed', 'pgop01/rf03=passed'])
  delivery = received(page_n, 'delivery c1', 60)
  last = metas.last
  judge(:p3, {gate: reply['gate'], verdict: row['verdict'],
              make_called: File.exist?(File.join(last['dir'], 'catalog.json')),
              case_verdicts: case_verdicts(last['assessment']), delivery_recorded: delivered?('c1', 'k1'),
              n_got_delivery: !delivery.nil?},
        ["result reply: #{reply.to_json}", "journal: #{row.to_json}", "assessment: #{last['assessment'].to_json}",
         "ledger c1 delivery: #{registry.dig('changes', 'c1', 'deliveries', 'k1').to_json}",
         "c1's N digest: #{delivery.lines.first.strip}"])

  # 4. 混合 step：Suite case 不能报；Suite backend + 三个实测 case。Suite 先停在运行中（@hold），
  #    第 7 点在这期间重发 result。
  commit_in(k['c2'], 'c2', 'regress.txt' => "regression\n")
  suite_case = refused(k['c2'], 'is not a 实测 case', 'result', 'c2', 'Suite case 报结论', '--plan', '0',
                       '--case', 'ui01=passed', '--case', 'd5f1f4/bk01=passed')
  no_space = refused(k['c2'], 'is not a 实测 case', 'result', 'c2', '紧跟文字的 case 报结论', '--plan', '0',
                     '--case', 'ui01=passed', '--case', 'bk02=passed')
  verdicts = ['ui01=passed', 'd5f1f4/ui02=passed', "ui03=passed:#{FULL_WIDTH_NOTE}"]
  File.write(@hold, '')
  rows = journal.size
  before = evidence('c2').size
  reply = cli(k['c2'], *result_args('c2', verdicts))
  until_true('c2 gate did not start') do
    journal.drop(rows).find { |r| r['ev'] == 'suite' && r['change'] == 'c2' && r['state'] == 'running' }
  end
  # 7（前半）：门槛停在运行中，同样的文字与结论、同样的文字换了结论。
  running_same = nmk(k['c2'], *result_args('c2', verdicts))
  running_changed = nmk(k['c2'], *result_args('c2', ['ui01=passed', "d5f1f4/ui02=failed:#{RECHECK}", 'ui03=passed']))
  File.delete(@hold)
  row = until_true('c2 gate did not finish', 90) do
    journal.drop(rows).find { |r| r['ev'] == 'suite' && r['change'] == 'c2' && r.key?('verdict') }
  end
  sleep 1
  delivery = received(sources['d5f1f4'], 'delivery c2', 60)
  last = evidence('c2').drop(before).last
  judge(:p4, {suite_case_rejected: !suite_case.empty?, gate: reply['gate'], verdict: row['verdict'],
              suites_run: suites_run(last), case_verdicts: case_verdicts(last['assessment']),
              delivery_recorded: delivered?('c2', 'k2'), n_got_delivery: !delivery.nil?},
        ["Suite case in --case: #{suite_case}", "result reply: #{reply.to_json}", "journal: #{row.to_json}",
         "catalog.json: #{File.read(File.join(last['dir'], 'catalog.json')).strip}",
         "assessment: #{last['assessment'].to_json}", "c2's N digest: #{delivery.lines.first.strip}"])
  # 10. 全角空格的 ui03 按 k2 的结论判；紧跟文字的 bk02 不能报、由 Suite 判。
  judge(:p10, {full_width_reported: case_verdicts(last['assessment'])['d5f1f4/ui03'], no_space_rejected: !no_space.empty?,
               no_space_by_suite: case_verdicts(last['assessment'])['d5f1f4/bk02']},
        ["`实测\\u3000列表排序回归 case` -> #{case_verdicts(last['assessment'])['d5f1f4/ui03']}",
         "`实测数据统计 case` in --case: #{no_space}",
         "`实测数据统计 case` in the gate -> #{case_verdicts(last['assessment'])['d5f1f4/bk02']} (backend Suite)"])

  # 7（后半）：门槛通过后，再发通过时的结论；再把 ui02 改报 failed。
  passed_same = nmk(k['c2'], *result_args('c2', verdicts))
  k2_before = digests('k2').size
  reply, row, metas = gate(k['c2'], 'c2', ['ui01=passed', "d5f1f4/ui02=failed:#{RECHECK}", "ui03=passed:#{FULL_WIDTH_NOTE}"])
  told = until_true('k2 got no gate failure', 15) { digests('k2').drop(k2_before).find { |d| d.include?('Suite gate of your result c2') } }
  last = metas.last || {}
  judge(:p7, {running_same: answer(running_same), running_changed: answer(running_changed),
              passed_same: answer(passed_same), passed_changed: reply['gate'] || (reply['duplicate'] && 'duplicate'),
              passed_changed_verdict: row && row['verdict'],
              passed_changed_ui02: case_verdicts(last.fetch('assessment', {}))['d5f1f4/ui02'],
              k2_told_reason: told.to_s.include?(RECHECK)},
        ["gate running, same text + verdicts: #{running_same.to_json}",
         "gate running, ui02 changed to failed: #{running_changed.to_json}",
         "gate passed, same text + verdicts: #{passed_same.to_json}",
         "gate passed, ui02 changed to failed: #{reply.to_json}; journal #{row.to_json}",
         "assessment: #{last['assessment'].to_json}", "k2 digest: #{told.to_s.strip.lines.first(2).join(' ')}"])

  # 5. 没有验证段的 step：提交被拒（见上）；提交之后规格分支上的验证段又被删掉，k3 交付 c3。
  set_apdc01_cases(nil)
  commit_in(k['c3'], 'c3', 'api.md' => "# 接口\n")
  n_before = digests(sources['apdc01']).size
  k3_before = digests('k3').size
  reply, row, metas = gate(k['c3'], 'c3')
  told = until_true('k3 got no gate failure', 15) { digests('k3').drop(k3_before).find { |d| d.include?('Suite gate of your result c3') } }
  last = metas.last
  judge(:p5, {submit_refused: !@apdc01_refused['status'].zero?, submit_error: @apdc01_refused['err'].to_s.strip,
              gate: reply['gate'], verdict: row['verdict'], detail: last.dig('assessment', 'detail'),
              case_verdicts: case_verdicts(last['assessment']), k3_told_failed: !told.nil?,
              n_got_delivery: digests(sources['apdc01']).drop(n_before).any? { |d| d.include?('delivery c3') },
              delivery_recorded: delivered?('c3', 'k3')},
        ["first submit (no verification section): #{@apdc01_refused.to_json}",
         "result reply: #{reply.to_json}", "journal: #{row.to_json}", "assessment: #{last['assessment'].to_json}",
         "k3 digest: #{told.strip}"])

  # 9. c1 的门槛通过（第 3 点）后，用户在 release/1.0.0 上改了实测 case op01 的正文；c1 的 N 验收并确认。
  webapp = File.join(@workspace, 'webapp')
  pages_doc = File.join(webapp, 'gsdv-spec', 'ps', 'p001.web', 't001.task-pages.md')
  File.write(pages_doc, File.read(pages_doc).sub('状态正确恢复。', '状态正确恢复，窗口位置也不变。'))
  git(webapp, 'commit', '-q', '-am', 'pgop01: op01 also keeps the window position')
  row, meta = accept_round(identity(page_n), '打开页面', 'c1')
  verdicts = case_verdicts(meta.fetch('assessment', {}))
  sleep 1
  judge(:p9, {land_verdict: row['verdict'], land_op01: verdicts['pgop01/op01'], land_du02: verdicts['pgop01/du02'],
              landed: !registry.dig('changes', 'c1', 'landed_at').nil?},
        ["landing Suite journal: #{row.to_json}", "assessment: #{meta['assessment'].to_json}",
         "release/1.0.0 op01 now: #{git(webapp, 'show', 'release/1.0.0:gsdv-spec/ps/p001.web/t001.task-pages.md')[/#### 实测 打开与重开.*?\n.*?\n/m].to_s.strip.tr("\n", ' ')}",
         "ledger c1 landed_at: #{registry.dig('changes', 'c1', 'landed_at').inspect}"])

  # 8. 旧台账：c2 另有一份没合入的交付（k9，较早的多 K 变更才有）。停掉 gsdv，往台账里加上它再启动。
  tmux('respawn-pane', '-k', '-t', 'nmk:0.0', '-c', @workspace, 'exec sleep 600')
  sleep 1.5
  data = JSON.parse(File.read(@store))
  c2 = data['workspaces'][0]['nmk']['changes']['c2']
  c2['deliveries']['k9'] = c2['deliveries']['k2'].merge(
    'branch' => 'nmk/c2-k9', 'reported' => {'d5f1f4/ui01' => {'status' => 'passed', 'detail' => LEGACY_NOTE}}
  )
  File.write(@store, JSON.generate(data))
  old_token = identity(sources['d5f1f4'])['GSDV_NMK_TOKEN']
  tmux('respawn-pane', '-k', '-t', 'nmk:0.0', '-c', @workspace, "exec #{command}")
  until_true('NMK canvas not shown after the restart') { screen.include?('[ ▤ ]') }
  until_true('git check still running after the restart') { !screen.include?('Checking git') }
  select_repo('service')
  row_menu('回归', 'Start agent')
  regress_n = until_true('回归 N did not start again') do
    id = identity(sources['d5f1f4'])
    id if id['GSDV_NMK_TOKEN'] != old_token
  end
  row, meta = accept_round(regress_n, '回归', 'c2')
  # A passed landing run lands right after; a failed one never does.
  (Timeout.timeout(60) { sleep 0.2 until registry.dig('changes', 'c2', 'landed_at') } rescue nil) if row['verdict'] == 'passed'
  judge(:p8, {land_verdict: row['verdict'], land_ui01: case_verdicts(meta.fetch('assessment', {}))['d5f1f4/ui01'],
              landed: !registry.dig('changes', 'c2', 'landed_at').nil?},
        ["injected k9 delivery: #{c2['deliveries']['k9'].to_json}",
         "c2 merges: #{registry.dig('changes', 'c2', 'merges').to_json}",
         "landing Suite journal: #{row.to_json}", "assessment: #{meta['assessment'].to_json}",
         "ledger c2 landed_at: #{registry.dig('changes', 'c2', 'landed_at').inspect}"])
  puts 'PASS all points match FIXED'
ensure
  unless @keep
    E2eCleanup.stop_tmux(@socket)
    E2eCleanup.remove_dir(@tmp)
  end
end
RUBY
