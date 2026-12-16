#!/bin/sh
# The pending (draft) panel above an N's terminal in the TUI, in Chinese, like a real run: six Ns
# await the user (five step Ns with an M question each, and the workspace N with a long request
# from step 「移植种子、磁力链接与 NAS 分享下载」). The workspace N, prepared by gsdv while the user
# was away, answers that request in an unattended turn, so its answer is a draft for `done`.
# Private tmux server, stub providers (nmk_provider.rb), isolated HOME / GSDV_STORE_PATH.
#
# For each terminal size (139x69, the user's; 100x30, a small one) and each way in (clicking the
# N's row in the 「待确认」 list, clicking `>_` after it in the tree), proves (each prints PASS):
# title   The N pane's title row says 「待发出 1 项 · 输入 done」 next to the N's name.
# panel   The panel heading 「待发出 · 输入 done 执行 1 项」 and the draft's first line, which
#         leads with the action and the answer (「1. 回答 dN：<answer…>」), not the question.
# origin  When there is room, the dim second line names the request: 「↳ 移植… 请求：<question…>」.
# frame   The panel has its own background and a rule row closes it: the N's terminal starts
#         below the rule and still gets rows (its first stub line is on screen).
# Every screen is printed (OBSERVED) before it is checked.
# Example: sh tests/e2e/third_party/tui_nmk_drafts_panel.sh [gsdv binary]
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
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')

# Print the screen and stop. Example: fail('x').
def fail(message)
  abort "FAIL: #{message}\nscreen:\n#{(screen rescue '')}"
end

# Poll until the block returns a value. Example: until_true('x') { File.exist?(path) }.
def until_true(label, seconds = 60)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  fail("timed out: #{label}")
end

# Run against the private tmux server only. Example: tmux('send-keys', '-t', 'dp:0.0', 'F7').
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# One SGR left press and release at 1-based cell (x, y). Example: click(3, 30).
def click(x, y)
  tmux('send-keys', '-l', '-t', @pane, "\e[<0;#{x};#{y}M\e[<0;#{x};#{y}m")
end

# Terminal columns before `text` in `line` (wide characters take two). Example: column('中a', 'a') -> 2.
def column(line, text)
  line[0, line.index(text)].each_char.sum do |char|
    code = char.ord
    code.between?(0x1100, 0x115F) || code.between?(0x2E80, 0xA4CF) || code.between?(0xAC00, 0xD7A3) ||
      code.between?(0xF900, 0xFAFF) || code.between?(0xFE30, 0xFE4F) || code.between?(0xFF00, 0xFF60) ? 2 : 1
  end
end

# Commit a directory with the test HOME's identity. Example: git(dir, 'add', '-A').
def git(dir, *args)
  _, err, status = Open3.capture3({'HOME' => @home, 'GIT_CONFIG_NOSYSTEM' => '1'}, 'git', '-C', dir, *args)
  fail("git #{args.join(' ')} in #{dir}: #{err}") unless status.success?
end

# The private ledger. Example: ledger['drafts'].
def ledger
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# Fixture file prefix of an agent. Example: prefix('n-ws') + '.run'.
def prefix(id)
  File.join(@log, Digest::SHA256.hexdigest(id))
end

# Digests an agent received, one per provider handoff. Example: digests('n-ws').last.
def digests(id)
  path = prefix(id) + '.messages'
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Make an agent run `gsdv nmk ARGV` inside one turn of its own and return what it printed.
# Example: in_turn('n-ws', ['answer', 'd6', 'x']) -> {"status"=>0, "out"=>"…"}.
def in_turn(id, args)
  ran = prefix(id) + '.ran'
  File.delete(ran) if File.exist?(ran)
  File.write(prefix(id) + '.run', args.to_json)
  until_true("#{id} did not run #{args.first}") { JSON.parse(File.read(ran)) if File.exist?(ran) }
end

# Rows of the 「待确认」 list: [row index, line] of each line below its heading that holds `text`.
# Example: awaiting_row(frame, 'seedhub') -> [40, "工作区 seedhub      1│…"].
def awaiting_row(frame, text)
  lines = frame.lines
  head = lines.index { |line| line.include?('待确认') } or return nil
  row = (head + 1...lines.size).find { |i| lines[i].split('│').any? { |cell| cell.include?(text) } }
  row && [row, lines[row]]
end

