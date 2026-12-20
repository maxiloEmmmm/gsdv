#!/bin/sh
# NMK's reply area in the TUI after the autonomy redesign, in Chinese, like a real run. The task
# carries `意图：export`, so its one N is n-i-export. The ledger, written by an older gsdv with one
# N per step, holds one question an N asks the user (`ask-user`) and everything that is the N's
# inbox and never the user's: an M question, a report, a request (withdrawn on load), a pending
# smoke delivery and a handoff; four rows of the document change feed (one read, three unread,
# pointing at a real spec commit of the fixture repository; two committed by the workspace N);
# eight changes of the intent line "export". A second workspace in the store makes the rail
# visible. Private tmux server, stub providers (nmk_provider.rb), isolated HOME / GSDV_STORE_PATH.
#
# Rows (each prints PASS), each at 139x69 and 100x30:
# only-questions  None of the N's inbox items is on the user's screen.
# feed            With the N open (the question clicked), clicking a 文档变更 row opens its change
#                 in the right panel and the saved ledger row reads `read: true`.
# center          That click also brought the row's committer (the workspace N) to the center in
#                 place of N · export.
# switch          With the panel open, another feed row replaces its content and is read;
#                 clicking it again changes nothing.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; each runs at both sizes):
# questions-only (only-questions), doc-feed (feed, center, switch: one sequence on the panel).
# Example: sh tests/e2e/third_party/tui_nmk_feed.sh [gsdv binary]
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
  'questions-only' => "待确认: the N's inbox items (M question, report, request, delivery, handoff) never reach the user's screen",
  'doc-feed' => '文档变更: a row opens its change in the right panel, ledger read; committer to the center; another row switches the panel',
})

# The terminal header of the intent's N and of the workspace N in the center (a narrow center
# cuts the name).
INTENT_CENTER = /[○◒◐◓◑●·] N · exp/
WS_CENTER = /[○◒◐◓◑●·] (?:工作区 )?seed/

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

# Run against the private tmux server only. Example: tmux('send-keys', '-t', 'fd:0.0', 'F8').
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# One SGR left press and release at 1-based cell (x, y). Example: click(3, 30).
def click(x, y)
  tmux('send-keys', '-l', '-t', @pane, "\e[<0;#{x};#{y}M\e[<0;#{x};#{y}m")
end

# Wheel down (times > 0) or up at 1-based cell (x, y). Example: wheel(3, 30, 2).
def wheel(x, y, times)
  code = times.positive? ? 65 : 64
  times.abs.times { tmux('send-keys', '-l', '-t', @pane, "\e[<#{code};#{x};#{y}M") }
end

# Terminal columns before `text` in `line` (wide characters take two). Example: column('中a', 'a') -> 2.
def column(line, text, from = 0)
  line[0, line.index(text, from)].each_char.sum do |char|
    code = char.ord
    code.between?(0x1100, 0x115F) || code.between?(0x2E80, 0xA4CF) || code.between?(0xAC00, 0xD7A3) ||
      code.between?(0xF900, 0xFAFF) || code.between?(0xFE30, 0xFE4F) || code.between?(0xFF00, 0xFF60) ? 2 : 1
  end
end

# Commit a directory with the test HOME's identity; returns stdout. Example: git(dir, 'add', '-A').
def git(dir, *args)
  out, err, status = Open3.capture3({'HOME' => @home, 'GIT_CONFIG_NOSYSTEM' => '1'}, 'git', '-C', dir, *args)
  fail("git #{args.join(' ')} in #{dir}: #{err}") unless status.success?
  out
end

# The private ledger of the NMK workspace. Example: ledger['doc_changes'].
def ledger
  JSON.parse(File.read(@store)).fetch('workspaces').find { |ws| ws['path'] == @workspace }.fetch('nmk')
end

# The NMK left column of a screen row (the tree and the reply area), right of the rail (the
# store has two workspaces, so the rail shows). Example: left("rail│ab │x") -> "ab ".
def left(line)
  line.to_s.chomp.split('│')[1].to_s
end

# 1-based column inside the reply area, for the wheel: just right of the rail.
AREA_X = 31

