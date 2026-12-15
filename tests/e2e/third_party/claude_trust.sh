#!/bin/sh
# 论证 Claude Code（真实二进制）对链接 worktree 的目录信任与 Codex 同类（O-10 的 Claude 路径）。
#
# 论证点：
# 1. 主仓库从未被信任时，在它的链接 worktree 里启动 `claude --dangerously-skip-permissions` 会停在
#    信任对话框，并说明信任落到主仓库（"This folder is part of the repository at …"）：
#    `--dangerously-skip-permissions` 不跳过它。
# 2. Claude 没有只作用于一次启动的信任参数（信任只记在 `~/.claude.json` 的 projects 里），所以 gsdv 不写用户
#    配置时只能靠启动后的连接检查（`not_ready` / `Ready` 阻塞项）把这种停摆告诉用户。
# 运行在临时 CLAUDE_CONFIG_DIR（只复制 `~/.claude.json`，跳过首次引导）与私有 tmux 下，不写用户配置。
# 示例：sh tests/e2e/third_party/claude_trust.sh -> ok: claude trust prompt in a linked worktree
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'open3'
require 'shellwords'
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')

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

fail('claude not on PATH') unless system('sh', '-c', 'command -v claude >/dev/null')
fail('~/.claude.json missing (run Claude Code once)') unless File.file?(File.join(Dir.home, '.claude.json'))
tmp = Dir.mktmpdir('gsdv-claude-trust')
socket = "gsdv-claude-trust-#{Process.pid}"
begin
  repo = File.join(tmp, 'infra', 'orbit-config')
  tree = File.join(tmp, '.store', 'nmk', 'ws', 'worktrees', 'k1')
  config = File.join(tmp, 'claude-config')
  FileUtils.mkdir_p([repo, File.dirname(tree), config])
  git(repo, 'init', '-q', '-b', 'main')
  git(repo, '-c', 'user.name=T', '-c', 'user.email=t@example.test', 'commit', '-q', '--allow-empty', '-m', 'init')
  git(repo, 'worktree', 'add', '-q', '-b', 'nmk/c1', tree)
  FileUtils.cp(File.join(Dir.home, '.claude.json'), File.join(config, '.claude.json'))
  command = "cd #{Shellwords.escape(tree)} && env CLAUDE_CONFIG_DIR=#{Shellwords.escape(config)} claude --dangerously-skip-permissions; sleep 30"
  system('tmux', '-L', socket, 'new-session', '-d', '-x', '120', '-y', '40', '-s', 'c', command) or fail('tmux')
  screen = ''
  deadline = Time.now + 40
  while Time.now < deadline
    screen = (TmuxCapture.capture(socket, 'c:0.0') rescue '')
    break if screen.include?('part of the repository')
    sleep 0.3
  end
  fail("no trust prompt in the linked worktree:\n#{screen}") unless screen.include?('part of the repository') &&
                                                                  screen.include?(File.realpath(repo))
  puts 'ok: claude trust prompt in a linked worktree (applies to the main repository; skip-permissions does not skip it)'
ensure
  system('tmux', '-L', socket, 'kill-server', out: File::NULL, err: File::NULL)
  FileUtils.rm_rf(tmp)
end
RUBY
