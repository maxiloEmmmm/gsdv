#!/bin/sh
# What the user sees of NMK in the TUI after the autonomy redesign, in Chinese, like a real run:
# the reply area under the tree has three tabs, 「待确认 N │ 进度 │ 文档变更 M」. The task carries
# `意图：export`, so its one N is n-i-export (「N · export」). The ledger, written by an older gsdv
# with one N per step, holds one question an N asks the user (`ask-user`, with options and a pick)
# and everything that is the N's inbox and never the user's: an M question, a report, a request
# (withdrawn on load), a pending smoke delivery and a handoff; four rows of the document change
# feed (one read, three unread, pointing at a real spec commit of the fixture repository; two
# committed by the workspace N); eight changes of the intent line "export", three of them with
# a K (k1, k2 resumed at start; k3 held). A second workspace in the store makes the rail visible.
# Private tmux server, stub providers (nmk_provider.rb), isolated HOME / GSDV_STORE_PATH.
#
# Rows (each prints PASS with what it saw; every screen is printed as OBSERVED before it is
# checked), each at 139x69 (the user's) and 100x30 (a small one):
# only-questions  The 「待确认」 tab lists only Import's question: its N's title row 「N · export」, then
#                 「问题 导入要跳过表头吗？（推荐：跳过）」 with 问题 in blue and the rest muted
#                 (`capture-pane -e`); the M question, the report, the request, the delivery
#                 and the handoff are nowhere on screen; the rail shows 「问题 1」 after
#                 the workspace name.
# not-in-replies  待确认 lists no document change (they never need the user's action).
# feed            With the N open (the question clicked), the 「文档变更 M」 tab (M = unread)
#                 lists the feed newest first, 「Export：<why>」 with its age 「N 分钟前」, unread
#                 rows bold, read ones not; clicking an unread row opens the Live Panel docked
#                 right with the commit's diff (its `+` line), the tab's count drops by one and
#                 the saved ledger row reads `read: true`.
# center          That click also brought the row's committer (the workspace N) to the center in
#                 place of N · export.
# switch          With the panel open and scrolled, another feed row replaces its content in place
#                 from the top and is read; clicking it again changes nothing; docked throughout.
# progress        With k1 in a long turn (`.busy`), 「进度」 shows the board in this order (read
#                 by wheeling the list): 「卡住」, 「Import c2 · k2 闲着 · 挡住 2 个」, 「└ Delta c4 ·
#                 k3 等它」, 「  └ India c7 …」 (two hops), 「Charlie c3 · k1 正在做 · 挡住 1 个」,
#                 「└ Echo c6 …」, 「没人管」, 「Golf c5 · 验收中 …」, 「Export c9 · 没人在做（等派工）」,
#                 「等你」 and Import's question; 「挡住 N」 is checked at 139 columns only.
# On a build without the 文档变更 tab the feed rows are read from 待确认; not-in-replies and
# center then FAIL (printed, the run goes on) and the script exits non-zero.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; each runs at both sizes):
# questions-only (only-questions + tip + not-in-replies), doc-feed (opening the question, then
# feed, track, center, switch: one sequence on the panel), progress-rows (progress).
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
require 'digest'
require File.expand_path('tests/e2e/fixtures/lease_gate.rb')
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'questions-only' => "待确认 lists only the user's question (「N · export」, 问题 in blue, rest muted), hover names the choices and pick, no inbox items, rail 问题 1, no document changes",
  'doc-feed' => '文档变更 tab: newest first, unread bold; a row opens the Live Panel diff (track changes: struck red / green), count drops, ledger read; committer to the center; another row switches in place, docked',
  'progress-rows' => '进度 tab: the board — 卡住 forest (idle root blocking a two-hop chain, busy root), 没人管, 等你 with the question',
})
require File.expand_path('tests/e2e/fixtures/sgr_cells.rb')
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')

# The terminal header of the intent's N and of the workspace N in the center (a narrow center
# cuts the name).
INTENT_CENTER = /[○◒◐◓◑●·] N · exp/
WS_CENTER = /[○◒◐◓◑●·] (?:工作区 )?seed/
# Ink of the question word (the dark palette's primary) and of the rest of its row.
BLUE = [96, 165, 250].freeze
MUTED = [151, 166, 184].freeze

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