# Rows of the reply area: [index, left text] from its header (「待确认 … 文档变更」) to the next rule.
# Example: area_rows(frame) -> [[40, "待确认 1 │ 文档变更"], [41, "Import …"], …].
def area_rows(frame)
  lines = frame.lines
  head = lines.index { |line| line.include?('待确认') && line.include?('文档') } or return []
  rows = [[head, lines[head].chomp.split('│', 2).last]]
  (head + 1...lines.size).each do |i|
    break if left(lines[i]).match?(/\A─{10,}/)
    rows << [i, left(lines[i])]
  end
  rows
end

# The reply area's row holding `needle` (a whole row when `exact`), wheeling the area down from
# its top until it shows; nil once the bottom is reached without it.
# Example: seek_row('Export · 已合入') -> [index, raw row with SGR].
def seek_row(needle, exact: false)
  head = area_rows(screen).first&.first or fail('no reply area')
  wheel(AREA_X, head + 3, -20)
  sleep 0.3
  last = nil
  40.times do
    frame = screen
    found = area_rows(frame).find { |_, text| exact ? text.strip == needle : text.include?(needle) }
    return [found[0], screen(@pane, '-e').lines[found[0]]] if found
    return nil if frame == last
    last = frame
    wheel(AREA_X, head + 3, 1)
    sleep 0.3
  end
  nil
end

# seek_row, failing when the row never shows. Example: find_row('Golf · 验收中').
def find_row(needle, exact: false)
  until_true("no 「#{needle}」 in the reply area") { seek_row(needle, exact: exact) }
end

# Character column of the divider right of the tree, on the workspace row (「◆ 工作区」), nil
# while that row is not drawn. Example: tree_divider(frame) -> 68.
def tree_divider(frame)
  line = frame.lines.find { |l| l.include?('◆ 工作区') } or return nil
  line.index('│', line.index('◆ 工作区'))
end

# Resize the window and wait until gsdv drew the new size: tmux crops the old frame at once, so
# when the width changes wait for the tree divider to leave its old column. Returns that frame.
# Example: resize('fd', 100, 30) -> the frame gsdv drew at 100x30.
def resize(session, width, height)
  old_width = tmux('display-message', '-p', '-t', session, '#{window_width}').to_i
  before = tree_divider(screen)
  tmux('resize-window', '-t', session, '-x', width.to_s, '-y', height.to_s)
  until_true("resize to #{width}x#{height}") do
    frame = screen
    moved = width == old_width || ((now = tree_divider(frame)) && now != before)
    frame if frame.lines.size == height && moved
  end
end

# Click the header tab `name` (「待确认」 or 「文档变更」). Example: tab('文档变更').
def tab(name)
  frame = until_true("no #{name} tab") { text = screen; text unless area_rows(text).empty? }
  row = area_rows(frame).first[0]
  line = frame.lines[row]
  click(column(line, name, line.index('待确认')) + 2, row + 1)
end

# Export's long sentence before the edit; the edit turns 创建 into 修改 in its middle.
EXPORT_SENTENCE = '导出时把每一条记录按照创建时间从早到晚排好顺序后写入同一个逗号分隔文件并在第一行写上列名。'
# The paragraph the edit adds after it.
EXPORT_ADDED = '导出完成后在状态栏提示文件路径。'

