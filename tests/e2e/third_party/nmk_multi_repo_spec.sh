#!/bin/sh
# NMK 多仓库规格（设计 3.1 / 3.3，G1=a）端到端：非 git 顶层 + 两个子仓库，各自 `gsdv-spec` 在 main 上。
#
# 论证：
# 1. NMK 开启时每个仓库有一份 gsdv 自管的规格检出（只含 gsdv-spec/，在规格分支头），用户把仓库目录切到
#    别的分支、改了目录里的规格，检出与 NMK 读到的仍是 main 上的内容；仓库配置不变、没有注册 worktree。
# 2. 顶层不属于任何仓库的旧规格不参与 NMK：Workflow 视图显示提示「顶层规格不参与 NMK」。
# 2b. 目标分支归 gsdv：仓库 root.md 里旧的 `目标分支：main` 在加载时导入台账（branches.repos），git 检查
#    通过后 gsdv 每个仓库以一个规格提交删掉它（文档变更流一行：作者 gsdv、why「目标分支改由 gsdv 设置，
#    不再写在文档里」）；beta 的目录仍在 feature、目录与改动不动。只认声明行：project root 正文里提到
#    「目标分支」的句子、值带空格的行、代码块里的行不导入、不删。单仓库（第 5 点）同样。
# 3. 每个仓库一个意图（root.md 的 `意图：`），从 task 行启动的是该意图的 N（一个意图一个 N）。它的
#    `spec add-step 仓库名#p001/t001` 提交进该 task 所在仓库的规格分支（不是工作区、不是另一个仓库），新 step
#    插在 task 尾部 `## References` 之前；仓库目录（在 feature 上）不受影响；检出随之更新。N 的命令立即生效（不
#    需要用户先在它的终端里说话）；add-step 带 `--why`，台账的文档变更流多一行（N、标题、提交、why，未读）。
# 用例（E2E_ONLY=<用例>[,…] 只跑这些，E2E_ONLY=list 列出）：repo-specs（第 1–4 点，两次启动；第 4 点核对第一次
# 启动记下的检出头）、single-repo（第 5 点，自己的仓库）。
# 运行在私有 tmux server 与隔离 HOME / GSDV_STORE_PATH 下，结束时清理。
# 示例：sh tests/e2e/third_party/nmk_multi_repo_spec.sh target/debug/gsdv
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
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'repo-specs' => "points 1-4: per-repo spec checkouts follow main (directory on feature untouched); top-level spec notice; 目标分支 imported and removed by gsdv; intent N add-step lands on its repo's spec branch; editor save commits as the user",
  'single-repo' => 'point 5: a single repository (spec at the root) loads from its checkout, node IDs keep scope root, add-step lands on main',
})
require 'digest'

# 轮询直到块返回真值；超时打印屏幕。示例：until_true('x') { File.exist?(path) }。
def until_true(label, seconds = 30)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  screen = (TmuxCapture.capture(@socket, 'nmk:0.0') rescue '')
  abort "timed out: #{label}\nscreen:\n#{screen}"
end

# 只对私有 tmux server 发命令。示例：tmux('send-keys', '-t', 'nmk:0.0', 'F8')。
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# 在仓库里跑 git（不读用户全局配置）。示例：git(dir, 'rev-parse', 'HEAD')。
def git(dir, *args)
  env = {'GIT_CONFIG_GLOBAL' => '/dev/null', 'GIT_CONFIG_NOSYSTEM' => '1'}
  out, err, status = Open3.capture3(env, 'git', '-C', dir, *args)
  abort "git #{args.join(' ')} in #{dir}: #{err}" unless status.success?
  out
end

