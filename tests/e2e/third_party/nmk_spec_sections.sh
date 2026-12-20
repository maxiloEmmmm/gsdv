#!/bin/sh
# NMK spec edit 的节点边界：task 文件只由 step 标题（`## [ ]<id> 标题`）与文件尾的 `## References` 划分，
# 其他任何标题（`## 验收范围`、step 里的 `## 附录`）都是所在节点的正文。每一点打印 OBSERVED，并与 FIXED
# 表比较；表里每项注释写明修复前（任何 `## ` 标题都截断节点正文）的行为。全部点跑完后才判失败。
#
# 现场：单仓库工作区（根即仓库，规格在 main 上）。task「sections」的引言里有 `## 验收范围` 段，step
# 「窗口打开」（aaaaa1）的正文在验证段之后有 `## 附录` 段，之后是 step「窗口关闭」（bbbbb2）与文件尾的
# `## References`。文档没有意图，都归工作区 N（一个意图一个 N）：用户从 task 行启动它；它的 spec 编辑立即
# 提交（每条带 `--why`，回复在加载读到提交后才回来，紧接着的下一条编辑看到的就是新文字）。
#
# 论证（每点打印 OBSERVED 与 PASS(FIXED)）：
# 1. N 改 task 的 `## 验收范围` 下的段落：成功并提交到 main。
# 2. N 连同标题行 `## 验收范围` 一起改：成功。
# 3. N 改 step aaaaa1 `## 附录` 下的文字并新增一个 `## 附录二` 段：成功；验证段与 case ID 不变，下一个 step 不动。
# 4. N 改 task 的片段带 step 标题行：仍被拒，错误说明 step 标题行是节点边界、给出正确写法。
# 5. N 把文字粘到 step 标题行上（删掉其前的换行）：被拒，step 标题不会消失。
# 6. N 改文件尾 `## References` 的条目：成功（不变）。
# 7. N 的 add-step：新 step 插在最后一个 step 之后、`## References` 之前（不变）。
# 用例（E2E_ONLY=<用例>[,…] 只跑这些，E2E_ONLY=list 列出；现场每次都搭）：section-paragraph（1）、section-heading（2）、
# step-appendix（3）、step-heading-refused（4）、boundary-kept（5）、references-add-step（6、7：第 7 点核对文件尾是第 6 点改过的条目）。
# 运行在私有 tmux server 与隔离 HOME / GSDV_STORE_PATH 下，结束时清理（NMK_SS_KEEP=1 失败时保留现场）。
# 示例：sh tests/e2e/third_party/nmk_spec_sections.sh [gsdv 二进制]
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
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'section-paragraph' => '1: the N edits a paragraph under a task heading (## 验收范围) and it commits to main',
  'section-heading' => '2: the N edits that ## heading line together with its paragraph',
  'step-appendix' => '3: edit under a step ## 附录 plus a new ## 附录二 section; cases and the next step stay',
  'step-heading-refused' => '4: a task edit carrying a step heading line is refused, naming the node boundary and the right form',
  'boundary-kept' => '5: gluing text onto a step heading (removing its newline) is refused; the heading stays',
  'references-add-step' => '6-7: a ## References entry edit commits; add-step lands after the last step, before ## References',
})

# task 文件（仓库相对路径）。
TASK_FILE = 'gsdv-spec/ps/p001.app/t001.task-sections.md'
# task 文件初始内容：引言带普通二级标题，step 正文带 `## 附录`，文件尾是 References。
TASK_TEXT = <<~MD
  # sections

  窗口相关的需求。

  ## 验收范围

  只验收打开与关闭。

  范围之外的需求另开 task。

  ## [ ]aaaaa1 窗口打开

  从入口打开窗口。

  ### 需要验证如下
  #### 打开 case {#op01}
  点击入口后窗口出现。

  ## 附录

  附录说明。

  ## [ ]bbbbb2 窗口关闭

  关闭窗口。

  ## References
  [1] https://example.com/rfc