# The rail cell of a screen row. Example: rail("› w/seedhub 问题 1 │…") -> "› w/seedhub 问题 1 ".
def rail(line)
  line.to_s.chomp.split('│', 2).first.to_s
end

# 1-based column inside the reply area, for the wheel: just right of the rail.
AREA_X = 31

# Rows of the reply area: [index, left text] from its header (「待确认 … 进度」) to the next rule.
# Example: area_rows(frame) -> [[40, "待确认 1 │ 进度"], [41, "Import …"], …].
def area_rows(frame)
  lines = frame.lines
  head = lines.index { |line| line.include?('待确认') && line.include?('进度') } or return []
  rows = [[head, lines[head].chomp.split('│', 2).last]]
  (head + 1...lines.size).each do |i|
    break if left(lines[i]).match?(/\A─{10,}/)
    rows << [i, left(lines[i])]
  end
  rows
end

# The text of a `capture-pane -e` row. Example: plain("\e[1mab") -> "ab".
def plain(row)
  SgrCells.cells(row).map(&:char).join
end

# Whether the first character of `text` on a `capture-pane -e` row is drawn bold (SGR 1 in force).
# Example: bold?("\e[1mExport：…", 'Export') -> true.
def bold?(row, text)
  bold = false
  seen = +''
  row.scan(/\e\[([0-9;:]*)m|\e[^\[]|([^\e])/m) do
    match = Regexp.last_match
    if match[1]
      codes = match[1].split(/[;:]/).map(&:to_i)
      codes = [0] if codes.empty?
      index = 0
      while index < codes.size
        case codes[index]
        when 0, 22 then bold = false
        when 1 then bold = true
        when 38, 48 then index += codes[index + 1] == 2 ? 4 : 2
        end
        index += 1
      end
    elsif match[2]
      seen << match[2]
      return bold if seen.end_with?(text[0]) && plain(row).index(text) == seen.length - 1
    end
  end
  false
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

# Character column of the tree divider on the 任务 / 步骤 header row, nil while that row is not
# drawn. Example: tree_divider(frame) -> 68.
def tree_divider(frame)
  line = frame.lines.find { |l| l.include?('任务') && l.include?('步骤') } or return nil
  line.index('│', line.index('步骤'))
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

# Click the header tab `name` (「待确认」, 「进度」 or 「文档变更」). Example: tab('进度').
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

# The right panel's cells of a `capture-pane -e` frame in reading order: [char, fg, struck]
# for every cell right of the last column divider. Example: panel_cells(raw) -> [["导", [163, …], false], …].
def panel_cells(raw)
  raw.lines.flat_map do |row|
    fg = nil
    struck = false
    cells = []
    row.scan(/\e\[([0-9;:]*)m|\e[^\[]|([^\e])/m) do
      match = Regexp.last_match
      if match[1]
        codes = match[1].split(/[;:]/).map(&:to_i)
        codes = [0] if codes.empty?
        index = 0
        while index < codes.size
          case codes[index]
          when 0 then fg = nil; struck = false
          when 9 then struck = true
          when 29 then struck = false
          when 39 then fg = nil
          when 38 then fg = codes[index + 1] == 2 ? codes[index + 2, 3] : [:index, codes[index + 2]]; index += codes[index + 1] == 2 ? 4 : 2
          when 48 then index += codes[index + 1] == 2 ? 4 : 2
          end
          index += 1
        end
      elsif match[2] && match[2] != "\n"
        cells << [match[2], fg, struck]
      end
    end
    divider = cells.rindex { |cell| cell[0] == '│' }
    # A wrapped CJK line continues on the next row: the padding around each row is dropped.
    inner = divider ? cells[(divider + 1)..] : []
    inner = inner.drop_while { |cell| cell[0] == " " }
    inner.reverse.drop_while { |cell| cell[0] == " " }.reverse
  end
end

# The cells of `text` in the panel (CJK and ASCII alike, a wide char is one cell here), or nil.
# Example: cells_of(cells, '修改') -> [["修", [34, 197, 94], false], ["改", …]].
def cells_of(cells, text)
  chars = cells.map(&:first).join
  at = chars.index(text) or return nil
  cells[at, text.length]
end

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
    # The left column is narrow: the row is cut at its edge; its hover holds the whole question.
    question = '问题 导入要跳过表头吗？'
    frame = until_true("#{size}: the question row") { text = screen; text if area_rows(text).any? { |_, t| t.include?(question) } }
    puts "OBSERVED #{size} 待确认:\n#{frame.lines.map(&:rstrip).join("\n")}"

    if E2eCases.run?('questions-only')
      # only-questions
      rows = area_rows(frame)
      fail("#{size}: the header is not 「待确认 1 │ 进度」: #{rows.first[1]}") unless rows.first[1].match?(/待确认\s*1\s*│\s*进度/)
      title = rows.index { |_, text| text.start_with?('N · export') } or fail("#{size}: no 「N · export」 title row")
      fail("#{size}: the question does not follow the N's title") unless rows[title + 1][1].include?(question)
      titles = rows.count { |_, text| text.match?(/\A(N · |Import|Charlie|Delta|Echo|Golf|India|Export)/) }
      fail("#{size}: #{titles} N rows in 待确认, want only N · export") unless titles == 1
      shown = absent.select { |text| frame.include?(text) }
      fail("#{size}: inbox items reached the user's screen: #{shown}") unless shown.empty?
      raw = screen(@pane, '-e').lines[rows[title + 1][0]]
      inks = SgrCells.word_inks(raw, '问题') or fail("#{size}: no 问题 in #{plain(raw).inspect}")
      fail("#{size}: 问题 in #{inks[:word].uniq}, not #{BLUE}: #{inks[:raw].inspect}") unless inks[:word].all?(BLUE)
      fail("#{size}: the question text is not muted: #{inks[:raw].inspect}") unless inks[:rest].first == MUTED && !inks[:rest].include?(BLUE)
      rail_row = frame.lines.map { |line| rail(line) }.find { |cell| cell.include?('seedhub') && cell.include?('问题 1') } or
        fail("#{size}: the rail lacks 「seedhub … 问题 1」")
      other = frame.lines.map { |line| rail(line) }.find { |cell| cell.include?('notes') }
      fail("#{size}: the other workspace shows a question count: #{other}") if other.to_s.include?('问题')
      # tip: hovering the question row shows its ID, its choices and the recommended one.
      detail_y = rows[title + 1][0] + 1
      tmux('send-keys', '-l', '-t', @pane, "\e[<35;#{AREA_X};#{detail_y}M")
      tip = (Timeout.timeout(10) { loop { text = screen; break text if text.include?('选项：跳过 / 保留'); sleep 0.1 } } rescue screen)
      tip_lines = tip.lines.select { |l| l.include?('d1 ·') || l.include?('选项') || l.include?('推荐') }.map(&:strip)
      puts "OBSERVED #{size} tip: #{tip_lines.inspect}"
      box = tip.lines.find { |l| l.include?('d1 ·') }.to_s
      if box.include?('选项：跳过 / 保留') && box.include?('推荐')
        puts "PASS #{size} only-questions tip: the hover names the choices and the pick"
      else
        @failed << "#{size} only-questions tip"
        puts "FAIL #{size} only-questions tip: the row is cut before 「（推荐：跳过）」 and the hover does not name the pick: #{tip_lines.inspect}"
      end
      tmux('send-keys', '-l', '-t', @pane, "\e[<35;#{width - 5};2M")
      puts "PASS #{size} only-questions: one row 「#{question}」, 问题 #{BLUE}, rest #{MUTED}; none of #{absent.size} inbox texts; rail 「#{rail_row.strip}」"

      # not-in-replies: 待确认 holds only what needs the user; no document change row is there.
      frame = screen
      feed_rows = area_rows(frame).drop(1).select { |_, text| text.include?('Export：') || text.include?('Golf：') || text.include?('文档变更') }
      if feed_rows.empty?
        puts "PASS #{size} not-in-replies: 待确认 lists no document change"
      else
        @failed << "#{size} not-in-replies"
        puts "FAIL #{size} not-in-replies: document changes in 待确认: #{feed_rows.map(&:last).inspect}"
      end
    end

    if E2eCases.run?('doc-feed')
      # The user is talking to the intent's N: the question row brings it to the center.
      question_row, = find_row('问题 导入要跳过表头吗')
      click(column(screen.lines[question_row], '问题') + 2, question_row + 1)
      until_true("#{size}: the question did not open N · export") { screen.match?(INTENT_CENTER) }
      # Its question panel opened too (when the build has one); close it so the list has room.
      frame = screen
      if (bar_row = frame.lines.index { |l| l.include?('● 问题 · ') }) && frame.lines[bar_row].include?('[×]')
        click(column(frame.lines[bar_row], '[×]') + 2, bar_row + 1)
        until_true("#{size}: the question panel did not close") { !screen.include?('● 问题 · ') }
      end

      # feed: the 文档变更 tab (on a build without it the rows sit in 待确认).
      unread = ledger['doc_changes'].count { |change| !change['read'] }
      head = area_rows(screen).first.to_a[1].to_s
      # A narrow column names the tab 「文档」 (short separators keep all three tabs reachable).
      docs_tab = head.include?('文档变更') ? '文档变更' : '文档'
      has_tab = head.include?('│文档') || head.include?('文档变更')
      if has_tab
        fail("#{size}: the tab is not 「#{docs_tab} #{unread}」: #{head.inspect}") unless head.gsub(/\s+/, ' ').include?("#{docs_tab} #{unread}")
        tab(docs_tab)
      end
      newest_row, newest = find_row('Export：中文表头')
      fail("#{size}: the newest row has no age: #{plain(newest)}") unless plain(newest).match?(/\d+ 分钟前/)
      target = clicks[width]
      why = target == 3 ? '中文表头' : '导出加表头'
      target_row, target_raw = find_row("Export：#{why}")
      fail("#{size}: the unread row 「#{why}」 is not bold: #{target_raw.inspect}") unless bold?(target_raw, 'Export')
      if width == 139
        _, read_raw = find_row('Export：旧说明')
        fail("#{size}: the read row is bold: #{read_raw.inspect}") if bold?(read_raw, 'Export')
        order = area_rows(screen).map(&:last)
        at = ->(text) { order.index { |line| line.include?(text) } }
        fail("#{size}: the feed is not newest first: #{order}") unless at.('中文表头') < at.('导出加表头') && at.('导出加表头') < at.('旧说明')
      end
      puts "OBSERVED #{size} feed:\n#{screen.lines.map(&:rstrip).join("\n")}"
      line = screen.lines[target_row]
      click(column(line, 'Export：') + 2, target_row + 1)
      panel = until_true("#{size}: the diff panel did not open") do
        text = screen
        text if text.include?('● 文档变更 · ') && text.include?('状态栏提示')
      end
      puts "OBSERVED #{size} track-changes panel:\n#{panel.lines.map(&:rstrip).join("\n")}"
      bar = panel.lines.find { |l| l.include?('● 文档变更 · ') }
      bar_text = bar[bar.index('● 文档变更 · ')..].strip
      # track: only 创建 is struck red, only 修改 green; the rest of the sentence keeps the body ink;
      # the added paragraph is green, the deleted bullet red and struck; no diff syntax anywhere.
      raw_track = screen(@pane, '-e')
      # NMK_FEED_CAPTURES=DIR keeps the coloured frame for people to look at (`cat` it in a terminal).
      File.write(File.join(ENV['NMK_FEED_CAPTURES'], "track-#{size}.ansi"), raw_track) if ENV['NMK_FEED_CAPTURES']
      cells = panel_cells(raw_track)
      body_ink = cells_of(cells, '保留原始编码') or fail("#{size}: the kept bullet is not in the panel")
      deleted = cells_of(cells, '创建') or fail("#{size}: the deleted word is not shown")
      inserted = cells_of(cells, '修改') or fail("#{size}: the inserted word is not shown")
      around = [cells_of(cells, '按照'), cells_of(cells, '时间从早到晚')].compact
      added = cells_of(cells, EXPORT_ADDED.delete('。')[0, 8]) or fail("#{size}: the added paragraph is not shown")
      gone = cells_of(cells, '跳过已删除') or fail("#{size}: the deleted bullet is not shown")
      body = body_ink.first[1]
      green = inserted.first[1]
      red = deleted.first[1]
      track = {
        deleted_red_struck: deleted.all? { |_, fg, st| fg == red && st } && red != body,
        inserted_green: inserted.all? { |_, fg, st| fg == green && !st } && green != body && green != red,
        rest_plain: around.size == 2 && around.flatten(1).all? { |_, fg, st| fg == body && !st } && body_ink.none? { |_, _, st| st },
        added_green: added.all? { |_, fg, st| fg == green && !st },
        bullet_red_struck: gone.all? { |_, fg, st| fg == red && st },
        no_diff_syntax: panel_cells(screen(@pane, '-e')).map(&:first).join.then { |t| !t.include?('@@') && !t.include?('diff --git') } &&
                        panel.lines.none? { |l| l.split('│', -1).last.to_s.strip.match?(/\A[+-][^\s]/) }
      }
      puts "OBSERVED #{size} track: body #{body.inspect}, inserted #{green.inspect}, deleted #{red.inspect} (+SGR 9); #{track.to_json}"
      if track.values.all?
        puts "PASS #{size} track: 「创建」 red+SGR9, 「修改」 green, 「按照」「时间从早到晚」 body ink; added paragraph green; deleted bullet red+SGR9; no diff syntax"
      else
        @failed << "#{size} track"
        puts "FAIL #{size} track: marks wrong: #{track.reject { |_, ok| ok }.keys}"
      end
      plus_text = '修改'
      fail("#{size}: the panel is not docked right of the tree") unless bar.split('│').size >= 4 && bar.split('│', -1).last.include?('文档变更 · ')
      until_true("#{size}: the saved row is not read") { ledger['doc_changes'].find { |c| c['id'] == target }&.fetch('read', false) }
      left_unread = unread - 1
      if has_tab
        until_true("#{size}: the tab count did not drop to #{left_unread}") do
          text = area_rows(screen).first.to_a[1].to_s.gsub(/\s+/, ' ')
          left_unread.zero? ? !text.match?(/#{docs_tab} \d/) : text.include?("#{docs_tab} #{left_unread}")
        end
      end
      puts "PASS #{size} feed: 「文档变更 #{unread}」, newest first, unread bold, read plain; clicking 「#{why}」 opened 「#{bar_text}」 with 「#{plus_text}」; count now #{left_unread}; ledger row #{target} read"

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

      # switch: with the panel open (and scrolled), another feed row replaces its content in place,
      # from the top, and is read; the same row again changes nothing; docked throughout.
      other_id, other, other_node = width == 139 ? [4, '末行更新', 'Golf'] : [1, '旧说明', 'Export']
      panel_text = -> { screen.lines.map { |l| l.split('│', -1).last.to_s.rstrip } }
      docked = -> { screen.lines.find { |l| l.include?('● ') && l.include?('[×]') }.then { |b| b && b.split('│').size >= 4 } }
      bar_at = screen.lines.index { |l| l.include?('● 文档变更 · ') }
      wheel(width - 8, bar_at + 4, 3)
      other_row, = find_row("#{other_node}：#{other}")
      click(column(screen.lines[other_row], "#{other_node}：") + 2, other_row + 1)
      # Golf's change sits under a long unchanged lead: the panel opens at it (header scrolled
      # away); Export's lead is short: the header with its reason stays in view.
      landed = other_node == 'Golf' ? '已更新' : other
      switched = until_true("#{size}: clicking 「#{other}」 with the panel open did not show it") do
        text = panel_text.()
        text if screen.include?("● 文档变更 · #{other_node[0]}") && text.any? { |l| l.include?(landed) } && text.none? { |l| l.include?(why) }
      end
      until_true("#{size}: the center did not show the intent's N") { screen.match?(INTENT_CENTER) }
      top = switched.drop(switched.index { |l| l.include?('● 文档变更 · ') } + 1).find { |l| !l.strip.empty? }.to_s.strip
      # Golf: its 90-paragraph lead is scrolled past (the reason is out of view, the change in view);
      # Export: nothing to scroll, the panel starts at its reason.
      opened = other_node == 'Golf' ? switched.none? { |l| l.include?(other) } && !top.include?('第1条') : top.include?(other)
      fail("#{size}: the switched panel did not open at the change: top #{top.inspect}") unless opened
      if other_node == 'Golf'
        cells = panel_cells(screen(@pane, '-e'))
        mark = cells_of(cells, '已更新') or fail("#{size}: Golf's inserted text is not shown")
        fail("#{size}: Golf's inserted text is not green") unless mark.all? { |_, fg, st| fg == green && !st }
      end
      fail("#{size}: the panel left its dock") unless docked.()
      until_true("#{size}: row #{other_id} is not read") { ledger['doc_changes'].find { |c| c['id'] == other_id }&.fetch('read', false) }
      other_row, = find_row("#{other_node}：#{other}")
      click(column(screen.lines[other_row], "#{other_node}：") + 2, other_row + 1)
      sleep 1
      after = screen
      same = panel_text.().any? { |l| l.include?(landed) } && docked.() && after.match?(INTENT_CENTER)
      fail("#{size}: clicking 「#{other}」 again changed the panel or the center") unless same
      puts "OBSERVED #{size} switched:\n#{after.lines.map(&:rstrip).join("\n")}"
      puts "PASS #{size} switch: 「#{why}」 -> 「#{other}」 in place (top 「#{top}」, row #{other_id} read); the same row again kept it; docked throughout"
      # Two conversations may be open (the intent's N with its question in the reply pane, the
      # workspace N in the main one): F7 closes one at a time.
      until_true("#{size}: F7 did not close the N's conversations") do
        next true unless screen.include?('[F7 关闭]')
        tmux('send-keys', '-t', @pane, 'F7')
        sleep 0.5
        false
      end
      # Close the panel ([×] on its bar) for the next checks.
      frame = screen
      bar_row = frame.lines.index { |l| l.include?('● 问题 · ') || l.include?('● 文档变更 · ') }
      if bar_row && frame.lines[bar_row].include?('[×]')
        click(column(frame.lines[bar_row], '[×]') + 2, bar_row + 1)
        until_true("#{size}: the panel did not close") { !screen.include?('● 文档变更 · ') && !screen.include?('● 问题 · ') }
      end
    end

    if E2eCases.run?('progress-rows')
      # k1 and k2 were resumed at start (open, unheld work); k1 takes a long turn on Charlie.
      unless @k1_busy
        k1, k2 = %w[k1 k2].map { |id| File.join(@log, Digest::SHA256.hexdigest(id)) }
        until_true('k1 and k2 did not connect', 120) { File.exist?(k1 + '.json') && File.exist?(k2 + '.json') }
        publish_trigger(k1 + '.busy', '600')
        @k1_busy = true
      end
      tab('进度')
      until_true("#{size}: the progress tab shows k1 working", 60) { seek_row('Charlie c3 · k1 正在做') }
      # Every row of the tab from the top, wheeling down (rows are unique, so overlaps drop out).
      head = area_rows(screen).first[0]
      wheel(AREA_X, head + 3, -20)
      sleep 0.3
      board = []
      last = nil
      40.times do
        frame = screen
        area_rows(frame).drop(1).each { |_, text| board << text.strip unless text.strip.empty? || board.include?(text.strip) }
        break if frame == last
        last = frame
        wheel(AREA_X, head + 3, 1)
        sleep 0.3
      end
      puts "OBSERVED #{size} 进度 board:\n#{board.join("\n")}"
      # 卡住: idle Import blocks Delta (k3 held on it) and India (two hops); busy Charlie blocks
      # Echo; 没人管: Golf (its N's verdict) and Export (no K); 等你: Import's question.
      want = ['卡住', 'Import c2 · k2 闲着', '└ Delta c4 · k3 等它', '└ India c7', 'Charlie c3 · k1 正在做',
              '└ Echo c6', '没人管', 'Golf c5 · 验收中', 'Export c9 · 没人在做', '等你', '问题 导入要跳过表头吗？']
      at = want.map { |text| board.index { |row| row.start_with?(text) } }
      fail("#{size}: board rows missing or out of order: #{want.zip(at)}") if at.any?(&:nil?) || at != at.sort
      # The roots say how many wait on them (cut only by a narrow column).
      if width == 139
        %w[Import Charlie].zip(['挡住 2 个', '挡住 1']).each do |name, count|
          row = board.find { |text| text.start_with?(name) }
          fail("#{size}: 「#{row}」 lacks 「#{count}」") unless row.include?(count)
        end
      end
      puts "PASS #{size} progress: #{want.map { |t| "「#{t}」" }.join(' ')}"
    end
    tab('待确认')
  end
  abort "FAIL rows: #{@failed.join(', ')}" unless @failed.empty?
ensure
  E2eCleanup.stop_tmux(@socket)
  E2eCleanup.remove_dir(@tmp)
end
RUBY