# 一次规格写入以它自己的提交落在 branch 上：提交在 before 之后、已在 branch 里、只改了 paths（gsdv 同时做的
# 别的提交不算错）。示例：landed?(alpha, 'main', added['commit'], alpha_main, [alpha_task]) -> true。
def landed?(dir, branch, commit, before, paths)
  env = {'GIT_CONFIG_GLOBAL' => '/dev/null', 'GIT_CONFIG_NOSYSTEM' => '1'}
  ancestor = ->(a, b) { system(env, 'git', '-C', dir, 'merge-base', '--is-ancestor', a, b) }
  commit.to_s != '' && commit != before && ancestor.(before, commit) && ancestor.(commit, branch) &&
    git(dir, 'diff-tree', '--no-commit-id', '--name-only', '-r', commit).split.sort == paths.sort
end

# 一个字符串在终端里占的列数（宽字符 2 列）。示例：column('中a', 'a') -> 2。
def column(line, text)
  line[0, line.index(text)].each_char.sum do |char|
    code = char.ord
    code.between?(0x1100, 0x115F) || code.between?(0x2E80, 0xA4CF) || code.between?(0xAC00, 0xD7A3) ||
      code.between?(0xF900, 0xFAFF) || code.between?(0xFE30, 0xFE4F) || code.between?(0xFF00, 0xFF60) ? 2 : 1
  end
end

# 右键一个可见标签并点菜单项。示例：node_menu('beta-one', 'Start agent')。
def node_menu(label, item)
  frame = until_true("missing #{label}") { text = screen; text if text.include?(label) }
  row = frame.lines.index { |line| line.include?(label) }
  x = column(frame.lines[row], label) + 2
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<2;#{x};#{row + 1}M\e[<2;#{x};#{row + 1}m")
  # A stopped agent's terminal reads "Right-click → Start agent" (O-52); skip that hint line.
  entry = ->(line) { line.include?(item) && !line.include?("→ #{item}") }
  menu = until_true("menu lacks #{item}") { text = screen; text if text.lines.any?(&entry) }
  row = menu.lines.index(&entry)
  x = column(menu.lines[row], item) + item.length / 2 + 1
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
end

# 由 provider fixture 记录的 agent 环境。示例：identity('n-…') -> {GSDV_NMK_TOKEN: …}。
def identity(id)
  path = File.join(@log, Digest::SHA256.hexdigest(id) + '.json')
  until_true("provider #{id} did not start") { JSON.parse(File.read(path)) if File.size?(path) }
end

# 以 agent 身份跑 `gsdv nmk`，返回 (成功?, stdout, stderr)。示例：nmk(n, 'show')。
def nmk(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkWhy.args(args))
  [status.success?, out, err]
end

# 等 gsdv 把这些仓库文档里的 `目标分支：` 行导入台账、再各以一个规格提交删掉：main 上的 root 不再有这行，
# 台账 branches.repos 记着 main，文档变更流里每个仓库一行（why 固定）。返回这些行。
# 示例：strip_branch_lines([alpha], ['core/alpha']) -> [{"n" => "gsdv", "repo" => "core/alpha", …}]。
def strip_branch_lines(dirs, rels)
  why = '目标分支改由 gsdv 设置，不再写在文档里'
  until_true("目标分支 lines of #{rels} were not moved into gsdv", 60) do
    nmk = (JSON.parse(File.read(@store))['workspaces'][0]['nmk'] rescue nil).to_h
    rows = nmk['doc_changes'].to_a.select { |row| row['why'] == why }
    clean = dirs.all? do |dir|
      root = git(dir, 'ls-tree', '--name-only', 'main', 'gsdv-spec/').lines.map(&:strip).find { |p| p.end_with?('.root.md') }
      !git(dir, 'show', "main:#{root}").include?('目标分支')
    end
    set = rels.all? { |rel| nmk.dig('branches', 'repos', rel) == 'main' }
    rows if clean && set && rows.map { |row| row['repo'] }.sort == rels.sort
  end
end

# project root.md：正文里提到「目标分支」的句子、值带空格的行、代码块里的行都不是声明，导入与删行都不碰。
PROJECT_ROOT = "# App\n\n发版说明里的目标分支：由用户决定。\n目标分支：见 gsdv 的设置 不写在这里\n\n```\n目标分支：main\n```\n"