MD

# 每一点修复后的期望。键是各点观察到的事实；注释写修复前的行为。
# 示例：FIXED[:p1][:ok] -> true（task N 改 `## 验收范围` 下的段落成功）。
FIXED = {
  # 1. 修复前：task 正文到第一个 `## ` 为止，`## 验收范围` 之后的段落不属于任何节点 ->
  #    「fragment appears 0 times in this node」。
  p1: {ok: true, error: '', on_main: true},
  # 2. 修复前：0 次，且提示「标题行不属于本节点的正文」（误导：普通标题本来就能写）。
  p2: {ok: true, error: '', on_main: true},
  # 3. 修复前：step 正文到 `## 附录` 为止 -> 0 次；新文字里的 `## 附录二` 也会被 lint 拒绝。
  p3: {ok: true, error: '', on_main: true, cases_kept: true, next_step_kept: true},
  # 4. 不变：带 step 标题行的片段被拒；现在错误点明是 step 标题行（节点边界）。
  p4: {ok: false, names_step_heading: true, shows_fix: true},
  # 5. 修复前：`另开 task。` 在 `## 验收范围` 之后，0 次被拒。现在：找到了，但改动会删掉节点边界 -> 被拒。
  p5: {ok: false, boundary_error: true, heading_kept: true},
  # 6. 不变：References 条目可改。
  p6: {ok: true, error: '', on_main: true},
  # 7. 不变：add-step 插在 `## References` 之前。
  p7: {ok: true, placed: true},
}.freeze

# 打印屏幕并结束（NMK_SS_KEEP=1 时保留 tmux 与临时目录）。示例：fail('x')。
def fail(message)
  screen = (TmuxCapture.capture(@socket, 'nmk:0.0') rescue '')
  @keep = ENV['NMK_SS_KEEP'] == '1'
  warn "kept: socket #{@socket}, dir #{@tmp}" if @keep
  abort "FAIL: #{message}\nscreen:\n#{screen}"
end

# 打印一点的观察结果并与 FIXED 表比较；不一致记下来，全部点跑完后再判。
# 示例：judge(:p1, {ok: true, …}, evidence)。
def judge(point, facts, evidence)
  puts "OBSERVED #{point}: #{facts.to_json}"
  evidence.each { |line| puts "  #{line}" }
  want = FIXED.fetch(point)
  diff = want.reject { |key, value| facts[key] == value }
  if diff.empty?
    puts "PASS #{point} (FIXED)"
  else
    @mismatches << "#{point}: want #{diff.to_json}, got #{facts.slice(*diff.keys).to_json}"
    puts "DIFF #{point}: want #{diff.to_json}"
  end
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
# 示例：tree_row('窗口打开') -> [5, 40, "… 窗口打开 >_"]。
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

# 右键树上一行的标签并点菜单项。示例：row_menu('窗口打开', 'Start agent')。
def row_menu(label, item)
  row, x, = tree_row(label)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<2;#{x + 2};#{row + 1}M\e[<2;#{x + 2};#{row + 1}m")
  entry = ->(line) { line.include?(item) && !line.include?("→ #{item}") }
  menu = until_true("menu lacks #{item}") { text = screen; text if text.lines.any?(&entry) }
  at = menu.lines.index(&entry)
  click_at(at, column(menu.lines[at], item) + item.length / 2 + 1)
end

# fixture 记录的、ID 以 -<suffix> 结尾的 agent 环境。示例：agent_ending('ws') -> {GSDV_AGENT_ID: n-ws}。
def agent_ending(suffix)
  until_true("agent -#{suffix} did not start") do
    Dir.glob(File.join(@log, '*.json')).filter_map { |f| JSON.parse(File.read(f)) rescue nil }
       .find { |env| env['GSDV_AGENT_ID'].to_s.end_with?("-#{suffix}") }
  end
end