binary = File.expand_path(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
@tmp = Dir.mktmpdir('gfd', '/tmp')
@socket = "gsdv-feed-#{Process.pid}"
@pane = 'fd:0.0'
@failed = []
begin
  root = File.realpath(@tmp)
  # Short parents: the rail names a workspace by its last two path segments, e.g. "w/seedhub".
  @workspace = File.join(root, 'w', 'seedhub')
  notes = File.join(root, 'n', 'notes')
  @log = File.join(root, 'providers')
  @store = File.join(root, 'store', 'store.json')
  @home = File.join(root, 'home')
  bin = File.join(root, 'bin')
  project = File.join(@workspace, 'gsdv-spec', 'ps', 'p001.desktop')
  FileUtils.mkdir_p([project, notes, @log, File.dirname(@store), @home, bin], mode: 0o700)
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = FD Fixture\n\temail = fd@example.test\n")
  File.write(File.join(@workspace, 'gsdv-spec', 'r001.root.md'), "# Requirements\n")
  File.write(File.join(project, 'root.md'), "# Desktop\n")
  steps = {'aaaaaa' => 'Import', 'bbbbbb' => 'Export', 'cccccc' => 'Charlie', 'dddddd' => 'Delta',
           'eeeeee' => 'Echo', 'ffffff' => 'Golf', 'gggggg' => 'India'}
  body = ->(name) do
    case name
    when 'Export' then "#{EXPORT_SENTENCE}\n\n- 保留原始编码\n- 跳过已删除的记录\n"
    when 'Golf' then (1..90).map { |i| "第#{i}条：冒烟检查覆盖的页面之一。" }.join("\n\n") + "\n\n末尾说明。\n"
    else "#{name} 的行为。\n"
    end
  end
  section = ->(id, name) { "## [ ]#{id} #{name}\n\n#{body.(name)}\n### 需要验证如下\n#### #{name} case {#c#{id[0]}01}\n" }
  task = File.join(project, 't001.task-flow.md')
  File.write(task, "# Flow\n\n意图：export\n\n流程任务。\n\n#{steps.map { |id, name| section.(id, name) }.join("\n")}")
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  # The N's spec commits the feed rows point at. Export: one word in the middle of the long
  # sentence changes, a paragraph is added, a bullet is deleted. Golf: its last line changes.
  edited = File.read(task).sub(EXPORT_SENTENCE, "#{EXPORT_SENTENCE.sub('创建', '修改')}\n\n#{EXPORT_ADDED}")
                          .sub("- 跳过已删除的记录\n", '')
  File.write(task, edited)
  git(@workspace, 'commit', '-q', '-am', 'spec: Export')
  commit = git(@workspace, 'rev-parse', 'HEAD').strip
  File.write(task, File.read(task).sub('末尾说明。', '末尾说明，已更新。'))
  git(@workspace, 'commit', '-q', '-am', 'spec: Golf')
  golf_commit = git(@workspace, 'rev-parse', 'HEAD').strip
  n = steps.keys.to_h { |id| [steps[id], "n-root-r001-p001-t001-#{id}"] }
  now = (Time.now.to_f * 1000).to_i
  dev = ->(source, text, extra = {}) { {source_n: source, manager: 'm1', intent: 'export', kind: 'development', text: text, workers: [], results: {}, reviews: []}.merge(extra) }
  # The board: k2 idles on Import c2, which Delta c4 (k3 held on it) and India c7 (held on c4,
  # two hops) wait on; k1 is in a turn on Charlie c3, which Echo c6 waits on; Golf c5 waits for
  # its N's verdict and Export c9 for a K. k1 and k2 are resumed at start (open, unheld work).
  wait = ->(id, agent, on) { [{id: id, action: {work: {agent: agent}}, reason: '', since: now, waits_for: [{change: on}]}] }
  changes = {
    c1: dev.(n['Export'], '导出 CSV', landed_at: now),
    c2: dev.(n['Import'], '导入 CSV', workers: ['k2']),
    c3: dev.(n['Charlie'], '超时设置', workers: ['k1']),
    c4: dev.(n['Delta'], '空文件导入', workers: ['k3'], blocks: wait.(9, 'k3', 'c2')),
    c5: dev.(n['Golf'], '冒烟检查', kind: 'smoke', reviews: [{round: 1, summary: '冒烟交付已完成', results: {}, status: 'pending', at: now}]),
    c6: dev.(n['Echo'], '回显', blocks: wait.(11, 'm1', 'c3')),
    c7: dev.(n['India'], '发布说明', blocks: wait.(13, 'm1', 'c4')),
    c9: dev.(n['Export'], '导出 Excel')
  }
  workers = {k1: {manager: 'm1', label: 'Busy'}, k2: {manager: 'm1', label: 'Idle'}, k3: {manager: 'm1', label: 'Held'}}
  decisions = {
    d1: {source_n: n['Import'], manager: '', change_id: '', kind: 'user', question: '导入要跳过表头吗？',
         options: %w[跳过 保留], recommend: '跳过', answer: nil, at: now},
    d2: {source_n: n['Charlie'], manager: 'm1', change_id: 'c3', question: 'Charlie 的超时取多少？', answer: nil, at: now},
    d3: {source_n: n['Delta'], manager: 'm1', change_id: 'c4', kind: 'report', question: '导入在空文件上崩溃', answer: nil, at: now},
    d4: {source_n: n['Echo'], manager: n['Import'], change_id: '', kind: 'request', question: '契约加一行 DELETE', answer: nil, at: now}
  }
  handoff = {id: 4242, from: 'n-ws', text: '背景：India 负责发布', at: now, created: false}
  # Rows 2 and 3 were committed by the workspace N, the others by the intent's N: a row opens the
  # N that committed it.
  task_n = 'n-ws'
  row = lambda do |id, why, minutes, read, node = 'Export', at = commit, by = 'n-i-export'|
    {id: id, at: now - minutes * 60_000, n: by, label: node, repo: '', commit: at,
     paths: ['gsdv-spec/ps/p001.desktop/t001.task-flow.md'], why: why, read: read}
  end
  feed = [row.(1, '旧说明', 30, true), row.(2, '导出加表头', 10, false, 'Export', commit, task_n),
          row.(3, '中文表头', 5, false, 'Export', commit, task_n),
          row.(4, '末行更新', 60, false, 'Golf', golf_commit)]
  nmk = {enabled: true, managers: {m1: 'export'}, intents: {export: 'm1'}, branches: {repos: {'' => 'main'}}, changes: changes, decisions: decisions, workers: workers,
         handoffs: {n['India'] => [handoff]}, doc_changes: feed}
  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'chinese', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: nmk}, {path: notes, agent_kind: 'codex'}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600']
  command = Shellwords.join([*env, binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '139', '-y', '69', '-c', @workspace, '-s', 'fd', "exec #{command}")
  until_true('NMK view did not open') do
    text = screen
    tmux('send-keys', '-t', @pane, 'F8') if text.include?('[Ctrl+Q]') && !text.include?('待确认')
    sleep 0.5 unless text.include?('待确认')
    text.include?('待确认')
  end
  tmux('send-keys', '-t', @pane, 'Home')

  absent = ['Charlie 的超时取多少', '导入在空文件上崩溃', '契约加一行', '冒烟交付已完成', '背景：India', '待发出', '待验收', '交接', '输入 done']
  clicks = {139 => 3, 100 => 2}
  [[139, 69], [100, 30]].each do |width, height|
    size = "#{width}x#{height}"
    resize('fd', width, height)
    tab('待确认')
    question = '问题 导入要跳过表头吗？'
    frame = until_true("#{size}: the question row") { text = screen; text if area_rows(text).any? { |_, t| t.include?(question) } }
    puts "OBSERVED #{size} 待确认:\n#{frame.lines.map(&:rstrip).join("\n")}"

    if E2eCases.run?('questions-only')
      # only-questions: the N's inbox (M question, report, request, delivery, handoff) never
      # reaches the user's screen.
      shown = absent.select { |text| frame.include?(text) }
      fail("#{size}: inbox items reached the user's screen: #{shown}") unless shown.empty?
      puts "PASS #{size} only-questions: none of #{absent.size} inbox texts on screen"
    end

    if E2eCases.run?('doc-feed')
      # The user is talking to the intent's N: the question row brings it to the center.
      question_row, = find_row('问题 导入要跳过表头吗')
      click(column(screen.lines[question_row], '问题') + 2, question_row + 1)
      until_true("#{size}: the question did not open N · export") { screen.match?(INTENT_CENTER) }
      # Its question panel opened too; close it so the list has room.
      frame = screen
      if (bar_row = frame.lines.index { |l| l.include?('● 问题 · ') }) && frame.lines[bar_row].include?('[×]')
        click(column(frame.lines[bar_row], '[×]') + 2, bar_row + 1)
        until_true("#{size}: the question panel did not close") { !screen.include?('● 问题 · ') }
      end

      # feed: a row of the 文档变更 tab opens its change in the right panel and is read.
      head = area_rows(screen).first.to_a[1].to_s
      # A narrow column names the tab 「文档」.
      tab(head.include?('文档变更') ? '文档变更' : '文档')
      target = clicks[width]
      why = target == 3 ? '中文表头' : '导出加表头'
      target_row, = find_row("Export：#{why}")
      click(column(screen.lines[target_row], 'Export：') + 2, target_row + 1)
      until_true("#{size}: the change panel did not open") do
        text = screen
        text.include?('● 文档变更 · ') && text.include?('状态栏提示')
      end
      until_true("#{size}: the saved row is not read") { ledger['doc_changes'].find { |c| c['id'] == target }&.fetch('read', false) }
      puts "PASS #{size} feed: clicking 「#{why}」 opened its change; ledger row #{target} read"

      # center: the feed row brought the N that committed it (the workspace N, not Export's intent
      # N) to the center, in place of N · export.
      centered = begin
        Timeout.timeout(10) { loop { break true if screen.match?(WS_CENTER); sleep 0.1 } }
      rescue Timeout::Error
        false
      end
      if centered && !screen.match?(INTENT_CENTER)
        puts "PASS #{size} center: clicking 「#{why}」 while N · export was open brought its committer (the workspace N) to the center"
      else
        @failed << "#{size} center"
        puts "FAIL #{size} center: after clicking 「#{why}」 the center still shows: #{screen.lines.grep(/[○◒◐◓◑●·] \S+/).map(&:strip).inspect}"
      end

      # switch: with the panel open, another feed row replaces its content and is read; the same
      # row again changes nothing.
      other_id, other, other_node = width == 139 ? [4, '末行更新', 'Golf'] : [1, '旧说明', 'Export']
      panel_text = -> { screen.lines.map { |l| l.split('│', -1).last.to_s.rstrip } }
      other_row, = find_row("#{other_node}：#{other}")
      click(column(screen.lines[other_row], "#{other_node}：") + 2, other_row + 1)
      landed = other_node == 'Golf' ? '已更新' : other
      until_true("#{size}: clicking 「#{other}」 with the panel open did not show it") do
        text = panel_text.()
        screen.include?("● 文档变更 · #{other_node[0]}") && text.any? { |l| l.include?(landed) } && text.none? { |l| l.include?(why) }
      end
      until_true("#{size}: the center did not show the intent's N") { screen.match?(INTENT_CENTER) }
      until_true("#{size}: row #{other_id} is not read") { ledger['doc_changes'].find { |c| c['id'] == other_id }&.fetch('read', false) }
      other_row, = find_row("#{other_node}：#{other}")
      click(column(screen.lines[other_row], "#{other_node}：") + 2, other_row + 1)
      sleep 1
      after = screen
      same = panel_text.().any? { |l| l.include?(landed) } && after.match?(INTENT_CENTER)
      fail("#{size}: clicking 「#{other}」 again changed the panel or the center") unless same
      puts "PASS #{size} switch: 「#{why}」 -> 「#{other}」 (row #{other_id} read); the same row again kept it"
      # Two conversations may be open (the intent's N with its question in the reply pane, the
      # workspace N in the main one): F7 closes one at a time.
      until_true("#{size}: F7 did not close the N's conversations") do
        next true unless screen.include?('[F7 关闭]')
        tmux('send-keys', '-t', @pane, 'F7')
        sleep 0.5
        false
      end
      # Close the panel ([×] on its bar) for the next size.
      frame = screen
      bar_row = frame.lines.index { |l| l.include?('● 问题 · ') || l.include?('● 文档变更 · ') }
      if bar_row && frame.lines[bar_row].include?('[×]')
        click(column(frame.lines[bar_row], '[×]') + 2, bar_row + 1)
        until_true("#{size}: the panel did not close") { !screen.include?('● 文档变更 · ') && !screen.include?('● 问题 · ') }
      end
    end
    tab('待确认')
  end
  abort "FAIL rows: #{@failed.join(', ')}" unless @failed.empty?
ensure
  E2eCleanup.stop_tmux(@socket)
  E2eCleanup.remove_dir(@tmp)
end
RUBY
