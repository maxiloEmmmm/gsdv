#!/bin/sh
# NMK 全局视图端到端：自建的 orbit 形状工作区（非 git 顶层下 5 个仓库，只有本测试要的节点，不读演示
# 工作区），台账夹具里有在途变更、前置阻塞与多条车道，events.jsonl 夹具里有 K 的忙闲。桩 provider
# （codex / claude 都指向 nmk_provider.rb），不启动真实 agent。
#
# 论证（每段打印 PASS）：
# 1. TUI：右键快捷操作有「NMK overview」，点开后面板实际渲染关系图（G6）、车道与 K 时间线（G2）、
#    阻塞清单与在途变更表；c2 的合入被「前置未完成」挡住出现在阻塞清单。
# 2. `gsdv nmk overview --markdown` 的图块通过 `chart-check --strict --render`。
# 3. 状态变化原地更新：M 对 c6 `block` 后，同一面板（仍只有一个标签）的阻塞清单出现原因、统计变化。
# O-47 / O-39（第四轮）：只允许一个 worktree 时 k3 排队，它的 K 卡片显示「等 worktree：前面 0 个」；阻塞清单
#    一个变更一行（c5 的「未就绪」与 k3 的 worktree 排队合成一行）；关系图不声明宽度（`autoFit`），窄栏的面板
#    不再横向延伸（没有「↔ a-b/W」）。
# 第五轮（O-48）：约 70 列的面板（终端 196 列）里各块都带 autoFit：面板不横向溢出（没有「↔ a-b/W」，两张表在块内
#    收窄列），车道图的车道轴标签完整（已合入数移到 tooltip）、数值轴完整；关系图放得下时照常展开（宽面板）。
#    约 45 列的面板（终端 140 列）里展开的关系图每档都放不下：默认是仓库级概览（仓库 combo 折叠），双击仓库展开它的
#    project / task / step；面板同样不横向溢出。
# 第六轮（O-55）：另起一个只有已合入变更的台账：车道图的数值轴从 0 起（不是 -1 0 1）。
# 第七轮（O-60 / O-56）：等决策 d9 的阻塞项在阻塞清单读「等 d9：…」、在途变更「等 d9，阻塞 1」，70 列面板
#    截断后 c7 行仍有「等 d9」；没人打开的交接列在「待打开的交接」表里。
# 运行在私有 tmux server、隔离 HOME / GSDV_STORE_PATH 下，结束时清理（NMK_OV_KEEP=1 失败时保留现场）。
# 示例：sh tests/e2e/third_party/nmk_overview.sh [gsdv 二进制] [截图目录]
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