# 以 NMK agent 身份跑 `gsdv nmk`，返回 (成功?, 解析后的 stdout 或 stderr)。示例：nmk(n, 'show')。
def nmk(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkWhy.args(args))
  status.success? ? [true, JSON.parse(out)] : [false, err.strip]
end

# 以 N 的身份 `spec edit NODE`，old / new 写进临时文件；返回 (成功?, 回复或错误)。
# 示例：spec_edit(task_n, 'n-…-t001', '只验收', '只验收全部') -> [true, {"commit" => …}]。
def spec_edit(scope, node, old, new)
  File.write(@old_file, old)
  File.write(@new_file, new)
  nmk(scope, 'spec', 'edit', node, '--old-file', @old_file, '--new-file', @new_file)
end

# 在目录里跑 git（不读用户全局配置之外的系统配置）。示例：git(dir, 'rev-parse', 'HEAD')。
def git(dir, *args)
  env = {'HOME' => @home, 'GIT_CONFIG_NOSYSTEM' => '1'}
  out, err, status = Open3.capture3(env, 'git', '-C', dir, *args)
  fail("git #{args.join(' ')} in #{dir}: #{err}") unless status.success?
  out
end

# main 上的 task 文件。示例：main_doc.include?('## References')。
def main_doc
  git(@workspace, 'show', "main:#{TASK_FILE}")
end

