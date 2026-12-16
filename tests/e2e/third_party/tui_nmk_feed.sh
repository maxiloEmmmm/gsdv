#!/bin/sh
# What the user sees of NMK in the TUI after the autonomy redesign, in Chinese, like a real run:
# the reply area under the tree has two tabs, 「待确认 N │ 进度」. The ledger holds one question an
# N asks the user (`ask-user`, with options and a pick) and, for other Ns, everything that is
# the N's inbox and never the user's: an M question, a report, a request, a pending smoke
# delivery, gsdv's hold on a landing and a handoff; three rows of the document change feed (one
# read, two unread, pointing at a real spec commit of the fixture repository); five changes of
# the intent line "export". A second workspace in the store makes the rail visible.
# Private tmux server, stub providers (nmk_provider.rb), isolated HOME / GSDV_STORE_PATH.
#
# Rows (each prints PASS with what it saw; every screen is printed as OBSERVED before it is
# checked), each at 139x69 (the user's) and 100x30 (a small one):
# only-questions  The 「待确认」 tab lists only Import's question: its title row, then
#                 「问题 导入要跳过表头吗？（推荐：跳过）」 with 问题 in blue and the rest muted
#                 (`capture-pane -e`); the M question, the report, the request, the delivery, the
#                 hold and the handoff are nowhere on screen; the rail shows 「问题 1」 after
#                 the workspace name.
# feed            Under the question: 「文档变更 N」 (N = unread rows), newest row first,
#                 「Export：<why>」 with its age 「N 分钟前」, unread rows bold, read ones not;
#                 clicking an unread row opens the Live Panel docked right with the commit's diff
#                 (its `+` line), the heading's count drops by one and the saved ledger row reads
#                 `read: true`.
# progress        Clicking 「进度」 shows the intent heading 「export」 and one row per change:
#                 「Import · 受阻：…」, 「Charlie · 等派工」, 「Delta · 等 c2」, 「Golf · 验收中」 and
#                 「Export · 已合入」 (wheeling the list when it is taller than the area).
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
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/sgr_cells.rb')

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