# XXH3-64（seed 0，输入 ≤ 128 字节）：gsdv 的 N ID 与 NMK 目录名用它哈希路径。
module Xxh3
  M64 = (1 << 64) - 1
  SECRET = [
    0xb8, 0xfe, 0x6c, 0x39, 0x23, 0xa4, 0x4b, 0xbe, 0x7c, 0x01, 0x81, 0x2c, 0xf7, 0x21, 0xad, 0x1c,
    0xde, 0xd4, 0x6d, 0xe9, 0x83, 0x90, 0x97, 0xdb, 0x72, 0x40, 0xa4, 0xa4, 0xb7, 0xb3, 0x67, 0x1f,
    0xcb, 0x79, 0xe6, 0x4e, 0xcc, 0xc0, 0xe5, 0x78, 0x82, 0x5a, 0xd0, 0x7d, 0xcc, 0xff, 0x72, 0x21,
    0xb8, 0x08, 0x46, 0x74, 0xf7, 0x43, 0x24, 0x8e, 0xe0, 0x35, 0x90, 0xe6, 0x81, 0x3a, 0x26, 0x4c,
    0x3c, 0x28, 0x52, 0xbb, 0x91, 0xc3, 0x00, 0xcb, 0x88, 0xd0, 0x65, 0x8b, 0x1b, 0x53, 0x2e, 0xa3,
    0x71, 0x64, 0x48, 0x97, 0xa2, 0x0d, 0xf9, 0x4e, 0x38, 0x19, 0xef, 0x46, 0xa9, 0xde, 0xac, 0xd8,
    0xa8, 0xfa, 0x76, 0x3f, 0xe3, 0x9c, 0x34, 0x3f, 0xf9, 0xdc, 0xbb, 0xc7, 0xc7, 0x0b, 0x4f, 0x1d,
    0x8a, 0x51, 0xe0, 0x4b, 0xcd, 0xb4, 0x59, 0x31, 0xc8, 0x9f, 0x7e, 0xc9, 0xd9, 0x78, 0x73, 0x64
  ].pack('C*').freeze

  module_function

  # 小端读 8 / 4 字节。示例：r64(SECRET, 0)。
  def r64(bytes, at) = bytes.byteslice(at, 8).unpack1('Q<')
  def r32(bytes, at) = bytes.byteslice(at, 4).unpack1('L<')
  # 128 位乘积高低折叠。示例：fold(2, 3) -> 6。
  def fold(a, b) = ((a * b) & M64) ^ ((a * b) >> 64)
  def rotl(v, r) = ((v << r) | (v >> (64 - r))) & M64
  def bswap(v) = [v].pack('Q<').unpack1('Q>')

  # XXH3 的末端混合。示例：avalanche(0) -> 0。
  def avalanche(h)
    h ^= h >> 37
    h = (h * 0x165667919E3779F9) & M64
    h ^ (h >> 32)
  end

  # XXH64 的末端混合。
  def avalanche64(h)
    h ^= h >> 33
    h = (h * 0xC2B2AE3D27D4EB4F) & M64
    h ^= h >> 29
    h = (h * 0x165667B19E3779F9) & M64
    h ^ (h >> 32)
  end

  # 4..8 字节的末端混合。
  def strong(h, len)
    h ^= rotl(h, 49) ^ rotl(h, 24)
    h = (h * 0x9FB21C651E98DF25) & M64
    h ^= ((h >> 35) + len) & M64
    h = (h * 0x9FB21C651E98DF25) & M64
    h ^ (h >> 28)
  end

  # 16 字节一组与密钥混合。
  def mix16(bytes, at, key) = fold(r64(bytes, at) ^ r64(SECRET, key), r64(bytes, at + 8) ^ r64(SECRET, key + 8))

  # 16 位小写十六进制。示例：hex('orbit-api') -> "…"（16 位）。
  def hex(text)
    s = text.b
    len = s.bytesize
    h = case len
        when 0 then avalanche64(r64(SECRET, 56) ^ r64(SECRET, 64))
        when 1..3
          combo = (s.getbyte(0) << 16) | (s.getbyte(len >> 1) << 24) | s.getbyte(len - 1) | (len << 8)
          avalanche64(combo ^ (r32(SECRET, 0) ^ r32(SECRET, 4)))
        when 4..8
          keyed = ((r32(s, len - 4) + (r32(s, 0) << 32)) & M64) ^ (r64(SECRET, 8) ^ r64(SECRET, 16))
          strong(keyed, len)
        when 9..16
          lo = r64(s, 0) ^ (r64(SECRET, 24) ^ r64(SECRET, 32))
          hi = r64(s, len - 8) ^ (r64(SECRET, 40) ^ r64(SECRET, 48))
          avalanche((len + bswap(lo) + hi + fold(lo, hi)) & M64)
        when 17..128
          acc = (len * 0x9E3779B185EBCA87) & M64
          if len > 32
            if len > 64
              if len > 96
                acc = (acc + mix16(s, 48, 96) + mix16(s, len - 64, 112)) & M64
              end
              acc = (acc + mix16(s, 32, 64) + mix16(s, len - 48, 80)) & M64
            end
            acc = (acc + mix16(s, 16, 32) + mix16(s, len - 32, 48)) & M64
          end
          avalanche((acc + mix16(s, 0, 0) + mix16(s, len - 16, 16)) & M64)
        else abort "xxh3 fixture supports up to 128 bytes: #{text}"
        end
    format('%016x', h)
  end
end

# 打印屏幕并结束（NMK_OV_KEEP=1 时保留 tmux 与临时目录）。示例：fail('x')。
def fail(message)
  screen = (Open3.capture2('tmux', '-L', @socket, 'capture-pane', '-p', '-t', 'ov:0.0').first rescue '')
  @keep = ENV['NMK_OV_KEEP'] == '1'
  warn "kept: socket #{@socket}, dir #{@tmp}" if @keep
  abort "FAIL: #{message}\nscreen:\n#{screen}"
end

# 轮询直到块返回真值；超时打印屏幕。示例：until_true('x') { File.exist?(path) }。
def until_true(label, seconds = 40)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.2 } }
rescue Timeout::Error
  fail("timed out: #{label}")
end

# 只对私有 tmux server 发命令。示例：tmux('send-keys', '-t', 'ov:0.0', 'F8')。
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# 当前屏幕文本。示例：screen.include?('阻塞清单')。
def screen
  tmux('capture-pane', '-p', '-t', 'ov:0.0')
end

# 一个字符串在终端里占的列数（宽字符 2 列）。示例：column('中a', 'a') -> 2。
def column(line, text)
  line[0, line.index(text)].each_char.sum do |char|
    code = char.ord
    code.between?(0x1100, 0x115F) || code.between?(0x2E80, 0xA4CF) || code.between?(0xAC00, 0xD7A3) ||
      code.between?(0xF900, 0xFAFF) || code.between?(0xFE30, 0xFE4F) || code.between?(0xFF00, 0xFF60) ? 2 : 1
  end
end

# 面板横向滚动指示（「↔ 1-69/149」）：有说明画布比面板宽。示例：overflow(screen) -> nil。
def overflow(text) = text[/↔ \d+-\d+\/\d+/]

# 一行从第 `at` 显示列起的部分（宽字符 2 列）。示例：from_column('中ab', 2) -> 'ab'。
def from_column(line, at)
  width = 0
  line.each_char.with_index do |char, index|
    return line[index..] if width >= at
    width += column(char + "\u0001", "\u0001")
  end
  ''
end

# 一行在显示列 [from, to) 之间的部分（宽字符 2 列）。示例：between_columns('ab中c', 1, 4) -> 'b中'。
def between_columns(line, from, to)
  width = 0
  line.each_char.select do |char|
    inside = width >= from && width < to
    width += column(char + "\u0001", "\u0001")
    inside
  end.join
