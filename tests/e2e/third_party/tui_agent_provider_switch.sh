#!/bin/sh
# O-38：普通 agent（工作区主 Agent，Codex 桩）在界面上改 provider：右键 Agent -> Set model provider，
# 选新 provider 后以新会话启动（不再 resume 旧会话），developer_instructions 告诉它旧 session id 与 rollout 路径，
# 排在用户自己的值（config.toml 当前 profile 的，压过顶层的）之后；首条消息只有 `goon`。
# O-50：子菜单列出 None、内置 openai 与 ~/.codex/config.toml 的 model_providers（当前项带 ●），另有 Other...
# 自由输入；自由输入的表单底部只提示 Enter / Esc（没有可选项就不提 ↑↓）。
# 私有 tmux server、隔离 HOME / GSDV_STORE_PATH，不启动真实 Codex；结束时清理（PV_KEEP=1 失败时保留现场）。
# 示例：sh tests/e2e/third_party/tui_agent_provider_switch.sh [gsdv 二进制]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require 'shellwords'
require 'timeout'
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')

# 打印屏幕并结束。示例：fail('x')。

# gsdv passes its launch text through a file: the argument holds a pointer line, expanded here.
# Example: ["-c", "developer_instructions=\"U\\n\\n[gsdv] gsdv 给你的说明在 /p：…\""] -> "U\n\n<content of /p>".
def instructions_of(argv)
  arg = argv.find { |item| item.to_s.start_with?('developer_instructions=') }
  return '' unless arg
  JSON.parse(arg.delete_prefix('developer_instructions=')).sub(/\[gsdv\] gsdv 给你的说明在 ([^：\s]+)：[^\n]*/) { File.read(Regexp.last_match(1)) }
end

def fail(message)
  screen = (TmuxCapture.capture(@socket, 'pv:0.0') rescue '')
  @keep = ENV['PV_KEEP'] == '1'
  warn "kept: socket #{@socket}, dir #{@tmp}" if @keep
  abort "FAIL: #{message}\nscreen:\n#{screen}"
end

# 轮询直到块返回真值。示例：until_true('x') { File.exist?(path) }。
def until_true(label, seconds = 30)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  fail("timed out: #{label}")
end

# 只对私有 tmux server 发命令。示例：tmux('send-keys', '-t', 'pv:0.0', 'Enter')。
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# 一个字符串在终端里占的列数（宽字符 2 列）。示例：column('中a', 'a') -> 2。
def column(line, text)
  line[0, line.index(text)].each_char.sum { |char| char.ord > 0x2E80 ? 2 : 1 }
end

# 鼠标点一处坐标（1 起）。示例：mouse(0, 10, 5) 左键，mouse(2, 10, 5) 右键。
def mouse(button, x, y)
  tmux('send-keys', '-l', '-t', 'pv:0.0', "\e[<#{button};#{x};#{y}M\e[<#{button};#{x};#{y}m")
end

