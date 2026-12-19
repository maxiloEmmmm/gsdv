#!/bin/sh
# NMK reply titles in the TUI: two clones (repos/webapp, repos/webapp-fork) with the same
# project and task names each have a question for the user on the same-named step "读取设置", another
# pair differs only at the task (接口 / 应用), one step is unique, one step's label holds
# " / " ("输入 / 输出格式"), and the workspace directory is named like the repo "webapp-fork",
# whose repo N also has a question for the user. Private tmux server, stub providers (nmk_provider.rb),
# isolated HOME / GSDV_STORE_PATH.
#
# Proves (each prints PASS):
# 1. The lone step shows just its node name; the pair across repos shows "repo / … / 读取设置";
#    the pair across tasks shows "接口 / 验收用例" and "应用 / 验收用例"; the label
#    "输入 / 输出格式" stays whole (titles come from the tree's labels, not the split path); the
#    workspace N reads "Workspace webapp-fork" as on the tree, apart from the repo N "webapp-fork".
# 2. Moving the mouse onto an abbreviated title paints a box with the full path
#    ("webapp / 重构 / 接口 / 读取设置"); moving it away removes the box; the
#    workspace N, whose title is its whole name ("Workspace webapp-fork"), shows no box.
# 3. A full-width divider row, as wide as the rule above the "Awaiting reply │ Progress │ Document changes" header, parts the last reply
#    row from the M tab row ("[○ M1 ›]"); clicking it opens nothing, clicking the last reply's
#    detail row just above it opens that N (and its questions in the right panel, which stays
#    open from here on), and the M1 tab's "›]" opens M1.
# 4. In a narrow terminal (80 columns, the question panel still open) the long lone title keeps
#    its end after "…", and hovering it shows the whole name. That list is 22 columns: the tab
#    header reads "Replies 8│Prog│Docs 2", every label whole (no "Progr").
# 5. There M2's tab (intent "dark-mode-settings-page-redesign") has no room for its name: it is
#    cut with "…", and hovering it shows "M2 · dark-mode-settings-page-redesign".
# 6. The Progress tab's heading of that intent is cut with "…"; hovering it shows the name.
# 7. With the panel closed (a 28-column list), d1's row (it has a detail, and c1 waits on it)
#    keeps "Question [detail]" whole; the right-hand "d1 → blocks c1" is cut with "…" instead.
# 8. With nothing to show (no question, no document change, no change in progress) there is no
#    reply area and no divider row above the M tab row.
# Example: sh tests/e2e/third_party/tui_nmk_reply_titles.sh [gsdv binary]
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
require File.expand_path('tests/e2e/fixtures/xxh3.rb')

# Print the screen and stop. Example: fail('x').
def fail(message)
  abort "FAIL: #{message}\nscreen:\n#{(screen rescue '')}"
end

# Poll until the block returns a value. Example: until_true('x') { File.exist?(path) }.
def until_true(label, seconds = 40)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  fail("timed out: #{label}")
end

# Run against the private tmux server only. Example: tmux('send-keys', '-t', 'rt:0.0', 'F8').
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# Commit a directory with the test HOME's identity. Example: git(dir, 'init', '-q', '-b', 'main').
def git(dir, *args)
  _, err, status = Open3.capture3({'HOME' => @home, 'GIT_CONFIG_NOSYSTEM' => '1'}, 'git', '-C', dir, *args)
  fail("git #{args.join(' ')} in #{dir}: #{err}") unless status.success?
end

# The reply area's tab header: full names, or the compact ones in a narrow list.
# Example: "Awaiting reply 8 │ Progress │ Document changes 2", "Replies 8│Prog│Docs 2".
HEADER = /\A(Awaiting reply|Replies \d)/

# Reply rows below the reply tab header: [row index, title] with the count and the
# column divider cut off. Example: [[30, "webapp / … / 读取设置"], …].
def reply_rows(frame)
  lines = frame.lines
  head = lines.index { |line| line.match?(HEADER) }
  return [] unless head
  lines.each_index.select { |i| i > head }.filter_map do |i|
    left = lines[i].split('│', 2).first.to_s
    title = left.sub(/\s+\d+\s*\z/, '')
    [i, title.strip] if title != left
  end
end

# Move the pointer without a button (SGR motion). Example: hover(3, 30).
def hover(x, y)
  tmux('send-keys', '-l', '-t', 'rt:0.0', "\e[<35;#{x};#{y}M")
end

