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
# 4. GUI：工作区节点汇总页的「NMK overview」按钮打开同样的面板（截图 + OCR），`block` 后原地更新；
#    结束时关闭自己启动的 GUI。
# O-47 / O-39（第四轮）：只允许一个 worktree 时 k3 排队，它的 K 卡片显示「等 worktree：前面 0 个」；阻塞清单
#    一个变更一行（c5 的「未就绪」与 k3 的 worktree 排队合成一行）；关系图不声明宽度（`autoFit`），窄栏的面板
#    不再横向延伸（没有「↔ a-b/W」）。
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
gui = nil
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
    c6: change(deploy_n, 'status 显示版本')
  }
  nmk = {enabled: true, git_native: true, multi_repo: true, managers: {m1: 'M1'},
         workers: {k1: {manager: 'm1', label: 'common 字段'}, k2: {manager: 'm1', label: 'api 标签'},
                   k3: {manager: 'm1', label: 'cli 标签'}},
         changes: changes, land_queue: ['c3']}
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
  # NMK_OV_GUI_ONLY=1：只跑 GUI 段（调试 GUI 时省掉 TUI 段）。
  unless ENV['NMK_OV_GUI_ONLY'] == '1'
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
      next t if t.include?('在途变更') && t.match?(/c3\s+apps\/orbit-web/) && t.match?(/c6\s+infra\/orbit-deploy/)
      tmux('send-keys', '-l', '-t', 'ov:0.0', "\e[<65;#{x};#{row + 4}M" * 5)
      sleep 0.3
      nil
    end
    File.write(File.join(@shots, '03b-tui-narrow-tables.txt'), bottom)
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
    puts "PASS O-39 narrow panel: lanes read api · main / api · release/1.0 / cli · main (shared prefix dropped), the block list and open changes are reachable by scrolling (#{@shots}/03-tui-narrow-lanes.txt)"
    tmux('kill-server')
  end

  # 4. GUI：工作区节点汇总页的按钮打开面板；block 后原地更新；截图 + OCR。
  # 新的台账副本：c6 的阻塞项去掉，GUI 里再加一次。
  state = JSON.parse(File.read(@store))
  state['workspaces'][0]['nmk']['changes']['c6']['blocks'] = []
  # GUI 段不测排队：去掉 k3 与 c5 的派工（K 数仍是 2，统计卡「0/2」）。
  state['workspaces'][0]['nmk']['workers'].delete('k3')
  state['workspaces'][0]['nmk']['changes']['c5']['workers'] = []
  state['workspaces'][0]['nmk']['changes']['c5']['dispatch_rounds'] = {}
  File.write(@store, state.to_json)
  captures = File.join(@tmp, 'target', 'gsdv-screenshots')
  request_file = File.join(captures, 'capture.request')
  ocr = File.join(@tmp, 'ocr')
  swift = File.join(@tmp, 'ocr.swift')
  FileUtils.mkdir_p(captures)
  File.write(swift, <<~'SWIFT')
    import AppKit
    import Foundation
    import ImageIO
    import Vision
    // Window points: the frame is in device pixels, the clicks in points (display scale).
    let url = URL(fileURLWithPath: CommandLine.arguments[1])
    let image = CGImageSourceCreateImageAtIndex(CGImageSourceCreateWithURL(url as CFURL, nil)!, 0, nil)!
    let ratio = NSScreen.main?.backingScaleFactor ?? 2
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    // Languages from argv[2] ("zh-Hans,en-US"); English alone reads Latin controls best.
    request.recognitionLanguages = CommandLine.arguments.count > 2 ? CommandLine.arguments[2].components(separatedBy: ",") : ["en-US"]
    request.usesLanguageCorrection = false
    try VNImageRequestHandler(cgImage: image).perform([request])
    var rows: [[Any]] = []
    for observation in request.results ?? [] {
      guard let candidate = observation.topCandidates(1).first else { continue }
      let box = observation.boundingBox
      rows.append([candidate.string,
                   Int(box.midX * CGFloat(image.width) / ratio),
                   Int((1 - box.midY) * CGFloat(image.height) / ratio)])
    }
    // The window size in points, for controls placed from its edges.
    rows.append(["__size__", Int(CGFloat(image.width) / ratio), Int(CGFloat(image.height) / ratio)])
    FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: rows))
  SWIFT
  fail('unable to compile OCR helper') unless system('swiftc', swift, '-o', ocr)
  request = lambda do |verb|
    latest = File.join(captures, 'latest.txt')
    previous = File.exist?(latest) && File.read(latest).strip
    File.write(request_file + '.new', verb)
    File.rename(request_file + '.new', request_file)
    until_true(verb) do
      next unless File.exist?(latest)
      name = File.read(latest).strip
      name if name != previous.to_s && File.file?(name) && File.size(name).positive?
    end
  end
  # OCR 行 [文字, x, y]（窗口点）；zh 为真时同时识别简体中文（慢，约 30 秒）。
  texts = lambda do |file, zh = false|
    out, err, status = Open3.capture3(ocr, file, zh ? 'zh-Hans,en-US' : 'en-US')
    fail(err) unless status.success?
    JSON.parse(out)
  end
    # The docked panel takes the right ~40% of the window. The workspace summary in the middle also
  # has cells like 「0/2」 (orbit-api steps) right of 560 points: a wheel there never reached the
  # panel, which is why this GUI part used to time out on 「GUI block list and open changes」.
  panel_x = ->(rows) { (rows.find { |text, _, _| text == '__size__' }&.dig(1) || 1560) * 0.6 }
  in_panel = ->(rows, x) { x > panel_x.(rows) }
  panel_text = ->(rows) { rows.select { |_, x, _| in_panel.(rows, x) }.map(&:first).join("\n") }
  shot = lambda do |name, zh = false|
    frame = request.('capture')
    FileUtils.cp(frame, File.join(@shots, "#{name}.png"))
    [frame, texts.(frame, zh)]
  end
  FileUtils.rm_rf(@log)
  FileUtils.mkdir_p(@log)
  gui_env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'HOME' => @home, 'TMPDIR' => root,
             'NMK_FIXTURE_DIR' => @log, 'GSDV_SCREENSHOT_REQUEST_POLL' => '1', 'GSDV_STORE_PATH' => @store,
             'LANG' => 'en_US.UTF-8', 'TERM' => 'xterm-256color', 'GSDV_NMK_MIN_FREE_MB' => '1'}
  gui_log = File.join(@tmp, 'gui.log')
  gui = Process.spawn(gui_env, @binary, chdir: @tmp, out: gui_log, err: [:child, :out], unsetenv_others: true)
  request.('focus:on')
  m1 = identity('m1')
  workspace_row = until_true('GUI workspace row', 120) do
    _, rows = shot.('03-gui-nmk')
    rows.find { |text, _, _| text.match?(/Workspace ws/i) }
  end
  # 点工作区行：汇总页（带「NMK overview」按钮）进入工作区。先看再点：点完等下一帧画出来再
  # 判断，不连点。OCR 的行时而带上「>_」：点它的中点，没中就左右挪一点再试。
  offsets = [0, 15, -10].cycle
  button = until_true('GUI overview button', 180) do
    _, rows = shot.('04-gui-summary')
    found = rows.find { |text, _, _| text.match?(/NMK overview/i) }
    unless found
      request.("click:#{workspace_row[1] + offsets.next},#{workspace_row[2]}")
      request.('pointer:900,600')
      sleep 1.5
    end
    found
  end
  stat = nil
  # 小号中文 OCR 读得不稳：拉丁字符（变更号、仓库名、K、坐标轴）证明图表与表格画出来了，
  # 中文只取标题里读得稳的词。
  until_true('GUI overview panel did not render', 240) do
    # 点「NMK overview」（再点只是把同一面板带到前台），直到面板出现在右侧。
    request.("click:#{button[1]},#{button[2]}")
    request.('pointer:900,600')
    sleep 2
    _, rows = shot.('05-gui-overview')
    labels = panel_text.(rows)
    # 汇总页（中间）也有仓库名：只认面板独有的字（统计「0/2」、K 时间线的 K 名）。
    found = [%r{0/2}, /k[12]/i].all? { |token| labels.match?(token) }
    stat = rows.find { |text, x, _| text.include?('0/2') && in_panel.(rows, x) } if found
    found &&= !stat.nil?
    button = rows.find { |text, _, _| text.match?(/NMK overview/i) } || button unless found
    found
  end
  # 面板上半部：车道与 K 时间线并排（拉丁字符：K 名、车道名）。
  until_true('GUI lane chart and K timeline', 180) do
    _, rows = shot.('05b-gui-charts')
    labels = panel_text.(rows)
    [/k1/i, /k2/i, %r{release/1\.0}].all? { |token| labels.match?(token) }
  end
  until_true('GUI overview headings', 180) do
    _, rows = shot.('05b-gui-charts', true)
    labels = panel_text.(rows)
    labels.match?(/车道/) && labels.match?(/忙/)
  end
  # 表格在关系图下面：在统计卡上（不在关系图上，图自己吃滚轮）向下滚。
  _, rows = shot.('05b-gui-charts')
  card = rows.find { |text, x, _| text.include?('0/2') && in_panel.(rows, x) } || fail('GUI stat card 0/2 not found')
  # 阻塞清单里 c6 的行：需求是 infra/orbit-deploy、被挡的是「m1 的工作」，同一行既有 orbit-deploy 又有 m1
  # （OCR 常把小号的 c 读成括号，不认变更号）。
  c6_held = lambda do |rows|
    rows.any? do |text, x, y|
      in_panel.(rows, x) && text.match?(%r{infra/orbit-deploy}) &&
        (text.match?(/m1/) || rows.any? { |other, ox, oy| (oy - y).abs < 6 && ox > x && other.match?(/m1/) })
    end
  end
  # 一次滚过关系图（滚完后那个位置可能落在图上，图会把滚轮当缩放）。
  request.("wheel:#{card[1]},#{card[2]},0,-2000")
  tables = until_true('GUI block list and open changes', 120) do
    sleep 1
    _, rows = shot.('05c-gui-tables')
    labels = panel_text.(rows)
    # The change IDs are small: OCR reads 「c3」 as 「(3」. The requirement paths (apps/…) appear only
    # in the two tables, so they prove the rows of c3 (web) and c5 (cli) are painted.
    rows if labels.match?(%r{apps/orbit-web}) && labels.match?(%r{apps/orbit-cli})
  end
  fail('c6 already held in the GUI block list') if c6_held.(tables)
  puts "PASS GUI: the workspace node's NMK overview button opens the panel: graph, lane chart, K timeline and tables (#{@shots}/05-gui-overview.png, 05b-gui-charts.png, 05c-gui-tables.png)"
  run_as(m1, 'nmk', 'block', 'c6', '等部署环境')
  until_true('GUI overview did not update in place', 240) do
    _, rows = shot.('06-gui-updated')
    c6_held.(rows)
  end
  puts "PASS GUI update: after M blocks c6 the same panel gains its block row in place (#{@shots}/06-gui-updated.png)"
ensure
  if gui
    Process.kill('TERM', gui) rescue nil
    Process.wait(gui) rescue nil
  end
  system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL) unless @keep
  FileUtils.rm_rf(File.join(@tmp, 'r')) unless @keep
end
RUBY