# 普通 Agent 每次启动的 argv。示例：launches.last -> ["resume", "…"]。
def launches
  path = File.join(@log, 'plain.argv')
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
@tmp = Dir.mktmpdir('gpv', '/tmp')
@socket = "gsdv-provider-switch-#{Process.pid}"
@pane = 'pv:0.0'
begin
  workspace = File.join(@tmp, 'ws')
  @log = File.join(@tmp, 'providers')
  store = File.join(@tmp, 'store', 'store.json')
  home = File.join(@tmp, 'home')
  bin = File.join(@tmp, 'bin')
  FileUtils.mkdir_p([workspace, @log, File.dirname(store), home, bin], mode: 0o700)
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  # 旧会话：frank 上建的 Codex thread，rollout 在 ~/.codex/sessions 的日期目录里。
  old = '01a25fb5-3c1d-7e2a-9b41-5d6e7f809a1b'
  rollout = File.join(home, '.codex', 'sessions', '2026', '12', '10', "rollout-2026-12-10T19-27-10-#{old}.jsonl")
  FileUtils.mkdir_p(File.dirname(rollout))
  File.write(rollout, {type: 'session_meta', payload: {id: old, model_provider: 'frank'}}.to_json + "\n")
  # 用户自己的 developer_instructions：顶层一份，当前 profile（work）一份，后者生效。
  File.write(File.join(home, '.codex', 'config.toml'),
             "profile = \"work\"\ndeveloper_instructions = \"USER TOP RULES\"\n" \
             "[profiles.work]\ndeveloper_instructions = \"USER WORK RULES\"\n" \
             "[model_providers.frank]\nname = \"frank\"\n[model_providers.next]\nname = \"next\"\n")
  File.write(store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                     workspaces: [{path: workspace, agent_kind: 'codex', agent_model_provider: 'frank',
                                   session_id: old}]}.to_json)
  env = ['env', '-i', "HOME=#{home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{@tmp}",
         "GSDV_STORE_PATH=#{store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color']
  command = Shellwords.join([*env, binary, 'tui', '--fps', '30'])
  tmux('new-session', '-d', '-x', '200', '-y', '50', '-c', workspace, '-s', 'pv', "exec #{command}")
  # 启动时按旧会话 resume，provider 仍是 frank。
  first = until_true('the Agent did not start') { launches.first }
  fail("first launch did not resume the frank thread: #{first}") unless first.include?('resume') && first.include?(old) &&
                                                                        first.include?('model_provider="frank"')
  # 续接旧会话时 gsdv 没有要加的：不传 developer_instructions，用户的配置原样生效。
  fail("the resumed launch overrides developer_instructions: #{first}") if first.any? { |arg| arg.start_with?('developer_instructions=') }
  # 右键 Agent -> Set model provider 子菜单；返回子菜单画面。
  open_providers = lambda do
    frame = until_true('agent pane') { text = screen; text if text.include?('Workspace terminal') }
    row = frame.lines.index { |line| line.include?('Workspace terminal') }
    mouse(2, column(frame.lines[row], 'Workspace terminal') + 3, row + 1)
    menu = until_true('agent menu lacks Set model provider') { text = screen; text if text.include?('Set model provider') }
    row = menu.lines.index { |line| line.include?('Set model provider') }
    # The palette may drop a click that lands while it is still opening: click again until the submenu shows.
    opened = 5.times.lazy.filter_map do
      mouse(0, column(menu.lines[row], 'Set model provider') + 4, row + 1)
      Timeout.timeout(2) { loop { text = screen; break text if text.include?('Other...') && text.include?('openai'); sleep 0.1 } } rescue nil
    end.first
    opened || fail('provider submenu did not open')
  end
  # 点子菜单里的一项（文字中间）。示例：pick_item(frame, '● frank')。
  pick_item = lambda do |frame, item|
    row = frame.lines.index { |line| line.include?(item) } || fail("submenu lacks #{item}: #{frame}")
    mouse(0, column(frame.lines[row], item) + item.length / 2 + 1, row + 1)
  end
  submenu = open_providers.call
  %w[None openai next].each { |item| fail("submenu lacks #{item}: #{submenu}") unless submenu.include?(item) }
  fail("current provider not marked: #{submenu}") unless submenu.include?('● frank')
  # Other...：自由输入，表单里是当前的 frank；底部只提示 Enter / Esc。Esc 取消，不重启。
  pick_item.(submenu, 'Other...')
  # Wait for the form's hint row (either hint) before asserting which one it is.
  form = until_true('provider form') { text = screen; text if text.include?('Value') && text.include?('frank') && text.match?(/Enter: Submit|Tab: Next|↑↓: Choose/) }
  fail("free-text provider form hints ↑↓: #{form}") if form.include?('↑↓') || !form.include?('Enter: Submit  Esc: Cancel')
  tmux('send-keys', '-t', 'pv:0.0', 'Escape')
  until_true('provider form did not close') { !screen.include?('Enter: Submit  Esc: Cancel') }
  fail('cancelling the form restarted the Agent') if launches.size > 1
  # 从列表里选 next。
  pick_item.(open_providers.call, 'next')
  second = until_true('the Agent did not restart on the new provider') { launches[1] }
  fail("restart resumed the old thread: #{second}") if second.include?('resume')
  fail("restart lacks the new provider: #{second}") unless second.include?('model_provider="next"')
  given = second.find { |arg| arg.start_with?('developer_instructions=') } || fail("no developer_instructions: #{second}")
  note = instructions_of(second)
  fail("developer_instructions do not start with the work profile's value: #{note[0, 200]}") unless note.start_with?("USER WORK RULES\n\n[gsdv] 这是新会话")
  fail("developer_instructions lack the old thread and its rollout: #{note}") unless note.include?(old) && note.include?(rollout)
  fail("the top-level value was used despite the work profile: #{note[0, 200]}") if note.include?('USER TOP RULES')
  fail("the first prompt is not goon: #{second.last}") unless second.last == 'goon'
  fail("the note is visible outside developer_instructions: #{second}") if (second - [given]).any? { |arg| arg.include?(old) }
  saved = until_true('provider not saved') do
    workspace_row = JSON.parse(File.read(store)).fetch('workspaces').first
    workspace_row if workspace_row['agent_model_provider'] == 'next'
  end
  fail("the old session id is still stored: #{saved['session_id']}") if saved['session_id'] == old
  puts "PASS O-50: the Codex provider submenu lists None, openai and the config.toml providers (● frank); Other... is a free-text form whose footer says Enter: Submit  Esc: Cancel (no ↑↓)"
  puts "PASS O-38: the plain Codex Agent's provider changed from its menu (frank -> next) starts a new session told in developer_instructions (after the user's work-profile value) about the old thread #{old[0, 8]}… and its rollout; its first prompt is goon"
ensure
  unless @keep
    system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL)
    FileUtils.rm_rf(@tmp)
  end
end
RUBY