# 一次 spec edit 的事实：成功?、错误（成功时为空）、新文字是否在 main 上。
# 示例：facts_of([true, {…}], '只验收全部') -> {ok: true, error: '', on_main: true}。
def facts_of((ok, out), text)
  {ok: ok, error: ok ? '' : out, on_main: main_doc.include?(text)}
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
# 短路径：agent 的 Unix socket 路径有长度上限（SUN_LEN）。
@tmp = Dir.mktmpdir('gss', '/tmp')
@socket = "gsdv-nmk-spec-sections-#{Process.pid}"
@pane = 'nmk:0.0'
@mismatches = []
begin
  root = File.join(@tmp, 's')
  @workspace = File.join(root, 'ws')
  @log = File.join(root, 'providers')
  @store = File.join(root, 'store', 'store.json')
  @home = File.join(root, 'home')
  @binary = File.join(root, 'gsdv')
  @old_file = File.join(root, 'old.md')
  @new_file = File.join(root, 'new.md')
  bin = File.join(root, 'bin')
  FileUtils.mkdir_p([@workspace, @log, File.dirname(@store), @home, bin], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  # gsdv 以用户身份提交规格：测试 HOME 的全局 git 配置要有身份。
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = Spec Fixture\n\temail = spec@example.test\n")

  # 单仓库：规格在根上，root.md 声明目标分支 main。
  spec = File.join(@workspace, 'gsdv-spec')
  FileUtils.mkdir_p(File.join(spec, 'ps', 'p001.app'))
  File.write(File.join(spec, 'r001.root.md'), "# ws\n\n目标分支：main\n")
  File.write(File.join(spec, 'ps', 'p001.app', 'root.md'), "# app\n\n项目说明。\n")
  File.write(File.join(@workspace, TASK_FILE), TASK_TEXT)
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'fixture')

  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: true, managers: {m1: 'M1'}}}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '220', '-y', '56', '-c', @workspace, '-s', 'nmk', "exec #{command}")
  until_true('NMK canvas not shown') { screen.include?('[ ▤ ]') }
  until_true('git check still running') { !screen.include?('Checking git') }

  # One N per intent: the task row's Start agent starts the workspace N, which owns these
  # documents (no intent); it edits the task and the step alike.
  row_menu('sections', 'Start agent')
  task_n = agent_ending('ws')
  step_n = task_n
  task_node = 'n-root-r001-p001-t001'
  puts "PASS setup: the N #{task_n['GSDV_AGENT_ID']} edits task #{task_node} and step aaaaa1"

  if E2eCases.run?('section-paragraph')
    # 1. task N 改 `## 验收范围` 下的段落。
    reply = spec_edit(task_n, task_node, "只验收打开与关闭。", "只验收打开、关闭与重开。")
    judge(:p1, facts_of(reply, '只验收打开、关闭与重开。'), ["reply: #{reply.last.to_json}"])
  end

  if E2eCases.run?('section-heading')
    # 2. task N 连同标题行一起改。
    reply = spec_edit(task_n, task_node, "## 验收范围\n\n只验收", "## 验收与回归范围\n\n只验收")
    judge(:p2, facts_of(reply, "## 验收与回归范围\n\n只验收"), ["reply: #{reply.last.to_json}"])
  end

  if E2eCases.run?('step-appendix')
    # 3. step N 改 `## 附录` 下的文字，并新增一个普通二级标题段。
    reply = spec_edit(step_n, 'aaaaa1', "附录说明。\n", "附录说明，含补充。\n\n## 附录二\n\n补充内容。\n")
    doc = main_doc
    judge(:p3, facts_of(reply, "附录说明，含补充。\n\n## 附录二\n\n补充内容。\n").merge(
      cases_kept: doc.include?("### 需要验证如下\n#### 打开 case {#op01}\n点击入口后窗口出现。\n\n## 附录\n"),
      next_step_kept: doc.include?("补充内容。\n\n## [ ]bbbbb2 窗口关闭\n")
    ), ["reply: #{reply.last.to_json}"])
  end

  if E2eCases.run?('step-heading-refused')
    # 4. task N 的片段带 step 标题行。
    reply = spec_edit(task_n, task_node, "## [ ]aaaaa1 窗口打开\n\n从入口打开窗口。", "## [ ]aaaaa1 窗口打开\n\n从入口或快捷键打开窗口。")
    judge(:p4, {ok: reply.first, names_step_heading: reply.last.to_s.include?('step 标题行'),
                shows_fix: reply.last.to_s.include?('正确写法')}, ["reply: #{reply.last}"])
  end

  if E2eCases.run?('boundary-kept')
    # 5. task N 删掉 step 标题行前的换行，把文字粘上去。
    reply = spec_edit(task_n, task_node, "另开 task。\n\n", "另开 task。")
    judge(:p5, {ok: reply.first, boundary_error: reply.last.to_s.include?('node boundary'),
                heading_kept: main_doc.include?("另开 task。\n\n## [ ]aaaaa1 窗口打开\n")}, ["reply: #{reply.last}"])
  end

  if E2eCases.run?('references-add-step')
    # 6. task N 改 References 条目。
    reply = spec_edit(task_n, task_node, "[1] https://example.com/rfc\n", "[1] https://example.com/rfc-v2\n")
    judge(:p6, facts_of(reply, "## References\n[1] https://example.com/rfc-v2\n"), ["reply: #{reply.last.to_json}"])

    # 7. task N 的 add-step。
    File.write(@new_file, "最小化窗口。\n")
    ok, out = nmk(task_n, 'spec', 'add-step', task_node, '--title', '窗口最小化', '--file', @new_file)
    doc = main_doc
    step = ok ? out['node'].to_s : ''
    placed = ok && doc.index("## [ ]#{step} 窗口最小化").to_i > doc.index('## [ ]bbbbb2').to_i &&
             doc.index("## [ ]#{step} 窗口最小化").to_i < doc.index('## References').to_i &&
             doc.rstrip.end_with?('[1] https://example.com/rfc-v2')
    judge(:p7, {ok: ok, placed: placed}, ["reply: #{out.to_json}", "main:\n#{doc}"])
  end

  fail("points differ from FIXED:\n#{@mismatches.join("\n")}") unless @mismatches.empty?
  puts 'PASS all points match FIXED'
ensure
  unless @keep
    E2eCleanup.stop_tmux(@socket)
    E2eCleanup.remove_dir(@tmp)
  end
end
RUBY