# Open the workspace N from the 「待确认」 list (wheel the list down until its row shows).
# Example: open_from_list -> the N pane is open.
def open_from_list
  frame = until_true('the workspace N row in 待确认') do
    now = screen
    found = awaiting_row(now, 'seedhub')
    next [now, found] if found
    head = now.lines.index { |line| line.include?('待确认') }
    tmux('send-keys', '-l', '-t', @pane, "\e[<65;3;#{head + 3}M") if head
    sleep 0.2
    nil
  end
  _, (row, line) = frame
  click(column(line, 'seedhub') + 2, row + 1)
end

# Open the workspace N by clicking the `>_` after its name in the tree. Example: open_from_tree.
def open_from_tree
  pattern = /seedhub[^│]*>_/
  frame = until_true('no >_ after the workspace N in the tree') { text = screen; text if text.match?(pattern) }
  row = frame.lines.index { |line| line.match?(pattern) }
  line = frame.lines[row]
  click(column(line, line[line.index('>_', line.index('seedhub'))..]) + 1, row + 1)
end

# Close the open N pane (F7) and wait until it is gone. Example: close_pane.
def close_pane
  tmux('send-keys', '-t', @pane, 'F7')
  until_true('the N pane did not close') { !screen.include?('[F7 Back]') }
end

# Check one open N pane: print it, then the title hint, the panel and its frame.
# Example: check('139x69 list', 'd6', answer, question).
def check(label, decision, answer, question)
  frame = until_true("#{label}: the panel heading") { text = screen; text if text.include?('[F7 Back]') && text.include?('待发出 · 输入 done 执行 1 项') }
  # Let the terminal's first frame land below the panel.
  frame = until_true("#{label}: the N terminal") { text = screen; text if text.include?(@stub_line) } rescue frame
  puts "OBSERVED #{label}:\n#{frame.lines.map(&:rstrip).join("\n")}"
  lines = frame.lines
  title = lines.index { |line| line.include?('[F7 Back]') }
  fail("#{label}: the title row lacks the pending hint: #{lines[title]}") unless lines[title].include?('待发出 1 项 · 输入 done')
  puts "PASS #{label} title: #{lines[title].strip}"
  heading = lines.index { |line| line.include?('待发出 · 输入 done 执行 1 项') }
  fail("#{label}: the heading is not under the title row") unless heading > title
  first = lines[heading + 1].to_s
  lead = "1. 回答 #{decision}：#{answer[0, 6]}"
  fail("#{label}: the draft line does not lead with the answer #{lead.inspect}: #{first}") unless first.include?(lead)
  puts "PASS #{label} panel: #{lines[heading].strip} / #{first.strip}"
  origin = lines[heading + 2].to_s
  if origin.include?('↳')
    fail("#{label}: the origin line is not the request: #{origin}") unless origin.include?("请求：#{question[0, 6]}")
    puts "PASS #{label} origin: #{origin.strip}"
  end
  # The rule closing the panel, then the terminal below it.
  rule = (heading + 1...lines.size).find { |i| lines[i].include?('────────') && i > heading }
  fail("#{label}: no rule closes the panel") unless rule
  stub = lines.index { |line| line.include?(@stub_line) }
  fail("#{label}: the N terminal has no rows under the panel (stub line at #{stub.inspect}, rule #{rule})") unless stub && stub > rule
  colored = screen(@pane, '-e').lines[heading + 1].to_s
  fail("#{label}: the panel has no background of its own") unless colored.include?('48;2;24;31;42')
  puts "PASS #{label} frame: rule at row #{rule}, terminal from row #{stub}"
end

