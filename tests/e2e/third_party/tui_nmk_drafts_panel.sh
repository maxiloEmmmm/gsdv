#!/bin/sh
# The pending (draft) panel above an N's terminal and the drafts Live Panel in the TUI, in
# Chinese, like a real run: ten Ns await the user (five step Ns with an M question each, a
# handoff to Bravo, the workspace N with two requests: a long one from step
# 「移植种子、磁力链接与 NAS 分享下载」 and a short one from Charlie; Golf with a delivery, Hotel
# with a `--user` hold, India with only a draft). The workspace N, prepared by
# gsdv while the user was away, answers both in an unattended turn, so its answers are drafts
# for `done`, each with the N's line for the user (`--for-user`).
# Private tmux server, stub providers (nmk_provider.rb), isolated HOME / GSDV_STORE_PATH.
#
# Proves (each prints PASS; every screen is printed as OBSERVED before it is checked):
# refuse  A draft without --for-user is refused and names --for-user; one over 120 characters is
#         refused with its length; nothing is drafted.
# For each terminal size (139x69, the user's; 100x30, a small one) and each way in (clicking the
# N's row in the 「待确认」 list, clicking `>_` after it in the tree):
# title   The N pane's title row says 「待发出 2 项 · 输入 done」 next to the N's name.
# panel   The panel heading, then per draft its title 「1. 回答 dN → 移植种子…」 (action and
#         receiver), 「给你：<the N's line>」 and, when there is room, 「↳ 来自：… 请求：…」.
# frame   The panel has its own background and a rule row closes it: the N's terminal starts
#         below the rule and still gets rows (its first stub line is on screen).
# At 139x69 only:
# detail  Clicking the second draft opens the drafts Live Panel docked right, scrolled to it (the
#         first draft's heading is above the view); clicking the first, then wheeling down the
#         panel, reaches the end of its long original text, whose paragraphs and list items
#         keep their own lines.
# handoff Bravo's pane shows its pending handoff once, as a line 「交接 Bravo：…」.
# kinds   Each kind word is drawn in its own color and the rest of its row is not (read from
#         `capture-pane -e`): in the 「待确认」 list 问题 / 请求 blue, 交接 amber, 待验收 green,
#         阻塞 rose, 待发出 violet, the rest muted (the open N's selected row too); above an N's
#         terminal the current 请求 line (rest gold), the title hint and panel heading 待发出
#         (rest gold), Hotel's heading 已阻塞 (rest gold), Bravo's 交接 line (rest white).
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
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')
require File.expand_path('tests/e2e/fixtures/sgr_cells.rb')

# Kind word inks (the dark palette tokens) and the inks around them.
KIND = {'问题' => [96, 165, 250], '请求' => [96, 165, 250], '交接' => [245, 184, 75], '待验收' => [52, 211, 153],
        '阻塞' => [251, 113, 133], '已阻塞' => [251, 113, 133], '待发出' => [167, 139, 250]}.freeze
MUTED = [151, 166, 184].freeze
GOLD = [232, 179, 57].freeze
TEXT = [216, 225, 237].freeze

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

# Wheel down (dy > 0) or up at 1-based cell (x, y), `times` notches. Example: wheel(120, 30, 5).
def wheel(x, y, times)
  code = times.positive? ? 65 : 64
  times.abs.times { tmux('send-keys', '-l', '-t', @pane, "\e[<#{code};#{x};#{y}M") }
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
# Example: in_turn('n-ws', ['answer', 'd6', 'x', '--for-user', 'y']) -> {"status"=>0, "out"=>"…"}.
def in_turn(id, args)
  ran = prefix(id) + '.ran'
  File.delete(ran) if File.exist?(ran)
  publish_trigger(prefix(id) + '.run', args.to_json)
  until_true("#{id} did not run #{args.first}") { JSON.parse(File.read(ran)) if File.exist?(ran) }
end