# 写一个仓库：规格在 main 上提交；root.md 还写着旧的 `目标分支：main`（gsdv 加载时导入台账再删掉），和整个
# 仓库的意图（task 名，它的 N 是 `n-i-<task>`）。
# 示例：make_repo(ws/svc/beta, 'b001', 'beta-one') -> 一个提交。
def make_repo(dir, root_id, task)
  spec = File.join(dir, 'gsdv-spec')
  project = File.join(spec, 'ps', 'p001.app')
  FileUtils.mkdir_p(project)
  File.write(File.join(spec, "#{root_id}.root.md"), "# #{File.basename(dir)}\n\n意图：#{task}\n\n目标分支：main\n")
  File.write(File.join(spec, '.gitignore'), ".gsdv-wf-agents\n.*.gsdv-wf-agents\n")
  File.write(File.join(project, 'root.md'), PROJECT_ROOT)
  File.write(File.join(project, "t001.task-#{task}.md"),
             "# #{task}\n\n## [ ]aaaaa1 First\n\nfirst body\n\n## References\n[1] https://example.com/rfc\n")
  File.write(File.join(dir, 'src.txt'), "base\n")
  git(dir, 'init', '-q', '-b', 'main')
  git(dir, 'config', 'user.name', 'Spec E2E')
  git(dir, 'config', 'user.email', 'spec@example.test')
  git(dir, 'add', '-A')
  git(dir, 'commit', '-q', '-m', 'base')
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
# 短路径：agent 的 Unix socket 路径有长度上限（SUN_LEN）。
tmp = Dir.mktmpdir('gmr', '/tmp')
@socket = "gsdv-nmk-multi-repo-#{Process.pid}"
@pane = 'nmk:0.0'
begin
  root = File.join(tmp, 'm')
  @workspace = File.join(root, 'ws')
  @log = File.join(root, 'providers')
  @store = File.join(root, 'store', 'store.json')
  home = File.join(root, 'home')
  @binary = File.join(root, 'gsdv')
  bin = File.join(root, 'bin')
  FileUtils.mkdir_p([@workspace, @log, File.dirname(@store), home, bin], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  # 非 git 顶层的旧规格：不属于任何仓库。
  FileUtils.mkdir_p(File.join(@workspace, 'gsdv-spec'))
  File.write(File.join(@workspace, 'gsdv-spec', 't000.root.md'), "# Top\n")
  alpha = File.join(@workspace, 'core', 'alpha')
  beta = File.join(@workspace, 'svc', 'beta')
  make_repo(alpha, 'a001', 'alpha-one')
  make_repo(beta, 'b001', 'beta-one')
  beta_task = 'gsdv-spec/ps/p001.app/t001.task-beta-one.md'
  alpha_task = 'gsdv-spec/ps/p001.app/t001.task-alpha-one.md'
  # 用户把 beta 的目录切到 feature，并在目录里改了规格：NMK 只认 main。
  git(beta, 'switch', '-q', '-c', 'feature')
  File.write(File.join(beta, beta_task), "# beta-one (feature copy)\n")
  git(beta, 'commit', '-q', '-am', 'feature edit')
  File.write(File.join(beta, 'src.txt'), "user edit on feature\n")
  beta_config = File.read(File.join(beta, '.git', 'config'))
  alpha_main = git(alpha, 'rev-parse', 'main').strip
  beta_main = git(beta, 'rev-parse', 'main').strip

  # 以全新的 NMK 开启台账启动 TUI（每次一个新 store）。示例：launch.('a')。
  launch = lambda do |name|
    @store = File.join(root, "store-#{name}", 'store.json')
    FileUtils.mkdir_p(File.dirname(@store), mode: 0o700)
    nmk = {enabled: true, managers: {m1: 'M1'}}
    LeaseGate.local(@workspace)
    File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                        workspaces: [{path: @workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
    env = ['env', '-i', "HOME=#{home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
           "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
           'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1']
    command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
    tmux('new-session', '-d', '-x', '200', '-y', '50', '-c', @workspace, '-s', 'nmk', "exec #{command}")
  end
  # Shared by both cases: the Workflow / Agents quick action, the add-step body and its placement check.
  quick = 'source tests/e2e/fixtures/tui_quick_action.sh; tui_quick_action "$0" "$1" "$2"'
  body = File.join(root, 'step.md')
  File.write(body, "second body\n")
  # 新 step 在 References 之前，References 仍在文件尾。
  placed = lambda do |text, step|
    at = text.index("## [ ]#{step} Second")
    refs = text.index('## References')
    at && refs && at < refs && text.rstrip.end_with?('[1] https://example.com/rfc')
  end

  # The spec checkout file of a repository under the current store's NMK folder (nmk_root, set
  # after each launch). Example: checkout.('beta', beta_task) -> ".../spec/beta-1a2b/gsdv-spec/…".
  nmk_root = nil
  checkout = lambda do |name, path|
    until_true("#{name} spec checkout missing") do
      Dir.glob(File.join(nmk_root, '*', 'spec', "#{name}-*", path)).first
    end
  end

  if E2eCases.run?('repo-specs')
    launch.('a')

    # 1. 规格检出：每个仓库一份，只含 gsdv-spec，内容是 main 上的。
    nmk_root = File.join(File.dirname(@store), 'nmk')
    beta_doc = checkout.('beta', beta_task)
    alpha_doc = checkout.('alpha', alpha_task)
    abort 'beta checkout is not main' unless File.read(beta_doc).start_with?("# beta-one\n\n## [ ]aaaaa1 First")
    beta_dir = File.dirname(beta_doc, 4)
    abort "checkout holds more than gsdv-spec: #{Dir.children(beta_dir)}" unless Dir.children(beta_dir) == ['gsdv-spec']
    # The head is recorded right after the checkout is written.
    head_file = until_true('checkout head not recorded') do
      Dir.glob(File.join(nmk_root, '*', 'spec', 'beta-*.head')).find { |f| File.read(f).strip == beta_main }
    end
    abort 'repository config changed' unless File.read(File.join(beta, '.git', 'config')) == beta_config
    abort 'a worktree was registered' unless git(beta, 'worktree', 'list', '--porcelain').scan(/^worktree /).size == 1
    puts 'PASS spec checkouts follow main, hold only gsdv-spec, leave the repositories untouched'

    # 2. 顶层规格不参与 NMK：Workflow 视图的提示行（load_error 之外）。
    abort 'Workflow quick action failed' unless system('bash', '-c', quick, @socket, 'nmk:0.0', 'Workflow')
    until_true('top-level notice not shown in Workflow') { screen.include?('顶层规格不参与 NMK') }
    frame = screen
    abort "Workflow lacks the repositories:\n#{frame}" unless frame.include?('core/alpha') && frame.include?('svc/beta')
    puts 'PASS Workflow view shows the top-level notice and both repositories'

    # 第二次启动：顶层换成一个没有规格的 git 仓库（当前基线的 NMK 入口检查还要求工作区根是仓库；
    # 旧的顶层规格移走），两个子仓库与它们的检出不变。
    E2eCleanup.stop_tmux(@socket)
    FileUtils.rm_rf(File.join(@workspace, 'gsdv-spec'))
    File.write(File.join(@workspace, 'README.md'), "workspace\n")
    git(@workspace, 'init', '-q', '-b', 'main')
    git(@workspace, 'config', 'user.name', 'Spec E2E')
    git(@workspace, 'config', 'user.email', 'spec@example.test')
    git(@workspace, 'add', 'README.md')
    git(@workspace, 'commit', '-q', '-m', 'workspace')
    launch.('b')
    nmk_root = File.join(File.dirname(@store), 'nmk')
    beta_doc = checkout.('beta', beta_task)
    alpha_doc = checkout.('alpha', alpha_task)
    abort 'Agents quick action failed' unless system('bash', '-c', quick, @socket, 'nmk:0.0', 'Agents')
    sleep 0.3
    tmux('send-keys', '-t', 'nmk:0.0', 'F8')
    until_true('NMK canvas not shown') { screen.include?('[ ▤ ]') }
    # 目标分支归 gsdv：两个仓库 root.md 里的 `目标分支：main` 进了台账，gsdv 各以一个规格提交删掉它们
    # （文档变更流里一行，作者 gsdv、固定的 why）；beta 的目录仍在 feature 上，目录与改动不动。
    migrated = strip_branch_lines([alpha, beta], %w[core/alpha svc/beta])
    # Only declaration lines: the project root's mentions stay and nothing else is imported.
    abort "branch rows #{migrated}" unless migrated.all? { |row| row['n'] == 'gsdv' && row['paths'].to_a.size == 1 && row['paths'][0].end_with?('.root.md') && !row['paths'][0].include?('/ps/') }
    [alpha, beta].each do |dir|
      abort "#{dir} project root touched" unless git(dir, 'show', 'main:gsdv-spec/ps/p001.app/root.md') == PROJECT_ROOT
    end
    ledger = JSON.parse(File.read(@store))['workspaces'][0]['nmk']['branches']
    abort "imported more than the two declarations: #{ledger}" unless ledger == {'repos' => {'core/alpha' => 'main', 'svc/beta' => 'main'}}
    {alpha => ['core/alpha', alpha_main], beta => ['svc/beta', beta_main]}.each do |dir, (rel, before)|
      row = migrated.find { |r| r['repo'] == rel }
      abort "#{rel} migration is not its own commit on main: #{row}" unless landed?(dir, 'main', row['commit'], before, row['paths'])
    end
    abort 'beta directory touched by the migration' unless git(beta, 'symbolic-ref', '--short', 'HEAD').strip == 'feature' &&
                                                           File.read(File.join(beta, beta_task)) == "# beta-one (feature copy)\n" &&
                                                           File.read(File.join(beta, 'src.txt')) == "user edit on feature\n"
    puts "OBSERVED migration rows #{migrated.map { |row| row.slice('n', 'label', 'repo', 'why', 'paths') }}"
    puts 'PASS 目标分支：main is imported into gsdv (both repositories) and removed by one gsdv spec commit each, shown in the feed'
    alpha_main = git(alpha, 'rev-parse', 'main').strip
    beta_main = git(beta, 'rev-parse', 'main').strip
    # 左键点文本里第 offset 个字符（0 起）。示例：click.('▾') 点顶栏第一个 ▾（仓库下拉）。
    click = lambda do |text, offset = 0|
      frame = until_true("visible #{text}") { t = screen; t if t.include?(text) }
      row = frame.lines.index { |line| line.include?(text) }
      x = column(frame.lines[row], text) + 1 + offset
      tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
    end
    # 3. 每个仓库的意图 N 的 add-step 进那个 task 所在仓库的规格分支。
    # 由 fixture 记录找到 N 的环境（意图的 N：`n-i-<task>`）。
    task_n = ->(task) { identity("n-i-#{task}") }
    node_menu('alpha-one', 'Start agent')
    an = task_n.('alpha-one')
    ok, out, err = nmk(an, 'spec', 'add-step', 'alpha#p001/t001', '--title', 'Second', '--file', body)
    abort "alpha add-step failed: #{err}" unless ok
    added = JSON.parse(out)
    step = added.fetch('node')
    abort "alpha add-step result #{added}" unless added['repo'] == 'alpha' && added['branch'] == 'main'
    alpha_text = git(alpha, 'show', "main:#{alpha_task}")
    abort "alpha step misplaced:\n#{alpha_text}" unless placed.(alpha_text, step)
    abort "alpha add-step is not its own commit on main: #{added}" unless landed?(alpha, 'main', added['commit'], alpha_main, [alpha_task])
    # alpha 的目录就在 main 上：两树更新带上了新文档；检出随之同步。
    abort 'alpha directory not updated' unless placed.(File.read(File.join(alpha, alpha_task)), step)
    until_true('alpha checkout did not follow main') { placed.(File.read(alpha_doc), step) }
    abort 'beta main moved' unless git(beta, 'rev-parse', 'main').strip == beta_main
    # The commit is one unread row of the document change feed, with the N's --why.
    feed = until_true('alpha add-step not in the document change feed') do
      rows = (JSON.parse(File.read(@store))['workspaces'][0]['nmk']['doc_changes'] rescue nil)
      rows&.find { |row| row['commit'] == git(alpha, 'rev-parse', 'main').strip }
    end
    abort "feed row #{feed}" unless feed['n'] == an.fetch('GSDV_AGENT_ID') && feed['label'] == 'Second' &&
                                      feed['why'] == 'E2E spec add-step alpha#p001/t001' && feed['repo'] == 'core/alpha' && !feed['read']
    puts "OBSERVED feed row #{feed.slice('n', 'label', 'why', 'repo', 'paths')}"
    ok, _, err = nmk(an, 'spec', 'add-step', 'alpha#p001/t001', '--title', 'Third', '--file', body, '--no-why')
    abort "add-step without --why was not refused: #{ok} #{err}" if ok || !err.include?('--why')
    puts 'PASS alpha intent N add-step lands on alpha main before the References tail at once; checkout follows; feed row with --why; no --why refused'

    # 顶栏是 `[ ▤ ] <仓库名>▾`：打开仓库下拉，点下拉里（顶栏下面）以 beta 开头的一行。
    click.('▾')
    frame = until_true('beta not in the repository picker') do
      t = screen
      top = t.lines.index { |line| line.include?('[ ▤ ]') }
      t if top && t.lines.drop(top + 1).any? { |line| line.lstrip.start_with?('beta') }
    end
    top = frame.lines.index { |line| line.include?('[ ▤ ]') }
    row = frame.lines.each_index.find { |i| i > top && frame.lines[i].lstrip.start_with?('beta') }
    x = column(frame.lines[row], 'beta') + 1
    tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
    until_true('beta not selected') { screen.include?('[ ▤ ] beta') }
    node_menu('beta-one', 'Start agent')
    bn = task_n.('beta-one')
    ok, out, err = nmk(bn, 'spec', 'add-step', 'beta#p001/t001', '--title', 'Second', '--file', body)
    abort "beta add-step failed: #{err}" unless ok
    added = JSON.parse(out)
    step = added.fetch('node')
    beta_text = git(beta, 'show', "main:#{beta_task}")
    abort "beta step misplaced:\n#{beta_text}" unless placed.(beta_text, step)
    abort "beta add-step is not its own commit on main: #{added}" unless landed?(beta, 'main', added['commit'], beta_main, [beta_task])
    # beta 的目录在 feature 上：分支、目录里的规格副本与用户改动都不变（只 CAS 了 refs/heads/main）。
    abort 'beta directory left feature' unless git(beta, 'symbolic-ref', '--short', 'HEAD').strip == 'feature'
    abort 'beta directory spec touched' unless File.read(File.join(beta, beta_task)) == "# beta-one (feature copy)\n"
    abort 'beta user edit touched' unless File.read(File.join(beta, 'src.txt')) == "user edit on feature\n"
    until_true('beta checkout did not follow main') { placed.(File.read(beta_doc), step) }
    abort 'repository config changed' unless File.read(File.join(beta, '.git', 'config')) == beta_config
    puts 'PASS beta intent N add-step (REPO#pppp/tttt target) lands on beta main while its directory stays on feature'

    # 4. 编辑器保存检出里的文档 -> 以用户身份提交到规格分支（beta 目录仍在 feature 上）。
    abort 'Workflow quick action failed' unless system('bash', '-c', quick, @socket, 'nmk:0.0', 'Workflow')
    # Each click once the previous one took effect: a click sent while the view still loads the
    # previous selection is undone when that load lands.
    click.('svc/beta')
    until_true('svc/beta projects not shown') { t = screen; !t.include?('alpha-one') && t.lines.any? { |l| l.match?(/│app\s+\d+\/\d+│/) } }
    click.('app')
    until_true("the project's root.md not shown") { screen.include?('发版说明') }
    click.('beta-one')
    # The task is open once its steps fill the Step column and the workbench left the project's
    # root.md (the Task column alone already reads │beta-one); [Edit] edits what the workbench shows.
    until_true('task workbench shows the checkout copy') { t = screen; t.include?('· First') && !t.include?('发版说明') }
    abort 'workbench shows the directory copy' if screen.include?('feature copy')
    before = git(beta, 'rev-parse', 'main').strip
    click.('[Edit]', 1)
    sleep 0.3
    tmux('send-keys', '-l', '-t', 'nmk:0.0', 'Edited in gsdv. ')
    click.('[Save]', 1)
    until_true('editor save did not commit to beta main') { git(beta, 'rev-parse', 'main').strip != before }
    # The editor's own commit among what landed since (gsdv may commit beside it).
    edit = git(beta, 'log', '--format=%H %s %ae', "#{before}..main").lines.map(&:split).find { |sha, *rest| rest.join(' ').start_with?('spec(user): edit ') }
    abort "no editor commit on main: #{git(beta, 'log', '--format=%h %s', "#{before}..main")}" unless edit &&
      landed?(beta, 'main', edit[0], before, [beta_task])
    subject = edit.drop(1).join(' ')
    abort "editor commit subject/author #{subject}" unless subject.start_with?('spec(user): edit ') && subject.end_with?('spec@example.test')
    abort 'edited text not on main' unless git(beta, 'show', "main:#{beta_task}").include?('Edited in gsdv.')
    abort 'beta directory touched by the editor commit' unless File.read(File.join(beta, beta_task)) == "# beta-one (feature copy)\n" &&
      git(beta, 'symbolic-ref', '--short', 'HEAD').strip == 'feature'
    head_file = Dir.glob(File.join(nmk_root, '*', 'spec', 'beta-*.head')).first
    abort 'checkout head did not follow the editor commit' unless File.read(head_file).strip == git(beta, 'rev-parse', 'main').strip
    puts 'PASS editor save in the spec checkout commits to beta main as the user'
  end

  if E2eCases.run?('single-repo')
    # 5. 单仓库（根即仓库、规格在根）：NMK 开启时同样从检出加载，节点 ID 的 scope 仍是 root。
    E2eCleanup.stop_tmux(@socket)
    @workspace = File.join(root, 'single')
    make_repo(@workspace, 'r001', 'solo')
    solo_task = 'gsdv-spec/ps/p001.app/t001.task-solo.md'
    solo_main = git(@workspace, 'rev-parse', 'main').strip
    launch.('c')
    nmk_root = File.join(File.dirname(@store), 'nmk')
    solo_doc = checkout.('single', solo_task)
    abort 'Agents quick action failed' unless system('bash', '-c', quick, @socket, 'nmk:0.0', 'Agents')
    sleep 0.3
    tmux('send-keys', '-t', 'nmk:0.0', 'F8')
    # The single repository's `目标分支：main` moves into gsdv the same way before its add-step.
    strip_branch_lines([@workspace], [''])
    solo_main = git(@workspace, 'rev-parse', 'main').strip
    node_menu('solo', 'Start agent')
    sn = identity('n-i-solo')
    ok, out, err = nmk(sn, 'spec', 'add-step', 'n-root-r001-p001-t001', '--title', 'Second', '--file', body)
    abort "single-repo add-step failed: #{err}" unless ok
    added = JSON.parse(out)
    step = added.fetch('node')
    abort "single-repo add-step is not its own commit on main: #{added}" unless landed?(@workspace, 'main', added['commit'], solo_main, [solo_task])
    abort 'single-repo directory not updated' unless placed.(File.read(File.join(@workspace, solo_task)), step)
    until_true('single-repo checkout did not follow main') { placed.(File.read(solo_doc), step) }
    puts 'PASS single repository: NMK loads from its checkout, node IDs keep scope root, add-step lands on main'
  end
ensure
  E2eCleanup.stop_tmux(@socket)
  E2eCleanup.remove_dir(tmp)
end
RUBY