# One SGR left press and release. Example: click(3, 30).
def click(x, y)
  tmux('send-keys', '-l', '-t', 'rt:0.0', "\e[<0;#{x};#{y}M\e[<0;#{x};#{y}m")
end

# Left-column cells of a screen row (before the column divider). Example: left("ab  │x") -> "ab  ".
def left(line)
  line.to_s.chomp.split('│', 2).first.to_s
end

# Index of the M tab row ("[○ M1 ›]" in the left column). Example: m_tab_row(frame) -> 52.
def m_tab_row(frame)
  frame.lines.index { |line| left(line).match?(/\A\[\S M1 ›\]/) }
end

# Whether the question panel (its bar "● Question…" with [×]) is open. Example: panel_open? -> true.
def panel_open?
  screen.lines.any? { |l| l.include?('● Questio') && l.include?('[×]') }
end

# Whether a left column is a full rule. Example: rule?("─────") -> true.
def rule?(cells)
  cells.length >= 20 && cells.delete('─').empty?
end

binary = File.expand_path(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
@tmp = Dir.mktmpdir('grt', '/tmp')
@socket = "gsdv-reply-titles-#{Process.pid}"
@pane = 'rt:0.0'
begin
  root = File.join(@tmp, 'r')
  # Named like the repo repos/webapp-fork: the workspace N and that repo N must read apart.
  workspace = File.join(root, 'webapp-fork')
  log = File.join(root, 'providers')
  store = File.join(root, 'store', 'store.json')
  @home = File.join(root, 'home')
  bin = File.join(root, 'bin')
  FileUtils.mkdir_p([workspace, log, File.dirname(store), @home, bin], mode: 0o700)
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = RT Fixture\n\temail = rt@example.test\n")
  long = '重新校验全部设置并生成新索引文件'
  slashed = '输入 / 输出格式'
  # An intent name (M2's tab, a Progress heading) longer than a narrow column.
  intent = 'dark-mode-settings-page-redesign'
  # One repository with project a1b2.重构 and the given task files, committed on main.
  # Example: spec_repo.('repos/webapp', 'wa01', {'c3d4.task-接口.md' => text}).
  spec_repo = lambda do |rel, root_id, tasks|
    dir = File.join(workspace, rel)
    project = File.join(dir, 'gsdv-spec', 'ps', 'a1b2.重构')
    FileUtils.mkdir_p(project)
    File.write(File.join(dir, 'gsdv-spec', "#{root_id}.root.md"), "# #{File.basename(rel)}\n\n目标分支：main\n")
    File.write(File.join(project, 'root.md'), "# 重构\n")
    tasks.each { |file, text| File.write(File.join(project, file), text) }
    git(dir, 'init', '-q', '-b', 'main')
    git(dir, 'add', '-A')
    git(dir, 'commit', '-q', '-m', 'fixture')
  end
  spec_repo.('repos/webapp', 'wa01',
             'c3d4.task-接口.md' => "## [ ]aaaa01 读取设置\n说明。\n\n## [ ]aaaa02 验收用例\n说明。\n",
             'e5f6.task-应用.md' => "## [ ]aaaa03 验收用例\n说明。\n\n## [ ]aaaa04 #{slashed}\n说明。\n")
  spec_repo.('repos/webapp-fork', 'wf01',
             'c3d4.task-接口.md' => "## [ ]bbbb01 读取设置\n说明。\n\n## [ ]bbbb02 #{long}\n说明。\n")
  n = ->(rel, repo, task, step) { "n-#{Xxh3.hex(rel)}-#{repo}-a1b2-#{task}-#{step}" }
  sources = {
    'c1' => n.('repos/webapp', 'wa01', 'c3d4', 'aaaa01'),
    'c2' => n.('repos/webapp-fork', 'wf01', 'c3d4', 'bbbb01'),
    'c3' => n.('repos/webapp', 'wa01', 'c3d4', 'aaaa02'),
    'c4' => n.('repos/webapp', 'wa01', 'e5f6', 'aaaa03'),
    'c5' => n.('repos/webapp-fork', 'wf01', 'c3d4', 'bbbb02'),
    'c6' => 'n-ws',
    'c7' => n.('repos/webapp', 'wa01', 'e5f6', 'aaaa04'),
    'c8' => "n-#{Xxh3.hex('repos/webapp-fork')}-wf01"
  }
  changes = sources.to_h do |id, source|
    [id, {source_n: source, manager: 'm1', kind: 'development', text: "work #{id}", workers: [], results: {}, reviews: []}]
  end
  # c1 is on the intent line of M2, whose name is longer than a narrow column, and waits for d1:
  # d1's row reads "Question [detail] Question 1?" with "d1 → blocks c1" on the right.
  changes['c1'].merge!(manager: 'm2', intent: intent,
                       blocks: [{id: 7, action: {work: {agent: 'm2'}}, reason: '', since: 0,
                                 waits_for: [{decision: 'd1'}]}])
  decisions = sources.each_with_index.to_h do |(id, source), index|
    # A question for the user (`ask-user`): the only kind of item in the reply list.
    ["d#{index + 1}", {source_n: source, manager: '', change_id: '', kind: 'user', question: "Question #{index + 1}?", answer: nil}]
  end
  decisions['d1'][:detail] = 'The plan in full.'
  nmk = {enabled: true, managers: {m1: 'M1', m2: intent}, intents: {intent => 'm2'}, changes: changes,
         decisions: decisions}
  File.write(store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                     nmk_defaults: {agent: 'codex'}, workspaces: [{path: workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{store}", "NMK_FIXTURE_DIR=#{log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color']
  command = Shellwords.join([*env, binary, 'tui', '--fps', '30'])
  # 80 rows: the lower half fits all eight replies (rule, title, 16 rows, divider) unscrolled.
  tmux('new-session', '-d', '-x', '200', '-y', '80', '-c', workspace, '-s', 'rt', "exec #{command}")
  until_true('NMK view did not open') do
    text = screen
    tmux('send-keys', '-t', 'rt:0.0', 'F8') if text.include?('[Ctrl+Q]') && !text.include?('Awaiting reply')
    sleep 0.5 unless text.include?('Awaiting reply')
    text.include?('Awaiting reply')
  end

  # 1. Titles over all tabs.
  expected = ['webapp / … / 读取设置', 'webapp-fork / … / 读取设置', '接口 / 验收用例',
              '应用 / 验收用例', long, 'Workspace webapp-fork', 'webapp-fork', slashed]
  rows = until_true('reply titles') do
    found = reply_rows(screen)
    found if expected.all? { |title| found.any? { |_, text| text == title } }
  end
  fail("old two-segment title still shown: #{rows}") if rows.any? { |_, text| text.include?('接口 / 读取设置') }
  fail("a label holding ' / ' was split: #{rows}") if rows.any? { |_, text| text == '输出格式' }
  fail("the workspace N reads like the repo: #{rows}") if rows.count { |_, text| text == 'webapp-fork' } != 1
  puts "PASS titles: lone -> #{long.inspect}; across repos -> \"webapp / … / 读取设置\" and " \
       "\"webapp-fork / … / 读取设置\"; across tasks -> \"接口 / 验收用例\" and \"应用 / 验收用例\"; " \
       "#{slashed.inspect} whole; \"Workspace webapp-fork\" apart from the repo N \"webapp-fork\""

  # 2. Hover tip.
  full = 'webapp / 重构 / 接口 / 读取设置'
  fail("full path shown before hovering: #{full}") if screen.include?(full)
  row, = rows.find { |_, text| text == expected[0] }
  hover(3, row + 1)
  # Wait for the tooltip's bottom border too: the assertion is about the rows around the path.
  tip = until_true('hover did not show the full path') do
    text = screen
    at = text.lines.index { |l| l.include?(full) }
    text if at && text.lines[at + 1].to_s.include?('└')
  end
  line = tip.lines.index { |l| l.include?(full) }
  fail('the full path is not boxed') unless tip.lines[line].match?(/│ #{Regexp.escape(full)} │/) &&
                                            tip.lines[line - 1].include?('┌') && tip.lines[line + 1].include?('└')
  hover(150, 3)
  until_true('the tip stayed after the pointer left') { !screen.include?(full) }
  # A lone step drops its ancestors too: its tip tells where it lives.
  lone_row, = rows.find { |_, text| text == long }
  hover(3, lone_row + 1)
  until_true('the lone step showed no full path') { screen.include?("webapp-fork / 重构 / 接口 / #{long}") }
  # The slashed label is one segment: its tip is its ancestry plus the whole label.
  slashed_row, = rows.find { |_, text| text == slashed }
  hover(3, slashed_row + 1)
  until_true('the slashed step showed no full path') { screen.include?("webapp / 重构 / 应用 / #{slashed}") }
  ws_row, = rows.find { |_, text| text == 'Workspace webapp-fork' }
  hover(2, ws_row + 1)
  until_true('the slashed tip stayed') { !screen.include?("应用 / #{slashed}") }
  sleep 1
  fail('the workspace N, shown whole, showed a tip') if screen.lines.any? { |l| l.match?(/│ Workspace webapp-fork\s*│/) }
  puts "PASS hover: \"#{expected[0]}\" shows a box with #{full.inspect}; it goes when the pointer leaves; " \
       'a lone step shows its path; the workspace N shows none'

  # 3. Divider between the reply list and the M tabs.
  hover(150, 3)
  until_true('the tip stayed before the divider check') { !screen.include?("应用 / #{slashed}") }
  frame = screen
  lines = frame.lines
  top = lines.index { |line| line.include?('Awaiting reply') } - 1
  last = reply_rows(frame).map(&:first).max
  tab = m_tab_row(frame) or fail('no M1 tab row')
  divider = tab - 1
  fail("the row above \"Awaiting reply\" is not the rule: #{left(lines[top]).inspect}") unless rule?(left(lines[top]))
  fail("no full-width divider above the M tab row: #{left(lines[divider]).inspect}") unless
    rule?(left(lines[divider])) && left(lines[divider]) == left(lines[top])
  fail("the divider does not follow the last reply (title #{last}, divider #{divider})") unless
    divider > last + 1 && ((last + 2)...divider).all? { |i| left(lines[i]).strip.empty? }
  detail = left(lines[last + 1]).strip
  fail("the last reply's detail row is empty: #{lines[last + 1].inspect}") if detail.empty?
  # The divider row is no click target.
  click(3, divider + 1)
  sleep 1
  fail('clicking the divider opened a pane') if screen.match?(/·\s+codex/)
  click(3, last + 2)
  until_true('clicking the last reply detail row did not open its N') do
    text = screen
    text.match?(/·\s+codex/) && text.scan(detail).size >= 2
  end
  tmux('send-keys', '-t', 'rt:0.0', 'F7')
  until_true('F7 did not close the reply pane') { !screen.match?(/·\s+codex/) }
  # The reply row also opened its N's questions in the right panel; it stays open from here on.
  until_true('the reply row did not open its question panel') { screen.lines.index { |l| l.include?('● Question') } }
  frame = screen
  tab = m_tab_row(frame) or fail('no M1 tab row after closing the reply')
  click(left(frame.lines[tab]).index('›]') + 1, tab + 1)
  until_true('clicking the M1 tab did not open M1') { screen.match?(/M1\s+·\s+codex/) }
  puts "PASS divider: rows #{top + 1} and #{divider + 1} are the same full-width rule, row #{divider + 1} " \
       "sits between the last reply (#{detail.inspect}) and \"#{left(frame.lines[tab]).strip}\"; " \
       'the divider takes no click, the reply row and the M1 tab open their panes'
  tmux('send-keys', '-t', 'rt:0.0', 'F7')
  until_true('F7 did not close the M1 pane') { !screen.match?(/M1\s+·\s+codex/) }

  # 4. Narrow terminal, the question panel still open on the right: keep the end of the long
  # title, and its tip still shows.
  tmux('resize-window', '-t', 'rt', '-x', '80', '-y', '80')
  cut = until_true('long title not cut at its start') do
    found = reply_rows(screen).find { |_, text| text.start_with?('…') && long.end_with?(text.delete_prefix('…')) }
    found if found && found[1].length > 3
  end
  fail('the question panel closed before the narrow checks') unless panel_open?
  hover(3, cut[0] + 1)
  until_true('hovering the cut title did not show its whole name') { screen.include?("接口 / #{long}") }
  puts "PASS narrow: with the question panel open the long title reads #{cut[1].inspect} and its tip " \
       'shows the whole name'
  # There the list is 22 columns: the tabs take their compact names, each whole (never "Progr").
  lines = screen.lines
  at = lines.index { |l| l.match?(HEADER) } or fail('no reply header in the narrow terminal')
  width = lines[at - 1][/\A─+/].to_s.length
  head_cells = lines[at][0, width].rstrip
  fail("the narrow list is #{width} columns, not 22") unless width == 22
  fail("a tab label is cut in the 22-column header: #{head_cells.inspect}") unless
    head_cells.match?(/\AReplies \d+│Prog│Docs( \d+)?\z/)
  puts "PASS compact tabs: the 22-column header reads #{head_cells.inspect}"
  hover(79, 1)
  until_true('the narrow tip stayed') { !screen.include?("接口 / #{long}") }

  # 5. M2's tab: no room for its whole intent name, so it is cut with "…" and its tip names it.
  caption = "M2 · #{intent}"
  frame = screen
  tab = m_tab_row(frame) or fail('no M1 tab row in the narrow terminal')
  tab_cells = left(frame.lines[tab])
  m2 = tab_cells.match(/\[\S (M[^\]\s]*…) ›\]/) or fail("M2's tab is not cut with …: #{tab_cells.inspect}")
  fail('the whole M2 name shows before hovering') if screen.include?(caption)
  hover(m2.begin(1) + 1, tab + 1)
  until_true("hovering M2's tab did not show #{caption.inspect}") do
    screen.lines.any? { |l| l.include?("│ #{caption} │") }
  end
  hover(79, 1)
  until_true('the M2 tip stayed') { !screen.include?(caption) }
  puts "PASS tab: #{tab_cells.strip.inspect}, hovering #{m2[1].inspect} shows #{caption.inspect}"

  # 6. Progress: the intent heading is cut with "…" in the narrow column and its tip names it.
  header = screen.lines.index { |l| l.match?(HEADER) } or fail('no reply header')
  head_cells = screen.lines[header]
  click(head_cells[0, head_cells.index('│')].length + 3, header + 1)
  heading = until_true('no cut intent heading in Progress') do
    lines = screen.lines
    at = lines.index { |l| left(l).strip.match?(/\Adark-mode-\S*…\z/) }
    [at, left(lines[at]).strip] if at
  end
  fail('the whole intent shows before hovering') if screen.lines.any? { |l| l.include?(intent) }
  hover(2, heading[0] + 1)
  until_true('hovering the intent heading did not show its name') { screen.include?("│ #{intent} │") }
  puts "PASS progress: the heading reads #{heading[1].inspect}, its tip #{intent.inspect}"
  hover(79, 1)
  click(2, header + 1)
  until_true('Awaiting reply did not come back') { screen.include?('Question [detail]') }

  # 7. Narrow column without the panel (28 columns): d1's row has room for "d1 → blocks c1" only
  # by squeezing "Question [detail]"; the marker stays whole and the right text is cut instead.
  bar = screen.lines.index { |l| l.include?('[×]') } or fail('no panel bar with [×]')
  line = screen.lines[bar]
  click(line[0, line.index('[×]')].each_char.sum { |c| c.ord > 0x2E80 ? 2 : 1 } + 2, bar + 1)
  until_true('the question panel did not close') { !panel_open? }
  detail_line = until_true('no d1 question line') do
    screen.lines.map { |l| left(l) }.find { |l| l.include?('Question [detail]') && l.include?('d1') }
  end
  fail("[detail] squeezed or the right text not cut: #{detail_line.inspect}") unless
    detail_line.match?(/Question \[detail\]\s+d1 → \S*…/)
  puts "PASS marker: the narrow d1 row reads #{detail_line.strip.inspect}"

  # 8. Nothing to show: no reply area and no divider above the M tab row (a fresh store without
  # questions, document changes or changes).
  tmux('kill-session', '-t', 'rt')
  quiet = File.join(root, 'quiet', 'store.json')
  FileUtils.mkdir_p(File.dirname(quiet), mode: 0o700)
  File.write(quiet, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                     nmk_defaults: {agent: 'codex'},
                     workspaces: [{path: workspace, agent_kind: 'codex',
                                   nmk: {enabled: true, managers: {m1: 'M1'}}}]}.to_json)
  quiet_env = env.map { |arg| arg.start_with?('GSDV_STORE_PATH=') ? "GSDV_STORE_PATH=#{quiet}" : arg }
  tmux('new-session', '-d', '-x', '200', '-y', '80', '-c', workspace, '-s', 'rt',
       "exec #{Shellwords.join([*quiet_env, binary, 'tui', '--fps', '30'])}")
  until_true('NMK view without pending items did not open') do
    text = screen
    tmux('send-keys', '-t', 'rt:0.0', 'F8') if text.include?('[Ctrl+Q]') && !m_tab_row(text)
    sleep 0.5 unless m_tab_row(text)
    m_tab_row(text)
  end
  sleep 1
  frame = screen
  tab = m_tab_row(frame) or fail('no M1 tab row with nothing pending')
  fail('a reply area shows with nothing to show') if frame.include?('Awaiting reply')
  above = frame.lines[0...tab].count { |line| rule?(left(line)) }
  fail("#{above} rule rows above the M tab row with nothing pending") unless above.zero?
  puts "PASS nothing to show: no reply area and no divider above \"#{left(frame.lines[tab]).strip}\" (row #{tab + 1})"
ensure
  system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL)
  FileUtils.rm_rf(@tmp)
end
RUBY