# Run `gsdv nmk ARGS` as agent `id` outside a turn, exactly as given (no --for-user added).
# Example: raw_cli('n-ws', 'answer', 'd6', 'x') -> [status, stdout, stderr].
def raw_cli(id, *args)
  scope = JSON.parse(File.read(prefix(id) + '.json'))
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *args)
  [status.exitstatus, out, err]
end

# Rows of the 「待确认」 list: [row index, line] of the first line below its heading holding `text`.
# Example: awaiting_row(frame, 'seedhub') -> [40, "工作区 seedhub      1│…"].
def awaiting_row(frame, text)
  lines = frame.lines
  head = lines.index { |line| line.include?('待确认') } or return nil
  row = (head + 1...lines.size).find { |i| lines[i].split('│').first.to_s.include?(text) }
  row && [row, lines[row]]
end

# Open an N from the 「待确认」 list (wheel the list down until its row shows).
# Example: open_from_list('seedhub') -> the N pane is open.
def open_from_list(text)
  frame = until_true("the #{text} row in 待确认") do
    now = screen
    found = awaiting_row(now, text)
    next [now, found] if found
    head = now.lines.index { |line| line.include?('待确认') }
    wheel(3, head + 3, 1) if head
    sleep 0.2
    nil
  end
  _, (row, line) = frame
  click(column(line, text) + 2, row + 1)
end

# Open the workspace N by clicking the `>_` after its name in the tree. Example: open_from_tree.
def open_from_tree
  pattern = /seedhub[^│]*>_/
  frame = until_true('no >_ after the workspace N in the tree') { text = screen; text if text.match?(pattern) }
  row = frame.lines.index { |line| line.match?(pattern) }
  line = frame.lines[row]
  click(column(line, line[line.index('>_', line.index('seedhub'))..]) + 1, row + 1)
end

# The text of a `capture-pane -e` row. Example: plain("\e[1mab") -> "ab".
def plain(row)
  SgrCells.cells(row).map(&:char).join
end

# Check that `word` at character `from` of a `capture-pane -e` row is drawn in its kind's ink and
# that the rest of the row segment (up to the next "│") is not, starting in `rest_ink`; prints the
# escape codes around it. Example: kind_ink('list 阻塞', row, '阻塞', MUTED, 0).
def kind_ink(label, row, word, rest_ink, from)
  found = SgrCells.word_inks(row, word, from) or fail("#{label}: no 「#{word}」 in #{plain(row).inspect}")
  want = KIND.fetch(word)
  fail("#{label}: 「#{word}」 drawn in #{found[:word].uniq}, not #{want}: #{found[:raw].inspect}") unless found[:word].all?(want)
  fail("#{label}: the rest of the row takes #{word}'s color: #{found[:raw].inspect}") if found[:rest].include?(want)
  fail("#{label}: the rest starts in #{found[:rest].first.inspect}, not #{rest_ink}: #{found[:raw].inspect}") unless found[:rest].first == rest_ink
  puts "PASS #{label}: 「#{word}」 #{want}, rest #{rest_ink}  SGR #{found[:raw].inspect}"
end

# The 「待确认」 detail row starting with `word` (wheeling the list down from its top until it
# shows), as a raw `capture-pane -e` row; the list is back at its top afterwards.
# Example: list_row('阻塞') -> "\e[…m阻塞  c7 …".
def list_row(word)
  head = screen.lines.index { |line| line.include?('待确认') } or fail('no 待确认 list')
  wheel(3, head + 3, -20)
  found = until_true("no 「#{word}」 row in 待确认") do
    rows = screen(@pane, '-e').lines
    row = rows.find { |raw| plain(raw).split('│', 2).first.to_s.start_with?(word) }
    wheel(3, head + 3, 1) unless row
    sleep 0.2 unless row
    row
  end
  wheel(3, head + 3, -20)
  found
end

# Close the open N pane (F7) and wait until it is gone. Example: close_pane.
def close_pane
  tmux('send-keys', '-t', @pane, 'F7')
  until_true('the N pane did not close') { !screen.include?('[F7 Back]') }
end