binary = File.expand_path(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
@tmp = Dir.mktmpdir('gdp', '/tmp')
@socket = "gsdv-drafts-panel-#{Process.pid}"
@pane = 'dp:0.0'
begin
  root = File.realpath(@tmp)
  workspace = File.join(root, 'seedhub')
  @log = File.join(root, 'providers')
  @store = File.join(root, 'store', 'store.json')
  @home = File.join(root, 'home')
  bin = File.join(root, 'bin')
  project = File.join(workspace, 'gsdv-spec', 'ps', 'p001.desktop')
  FileUtils.mkdir_p([project, @log, File.dirname(@store), @home, bin], mode: 0o700)
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = DP Fixture\n\temail = dp@example.test\n")
  File.write(File.join(workspace, 'gsdv-spec', 'r001.root.md'), "# Requirements\n\n目标分支：main\n")
  File.write(File.join(project, 'root.md'), "# Desktop\n")
  seed = '移植种子、磁力链接与 NAS 分享下载'
  steps = { 'aaaaaa' => seed, 'bbbbbb' => 'Bravo', 'cccccc' => 'Charlie', 'dddddd' => 'Delta', 'eeeeee' => 'Echo', 'ffffff' => 'Foxtrot' }
  section = ->(id, name) { "## [ ]#{id} #{name}\n\n#{name} 的行为。\n\n### 需要验证如下\n#### #{name} case {#c#{id[0]}01}\n" }
  File.write(File.join(project, 't001.task-flow.md'), "# Flow\n\n流程任务。\n\n#{steps.map { |id, name| section.(id, name) }.join("\n")}")
  git(workspace, 'init', '-q', '-b', 'main')
  git(workspace, 'add', '-A')
  git(workspace, 'commit', '-q', '-m', 'base')
  n = steps.keys.to_h { |id| [id, "n-root-r001-p001-t001-#{id}"] }
  # Five step Ns each hold an M question on their own change; the seed step asks the workspace N.
  owners = %w[bbbbbb cccccc dddddd eeeeee ffffff].each_with_index.to_h { |id, i| ["c#{i + 1}", n[id]] }
  changes = owners.to_h { |id, source| [id, {source_n: source, manager: 'm1', kind: 'development', text: "#{id} work", workers: [], results: {}, reviews: []}] }
  decisions = owners.each_with_index.to_h do |(change, source), i|
    ["d#{i + 1}", {source_n: source, manager: 'm1', change_id: change, question: "#{change} 的超时取多少？", answer: nil}]
  end
  question = "用户已同意转请工作区协调：移植种子、磁力链接与 NAS 分享下载需要一台能长时间运行下载的测试机，" \
             "并需要确认 NAS 分享目录的归属与账号。\n\n请工作区 N 明确：① 哪台测试机用于下载；② NAS 分享账号归谁；③ 失败时如何回报。"
  decisions['d6'] = {source_n: 'n-ws', manager: n['aaaaaa'], change_id: '', question: question, answer: nil, kind: 'request'}
  nmk = {enabled: true, managers: {m1: 'M1'}, changes: changes, decisions: decisions}
  File.write(@store, {active: 0, language: 'chinese', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'}, workspaces: [{path: workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600']
  command = Shellwords.join([*env, binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '139', '-y', '69', '-c', workspace, '-s', 'dp', "exec #{command}")
  until_true('NMK view did not open') do
    text = screen
    tmux('send-keys', '-t', @pane, 'F8') if text.include?('[Ctrl+Q]') && !text.include?('待确认')
    sleep 0.5 unless text.include?('待确认')
    text.include?('待确认')
  end
  # Expand the tree so `>_` after the workspace N shows.
  tmux('send-keys', '-t', @pane, 'Home')

  # The workspace N, prepared while the user is away, answers the request: a draft.
  until_true('the workspace N was not prepared', 90) { digests('n-ws').any? { |digest| digest.include?('d6') } }
  answer = "测试机 nas-lab-02 专用于下载，可按测试需要自主操作；NAS 分享账号归 seedhub 测试组，" \
           "失败时不得处理该名称或其他账号。\n\n回报方式：\n- 下载失败：在本 step 的回复里贴日志\n- 归属不清：先停下问用户"
  ran = in_turn('n-ws', ['answer', 'd6', answer])
  reply = (JSON.parse(ran['out']) rescue {})
  fail("the unattended answer did not become a draft: #{ran}") unless ran['status'].zero? && reply['pending'] == true
  until_true("the draft is not in the ledger: #{ledger['drafts']}") { ledger.dig('drafts', 'n-ws').to_a.size == 1 }
  puts "PASS draft: the unattended workspace N's answer to d6 is a draft (#{reply['draft']})"
  # The first line the stub prints in an opened N's terminal.
  @stub_line = 'native session'

  [[139, 69], [100, 30]].each do |width, height|
    tmux('resize-window', '-t', 'dp', '-x', width.to_s, '-y', height.to_s)
    until_true("resize to #{width}x#{height}") { screen.lines.size == height }
    sleep 0.5
    open_from_list
    check("#{width}x#{height} list", 'd6', answer, question)
    close_pane
    open_from_tree
    check("#{width}x#{height} tree", 'd6', answer, question)
    close_pane
  end
ensure
  system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL)
  FileUtils.rm_rf(@tmp)
end
RUBY
