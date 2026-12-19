#!/bin/sh
# 论证 Codex（真实二进制）的目录信任规则与 gsdv 给 NMK 会话用的一次性信任覆盖（O-10）。
#
# 论证点：
# 1. 链接 worktree（主仓库从未被信任）里启动 Codex 会停在「Trust this folder?」对话框，并说明信任会
#    落到主仓库根：Codex 先查 cwd 的 `projects."<路径>"`，再查主仓库根（resolve_root_git_project_for_trust）。
# 2. `-c 'projects={"<cwd 规范路径>"={trust_level="trusted"}}'`：一次性覆盖跳过对话框，直接进入输入框。
#    `-c` 的键按 `.` 切分、不认引号，路径里的点（如 `~/.gsdv`）会被切碎：只能把整个 `projects` 写成一个
#    内联表；cwd 的规范路径（/tmp -> /private/tmp）是 Codex 先查的键。
# 3. 只信任主仓库根（不含 cwd）同样跳过：与「Trust and continue」写入的键一致。
# 4. `projects."<路径>".trust_level` 的点号写法对路径无效（仍弹对话框）。
# 5. 覆盖不往 CODEX_HOME 的 config.toml 写信任条目（这里是临时 CODEX_HOME，只复制 auth.json 以免出现登录页）。
# 用例（E2E_ONLY=<用例>[,…] 只跑这些，E2E_ONLY=list 列出；每个是一次独立的 codex 启动）：untrusted-prompt（1）、
# cwd-override（2）、root-override（3）、dotted-key（4）；跑过任一覆盖用例都核对第 5 点。
# 示例：sh tests/e2e/third_party/codex_trust.sh -> ok: codex trust override
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'shellwords'
require 'tmpdir'
require 'fileutils'
require 'open3'
require 'timeout'
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'untrusted-prompt' => "1: a linked worktree of a never-trusted repository stops at Codex's Trust this folder prompt, naming the main repository root",
  'cwd-override' => '2: one-shot -c projects={"<cwd>"={trust_level="trusted"}} inline table skips the prompt (path with dots); no trust entry written',
  'root-override' => '3: trusting only the main repository root also skips the prompt; no trust entry written',
  'dotted-key' => '4: the dotted key form projects."<path>".trust_level does not work for paths; no trust entry written',
})

# 打印原因并退出。示例：fail('x') -> stderr "FAIL: x"。
def fail(message)
  abort "FAIL: #{message}"
end

# 在目录里跑 git（不读用户全局配置）。示例：git(dir, 'init', '-q')。
def git(dir, *args)
  env = {'GIT_CONFIG_GLOBAL' => '/dev/null', 'GIT_CONFIG_NOSYSTEM' => '1'}
  out, err, status = Open3.capture3(env, 'git', '-C', dir, *args)
  fail("git #{args.join(' ')}: #{err}") unless status.success?
  out
end

# 在私有 tmux 里启动 codex（tmux 回答终端能力查询），屏幕出现 want 中任一文本、codex 退出或超时为止，
# 返回屏幕文本。信任检查之前的欢迎动画里已有输入框，所以「就绪」用信任检查之后才出现的底栏
# `← for agents` 判断。示例：run_codex(home, cwd, [], ['Trust']) -> "...Trust this folder?..."。
def run_codex(home, cwd, extra, want, seconds = 40)
  socket = "gsdv-codex-trust-#{Process.pid}"
  args = ['env', "CODEX_HOME=#{home}", 'TERM=xterm-256color', 'codex', '--no-daemon', '-C', cwd,
          '--dangerously-bypass-approvals-and-sandbox', *extra]
  system('tmux', '-L', socket, 'new-session', '-d', '-x', '120', '-y', '40', '-s', 'c', Shellwords.join(args) + '; echo CODEX-EXITED $?; sleep 60') or fail('tmux')
  text = ''
  deadline = Time.now + seconds
  while Time.now < deadline
    text = (TmuxCapture.capture(socket, 'c:0.0') rescue '')
    break if want.any? { |w| text.include?(w) } || text.include?('CODEX-EXITED')
    sleep 0.3
  end
  text
ensure
  system('tmux', '-L', socket, 'kill-server', out: File::NULL, err: File::NULL)