# Click the header tab `name` (「待确认」 or 「进度」). Example: tab('进度').
def tab(name)
  frame = until_true("no #{name} tab") { text = screen; text unless area_rows(text).empty? }
  row = area_rows(frame).first[0]
  line = frame.lines[row]
  click(column(line, name, line.index('待确认')) + 2, row + 1)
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
  File.write(File.join(@workspace, 'gsdv-spec', 'r001.root.md'), "# Requirements\n\n目标分支：main\n")
  File.write(File.join(project, 'root.md'), "# Desktop\n")
  steps = {'aaaaaa' => 'Import', 'bbbbbb' => 'Export', 'cccccc' => 'Charlie', 'dddddd' => 'Delta',
           'eeeeee' => 'Echo', 'ffffff' => 'Golf', 'gggggg' => 'India'}
  section = ->(id, name) { "## [ ]#{id} #{name}\n\n#{name} 的行为。\n\n### 需要验证如下\n#### #{name} case {#c#{id[0]}01}\n" }
  task = File.join(project, 't001.task-flow.md')
  File.write(task, "# Flow\n\n流程任务。\n\n#{steps.map { |id, name| section.(id, name) }.join("\n")}")
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  # The N's spec commit the feed rows point at: Export gets a header.
  File.write(task, File.read(task).sub('Export 的行为。', 'Export 的行为，导出带表头。'))
  git(@workspace, 'commit', '-q', '-am', 'spec: Export')
  commit = git(@workspace, 'rev-parse', 'HEAD').strip
  n = steps.keys.to_h { |id| [steps[id], "n-root-r001-p001-t001-#{id}"] }
  now = (Time.now.to_f * 1000).to_i
  dev = ->(source, text, extra = {}) { {source_n: source, manager: 'm1', intent: 'export', kind: 'development', text: text, workers: [], results: {}, reviews: []}.merge(extra) }
  changes = {
    c1: dev.(n['Export'], '导出 CSV', landed_at: now),
    c2: dev.(n['Import'], '导入 CSV', blocks: [{id: 7, action: 'land', reason: '本地有未提交改动 a.rs', since: now}]),
    c3: dev.(n['Charlie'], '超时设置'),
    c4: dev.(n['Delta'], '空文件导入', blocks: [{id: 9, action: {work: {agent: 'm1'}}, reason: '', since: now, waits_for: [{change: 'c2'}]}]),
    c5: dev.(n['Golf'], '冒烟检查', kind: 'smoke', reviews: [{round: 1, summary: '冒烟交付已完成', results: {}, status: 'pending', at: now}])
  }
  decisions = {
    d1: {source_n: n['Import'], manager: '', change_id: '', kind: 'user', question: '导入要跳过表头吗？',
         options: %w[跳过 保留], recommend: '跳过', answer: nil, at: now},
    d2: {source_n: n['Charlie'], manager: 'm1', change_id: 'c3', question: 'Charlie 的超时取多少？', answer: nil, at: now},
    d3: {source_n: n['Delta'], manager: 'm1', change_id: 'c4', kind: 'report', question: '导入在空文件上崩溃', answer: nil, at: now},
    d4: {source_n: n['Echo'], manager: n['Import'], change_id: '', kind: 'request', question: '契约加一行 DELETE', answer: nil, at: now}
  }
  handoff = {id: 4242, from: 'n-ws', text: '背景：India 负责发布', at: now, created: false}
  row = ->(id, why, minutes, read) { {id: id, at: now - minutes * 60_000, n: n['Export'], label: 'Export', repo: '', commit: commit, paths: ['gsdv-spec/ps/p001.desktop/t001.task-flow.md'], why: why, read: read} }
  feed = [row.(1, '旧说明', 30, true), row.(2, '导出加表头', 10, false), row.(3, '中文表头', 5, false)]
  nmk = {enabled: true, managers: {m1: 'export'}, intents: {export: 'm1'}, changes: changes, decisions: decisions,
         handoffs: {n['India'] => [handoff]}, doc_changes: feed}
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
    tmux('resize-window', '-t', 'fd', '-x', width.to_s, '-y', height.to_s)
    until_true("resize to #{size}") { screen.lines.size == height }
    tab('待确认')
    # The left column is narrow: the row is cut at its edge; its hover holds the whole question.
    question = '问题 导入要跳过表头吗？'
    frame = until_true("#{size}: the question row") { text = screen; text if area_rows(text).any? { |_, t| t.include?(question) } }
    puts "OBSERVED #{size} 待确认:\n#{frame.lines.map(&:rstrip).join("\n")}"

    # only-questions
    rows = area_rows(frame)
    fail("#{size}: the header is not 「待确认 1 │ 进度」: #{rows.first[1]}") unless rows.first[1].include?('待确认 1 │ 进度')
    title = rows.index { |_, text| text.start_with?('Import') } or fail("#{size}: no Import title row")
    fail("#{size}: the question does not follow Import's title") unless rows[title + 1][1].include?(question)
    titles = rows.count { |_, text| text.match?(/\A(Import|Charlie|Delta|Echo|Golf|India|Export)\s/) }
    fail("#{size}: #{titles} N rows in 待确认, want only Import") unless titles == 1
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

    # feed
    unread = ledger['doc_changes'].count { |change| !change['read'] }
    heading = "文档变更 #{unread}"
    head_row, head_raw = find_row('文档变更')
    fail("#{size}: the heading is not 「#{heading}」: #{plain(head_raw).inspect}") unless left(plain(head_raw)).strip.gsub(/\s+/, ' ') == heading
    newest_row, newest = find_row('Export：中文表头')
    fail("#{size}: the newest row is not right under the heading (#{head_row} / #{newest_row})") unless newest_row == head_row + 1 || size == '100x30' && newest_row >= head_row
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
      text if text.include?('● 文档变更 · ') && text.include?('导出带表头')
    end
    puts "OBSERVED #{size} diff panel:\n#{panel.lines.map(&:rstrip).join("\n")}"
    bar = panel.lines.find { |l| l.include?('● 文档变更 · ') }
    plus = panel.lines.find { |l| l.include?('+Export 的行为，导出带表头。') || (l.include?('+') && l.include?('导出带表头')) } or
      fail("#{size}: the panel shows no + line of the commit")
    bar_text = bar[bar.index('● 文档变更 · ')..].strip
    plus_text = plus.split('│').last.strip
    fail("#{size}: the panel is not docked right of the tree") unless bar.split('│').size >= 4 && bar.split('│').last.include?('文档变更 · ')
    left_unread = unread - 1
    until_true("#{size}: the heading did not drop to #{left_unread}") do
      want = left_unread.zero? ? '文档变更' : "文档变更 #{left_unread}"
      seek_row('文档变更').then { |found| found && left(plain(found[1])).strip.gsub(/\s+/, ' ') == want }
    end
    until_true("#{size}: the saved row is not read") { ledger['doc_changes'].find { |c| c['id'] == target }&.fetch('read', false) }
    puts "PASS #{size} feed: 「#{heading}」, newest first, unread bold, read plain; clicking 「#{why}」 opened 「#{bar_text}」 with 「#{plus_text}」; heading now #{unread - 1}; ledger row #{target} read"
    # Close the panel ([×] on its bar) for the next checks.
    frame = screen
    bar_row = frame.lines.index { |l| l.include?('● 文档变更 · ') }
    if bar_row && frame.lines[bar_row].include?('[×]')
      click(column(frame.lines[bar_row], '[×]') + 2, bar_row + 1)
      until_true("#{size}: the panel did not close") { !screen.include?('● 文档变更 · ') }
    end

    # progress
    tab('进度')
    until_true("#{size}: the progress tab") { area_rows(screen).any? { |_, text| text.strip == 'export' } }
    want = ['Import · 受阻：本地', 'Charlie · 等派工', 'Delta · 等 c2', 'Golf · 验收中', 'Export · 已合入']
    found = want.map { |text| find_row(text)[0] }
    puts "OBSERVED #{size} 进度:\n#{screen.lines.map(&:rstrip).join("\n")}"
    fail("#{size}: the finished change is not last: #{found}") unless found.last == found.max
    puts "PASS #{size} progress: 「export」 then #{want.map { |t| "「#{t}」" }.join(' ')}"
    tab('待确认')
  end
  abort "FAIL rows: #{@failed.join(', ')}" unless @failed.empty?
ensure
  system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL)
  FileUtils.rm_rf(@tmp)
end
RUBY