# Check one open N pane: print it, then the title hint, the panel and its frame.
# Example: check('139x69 list') -> the row of the first draft's title.
def check(label)
  frame = until_true("#{label}: the panel heading") { text = screen; text if text.include?('[F7 Back]') && text.include?('待发出 · 输入 done 按此顺序执行 2 项') }
  # Let the terminal's first frame land below the panel.
  frame = (Timeout.timeout(20) { loop { text = screen; break text if text.include?(@stub_line); sleep 0.1 } } rescue frame)
  puts "OBSERVED #{label}:\n#{frame.lines.map(&:rstrip).join("\n")}"
  lines = frame.lines
  title = lines.index { |line| line.include?('[F7 Back]') }
  fail("#{label}: the title row lacks the pending hint: #{lines[title]}") unless lines[title].include?('待发出 2 项 · 输入 done')
  puts "PASS #{label} title: #{lines[title].strip}"
  heading = lines.index { |line| line.include?('待发出 · 输入 done 按此顺序执行 2 项') }
  fail("#{label}: the heading is not under the title row") unless heading > title
  first = lines[heading + 1].to_s
  fail("#{label}: the first draft's title is not 「1. 回答 d6 → 移植…」: #{first}") unless first.include?('1. 回答 d6 → 移植种子')
  words = lines[heading + 2].to_s
  fail("#{label}: no 给你 line under the title: #{words}") unless words.include?("给你：#{@for_user[0, 8]}")
  puts "PASS #{label} panel: #{lines[heading].strip} / #{first.strip} / #{words.strip}"
  origin = lines[heading + 3].to_s
  if origin.include?('↳')
    fail("#{label}: the origin line is not the request: #{origin}") unless origin.include?('↳ 来自：移植种子') && origin.include?('请求：用户已同意')
    puts "PASS #{label} origin: #{origin.strip}"
  end
  rule = (heading + 1...lines.size).find { |i| lines[i].include?('────────') }
  fail("#{label}: no rule closes the panel") unless rule
  stub = lines.index { |line| line.include?(@stub_line) }
  fail("#{label}: the N terminal has no rows under the panel (stub line at #{stub.inspect}, rule #{rule})") unless stub && stub > rule
  raw = screen(@pane, '-e').lines
  colored = raw[heading + 1].to_s
  fail("#{label}: the panel has no background of its own") unless colored.include?('48;2;24;31;42')
  puts "PASS #{label} frame: rule at row #{rule}, terminal from row #{stub}"
  # kinds: the hint, the heading, the current item line and the open N's selected list row.
  kind_ink("#{label} hint", raw[title], '待发出', GOLD, plain(raw[title]).rindex('待发出 2 项'))
  kind_ink("#{label} heading", raw[heading], '待发出', GOLD, plain(raw[heading]).rindex('待发出 · 输入'))
  # Opened from the list, the N is the reply pane: its current question shows above it.
  if label.end_with?('list')
    current = raw.find { |row| (at = plain(row).rindex('请求 d6')) && at > plain(row).index('│').to_i } or
      fail("#{label}: no current 请求 d6 line")
    kind_ink("#{label} current item", current, '请求', GOLD, plain(current).rindex('请求 d6'))
  end
  row, = awaiting_row(frame, 'seedhub')
  kind_ink("#{label} selected list row", raw[row + 1], '请求', MUTED, 0) if row && raw[row + 1]
  heading + 1
end

