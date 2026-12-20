#!/bin/sh
# NMK 全局视图端到端：自建的 orbit 形状工作区（非 git 顶层下 5 个仓库，只有本测试要的节点，不读演示
# 工作区），台账夹具里有在途变更、前置阻塞与多条车道，events.jsonl 夹具里有 K 的忙闲。桩 provider
# （codex / claude 都指向 nmk_provider.rb），不启动真实 agent。
#
# 论证（每段打印 PASS）：
# 1. TUI：右键快捷操作有「NMK overview」，点开后打开全局视图面板；c3 的合入被「前置未完成」挡住（台账）。
# 2. `gsdv nmk overview --markdown` 的图块通过 `chart-check --strict --render`。
# 一个意图一个 N：工作区 N 写下的节点交给意图的 N 的接手说明是信箱项、送达即结束：gsdv 为信箱里有接手说明的
#    n-i-task-tags 做准备启动，送达后离开台账。
# 用例（E2E_ONLY=<用例>[,…] 只跑这些，E2E_ONLY=list 列出）：overview-panel（一条序列）。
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
require File.expand_path('tests/e2e/fixtures/lease_gate.rb')
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'overview-panel' => 'NMK overview panel (one sequence): quick actions open it; chart-check of --markdown; the takeover note leaves the ledger',
})
require 'digest'
require File.expand_path('tests/e2e/fixtures/xxh3.rb')

# 打印屏幕并结束（NMK_OV_KEEP=1 时保留 tmux 与临时目录）。示例：fail('x')。
def fail(message)
  screen = (TmuxCapture.capture(@socket, 'ov:0.0') rescue '')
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
@pane = 'ov:0.0'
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
    # 第七轮（O-60）：common 的第二个变更被 M 挡住，等意图 task-tags 的 N 问用户的 d9（M 写的原因不以「等 d9」开头）。
    c7: change(common_n, '标签大小写', blocks: [{id: 4242, action: {work: {agent: 'm1'}}, since: now - 600_000,
                                               reason: '需要 api task 先定标签格式', waits_for: [{decision: 'd9'}]}])
  }
  # 一个意图一个 N：协同 task qtqw 的 `意图：task-tags` 覆盖它和它列的部分。
  intent_n = 'n-i-task-tags'
  nmk = {enabled: true, managers: {m1: 'M1'},
         workers: {k1: {manager: 'm1', label: 'common 字段'}, k2: {manager: 'm1', label: 'api 标签'},
                   k3: {manager: 'm1', label: 'cli 标签'}},
         changes: changes, land_queue: ['c3'],
         decisions: {d9: {source_n: intent_n, manager: '', change_id: '', question: '标签格式：大小写？', answer: nil, kind: 'user'}},
         # O-56：没送达的接手说明也列在全局视图里。
         handoffs: {intent_n => [{from: 'n-ws', text: "先和用户定 status 的版本格式\n细节见 task。", at: now - 7_200_000, created: true}]}}
  LeaseGate.local(@workspace)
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
  if E2eCases.run?('overview-panel')
    command = Shellwords.join([*env, @binary, 'tui', '--fps', '30'])
    tmux('new-session', '-d', '-x', '240', '-y', '64', '-c', @workspace, '-s', 'ov', "exec #{command}")
    found = until_true('journal folder missing') do
      Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'spec')).map { |f| File.dirname(f) }.first
    end
    fail("NMK folder #{found} is not the fixture's #{@nmk_dir}: the XXH3 helper is wrong") unless found == @nmk_dir
    m1 = identity('m1')

    # 1. 右键快捷操作 -> NMK overview：打开全局视图面板。
    until_true('NMK view did not load') { screen.include?('Workspace ws') }
    until_true('quick actions lack NMK overview') do
      tmux('send-keys', '-l', '-t', 'ov:0.0', "\e[<2;120;40M\e[<2;120;40m")
      sleep 0.5
      screen.include?('NMK overview') || (tmux('send-keys', '-t', 'ov:0.0', 'Escape') && false)
    end
    click('NMK overview')
    until_true('overview panel did not open', 60) { screen.include?('NMK 全局视图') }
    # c3 的合入被 gsdv 挡住（前置未完成）：台账有 Land 阻塞项。
    until_true('c3 has no prerequisite Land block') do
      registry.dig('changes', 'c3', 'blocks').to_a.any? { |b| b['action'] == 'land' && b['reason'].start_with?('前置未完成') }
    end
    save_screen('01-tui-overview')
    puts "PASS TUI: quick actions open the overview (#{@shots}/01-tui-overview.txt)"

    # 2. Markdown 输出的图块通过 chart-check --strict。
    markdown = run_as(m1, 'nmk', 'overview', '--markdown')
    md = File.join(@shots, 'overview.md')
    File.write(md, markdown)
    %w[```g6 ```chart].each do |needle|
      fail("markdown lacks #{needle}") unless markdown.include?(needle)
    end
    # 接手说明送达即结束。意图的 N 被 gsdv 为信箱里的接手说明启动，送达后离开台账。
    intent_dir = File.join(@log, Digest::SHA256.hexdigest(intent_n))
    until_true('the takeover note did not reach the intent N', 60) do
      File.read(intent_dir + '.messages').include?('先和用户定 status 的版本格式') rescue false
    end
    until_true('the delivered takeover note stayed in the ledger', 60) { registry.fetch('handoffs', {})[intent_n].nil? }
    puts 'PASS autonomy: the takeover note reached the intent N (prepare start) and left the ledger'

    out, err, status = Open3.capture3({'HOME' => @home}, @binary, 'chart-check', '--strict', md, '--render')
    fail("chart-check --strict failed:\n#{out}\n#{err}") unless status.success?
    File.write(File.join(@shots, 'chart-check.txt'), out + err)
    puts 'PASS markdown: the overview blocks pass chart-check --strict --render'
  end
ensure
  unless @keep
    E2eCleanup.stop_tmux(@socket)
    E2eCleanup.remove_dir(File.join(@tmp, 'r'))
  end
end
RUBY