end

# Codex 的 `-c projects=` 内联表（键为 TOML 基本字符串）。示例：trusted(['/a']) -> 'projects={"/a"={trust_level="trusted"}}'。
def trusted(paths)
  'projects={' + paths.map { |p| "#{p.dump}={trust_level=\"trusted\"}" }.join(',') + '}'
end

fail('codex not on PATH') unless system('sh', '-c', 'command -v codex >/dev/null')
tmp = Dir.mktmpdir('gsdv-codex-trust')
begin
  # 带点的路径：模拟 `~/.gsdv/store/nmk/<ws>/worktrees/k1`。
  repo = File.join(tmp, 'infra', 'orbit-config')
  tree = File.join(tmp, '.store', 'nmk', 'ws', 'worktrees', 'k1')
  home = File.join(tmp, 'codex-home')
  FileUtils.mkdir_p([repo, File.dirname(tree), home])
  git(repo, 'init', '-q', '-b', 'main')
  git(repo, '-c', 'user.name=T', '-c', 'user.email=t@example.test', 'commit', '-q', '--allow-empty', '-m', 'init')
  git(repo, 'worktree', 'add', '-q', '-b', 'nmk/c1', tree)
  auth = File.join(Dir.home, '.codex', 'auth.json')
  FileUtils.cp(auth, File.join(home, 'auth.json')) if File.file?(auth)
  # 临时 CODEX_HOME 首启会弹更新提示，关掉它；Codex 自己会往这里写 tui 的引导状态，但不该出现信任条目。
  File.write(File.join(home, 'config.toml'), "check_for_update_on_startup = false\n")
  canon_tree = File.realpath(tree)
  canon_repo = File.realpath(repo)
  ready = ['for agents']

  if E2eCases.run?('untrusted-prompt')
    screen = run_codex(home, tree, [], ['Trust this folder', 'Do you trust'] + ready)
    fail("untrusted worktree did not ask for trust:\n#{screen}") unless screen.include?('Trust')
    fail("trust prompt does not name the main repository root:\n#{screen}") unless screen.include?('orbit-config')
    puts 'ok: untrusted linked worktree stops at the trust prompt, applying to the main repository root'
  end

  if E2eCases.run?('cwd-override')
    screen = run_codex(home, tree, ['-c', trusted([canon_tree, tree].uniq)], ['Trust this folder'] + ready)
    fail("cwd override still asked for trust:\n#{screen}") if screen.include?('Trust this folder')
    fail("cwd override did not reach the composer:\n#{screen}") unless ready.any? { |w| screen.include?(w) }
    puts 'ok: one-shot -c projects={"<cwd>"=…} skips the prompt (path with dots, inline table)'
  end

  if E2eCases.run?('root-override')
    screen = run_codex(home, tree, ['-c', trusted([canon_repo])], ['Trust this folder'] + ready)
    fail("repository-root override still asked for trust:\n#{screen}") if screen.include?('Trust this folder')
    fail("repository-root override did not reach the composer:\n#{screen}") unless ready.any? { |w| screen.include?(w) }
    puts 'ok: trusting only the main repository root also skips the prompt'
  end

  if E2eCases.run?('dotted-key')
    dotted = "projects.\"#{canon_tree}\".trust_level=\"trusted\""
    screen = run_codex(home, tree, ['-c', dotted], ['Trust this folder'] + ready)
    # Older Codex asks for trust, newer Codex exits with a config error: either way the form
    # does not trust the path. Only reaching the composer without the prompt would be a pass.
    worked = !screen.include?('Trust this folder') && ready.any? { |w| screen.include?(w) }
    fail("dotted key unexpectedly worked:\n#{screen}") if worked
    puts 'ok: the dotted key form does not trust a path (prompt or config error)'
  end

  # Whenever an override ran: none of them wrote a trust entry into CODEX_HOME (point 5).
  if E2eCases.any?('cwd-override', 'root-override', 'dotted-key')
    config = File.read(File.join(home, 'config.toml'))
    fail("override wrote a trust entry:\n#{config}") if config.include?('trust_level') || config.include?('[projects')
  end
  puts 'ok: codex trust override'
ensure
  FileUtils.rm_rf(tmp)
end
RUBY