binary = File.expand_path(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
@tmp = Dir.mktmpdir('gdp', '/tmp')
@socket = "gsdv-drafts-panel-#{Process.pid}"
@pane = 'dp:0.0'
@binary = binary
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
  steps = { 'aaaaaa' => seed, 'bbbbbb' => 'Bravo', 'cccccc' => 'Charlie', 'dddddd' => 'Delta', 'eeeeee' => 'Echo', 'ffffff' => 'Foxtrot',
            'gggggg' => 'Golf', 'hhhhhh' => 'Hotel', 'iiiiii' => 'India' }
  section = ->(id, name) { "## [ ]#{id} #{name}\n\n#{name} 的行为。\n\n### 需要验证如下\n#### #{name} case {#c#{id[0]}01}\n" }
  File.write(File.join(project, 't001.task-flow.md'), "# Flow\n\n流程任务。\n\n#{steps.map { |id, name| section.(id, name) }.join("\n")}")
  git(workspace, 'init', '-q', '-b', 'main')
  git(workspace, 'add', '-A')
  git(workspace, 'commit', '-q', '-m', 'base')
  n = steps.keys.to_h { |id| [id, "n-root-r001-p001-t001-#{id}"] }
  # Five step Ns each hold an M question on their own change; two steps ask the workspace N.
  owners = %w[bbbbbb cccccc dddddd eeeeee ffffff].each_with_index.to_h { |id, i| ["c#{i + 1}", n[id]] }
  changes = owners.to_h { |id, source| [id, {source_n: source, manager: 'm1', kind: 'development', text: "#{id} work", workers: [], results: {}, reviews: []}] }
  decisions = owners.each_with_index.to_h do |(change, source), i|
    ["d#{i + 1}", {source_n: source, manager: 'm1', change_id: change, question: "#{change} 的超时取多少？", answer: nil}]
  end
  question = "用户已同意转请工作区协调：移植种子、磁力链接与 NAS 分享下载需要一台能长时间运行下载的测试机，" \
             "并需要确认 NAS 分享目录的归属与账号。\n\n请工作区 N 明确：① 哪台测试机用于下载；② NAS 分享账号归谁；③ 失败时如何回报。"
  decisions['d6'] = {source_n: 'n-ws', manager: n['aaaaaa'], change_id: '', question: question, answer: nil, kind: 'request'}
  decisions['d7'] = {source_n: 'n-ws', manager: n['cccccc'], change_id: '', question: 'Charlie 要一个只读的共享目录', answer: nil, kind: 'request'}
  handoff = {id: 4242, from: 'n-ws', text: "背景：Bravo 负责导出\n下一步和用户定验收", at: (Time.now.to_f * 1000).to_i, created: false}
  now = (Time.now.to_f * 1000).to_i
  # Golf awaits a delivery, Hotel a `--user` hold, India only a draft (kinds).
  changes['c6'] = {source_n: n['gggggg'], manager: 'm1', kind: 'development', text: 'c6 work', workers: [], results: {},
                   reviews: [{round: 1, summary: '导出按钮已完成', results: {}, status: 'pending', at: now}]}
  changes['c7'] = {source_n: n['hhhhhh'], manager: 'm1', kind: 'development', text: 'c7 work', workers: [], results: {}, reviews: [],
                   blocks: [{id: 7, action: {work: {agent: 'm1'}}, reason: '等用户确认测试机', since: now}]}
  drafts = {n['iiiiii'] => [{id: 1, action: {Notify: {text: '导出接口改了', to: []}}, at: now, for_user: '通知下层导出接口改了'}]}
  nmk = {enabled: true, managers: {m1: 'M1'}, changes: changes, decisions: decisions, handoffs: {n['bbbbbb'] => [handoff]},
         drafts: drafts}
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
  tmux('send-keys', '-t', @pane, 'Home')

  # The workspace N, prepared while the user is away, gets both requests.
  until_true('the workspace N was not prepared', 90) { digests('n-ws').any? { |digest| digest.include?('d6') } }
  # refuse: without --for-user, and with one over 120 characters.
  status, out, err = raw_cli('n-ws', 'answer', 'd6', 'x')
  fail("an answer without --for-user was not refused: #{status} #{out} #{err}") unless status == 1 && err.include?('--for-user')
  long = '说明' * 61
  status2, _, err2 = raw_cli('n-ws', 'answer', 'd6', 'x', '--for-user', long)
  fail("a 122-character --for-user was not refused: #{status2} #{err2}") unless status2 == 1 && err2.include?('122 字')
  fail("a refused command drafted: #{ledger['drafts']}") unless ledger.dig('drafts', 'n-ws').to_a.empty?
  puts "PASS refuse: #{err.strip[0, 90]}… / #{err2.strip[0, 60]}…"

  paragraphs = (1..40).map { |i| "第 #{i} 段：测试机 nas-lab-02 的第 #{i} 项安排，按测试需要自主操作，失败时不得处理该名称或其他账号。" }
  @answer = "测试机 nas-lab-02 专用于下载；NAS 分享账号归 seedhub 测试组。\n\n#{paragraphs.join("\n\n")}\n\n回报方式：\n- 下载失败：在本 step 的回复里贴日志\n- 归属不清：先停下问用户"
  @for_user = '同意用 nas-lab-02 下载，NAS 账号归测试组，失败先停下问你'
  ran = in_turn('n-ws', ['answer', 'd6', @answer, '--for-user', @for_user])
  reply = (JSON.parse(ran['out']) rescue {})
  fail("the unattended answer did not become a draft: #{ran}") unless ran['status'].zero? && reply['pending'] == true
  fail("the draft line is not 「<action> → <receiver>：<给你>」: #{reply['draft']}") unless reply['draft'] == "回答 d6 → #{seed}：#{@for_user}"
  ran = in_turn('n-ws', ['answer', 'd7', '用 /srv/share/ro，只读', '--for-user', '给 Charlie 一个只读共享目录'])
  fail("the second answer did not become a draft: #{ran}") unless ran['status'].zero?
  until_true("the drafts are not in the ledger: #{ledger['drafts']}") { ledger.dig('drafts', 'n-ws').to_a.size == 2 }
  puts "PASS draft: #{reply['draft']}"
  @stub_line = 'native session'

  # kinds: every kind word in the 「待确认」 list in its color, the rest of its row muted.
  %w[问题 请求 交接 待验收 阻塞 待发出].each { |word| kind_ink("list #{word}", list_row(word), word, MUTED, 0) }

  [[139, 69], [100, 30]].each do |width, height|
    tmux('resize-window', '-t', 'dp', '-x', width.to_s, '-y', height.to_s)
    until_true("resize to #{width}x#{height}") { screen.lines.size == height }
    sleep 0.5
    open_from_list('seedhub')
    first_row = check("#{width}x#{height} list")
    if width == 139
      # detail: the second draft's title opens the drafts panel scrolled to it.
      lines = screen.lines
      second = lines.index { |line| line.include?('2. 回答 d7 → Charlie') } or fail('no second draft row')
      click(column(lines[second], '2. 回答 d7') + 3, second + 1)
      frame = until_true('the drafts panel did not open') { text = screen; text if text.include?('待发出 · 工作区') }
      frame = (Timeout.timeout(5) { loop { text = screen; break text if text.include?('给你：给 Charlie'); sleep 0.1 } } rescue frame)
      puts "OBSERVED 139x69 drafts panel (clicked draft 2):\n#{frame.lines.map(&:rstrip).join("\n")}"
      panel_x = column(frame.lines.find { |line| line.include?('待发出 · 工作区') }, '待发出 · 工作区')
      in_panel = ->(text, needle) { text.lines.any? { |line| line.include?(needle) && column(line, needle) >= panel_x - 2 } }
      fail('the panel is not scrolled to draft 2') unless in_panel.(frame, '2. 回答 d7 → Charlie') && !in_panel.(frame, '1. 回答 d6 →')
      puts 'PASS detail scroll: the drafts panel shows draft 2 at the top, draft 1 above the view'
      # The first draft, then wheel to the end of its original text.
      lines = screen.lines
      row = lines.index { |line| line.include?('1. 回答 d6 → 移植') && column(line, '1. 回答 d6') < panel_x - 2 } or fail('no first draft row')
      click(column(lines[row], '1. 回答 d6') + 3, row + 1)
      until_true('the panel did not scroll to draft 1') { text = screen; in_panel.(text, '1. 回答 d6 →') && in_panel.(text, '给你：同意用') }
      top = screen
      puts "OBSERVED 139x69 drafts panel (clicked draft 1):\n#{top.lines.map(&:rstrip).join("\n")}"
      fail('the original is not headed with its length') unless in_panel.(top, '发给对方的原文（')
      body_row = top.lines.index { |line| in_panel.(line, '给你：同意用') }
      end_frame = nil
      30.times do
        text = screen
        if in_panel.(text, '归属不清：先停下问用户')
          end_frame = text
          break
        end
        wheel(panel_x + 4, body_row + 4, 3)
        sleep 0.15
      end
      fail('wheeling never reached the end of the long draft') unless end_frame
      puts "OBSERVED 139x69 drafts panel (end of draft 1):\n#{end_frame.lines.map(&:rstrip).join("\n")}"
      # Each paragraph and list item starts its own row in the panel (after its left edge).
      starts = ->(needle) { end_frame.lines.any? { |line| in_panel.(line, needle) && line[line.index(needle) - 2, 2].to_s.match?(/\A[│ •]*\s*\z/) } }
      kept = ['第 40 段', '回报方式：', '下载失败：在本 step', '归属不清：先停下问用户'].all? { |needle| starts.(needle) }
      fail("paragraphs or list items lost their own lines") unless kept
      puts 'PASS detail end: wheeling the panel reaches 「归属不清：先停下问用户」; paragraphs and list items keep their lines'
      # The docked panel takes its own columns: the N pane's title row keeps its hint and close.
      header = end_frame.lines.find { |line| line.include?('○ seedhub') }.to_s
      fail("the docked panel covers the N pane's title row: #{header}") unless header.include?('待发出 2 项 · 输入 done') && header.include?('[F7 Back]') && column(header, '[F7 Back]') < panel_x
      puts "PASS detail dock: the N pane beside the panel keeps 「待发出 2 项 · 输入 done [F7 Back]」"
      # Close the drafts panel (its [×]) for the other checks.
      bar = end_frame.lines.index { |line| line.include?('待发出 · 工作区') }
      click(column(end_frame.lines[bar], '[×]') + 2, bar + 1)
      until_true('the drafts panel did not close') { !screen.include?('待发出 · 工作区 seedhu') }
    end
    close_pane
    open_from_tree
    check("#{width}x#{height} tree")
    close_pane
  end

  # handoff: Bravo's pane shows its pending handoff as a line.
  tmux('resize-window', '-t', 'dp', '-x', '139', '-y', '69')
  until_true('resize back') { screen.lines.size == 69 }
  open_from_list('Bravo')
  frame = until_true('Bravo pane with its handoff line') { text = screen; text if text.include?('[F7 Back]') && text.include?('交接 Bravo：背景：Bravo 负责导出') }
  puts "OBSERVED 139x69 Bravo:\n#{frame.lines.first(8).map(&:rstrip).join("\n")}"
  pane_x = column(frame.lines.find { |line| line.include?('[F7 Back]') }, '○ Bravo')
  shown = frame.lines.count { |line| line.include?('交接 Bravo：背景') && column(line, '交接 Bravo：背景') >= pane_x }
  fail("the handoff line shows #{shown} times in Bravo's pane") unless shown == 1
  puts 'PASS handoff: Bravo\'s pane shows 「交接 Bravo：背景：Bravo 负责导出」 once above its terminal'
  line = screen(@pane, '-e').lines.find { |row| (at = plain(row).rindex('交接 Bravo：背景')) && at > plain(row).index('│').to_i } or
    fail('no handoff line in Bravo\'s pane')
  kind_ink('Bravo pane handoff', line, '交接', TEXT, plain(line).rindex('交接 Bravo：背景'))
  close_pane

  # kinds: Hotel's hold list heading 已阻塞 in the hold color; its hold row stays plain.
  open_from_list('Hotel')
  until_true('Hotel pane with its hold heading') { text = screen; text.include?('[F7 Back]') && text.include?('已阻塞 · 点继续或输入 done 重试 1 项') }
  row = screen(@pane, '-e').lines.find { |raw| plain(raw).include?('已阻塞 · 点继续') }
  kind_ink('Hotel pane heading', row, '已阻塞', GOLD, plain(row).rindex('已阻塞 · 点继续'))
ensure
  system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL)
  FileUtils.rm_rf(@tmp)
end
RUBY