end

# 面板里关系图那一段：「需求与引用」说明之后、「阻塞清单」之前的行，只取面板的列（不含左侧 NMK 视图与表格）。
# 示例：graph_lines(screen) -> ["   ┬┄┬", …]。
def graph_lines(text)
  lines = text.lines
  title = lines.find { |line| line.include?('NMK 全局视图') }
  return [] unless title
  left = column(title, '● NMK 全局视图')
  panel = lines.map { |line| from_column(line, left) }
  top = panel.index { |line| line.include?('再双击展开') }
  return [] unless top
  bottom = panel.index { |line| line.include?('阻塞清单') } || panel.size
  panel[(top + 1)...bottom]
end

# 左键点第一处可见文本。示例：click('NMK overview')。
def click(text)
  frame = until_true("visible #{text}") { t = screen; t if t.include?(text) }
  row = frame.lines.index { |line| line.include?(text) }
  x = column(frame.lines[row], text) + 1 + text.length / 2
  tmux('send-keys', '-l', '-t', 'ov:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
end

# 保存一帧屏幕文本。示例：save_screen('01-tui-open')。
def save_screen(name)
  text = screen
  File.write(File.join(@shots, "#{name}.txt"), text)
  text
end

# 用测试 HOME 的全局配置在目录里跑 git。示例：git(dir, 'switch', '-q', 'main')。
def git(dir, *args)
  out, err, status = Open3.capture3({'HOME' => @home, 'GIT_CONFIG_NOSYSTEM' => '1'}, 'git', '-C', dir, *args)
  fail("git #{args.join(' ')} in #{dir}: #{err}") unless status.success?
  out
end

# 读私有台账。示例：registry['changes']['c6']。
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# fixture 记录的 agent 环境。示例：identity('m1') -> {GSDV_NMK_TOKEN: …}。
def identity(id)
  path = File.join(@log, Digest::SHA256.hexdigest(id) + '.json')
  until_true("provider #{id} did not start", 60) { JSON.parse(File.read(path)) if File.size?(path) }
end

# 以某个 agent 的身份跑 gsdv 子命令。示例：run_as(m1, 'nmk', 'overview', '--markdown')。
def run_as(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN').merge('HOME' => @home)
  out, err, status = Open3.capture3(env, @binary, *args)
  fail("#{args.join(' ')}: #{err}") unless status.success?
  out
end

# 一个 step 的 N ID：n-<仓库相对路径哈希>-<root>-<project>-<task>-<step>。
def n_id(rel, root, project, task, step) = "n-#{Xxh3.hex(rel)}-#{root}-#{project}-#{task}-#{step}"

# 一个开发变更（台账 JSON）。示例：change('n-…', workers: ['k1'])。
def change(source, text, workers: [], results: {}, reviews: [], base: nil, blocks: [], landed_at: nil)
  row = {source_n: source, manager: 'm1', kind: 'development', text: text, workers: workers,
         dispatch_rounds: workers.to_h { |k| [k, 0] }, results: results, reviews: reviews, blocks: blocks}
  row[:base] = base if base
  row[:landed_at] = landed_at if landed_at
  row
end

binary = File.expand_path(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
@tmp = Dir.mktmpdir('gov', '/tmp')
@shots = File.expand_path(ARGV.fetch(1, File.join(@tmp, 'shots')))
FileUtils.mkdir_p(@shots)
@socket = "gsdv-nmk-overview-#{Process.pid}"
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
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = OV Fixture\n\temail = ov@example.test\n")
  # 自包含夹具：在临时目录里建 orbit 形状的仓库，只放本测试要的节点（O-39：演示工作区还在被推进，
  # 复制它会让夹具漂移，例如前置 step 被勾掉后不再有「前置未完成」）。
  step = ->(id, title) { "## [ ]#{id} #{title}\n#{title}的说明。\n" }
  # 一个仓库：root.md（目标分支 main）、若干 project 与 task 文件，提交在 main 上。
  # 示例：spec_repo.('libs/orbit-common', '16jw', {'i1bo.model' => {'0jxf.task-model.md' => text}})。
  spec_repo = lambda do |rel, root_id, projects|
    dir = File.join(@workspace, rel)
    name = File.basename(rel)
    FileUtils.mkdir_p(File.join(dir, 'gsdv-spec', 'ps'))
    File.write(File.join(dir, 'gsdv-spec', "#{root_id}.root.md"), "# #{name}\n\n目标分支：main\n\n#{name} 仓库。\n")
    projects.each do |project, tasks|
      folder = File.join(dir, 'gsdv-spec', 'ps', project)
      FileUtils.mkdir_p(folder)
      File.write(File.join(folder, 'root.md'), "# #{project.split('.', 2).last}\n\n项目说明。\n")
      tasks.each { |file, text| File.write(File.join(folder, file), text) }
    end
    File.write(File.join(dir, 'README.md'), "#{name}\n")
    git(dir, 'init', '-q', '-b', 'main')
    git(dir, 'add', '-A')
    git(dir, 'commit', '-q', '-m', 'fixture')
    dir
  end
  # 协同 task qtqw（任务标签）：[3] cli、[4] web、[5] api 都要等 [2] common 的 7a95g2（未完成）先合入。
  tags = "意图：task-tags\n\n任务标签的跨仓库协同。\n\n#{step.('775c30', '任务标签接口')}\n## References\n" \
         "[1] orbit-api/gsdv-spec/ps/cmyr.api/root.md — 任务接口契约\n" \
         "[2] orbit-common#7a95g2 — 共享标签字段\n" \
         "[3] orbit-cli#3b0add — 命令行入口（前置：[2]）\n" \
         "[4] orbit-web#15ca8f — 网页入口（前置：[2]）\n" \
         "[5] orbit-api#775c30 — 标签接口（前置：[2]）\n"
  api = spec_repo.('orbit-api', '01zp', {'cmyr.api' => {'qtqw.task-tags.md' => tags,
                                                       'zmcw.task-tasks.md' => "任务接口。\n\n#{step.('7bajhf', '1.0 线 404')}"}})
  git(api, 'branch', 'release/1.0')
  spec_repo.('libs/orbit-common', '16jw', {'i1bo.model' => {'0jxf.task-model.md' => "数据模型。\n\n#{step.('7a95g2', '任务标签字段')}"}})
  spec_repo.('apps/orbit-web', 'zf1y', {'qkia.board' => {'m8io.task-board.md' => "看板。\n\n#{step.('15ca8f', '网页标签')}"}})
  spec_repo.('apps/orbit-cli', 'ennj', {'pme7.commands' => {'s71g.task-commands.md' => "命令。\n\n#{step.('3b0add', '命令行标签')}"}})
  spec_repo.('infra/orbit-deploy', 'fztu', {'x59z.local' => {'zkbe.task-local.md' => "本地部署。\n\n#{step.('av2kfp', 'status 显示版本')}"}})

  common_n = n_id('libs/orbit-common', '16jw', 'i1bo', '0jxf', '7a95g2')
  web_n = n_id('apps/orbit-web', 'zf1y', 'qkia', 'm8io', '15ca8f')
  api_n = n_id('orbit-api', '01zp', 'cmyr', 'qtqw', '775c30')
  cli_n = n_id('apps/orbit-cli', 'ennj', 'pme7', 's71g', '3b0add')
  deploy_n = n_id('infra/orbit-deploy', 'fztu', 'x59z', 'zkbe', 'av2kfp')
  release_n = n_id('orbit-api', '01zp', 'cmyr', 'zmcw', '7bajhf')
  accepted = [{round: 1, summary: 'ok', results: {}, status: 'accepted'}]
  now = (Time.now.to_f * 1000).to_i
  changes = {
    # 已合入 orbit-api 的 release/1.0：第二条分支车道。
    c1: change(release_n, '1.0 线 404', reviews: accepted, base: {repo: 'orbit-api', branch: 'release/1.0'},
               landed_at: now - 3_600_000),
    # 前置本身：common 的标签字段在开发中（k1）。
    c2: change(common_n, '标签字段', workers: ['k1'], base: {repo: 'libs/orbit-common', branch: 'main'}),
    # web 的标签已验收、排队合入，但前置 [2] 未完成：gsdv 生成「前置未完成」的合入阻塞项。
    c3: change(web_n, '网页标签', reviews: accepted, base: {repo: 'apps/orbit-web', branch: 'main'}),
    # api 的标签待用户验收。
    c4: change(api_n, '标签接口', workers: ['k2'], results: {k2: 'done'},
               reviews: [{round: 1, summary: '接口与存储', results: {k2: 'done'}, status: 'pending'}],
               base: {repo: 'orbit-api', branch: 'main'}),
    # cli 的标签刚提交：前置未完成（未就绪）；派给 k3，k3 在等 worktree（只允许一个，k1 占着）。
    c5: change(cli_n, '命令行标签', workers: ['k3']),
    # deploy 的 status：待派工；之后 M 对它 block（状态变化）。
    c6: change(deploy_n, 'status 显示版本'),
    # 第七轮（O-60）：common 的第二个变更被 M 挡住，等 api task N 的决策 d9（M 写的原因不以「等 d9」开头）。
    c7: change(common_n, '标签大小写', blocks: [{id: 4242, action: {work: {agent: 'm1'}}, since: now - 600_000,
                                               reason: '需要 api task 先定标签格式', waits_for: {decision: 'd9'}}])
  }
  api_task_n = "n-#{Xxh3.hex('orbit-api')}-01zp-cmyr-qtqw"
  deploy_task_n = "n-#{Xxh3.hex('infra/orbit-deploy')}-fztu-x59z-zkbe"
  nmk = {enabled: true, git_native: true, multi_repo: true, managers: {m1: 'M1'},
         workers: {k1: {manager: 'm1', label: 'common 字段'}, k2: {manager: 'm1', label: 'api 标签'},
                   k3: {manager: 'm1', label: 'cli 标签'}},
         changes: changes, land_queue: ['c3'],
         decisions: {d9: {source_n: api_task_n, manager: common_n, change_id: '', question: '标签格式：大小写？', answer: nil, kind: 'request'}},
         # O-56：第三轮起没人打开的交接（树上只有「交接」一个词）也列在全局视图里。
         handoffs: {deploy_task_n => [{from: 'n-ws', text: "先和用户定 status 的版本格式\n细节见 task。", at: now - 7_200_000, created: true}]}}
  File.write(@store, {active: 0, language: 'english', theme_mode: 'light', rail_collapsed: false,
                      runtime_settings: {remote_server_enabled: false}, nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
  # K 的忙闲：k1 90..60 分钟前、20 分钟前起在忙；k2 100..40 分钟前。
  @nmk_dir = File.join(File.dirname(@store), 'nmk', Xxh3.hex(@workspace))
  FileUtils.mkdir_p(@nmk_dir)
  rows = [['k2', 'busy', 100], ['k1', 'busy', 90], ['k1', 'idle', 60], ['k2', 'idle', 40], ['k1', 'busy', 20]]
  File.write(File.join(@nmk_dir, 'events.jsonl'),
             rows.map { |agent, ev, ago| {at: now - ago * 60_000, ev: ev, agent: agent}.to_json + "\n" }.join)

  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600',
         # O-47：一个 worktree，k1 占着，k3 排队。
         'GSDV_NMK_MAX_WORKTREES=1']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30'])
  tmux('new-session', '-d', '-x', '240', '-y', '64', '-c', @workspace, '-s', 'ov', "exec #{command}")
  found = until_true('journal folder missing') do
    Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'spec')).map { |f| File.dirname(f) }.first
  end
  fail("NMK folder #{found} is not the fixture's #{@nmk_dir}: the XXH3 helper is wrong") unless found == @nmk_dir
  m1 = identity('m1')

  # 1. 右键快捷操作 -> NMK overview：面板渲染图、图表与表格。
  until_true('NMK view did not load') { screen.include?('Workspace ws') }
  until_true('quick actions lack NMK overview') do
    tmux('send-keys', '-l', '-t', 'ov:0.0', "\e[<2;120;40M\e[<2;120;40m")
    sleep 0.5
    screen.include?('NMK overview') || (tmux('send-keys', '-t', 'ov:0.0', 'Escape') && false)
  end
  click('NMK overview')
  # 面板上半部：统计、车道与 K 时间线并排、关系图。
  opened = until_true('overview panel did not render', 60) do
    t = screen
    t if t.include?('NMK 全局视图') && t.include?('车道') && t.include?('K 忙闲') && t.include?('k1') &&
         t.include?('需求与引用') && t.include?('待验')
  end
  # c3 的合入被 gsdv 挡住（前置未完成）：台账有 Land 阻塞项。
  until_true('c3 has no prerequisite Land block') do
    registry.dig('changes', 'c3', 'blocks').to_a.any? { |b| b['action'] == 'land' && b['reason'].start_with?('前置未完成') }
  end
  save_screen('01-tui-overview')
  # 表格在关系图下面：在面板里向下滚（滚轮落在统计行上，不在图上）。
  row = opened.lines.index { |line| line.include?('K 忙 / 总数') }
  x = column(opened.lines[row], 'K 忙 / 总数') + 2
  tables = until_true('panel lacks the block list and the open changes', 30) do
    t = screen
    next t if t.include?('阻塞清单') && t.include?('在途') && t.match?(/c3\s+apps\/orbit-web/) && t.include?('c5')
    tmux('send-keys', '-l', '-t', 'ov:0.0', "\e[<65;#{x};#{row + 1}M" * 5)
    sleep 0.3
    nil
  end
  fail("TUI panel shows unresolved N IDs:\n#{tables}") if tables.match?(/\bn-[0-9a-f]{16}/)
  File.write(File.join(@shots, '01b-tui-tables.txt'), tables)
  puts "PASS TUI: quick actions open the overview; lane chart, K timeline, graph, block list and open changes render (#{@shots}/01-tui-overview.txt, 01b-tui-tables.txt)"

  # 2. Markdown 输出的图块通过 chart-check --strict。
  markdown = run_as(m1, 'nmk', 'overview', '--markdown')
  md = File.join(@shots, 'overview.md')
  File.write(md, markdown)
  %w[```g6 ```chart 阻塞清单 在途变更 c3 前置未完成].each do |needle|
    fail("markdown lacks #{needle}") unless markdown.include?(needle)
  end
  fail('markdown should have two charts') unless markdown.scan('```chart').size == 2
  # O-39：一个变更一行：c5 的「未就绪」与 k3 的 worktree 排队（O-47）在同一行。
  attention = markdown[/#### 阻塞清单\n(.*?)#### 在途变更/m, 1].to_s
  c5_rows = attention.lines.select { |line| line.start_with?('| c5 |') }
  fail("c5 should have one block-list row: #{c5_rows}") unless c5_rows.size == 1 &&
    c5_rows.first.include?('前置未完成') && c5_rows.first.include?('等 worktree：前面 0 个')
  changes = attention.lines.select { |line| line.match?(/\A\| c\d+ \|/) }.map { |line| line.split('|')[1].strip }
  fail("a change has more than one block-list row: #{changes}") unless changes.uniq.size == changes.size
  # O-39：关系图按 G6 语义适应画布（autoFit），图块不声明宽度。
  fail('the overview graph lacks autoFit') unless markdown.include?('"autoFit": "view"')
  puts 'PASS O-39/O-47: one block-list row per change (c5 未就绪 + k3 等 worktree：前面 0 个 in one row); the graph declares autoFit'
  # O-60（第七轮 00:26：窄面板里「k2 waits for decisio…」）：在等决策的阻塞项原因以「等 d9」开头，
  # 在途变更的「关注」列也以它开头。
  c7_row = attention.lines.find { |line| line.start_with?('| c7 |') }.to_s
  fail("c7 block-list row: #{c7_row}") unless c7_row.include?('| 等 d9：需要 api task 先定标签格式 |')
  open_rows = markdown[/#### 在途变更\n(.*?)(####|\z)/m, 1].to_s
  fail("c7 open-change flag: #{open_rows}") unless open_rows.lines.any? { |line| line.start_with?('| c7 |') && line.include?('| 等 d9，阻塞 1 |') }
  puts 'PASS O-60: a hold waiting for d9 reads 「等 d9：…」 in the block list and 「等 d9，阻塞 1」 in the open changes'
  # O-56（第三轮起没人打开的交接）：全局视图列出待打开的交接（需求路径、说明首行、时间）。
  handoffs = markdown[/#### 待打开的交接\n(.*)\z/m, 1].to_s
  fail("handoff table: #{handoffs}") unless handoffs.include?('| infra/orbit-deploy / local / local | 先和用户定 status 的版本格式 | 2 小时前 |')
  puts 'PASS O-56: the overview lists the handoff its N never opened (path, first line, age)'
  # O-47：k3 的 K 卡片显示排队位置。
  until_true('the K3 card lacks 等 worktree') { screen.include?('等 worktree：前面 0 个') }
  puts 'PASS O-47: the K card of a K waiting for a free worktree shows 等 worktree：前面 0 个'

  out, err, status = Open3.capture3({'HOME' => @home}, @binary, 'chart-check', '--strict', md, '--render')
  fail("chart-check --strict failed:\n#{out}\n#{err}") unless status.success?
  File.write(File.join(@shots, 'chart-check.txt'), out + err)
  puts 'PASS markdown: the overview blocks pass chart-check --strict --render'

  # 3. 状态变化：M block c6 -> 同一面板原地更新（面板停在表格处）。
  # 阻塞清单里 c6 的行（左侧待确认列表也会出现 c6，只认面板表格里的「c6  infra/orbit-deploy」）。
  row_c6 = /c6\s+infra\/orbit-deploy/
  fail('c6 already blocked') if screen.match?(row_c6)
  reply = JSON.parse(run_as(m1, 'nmk', 'block', 'c6', '等部署环境'))
  fail("block failed: #{reply}") unless reply['held'] == 'm1'
  updated = until_true('the overview did not update in place') do
    t = screen
    t if t.match?(row_c6)
  end
  save_screen('02-tui-updated')
  tabs = updated.scan('NMK 全局视图').size
  fail("expected one overview panel, saw #{tabs}:\n#{updated}") unless tabs == 1
  puts "PASS update: after M blocks c6 the same panel gains its block row in place (#{@shots}/02-tui-updated.txt)"

  # O-48：约 70 列的面板：不横向溢出，车道轴标签完整，关系图放得下时展开。
  tmux('resize-window', '-t', 'ov', '-x', '196', '-y', '64')
  mid = until_true('70-column overview did not repaint') { t = screen; t if t.include?('NMK 全局视图') && !t.lines.any? { |l| l.length > 260 } }
  row = mid.lines.index { |line| line.include?('NMK 全局视图') }
  x = column(mid.lines[row], 'NMK 全局视图') + 2
  lane_labels = ['api · main ┤', 'api · release/1.0 ┤', 'cli · main ┤', 'common · main ┤', 'deploy · main ┤', 'web · main ┤']
  lanes70 = until_true('70-column panel lacks complete lane labels', 30) do
    t = screen
    next t if lane_labels.all? { |label| t.include?(label) } && t.include?('变更数')
    tmux('send-keys', '-l', '-t', 'ov:0.0', "\e[<64;#{x};#{row + 4}M" * 10)
    sleep 0.3
    nil
  end
  File.write(File.join(@shots, '04-tui-70-lanes.txt'), lanes70)
  fail("the 70-column panel scrolls sideways (#{overflow(lanes70)}):\n#{lanes70}") if overflow(lanes70)
  fail("lane labels are cut:\n#{lanes70}") if lanes70.match?(/·[^┤\n]*…\s*┤/)
  graph70 = until_true('70-column panel lacks the expanded graph', 30) do
    t = screen
    next t if graph_lines(t).join.include?('命令行标签')
    tmux('send-keys', '-l', '-t', 'ov:0.0', "\e[<65;#{x};#{row + 4}M" * 3)
    sleep 0.3
    nil
  end
  File.write(File.join(@shots, '04b-tui-70-graph.txt'), graph70)
  tables70 = until_true('70-column panel lacks both tables', 30) do
    t = screen
    # 表格在块内收窄：编号列完整，长的需求路径截成省略号。
    next t if t.include?('在途变更') && t.match?(/│ c3\s+apps\/orbit-w/) && t.match?(/│ c6\s+infra\/orbit/)
    tmux('send-keys', '-l', '-t', 'ov:0.0', "\e[<65;#{x};#{row + 4}M" * 5)
    sleep 0.3
    nil
  end
  File.write(File.join(@shots, '04c-tui-70-tables.txt'), tables70)
  [graph70, tables70].each { |t| fail("the 70-column panel scrolls sideways (#{overflow(t)}):\n#{t}") if overflow(t) }
  # O-60：表格在块内收窄后，c7 的原因列仍以「等 d9」开头（窄栏截断时决策号还在）。
  c7_70 = until_true('70-column tables lack a c7 row that still reads 等 d9', 30) do
    t = screen
    next t if t.lines.any? { |l| l.match?(/│ c7\s.*等 d9/) }
    tmux('send-keys', '-l', '-t', 'ov:0.0', "\e[<65;#{x};#{row + 4}M" * 2)
    sleep 0.3
    nil
  end
  File.write(File.join(@shots, '04d-tui-70-c7.txt'), c7_70)
  puts "PASS O-48 70-column panel: no sideways scroll, complete lane axis (#{lane_labels.size} lanes, 变更数), the graph that fits stays expanded, tables fit (#{@shots}/04-tui-70-lanes.txt, 04b, 04c)"

  # O-39：窄面板（终端 140 列，面板约 50 列）：车道标签去掉共有前缀 orbit-，api 的 main 与
  # release/1.0、各仓库都分得开；
  # 各块从上到下排，向下滚能看到两张表。
  tmux('resize-window', '-t', 'ov', '-x', '140', '-y', '64')
  narrow = until_true('narrow overview did not repaint') { t = screen; t if t.include?('NMK 全局视图') && !t.lines.any? { |l| l.length > 150 } }
  row = narrow.lines.index { |line| line.include?('NMK 全局视图') }
  x = column(narrow.lines[row], 'NMK 全局视图') + 2
  lanes = until_true('narrow panel lacks distinct lane labels', 30) do
    t = screen
    next t if t.match?(/api · rel/) && t.include?('api · main') && t.include?('cli · main')
    tmux('send-keys', '-l', '-t', 'ov:0.0', "\e[<64;#{x};#{row + 4}M" * 10)
    sleep 0.3
    nil
  end
  File.write(File.join(@shots, '03-tui-narrow-lanes.txt'), lanes)
  bottom = until_true('narrow panel lacks both tables', 30) do
    t = screen
    # 约 45 列：表格在块内收窄（长列截成省略号），编号列保持完整。
    next t if t.include?('在途变更') && t.match?(/│ c3\s+\S/) && t.match?(/│ c6\s+\S/)
    tmux('send-keys', '-l', '-t', 'ov:0.0', "\e[<65;#{x};#{row + 4}M" * 5)
    sleep 0.3
    nil
  end
  File.write(File.join(@shots, '03b-tui-narrow-tables.txt'), bottom)
  [narrow, lanes, bottom].each { |t| fail("the narrow panel scrolls sideways (#{overflow(t)}):\n#{t}") if overflow(t) }
  # O-39：关系图块不再声明 760px：画布就是面板的可见宽度，放不下时在图里平移（图自己的提示
  # 「▸ 1–<可见宽>/<图宽>」），而不是靠面板横向滚动露出一截。表格的最小宽度仍可能让面板横向滚动。
  graph_hint = [narrow, lanes, bottom].join("\n")[/[◂ ][▸ ] 1–(\d+)\/(\d+)/]
  if graph_hint
    seen, total = graph_hint.match(/1–(\d+)\/(\d+)/).captures.map(&:to_i)
    # 面板横向滚动（表格更宽时）的可见列数与图的视口一致：图按面板宽度排、在图里平移。
    visible = [narrow, lanes, bottom].join("\n")[/↔ 1-(\d+)\//, 1]&.to_i
    fail("the graph viewport #{seen} is not the panel width #{visible}: #{graph_hint}") if visible && seen != visible
    puts "PASS O-39 graph: autoFit picks the narrowest layout (#{total} columns) and pans inside the #{seen}-column panel"
  end
  puts "PASS O-39 narrow panel: lanes read api · main / api · release/1.0 / cli · main (shared prefix dropped), the block list and open changes are reachable by scrolling, no sideways scroll (#{@shots}/03-tui-narrow-lanes.txt)"

  # O-48：约 45 列放不下展开的关系图：默认仓库级概览（仓库 combo 折叠成节点），双击 orbit-web 展开它。
  overview = until_true('narrow panel lacks the repository overview', 30) do
    t = screen
    g = graph_lines(t).join
    next t if %w[orbit-api orbit-web orbit-cli orbit-deploy].all? { |name| g.include?(name) }
    tmux('send-keys', '-l', '-t', 'ov:0.0', "\e[<64;#{x};#{row + 4}M" * 3)
    sleep 0.3
    nil
  end
  File.write(File.join(@shots, '05-tui-narrow-overview.txt'), overview)
  shown = graph_lines(overview).join
  %w[命令行标签 网页标签 任务标签接口 board].each do |inner|
    fail("the narrow overview is not folded to repositories (#{inner} shows):\n#{overview}") if shown.include?(inner)
  end
  # 双击 orbit-web 的折叠节点（标签上面一行、离标签中心最近的节点格）。
  lines = overview.lines
  left = column(lines.find { |l| l.include?('NMK 全局视图') }, '● NMK 全局视图')
  heading = lines.index { |l| from_column(l, left).include?('再双击展开') }
  label_row = lines.each_index.find { |i| i > heading && from_column(lines[i], left).include?('orbit-web') && !from_column(lines[i], left).include?('apps/') }
  fail("no orbit-web node in the overview:\n#{overview}") unless label_row
  center = left + column(from_column(lines[label_row], left), 'orbit-web') + 'orbit-web'.length / 2
  above = lines[label_row - 1]
  # 节点格（折叠标记的数字或下边框），按显示列算离标签中心最近的。
  cells = []
  width = 0
  above.each_char do |char|
    cells << width if width >= left && (char == '┴' || char.match?(/\d/))
    width += column(char + "\u0001", "\u0001")
  end
  fail("no folded node above orbit-web:\n#{overview}") if cells.empty?
  node_x = cells.min_by { |at| (at - center).abs } + 1
  press = "\e[<0;#{node_x};#{label_row}M\e[<0;#{node_x};#{label_row}m"
  tmux('send-keys', '-l', '-t', 'ov:0.0', press + press)
  expanded = until_true('double-clicking orbit-web did not expand it', 30) do
    t = screen
    t if graph_lines(t).join.include?('网页标签')
  end
  File.write(File.join(@shots, '05b-tui-narrow-expanded.txt'), expanded)
  fail("expanding orbit-web also expanded orbit-cli:\n#{expanded}") if graph_lines(expanded).join.include?('命令行标签')
  puts "PASS O-48 narrow graph: the 45-column panel opens on the repository overview (repos folded), a double-click on orbit-web shows its step (#{@shots}/05-tui-narrow-overview.txt, 05b)"
  tmux('kill-server')

  # O-55（第六轮 22:08）：全部合入后车道里只剩已合入数，各段都是 0：数值轴从 0 起（0…1），不是 -1 0 1。
  # 另起一个 gsdv（自己的 store），台账只有已合入的 c1。
  @store = File.join(root, 'store-landed', 'store.json')
  FileUtils.mkdir_p(File.dirname(@store), mode: 0o700)
  landed = {enabled: true, git_native: true, multi_repo: true, managers: {m1: 'M1'},
            changes: {c1: change(release_n, '1.0 线 404', reviews: accepted,
                                 base: {repo: 'orbit-api', branch: 'release/1.0'}, landed_at: now - 3_600_000)}}
  File.write(@store, {active: 0, language: 'english', theme_mode: 'light', rail_collapsed: false,
                      runtime_settings: {remote_server_enabled: false}, nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: landed}]}.to_json)
  env = env.map { |arg| arg.start_with?('GSDV_STORE_PATH=') ? "GSDV_STORE_PATH=#{@store}" : arg }
  tmux('new-session', '-d', '-x', '240', '-y', '64', '-c', @workspace, '-s', 'ov', "exec #{Shellwords.join([*env, @binary, 'tui', '--fps', '30'])}")
  until_true('NMK view did not load (landed ledger)') { screen.include?('Workspace ws') }
  until_true('quick actions lack NMK overview (landed ledger)') do
    tmux('send-keys', '-l', '-t', 'ov:0.0', "\e[<2;120;40M\e[<2;120;40m")
    sleep 0.5
    screen.include?('NMK overview') || (tmux('send-keys', '-t', 'ov:0.0', 'Escape') && false)
  end
  click('NMK overview')
  empty = until_true('the landed overview lacks its lane axis', 60) { t = screen; t if t.include?('车道') && t.include?('变更数') }
  File.write(File.join(@shots, '06-tui-landed-lanes.txt'), empty)
  lines = empty.lines
  title_row = lines.index { |l| l.include?('车道：') }
  axis_row = lines.index { |l| l.include?('变更数') }
  fail("no lane chart title above its axis:\n#{empty}") unless title_row && axis_row && title_row < axis_row
  # 车道图占的列：从它的标题起，到同一行 K 时间线标题之前（并排时）；K 时间线的横轴是负的分钟数。
  from = column(lines[title_row], '车道：')
  to = lines[title_row].include?('K 忙闲') ? column(lines[title_row], 'K 忙闲') : 10_000
  ticks = between_columns(lines[axis_row - 1], from, to)
  fail("the empty lane axis is not 0-based (#{ticks.strip.inspect}):\n#{empty}") if ticks.include?('-1') || !ticks.match?(/(^|[\s┼┬─])0([\s┼┬─]|$)/)
  puts "PASS O-55 empty lanes: with every change landed the lane axis reads #{ticks.strip.squeeze(' ').inspect} (0-based, no -1) (#{@shots}/06-tui-landed-lanes.txt)"
  tmux('kill-server')
ensure
  system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL) unless @keep
  FileUtils.rm_rf(File.join(@tmp, 'r')) unless @keep
end
RUBY
