#!/bin/sh
# NMK 阻塞项的等待流：M 的 `block CHANGE REASON [--worker K] (--wait ID... | --user)` 与 K 的 `depend`
# 在真实 TUI、私有 tmux server、隔离 HOME / GSDV_STORE_PATH 与桩 provider（nmk_provider.rb）下逐个转移论证。
#
# 夹具：仓库 demo-ui（main），task「功能」四个 step：组件甲（c1，K 甲）、组件乙（c2，K 乙）、入口（c3，K 入口）、
# 合包（c4..c10，合包 N 依次提交）：c4 手动出口、c5 用户阻塞、c6 混合等待（K）、c7 depend（K）、c8 等撤回的
# 决策、c9 M 自己的两目标阻塞（原因里写了别的变更号）、c10 重新 block。
#
# 每一行打印 OBSERVED 与证据，再和 EXPECT 表比较（PASS rN）：
# r1  block c3 --worker K --wait c1 --wait c2：两个都记下；不在回复列表；没有为它预备启动入口 N；K 卡片显示等待。
# r2  c1 合入：仍挡着，标签「（还剩 c2）」，谁也没收到放行消息（journal wait_done），仍不是待处理项。
# r3  c2 合入：自动放行；K 恢复（让出过 worktree 的拿回 worktree，通知带重建说明）；M 收到放行；阻塞项消失。
# r4  c6 等 c2 与决策 d1：d1 先答复（plan_answers 当时记下），c2 合入时放行，K 的放行通知带 d1 的答复。
# r5  c8 等 c1 与决策 d2：c1 合入后 d2 被撤回 = 定下，最后一个目标，放行（M 收到「d2 已撤回」）。
# r6  拒绝：不带 --wait / --user、--wait K 号（提示它的变更）、--wait 与 --user 同时、--wait 已合入的变更，都被拒且不存；
#     REASON 里出现的编号不成为目标（c9 的原因写了 c10，只等 --wait 的 c1、c2）。
# r7  重新 block 整体替换：c10 --wait c1 -> --user（变成待处理项「需要你」）-> --wait c2（又是等待项，c1 合入不碰它），
#     c2 合入时放行（单目标对照）。
# r8  depend c1、depend c2、depend c1：一个列表两项；c1 后还剩 c2，c2 后放行。
# r9  M 自己的阻塞（不带 --worker）等 c1、c2：两者都合入后放行 M。
# r10 c1 合入后重启 gsdv：列表原样持久化（各剩一项）；重启后 c2 合入照常放行（c4 也在其中）。
# r11 等用户的事项只有一个来源：合包 N 的回复面板（TUI 终端上方的阻塞列表）列出 --user 阻塞 c5 与 [Continue]，
#     不列等 c2 的 c4（没有 [Continue]）；N 的 `show` 的 awaiting_user 恰好是回复列表里它的事项
#     （决策 d1、d2，阻塞项 c5，草稿 amend c6；条数等于回复标签上的计数），不含 c4。
# r12 --user 阻塞（c5）：在回复列表里，标签「c5 m1 需要你：…」，点 [Continue] 放行，M 收到用户放行。
# r13 旧格式（waits_for 为单个对象）的 store：gsdv 报 store 不可读，不覆盖文件。
# r14 N 改 step 时 spec edit 的 note：K 还被挡着时 d1 的答复「将随放行到 K」，放行后「已经到 K」。
# r15 N 预备启动：没被打开过的 N 唯一的事项是等待项时不启动；同一个 N 有 --user 阻塞时 gsdv 为它预备启动。
# r16 交付 c2 时，组件乙 N 的 `show` 的 awaiting_user 是它的待验收（review c2）。
# r17 重启：gsdv 停着时台账里多了一条 --user 阻塞（入口 N 唯一的事项）；重启后 gsdv 为入口 N 预备启动，
#     它的 digest 里恰好一次带这条阻塞的说明（与在线投递同一文本：标签 + 「It is in your pending list」）。
# 台账只存给阻塞项的全部目标（waits_for 不缩短）；还剩哪些按台账算（脚本里的 left 同样算）。
# NMK_BW_KEEP=1 失败时保留现场。示例：sh tests/e2e/third_party/nmk_block_wait.sh [gsdv 二进制]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require File.expand_path('tests/e2e/fixtures/nmk_for_user.rb')
require 'shellwords'
require 'timeout'
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require 'digest'

# 每一行的期望。键是该行观察到的事实。示例：EXPECT[:r1][:stored] -> [{'change'=>'c1'}, {'change'=>'c2'}]。
EXPECT = {
  r1: {stored: [{'change' => 'c1'}, {'change' => 'c2'}], reply_waits_for: [{'change' => 'c1'}, {'change' => 'c2'}],
       in_reply_list: false, entry_n_prepared: false, k_card: true},
  r2: {stored: [{'change' => 'c1'}, {'change' => 'c2'}], left: [{'change' => 'c2'}], label_left: true, release_mail: 0, wait_done: true, in_reply_list: false},
  r3: {released: true, auto_continue: true, k_note: true, rebuild_note: true, worktree_back: true, m_note: true},
  r4: {left_after_answer: [{'change' => 'c2'}], answer_recorded: true, released: true, k_note_answer: true},
  r5: {left_after_c1: [{'decision' => 'd2'}], released_on_withdraw: true, m_note_withdrawn: true},
  r6: {free_text: true, k_hint: true, both: true, landed: true, nothing_stored: true, reason_ids_ignored: true},
  r7: {user_pending: true, user_label: true, back_to_wait: [{'change' => 'c2'}], untouched_by_c1: true, released: true},
  r8: {after_three: [{'change' => 'c1'}, {'change' => 'c2'}], after_c1: [{'change' => 'c2'}], released: true},
  r9: {left_after_c1: [{'change' => 'c2'}], released: true, m_note: true},
  r10: {persisted: true, released_after_restart: true},
  r11: {user_hold_listed_with_continue: true, waiting_hold_listed: false,
        awaiting_kinds: %w[decision decision hold draft], awaiting_ids_start: %w[d1 d2], hold_change: 'c5',
        waiting_in_awaiting: false, count_matches_reply_tab: true},
  r12: {in_reply_list: true, label: true, released: true, m_note: true},
  r13: {banner: true, file_kept: true},
  r14: {held_says_coming: true, released_says_arrived: true},
  r15: {waiting_only_prepared: false, user_block_prepared: true, waiting_still_held: true},
  r16: {awaiting: [['review', 'c2']]},
  r17: {prepared: true, notice_once: true, same_text_as_online: true},
}.freeze

# 打印屏幕并结束（NMK_BW_KEEP=1 时保留 tmux 与临时目录）。示例：fail('x')。
def fail(message)
  screen = (TmuxCapture.capture(@socket, 'nmk:0.0') rescue '')
  @keep = ENV['NMK_BW_KEEP'] == '1'
  warn "kept: socket #{@socket}, dir #{@tmp}" if @keep
  abort "FAIL: #{message}\nscreen:\n#{screen}"
end

# 打印一行的观察结果与证据，并与 EXPECT 表比较。示例：judge(:r1, {stored: […]}, ['reply: …'])。
def judge(row, facts, evidence)
  puts "OBSERVED #{row}: #{facts.to_json}"
  evidence.each { |line| puts "  #{line}" }
  want = EXPECT.fetch(row)
  diff = want.reject { |key, value| facts[key] == value }
  fail("#{row} differs: want #{diff.to_json}, got #{facts.slice(*diff.keys).to_json}") unless diff.empty?
  puts "PASS #{row}"
end

# 轮询直到块返回真值；超时打印屏幕。示例：until_true('x') { File.exist?(path) }。
def until_true(label, seconds = 30)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  fail("timed out: #{label}")
end

# 只对私有 tmux server 发命令。示例：tmux('send-keys', '-t', 'nmk:0.0', 'F7')。
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# 一个字符串在终端里占的列数（宽字符 2 列）。示例：column('中a', 'a') -> 2。
def column(line, text)
  line[0, line.index(text)].each_char.sum do |char|
    code = char.ord
    code.between?(0x1100, 0x115F) || code.between?(0x2E80, 0xA4CF) || code.between?(0xAC00, 0xD7A3) ||
      code.between?(0xF900, 0xFAFF) || code.between?(0xFE30, 0xFE4F) || code.between?(0xFF00, 0xFF60) ? 2 : 1
  end
end

# 左键点屏幕上第 row 行、第 x 列（1 起）。示例：click_at(3, 10)。
def click_at(row, x)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
end

# 树上标签为 label 的一行（窄列里标题会被截断）：返回 [行号, 标签起始列, 行文本]。
# 示例：tree_row('入口') -> [5, 40, "… 入口 >_ Blocked c3"]。
def tree_row(label)
  prefixes = label.length.downto([2, label.length].min).map { |n| label[0, n] }
  until_true("#{label} not in the tree") do
    lines = screen.lines
    prefixes.lazy.filter_map do |prefix|
      pattern = /(?:\A|[\s│])#{Regexp.escape(prefix)}[^ │]* >_/
      row = lines.index { |line| line.match?(pattern) }
      next unless row
      start = lines[row].index(pattern)
      start += 1 unless lines[row][start..].start_with?(prefix)
      [row, column(lines[row], lines[row][start..]), lines[row]]
    end.first
  end
end

# 右键树上一行的标签并点菜单项。示例：row_menu('入口', 'Start agent')。
def row_menu(label, item)
  row, x, = tree_row(label)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<2;#{x + 2};#{row + 1}M\e[<2;#{x + 2};#{row + 1}m")
  entry = ->(line) { line.include?(item) && !line.include?("→ #{item}") }
  menu = until_true("menu lacks #{item}") { text = screen; text if text.lines.any?(&entry) }
  at = menu.lines.index(&entry)
  click_at(at, column(menu.lines[at], item) + item.length / 2 + 1)
end

# 打开树上一行的终端（点它后面的 `>_`）。示例：open_terminal('入口')。
def open_terminal(label)
  row, _, line = tree_row(label)
  click_at(row, column(line, line[line.index('>_', line.index(label[0, 2]))..]) + 1)
end

# 读私有台账。示例：registry['changes']['c3']。
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# fixture 文件前缀。示例：prefix('m1') + '.messages'。
def prefix(id)
  File.join(@log, Digest::SHA256.hexdigest(id))
end

# fixture 记录的 agent 环境（重启前删掉旧文件，这里等新进程写的）。示例：identity('m1') -> {GSDV_NMK_TOKEN: …}。
def identity(id)
  until_true("provider #{id} did not start") { JSON.parse(File.read(prefix(id) + '.json')) if File.size?(prefix(id) + '.json') }
end

# fixture 记录的、ID 以 -<suffix> 结尾的 agent 环境。示例：agent_ending('entr01') -> {GSDV_AGENT_ID: n-…-entr01}。
def agent_ending(suffix)
  until_true("agent -#{suffix} did not start") do
    Dir.glob(File.join(@log, '*.json')).filter_map { |f| JSON.parse(File.read(f)) rescue nil }
       .find { |env| env['GSDV_AGENT_ID'].to_s.end_with?("-#{suffix}") }
  end
end

# 工作区 journal。示例：journal.select { |row| row['ev'] == 'auto_continue' }。
def journal
  path = File.join(@nmk_dir, 'events.jsonl')
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# agent 收到的 digest（跨重启累积）。示例：digests('m1').last。
def digests(id)
  path = prefix(id) + '.messages'
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# 等一条含 text 的 digest。示例：received('k1', 'assignment c1')。
def received(id, text, seconds = 30)
  until_true("#{id} never received #{text.inspect}; got #{digests(id).last(3).inspect}", seconds) do
    digests(id).find { |digest| digest.include?(text) }
  end
end

# 以 NMK agent 身份跑 `gsdv nmk`，返回 (成功?, 解析后的 stdout 或 stderr)。示例：nmk(m1, 'show')。
def nmk(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkForUser.args(args))
  status.success? ? [true, JSON.parse(out)] : [false, err]
end

# 以 NMK agent 身份跑 `gsdv nmk`，失败即结束。示例：cli(m1, 'show')。
def cli(scope, *args)
  ok, out = nmk(scope, *args)
  fail("nmk #{args.join(' ')} as #{scope['GSDV_AGENT_ID']}: #{out}") unless ok
  out
end

# 在目录里跑 git（不读用户全局配置）。示例：git(dir, 'rev-parse', 'HEAD')。
def git(dir, *args)
  env = {'HOME' => @home, 'GIT_CONFIG_NOSYSTEM' => '1'}
  out, err, status = Open3.capture3(env, 'git', '-C', dir, *args)
  fail("git #{args.join(' ')} in #{dir}: #{err}") unless status.success?
  out
end

# 一个变更上 agent 的 Work 阻塞项。示例：work_block('c3', 'k3') -> {"waits_for" => […], "id" => 7313}。
def work_block(change, agent)
  registry.dig('changes', change, 'blocks').to_a.find { |block| block['action'] == {'work' => {'agent' => agent}} }
end

# 一个阻塞项还没完成的目标，按台账算（gsdv 只存给它的全部目标）：变更没合入、决策既没答复也没撤回。
# 示例：left({'waits_for' => [{'change' => 'c1'}, {'change' => 'c2'}]}) -> [{'change' => 'c2'}]（c1 已合入）。
def left(block)
  ledger = registry
  block.to_h['waits_for'].to_a.reject do |target|
    if target['change']
      ledger.dig('changes', target['change'], 'landed_at')
    else
      decision = ledger.dig('decisions', target['decision']).to_h
      decision['answer'] || decision['withdrawal_reason']
    end
  end
end

# N 用 spec edit 改自己 step 文档里的一段，返回 note 里某个变更的那一行。
# 示例：spec_note(pack, '合包的说明。', '合包的说明（一）。', 'c6') -> "c6（demo-ui）正由 k4 按 plan 0 …"。
def spec_note(n, old, new, change)
  files = [old, new].each_with_index.map do |text, i|
    path = File.join(@tmp, "spec-#{i}-#{Digest::SHA256.hexdigest(text)[0, 8]}.md")
    File.write(path, text)
    path
  end
  reply = cli(n, 'spec', 'edit', n.fetch('GSDV_AGENT_ID'), '--old-file', files[0], '--new-file', files[1])
  reply['note'].to_s.lines.find { |line| line.start_with?("#{change}（") }.to_s.strip
end

# 「Awaiting reply」列表里某个节点的标题行（节点名，或 `仓库 / … / 节点`，或截断后的 `…节点`，后跟计数）。
# 示例：reply_tab?("合包   3│…", '合包') -> true。
def reply_tab?(line, node)
  line.split('│').any? do |cell|
    title = cell.strip.sub(/\s+\d+\z/, '').sub(/\s+(?:waited|已等) .*\z/, '')
    next false if title == cell.strip
    title == node || title.end_with?(" / #{node}") || (title.start_with?('…') && node.end_with?(title.delete_prefix('…')))
  end
end

# 回复列表里这个节点的标签页上的计数（没有标签页时 nil）。示例：reply_count('合包') -> 4。
def reply_count(node)
  screen.lines.each do |line|
    line.split('│').each do |cell|
      title = cell.strip.sub(/\s+\d+\z/, '').sub(/\s+(?:waited|已等) .*\z/, '')
      next if title == cell.strip
      return cell.strip[/\d+\z/].to_i if title == node || title.end_with?(" / #{node}")
    end
  end
  nil
end

# 回复列表里有没有这个节点的标签页。示例：in_reply_list?('入口') -> false。
def in_reply_list?(node)
  screen.lines.any? { |line| reply_tab?(line, node) }
end

# 在 step N 的终端里说一句话，fixture 在这一轮（用户开启）里跑 `gsdv nmk submit development TEXT`。
# 示例：submit_in_turn('entr01', '入口', '入口外壳') -> "c3"。
def submit_in_turn(step, title, text)
  run = File.join(@log, "line-run-#{step}")
  File.write(run, ['submit', 'development', text].to_json)
  n = agent_ending(step).fetch('GSDV_AGENT_ID')
  File.delete(prefix(n) + '.ran') rescue nil
  open_terminal(title)
  sleep 0.5
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "提交开发：#{text}")
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  ran = until_true("#{title} submit did not run") { JSON.parse(File.read(prefix(n) + '.ran')) if File.size?(prefix(n) + '.ran') }
  File.delete(run)
  fail("#{title} submit: #{ran}") unless ran['status'].zero?
  tmux('send-keys', '-t', 'nmk:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
  JSON.parse(ran['out']).fetch('change_id')
end

# 让 agent 在自己的一轮里跑 `gsdv nmk ARGS`（之后它空闲：被挡且空闲的 K 才会让出 worktree）。
# 示例：turn('k3', %w[progress c3 外壳完成 --plan 0])。
def turn(id, args)
  File.delete(prefix(id) + '.ran') rescue nil
  publish_trigger(prefix(id) + '.run', args.to_json)
  ran = until_true("#{id} turn did not run") { JSON.parse(File.read(prefix(id) + '.ran')) if File.size?(prefix(id) + '.ran') }
  fail("#{id} #{args.first}: #{ran}") unless ran['status'].zero?
  sleep 1.5
end

# K 在自己的 worktree 里提交一个文件并交付，等门槛 Suite 通过、交付到 N。示例：deliver(k1, 'c1', 'a.txt', n)。
def deliver(k, change, file, n_id)
  tree = until_true("#{change}: no worktree") { registry.dig('worktrees', k.fetch('GSDV_AGENT_ID'), 'path') }
  File.write(File.join(tree, file), "#{change} work\n")
  git(tree, 'add', '--', file)
  git(tree, 'commit', '-q', '-m', "#{change} work")
  reply = cli(k, 'result', change, "#{change} 完成", '--plan', '0')
  fail("#{change} gate did not queue: #{reply}") unless reply['gate'] == 'queued'
  until_true("#{change} did not reach review", 60) { registry.dig('changes', change, 'reviews').to_a.any? }
end

# 点回复列表里某个 N 的标签页，打开它的回复面板。示例：open_reply('合包')。
def open_reply(tab)
  4.times do
    frame = until_true("reply tab #{tab}") { text = screen; text if text.lines.any? { |line| reply_tab?(line, tab) } }
    row = frame.lines.index { |line| reply_tab?(line, tab) }
    click_at(row, column(frame.lines[row], frame.lines[row][/\S/]) + 2)
    return if (Timeout.timeout(5) { sleep 0.1 until yield(screen); true } rescue false)
    tmux('send-keys', '-t', 'nmk:0.0', 'Escape')
  end
  fail("reply pane of #{tab} did not open")
end

# 在某个 N 的回复面板输入 done，等它的待发出项执行。示例：confirm_done('组件甲', 'n-…-alph01')。
def confirm_done(tab, n_id)
  open_reply(tab) { |text| text.include?('Pending · type done to send') }
  # Opening the tab starts an N that is not running; type only once its session is up.
  identity(n_id)
  sleep 1
  receipts = digests(n_id).count { |digest| digest.include?('[NMK done]') }
  tmux('send-keys', '-l', '-t', 'nmk:0.0', 'done')
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  until_true("#{n_id} did not apply the drafts") { registry.dig('drafts', n_id).to_a.empty? }
  until_true("#{n_id} did not get the done receipt") { digests(n_id).count { |digest| digest.include?('[NMK done]') } > receipts }
  tmux('send-keys', '-t', 'nmk:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
end

# 在打开的回复面板里点某个变更那一行的 [Continue]。示例：click_continue('c4 m1 ')。
def click_continue(label)
  frame = until_true("[Continue] for #{label}") do
    text = screen
    text if text.lines.any? { |line| line.include?(label) && line.include?('[Continue]') }
  end
  row = frame.lines.index { |line| line.include?(label) && line.include?('[Continue]') }
  click_at(row, column(frame.lines[row], '[Continue]') + 2)
end

# 用户打开一个 N 的终端再退回树：gsdv 为准备启动的 N 结束准备（用户来了），之后它才能 accept。
# 示例：user_opens('组件甲')。
def user_opens(title)
  open_terminal(title)
  until_true("#{title} terminal did not open") { screen.include?('[F7 Back]') }
  tmux('send-keys', '-t', 'nmk:0.0', 'F7')
  until_true("#{title} terminal did not close") { !screen.include?('[F7 Back]') }
end

# 用户在一个 N 的终端里说一句话再退回树：打开不算用户在场，说过话之后它的命令才立即生效。
# 示例：talk('合包', 'n-…-pack01')。
def talk(title, n_id)
  open_terminal(title)
  until_true("#{title} terminal did not open") { screen.include?('[F7 Back]') }
  input = prefix(n_id) + '.stdin'
  prior = File.size?(input).to_i
  tmux('send-keys', '-l', '-t', 'nmk:0.0', '看看')
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  until_true("#{n_id} did not get the line") { File.size?(input).to_i > prior && File.binread(input).byteslice(prior..).include?("看看\r".b) }
  tmux('send-keys', '-t', 'nmk:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
  until_true("#{title} terminal did not close") { !screen.include?('[F7 Back]') }
end

# N 接受交付并在它的回复面板 done，等变更合入。示例：land('c1', '组件甲', n)。
def land(change, title, n_id)
  user_opens(title)
  drafted = cli(identity(n_id), 'accept', change, '1')
  fail("accept #{change}: #{drafted}") unless drafted['pending']
  confirm_done(title, n_id)
  until_true("#{change} did not land", 60) { registry.dig('changes', change, 'landed_at') }
end

# 一个仓库：root.md 声明目标分支、一个 project、一个 task 文件；根上是通用 Suite 夹具。
# 示例：make_repo(dir, 'r001', 'main', 'p001.app', 't001.task-x.md' => text, cases)。
def make_repo(dir, root_id, branch, project, tasks, cases)
  folder = File.join(dir, 'gsdv-spec', 'ps', project)
  FileUtils.mkdir_p(folder)
  File.write(File.join(dir, 'gsdv-spec', "#{root_id}.root.md"), "# #{File.basename(dir)}\n\n目标分支：#{branch}\n意图：e2e\n")
  File.write(File.join(folder, 'root.md'), "# #{project.split('.', 2).last}\n\n项目说明。\n")
  tasks.each { |file, text| File.write(File.join(folder, file), text) }
  # Suite 契约：nmk-* 入口只用 exec；每个 step 一个 Suite，全部通过。
  File.write(File.join(dir, 'Makefile'), ".PHONY: nmk-catalog nmk-run\nnmk-catalog:\n\t@exec ruby suite.rb catalog\nnmk-run:\n\t@exec ruby suite.rb run\n")
  File.write(File.join(dir, 'suite.rb'), <<~SUITE)
    require 'json'
    cases = #{cases.to_json}
    if ARGV.first == 'catalog'
      puts JSON.generate(suites: cases.map { |c| {name: "s" + c.split('/').first, cases: [c]} })
    else
      id = ENV.fetch('NMK_SUITE').delete_prefix('s')
      puts JSON.generate(cases: cases.select { |c| c.start_with?(id + '/') }.to_h { |c| [c, {status: 'passed'}] })
    end
  SUITE
  git(dir, 'init', '-q', '-b', branch)
  git(dir, 'add', '-A')
  git(dir, 'commit', '-q', '-m', 'fixture')
end

# 启动（或重启后再启动）gsdv TUI，等画布与 git 检查，选中 demo-ui。示例：launch。
def launch
  tmux('new-session', '-d', '-x', '220', '-y', '56', '-c', @workspace, '-s', 'nmk', "exec #{@command}")
  @nmk_dir ||= until_true('NMK folder missing') do
    Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'spec')).map { |f| File.dirname(f) }.first
  end
  until_true('NMK canvas not shown') { screen.include?('[ ▤ ]') }
  until_true('git check still running') { !screen.include?('Checking git') }
end

# 用 Ctrl+Q 退出 gsdv（台账落盘），删掉旧的 agent 环境记录，再启动；带块时在 gsdv 停着的时候
# 先执行它（例如改台账）。示例：restart；restart { edit_store }。
def restart
  pid = tmux('display-message', '-p', '-t', 'nmk:0.0', '#{pane_pid}').to_i
  tmux('send-keys', '-t', 'nmk:0.0', 'C-q')
  until_true('gsdv did not quit', 30) do
    Process.kill(0, pid)
    false
  rescue Errno::ESRCH
    true
  end
  E2eCleanup.stop_tmux(@socket)
  Dir.glob(File.join(@log, '*.json')).each { |file| File.delete(file) }
  yield if block_given?
  launch
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
# 短路径：agent 的 Unix socket 路径有长度上限（SUN_LEN）。
@tmp = Dir.mktmpdir('gbw', '/tmp')
@socket = "gsdv-nmk-block-wait-#{Process.pid}"
@pane = 'nmk:0.0'
begin
  root = File.join(@tmp, 'r')
  @workspace = File.join(root, 'ws')
  @log = File.join(root, 'providers')
  @store = File.join(root, 'store', 'store.json')
  @home = File.join(root, 'home')
  @binary = File.join(root, 'gsdv')
  bin = File.join(root, 'bin')
  FileUtils.mkdir_p([@workspace, @log, File.dirname(@store), @home, bin], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  # gsdv 以用户身份提交合入：测试 HOME 的全局 git 配置要有身份。
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = BW Fixture\n\temail = bw@example.test\n")

  # 非 git 顶层下一个仓库 demo-ui（main），一个 task 四个 step。
  step = ->(id, title) { "## [ ]#{id} #{title}\n#{title}的说明。\n\n### 需要验证如下\n#### #{title} case {#c#{id[-3..]}}\n\n" }
  steps = {'alph01' => '组件甲', 'beta01' => '组件乙', 'entr01' => '入口', 'pack01' => '合包'}
  ui = File.join(@workspace, 'demo-ui')
  make_repo(ui, 'r001', 'main', 'p001.app',
            {'t001.task-feature.md' => "# feature\n\n功能：两个组件、入口与合包。\n\n" + steps.map { |id, title| step.(id, title) }.join},
            steps.keys.map { |id| "#{id}/c#{id[-3..]}" })
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: true, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}}}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1',
         'GSDV_NMK_PARK_AFTER_SECS=600', 'GSDV_NMK_MAX_WORKTREES=3', 'GSDV_NMK_EVICT_IDLE_SECS=1']
  @command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  launch

  # 每个 step 的 N 在用户开启的一轮里提交开发（顺序决定 ID）。
  sources = {}
  [%w[alph01 组件甲], %w[beta01 组件乙], %w[entr01 入口]].each do |id, title|
    row_menu(title, 'Start agent')
    sources[id] = agent_ending(id).fetch('GSDV_AGENT_ID')
    submit_in_turn(id, title, "#{title}的实现")
  end
  row_menu('合包', 'Start agent')
  pack_n = sources['pack01'] = agent_ending('pack01').fetch('GSDV_AGENT_ID')
  %w[手动出口 用户阻塞 混合等待 依赖累积 等撤回 两目标 重新阻塞].each { |text| submit_in_turn('pack01', '合包', text) }
  until_true("changes #{registry['changes'].to_h.keys}") { registry['changes'].to_h.keys.sort_by { |c| c[1..].to_i } == (1..10).map { |i| "c#{i}" } }
  entry_n = sources['entr01']
  puts 'PASS setup: c1 组件甲, c2 组件乙, c3 入口, c4..c10 合包 (手动出口, 用户阻塞, 混合等待, 依赖累积, 等撤回, 两目标, 重新阻塞)'

  # 重启一次：之后没人打开的 N 都不在运行，「没有为它预备启动」才有意义。
  restart
  m1 = identity('m1')
  workers = {}
  %w[c1 c2 c3].each { |c| workers[c] = cli(m1, 'dispatch', c, "实现 #{c}", '--plan', '0', '--new').fetch('worker_id') }
  workers.each { |change, worker| received(worker, "assignment #{change} plan 0") }
  k = workers.transform_values { |id| identity(id) }
  ke = workers['c3']

  # r1. block c3 等 c1、c2（k 做完了外壳，还没交付）。
  File.write(File.join(registry.dig('worktrees', ke, 'path'), 'shell.txt'), "entry shell, not delivered\n")
  turn(ke, %w[progress c3 外壳已完成，合包要等两个组件 --plan 0])
  rows = journal.size
  reply = cli(m1, 'block', 'c3', '外壳已完成，合包要等两个组件', '--worker', ke, '--wait', 'c1', '--wait', 'c2')
  block = until_true('c3 block missing') { work_block('c3', ke) }
  sleep 2
  card = until_true('the K card lacks 等 c1、c2', 15) { text = screen; text if text.include?('等 c1、c2') }
  entry_rows = journal.drop(rows).select { |row| row['agent'] == entry_n && %w[prepare start].include?(row['ev']) }
  judge(:r1, {stored: block['waits_for'], reply_waits_for: reply['waits_for'], in_reply_list: in_reply_list?('入口'),
              entry_n_prepared: !entry_rows.empty?, k_card: card.lines.any? { |line| line.include?('等 c1、c2') }},
        ["reply: #{reply.to_json}", "ledger block: #{block.to_json}", "journal rows of #{entry_n} (prepare/start): #{entry_rows.to_json}",
         "card line: #{card.lines.find { |line| line.include?('等 c1、c2') }.to_s.strip}"])

  # r15. N 预备启动：入口 N 没被打开过、唯一的事项是 c3 上的等待项（r1：没有 prepare / start）；同一个 N
  # 再有一条 --user 阻塞（M 自己在 c3 上的工作）时，gsdv 立即为它预备启动。随后用户在它的回复面板点
  # [Continue] 放行这条，入口 N 又没有待处理项。
  rows = journal.size
  cli(m1, 'block', 'c3', '请确认入口的配色', '--user')
  prepared = until_true('entry N was not started to prepare for a --user block', 30) do
    journal.drop(rows).find { |row| row['ev'] == 'prepare' && row['agent'] == entry_n && row['state'] == 'started' }
  end
  open_reply('入口') { |text| text.include?('c3 m1 需要你：请确认入口的配色') }
  click_continue('c3 m1 需要你：')
  until_true('c3 user hold not released') { work_block('c3', 'm1').nil? }
  tmux('send-keys', '-t', 'nmk:0.0', 'Escape')
  judge(:r15, {waiting_only_prepared: !entry_rows.empty?, user_block_prepared: !prepared.nil?,
               waiting_still_held: !work_block('c3', ke).nil?},
        ["before (only the waiting hold): #{entry_rows.to_json}", "after the --user block: #{prepared.to_json}"])

  # 合包 N 由用户打开并和它说了话（只打开不算在场）：它登记两个本地待确认问题 d1、d2。
  row_menu('合包', 'Start agent')
  pack = identity(pack_n)
  talk('合包', pack_n)
  d1 = cli(pack, 'ask-n', 'c6', '合包要不要带调试符号？').fetch('decision_id')
  d2 = cli(pack, 'ask-n', 'c8', '合包放哪个目录？').fetch('decision_id')
  fail("decisions #{d1} #{d2}") unless [d1, d2] == %w[d1 d2]
  # c6、c7 各派一个 K（最多 3 个 worktree：被挡且空闲的 K 让出）。
  workers['c6'] = cli(m1, 'dispatch', 'c6', '实现 c6', '--plan', '0', '--new').fetch('worker_id')
  received(workers['c6'], 'assignment c6 plan 0')
  turn(workers['c6'], %w[progress c6 配置骨架已完成 --plan 0])
  cli(m1, 'block', 'c6', '合包配置等组件乙与 d1', '--worker', workers['c6'], '--wait', 'c2', '--wait', d1)
  sleep 1.5
  workers['c7'] = cli(m1, 'dispatch', 'c7', '实现 c7', '--plan', '0', '--new').fetch('worker_id')
  received(workers['c7'], 'assignment c7 plan 0')
  kd = identity(workers['c7'])
  depends = [%w[c1], %w[c2], %w[c1]].map { |(fix)| cli(kd, 'depend', fix, '--change', 'c7', '--plan', '0') }
  sleep 1.5 # the store writer catches up
  after_three = work_block('c7', workers['c7'])['waits_for']
  # M 自己的阻塞（不带 --worker）。
  cli(m1, 'block', 'c4', '手动出口演示', '--wait', 'c2')
  cli(m1, 'block', 'c8', '等组件甲与目录结论', '--wait', 'c1', '--wait', d2)
  c9 = cli(m1, 'block', 'c9', '原因里写 c10 和 d1 也不算目标', '--wait', 'c1', '--wait', 'c2')

  # r6. 拒绝：都不存。
  before = registry.dig('changes', 'c5', 'blocks').to_a
  free = nmk(m1, 'block', 'c5', '等 c1 合入')
  hint = nmk(m1, 'block', 'c5', '等组件', '--wait', workers['c1'])
  both = nmk(m1, 'block', 'c5', '等组件', '--wait', 'c1', '--user')
  after_rejects = registry.dig('changes', 'c5', 'blocks').to_a

  # r7（前半）。c10 先等 c1，再换成 --user，再换成等 c2。
  cli(m1, 'block', 'c10', '先等组件甲', '--wait', 'c1')
  cli(m1, 'block', 'c10', '请在测试机上装好证书', '--user')
  sleep 1.5
  user_block = work_block('c10', 'm1')
  user_listed = until_true('c10 user block not in 合包 reply items', 15) do
    open_reply('合包') { |text| text.include?('c10 m1 需要你：请在测试机上装好证书') }
    screen
  end
  tmux('send-keys', '-t', 'nmk:0.0', 'Escape')
  cli(m1, 'block', 'c10', '最后只等组件乙', '--wait', 'c2')
  sleep 1.5
  back = work_block('c10', 'm1')

  # r11 / r12. c4 是等待项（不是等用户的事项），c5 是用户阻塞；合包 N 另有 d1、d2 与一条草稿（amend c6）。
  cli(m1, 'block', 'c5', '请把测试设备接到构建机', '--user')
  drafted = cli(pack, 'amend', 'c6', '合包配置改为按平台分目录')
  fail("amend c6 did not draft: #{drafted}") unless drafted['pending']
  open_reply('合包') { |text| text.include?('c5 m1 需要你：请把测试设备接到构建机') && text.include?('Pending · type done to send') }
  sleep 1
  pane = screen
  awaiting = cli(pack, 'show').fetch('awaiting_user')
  hold = awaiting.find { |item| item['kind'] == 'hold' }.to_h
  judge(:r11, {user_hold_listed_with_continue: pane.lines.any? { |line| line.include?('c5 m1 需要你：') && line.include?('[Continue]') },
               waiting_hold_listed: pane.include?('c4 m1'),
               awaiting_kinds: awaiting.map { |item| item['kind'] }, awaiting_ids_start: awaiting.first(2).map { |item| item['id'] },
               hold_change: hold['change'], waiting_in_awaiting: awaiting.any? { |item| item['change'] == 'c4' },
               count_matches_reply_tab: reply_count('合包') == awaiting.size},
        ['回复面板（合包 N）:', *pane.lines.grep(/c4 m1|c5 m1|Blocked|Pending|合包/).map { |line| "| #{line.rstrip}" },
         "show awaiting_user: #{awaiting.to_json}", "reply tab count: #{reply_count('合包')}",
         "c4 still held: #{work_block('c4', 'm1').to_json}"])
  cli(pack, 'discard', 'c6')
  until_true('the amend draft was not discarded') { registry.dig('drafts', pack_n).to_a.empty? }
  listed = in_reply_list?('合包')
  label_row = screen.lines.find { |line| line.include?('c5 m1 需要你：请把测试设备接到构建机') }
  click_continue('c5 m1 需要你：')
  until_true('c5 user hold not released') { work_block('c5', 'm1').nil? }
  m_note = received('m1', 'The user released the hold on c5')
  tmux('send-keys', '-t', 'nmk:0.0', 'Escape')
  judge(:r12, {in_reply_list: listed, label: !label_row.nil?, released: work_block('c5', 'm1').nil?, m_note: !m_note.nil?},
        ["row: #{label_row.to_s.strip}", "m1 told: #{m_note.lines.grep(/c5/).first.to_s.strip}"])

  # 交付 c1、c2（c2 停在待验收，等重启之后再合入）。
  deliver(k['c1'], 'c1', 'alpha.txt', sources['alph01'])
  deliver(k['c2'], 'c2', 'beta.txt', sources['beta01'])
  # r16：组件乙 N 唯一等用户的事项是 c2 的待验收。
  beta_awaiting = cli(identity(sources['beta01']), 'show').fetch('awaiting_user')
  judge(:r16, {awaiting: beta_awaiting.map { |item| [item['kind'], item['id']] }},
        ["show awaiting_user of #{sources['beta01']}: #{beta_awaiting.to_json}"])

  # r2 / r5（前半）/ r8（前半）/ r9（前半）：c1 合入。
  watched = [ke, workers['c6'], workers['c7'], 'm1', entry_n]
  released_before = watched.to_h { |id| [id, digests(id).count { |d| d.include?('released the hold') }] }
  rows = journal.size
  land('c1', '组件甲', sources['alph01'])
  sleep 3
  c3_now = work_block('c3', ke)
  overview = until_true('overview lacks the 还剩 label') do
    o, _, s = Open3.capture3(m1.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN'), @binary, 'nmk', 'overview', '--markdown')
    o if s.success? && o.include?('等 c1、c2 合入（还剩 c2）')
  end
  release_mail = watched.sum { |id| digests(id).count { |d| d.include?('released the hold') } - released_before[id] }
  wait_done = journal.drop(rows).select { |row| row['ev'] == 'wait_done' }
  judge(:r2, {stored: c3_now['waits_for'], left: left(c3_now), label_left: overview.include?('等 c1、c2 合入（还剩 c2）：外壳已完成'),
              release_mail: release_mail, wait_done: wait_done.any? { |row| row['change'] == 'c3' },
              in_reply_list: in_reply_list?('入口')},
        ["c3 block: #{c3_now.to_json}", "overview row: #{overview.lines.grep(/还剩/).first.to_s.strip}",
         "wait_done rows: #{wait_done.to_json}", "auto_continue since c1 landed: #{journal.drop(rows).count { |r| r['ev'] == 'auto_continue' }}"])

  # r6（后半）：c1 已合入后再 --wait c1。
  landed = nmk(m1, 'block', 'c5', '等组件甲', '--wait', 'c1')
  judge(:r6, {free_text: !free[0] && free[1].include?('block needs --wait or --user'),
              k_hint: !hint[0] && hint[1].include?("#{workers['c1']} is a K, not a change; its open change is c1"),
              both: !both[0] && both[1].include?('not both'),
              landed: !landed[0] && landed[1].include?('c1 has already landed'),
              nothing_stored: before.empty? && after_rejects.empty? && registry.dig('changes', 'c5', 'blocks').to_a.empty?,
              reason_ids_ignored: c9['waits_for'] == [{'change' => 'c1'}, {'change' => 'c2'}]},
        ["free text: #{free[1].strip}", "--wait #{workers['c1']}: #{hint[1].strip}", "both: #{both[1].strip.lines.first}",
         "--wait c1 (landed): #{landed[1].strip.lines.first}", "c9 reply (reason names c10, d1): #{c9.to_json}"])

  # r5：c8 剩 d2；合包 N 撤回 d2。
  c8_left = left(work_block('c8', 'm1'))
  cli(pack, 'withdraw', d2, '目录已在 step 里写明')
  until_true('c8 not released on withdraw') { work_block('c8', 'm1').nil? }
  withdrawn = received('m1', "#{d2} 已撤回")
  judge(:r5, {left_after_c1: c8_left, released_on_withdraw: work_block('c8', 'm1').nil?, m_note_withdrawn: !withdrawn.nil?},
        ["m1 told: #{withdrawn.lines.grep(/c8|d2/).first(2).map(&:strip).join(' / ')}"])

  # r4（前半）：d1 先答复（N 自己的本地待确认问题，answer 即时生效）。
  cli(pack, 'answer', d1, '带调试符号')
  until_true('d1 not answered') { registry.dig('decisions', d1, 'answer') }
  c6_left = left(work_block('c6', workers['c6']))
  answers = registry.dig('changes', 'c6', 'plan_answers')
  # r14（前半）：c6 的 K 还被挡着（还剩 c2），合包 N 改自己的 step：note 说 d1 的答复将随放行到 K。
  held_note = spec_note(pack, '合包的说明。', '合包的说明（一）。', 'c6')

  # r10：c1 合入之后重启。
  beta_n = sources['beta01']
  user_opens('组件乙')
  drafted = cli(identity(beta_n), 'accept', 'c2', '1')
  fail("accept c2: #{drafted}") unless drafted['pending']
  holds = %w[c3 c4 c6 c7 c9 c10].to_h { |c| [c, registry.dig('changes', c, 'blocks')] }
  holds_left = holds.transform_values { |b| b.to_a.map { |x| left(x) } }
  c7_after_c1 = left(work_block('c7', workers['c7']))
  c9_after_c1 = left(work_block('c9', 'm1'))
  c10_touched = journal.any? { |row| row['ev'] == 'wait_done' && row['change'] == 'c10' }
  restart
  persisted = %w[c3 c4 c6 c7 c9 c10].to_h { |c| [c, registry.dig('changes', c, 'blocks')] }
  persisted_left = persisted.transform_values { |b| b.to_a.map { |x| left(x) } }
  m1 = identity('m1')

  # c2 合入（接受在重启前已起草，这里只 done）：r3、r4、r7、r8、r9。
  rows = journal.size
  confirm_done('组件乙', beta_n)
  until_true('c2 did not land', 60) { registry.dig('changes', 'c2', 'landed_at') }
  until_true('holds waiting for c2 were not released', 60) { %w[c3 c4 c6 c7 c9 c10].all? { |c| registry.dig('changes', c, 'blocks').to_a.empty? } }
  auto = journal.drop(rows).select { |row| row['ev'] == 'auto_continue' }
  judge(:r10, {persisted: persisted == holds && persisted_left == holds_left && holds_left.values.flatten.uniq == [{'change' => 'c2'}], released_after_restart: auto.map { |row| row['change'] }.sort == %w[c10 c3 c4 c6 c7 c9]},
        ["before restart: stored #{holds.transform_values { |b| b.to_a.map { |x| x['waits_for'] } }.to_json}, left #{holds_left.to_json}",
         "after restart:  stored #{persisted.transform_values { |b| b.to_a.map { |x| x['waits_for'] } }.to_json}, left #{persisted_left.to_json}",
         "auto_continue after c2 landed: #{auto.map { |row| row['change'] }.to_json}"])

  k_note = received(ke, 'gsdv released the hold on c3', 60)
  tree = until_true("#{ke} did not get a worktree back", 60) { registry.dig('worktrees', ke, 'path') }
  judge(:r3, {released: work_block('c3', ke).nil?, auto_continue: auto.any? { |row| row['change'] == 'c3' },
              k_note: k_note.include?('c2 landed'), rebuild_note: k_note.include?('Your worktree was taken back while you waited on a hold'),
              worktree_back: !tree.nil? && File.exist?(File.join(tree, 'shell.txt')),
              m_note: digests('m1').any? { |d| d.include?('released the hold on c3') }},
        ["#{ke} note: #{k_note.lines.grep(/released the hold on c3/).first.to_s.strip[0, 240]}",
         "#{ke} worktree: #{tree} (shell.txt kept: #{File.exist?(File.join(tree.to_s, 'shell.txt'))})"])

  k6_note = received(workers['c6'], 'gsdv released the hold on c6', 60)
  judge(:r4, {left_after_answer: c6_left, answer_recorded: answers.to_a.flatten.to_json.include?(d1) && answers.to_json.include?('带调试符号'),
              released: work_block('c6', workers['c6']).nil?, k_note_answer: k6_note.include?("#{d1} 已答复") && k6_note.include?('带调试符号')},
        ["plan_answers after d1 was answered: #{answers.to_json}", "#{workers['c6']} note: #{k6_note.gsub("\n", ' ⏎ ')[0, 300]}"])

  # r14（后半）：c6 的 K 已放行，再改一次：note 说 d1 的答复已经到 K。
  row_menu('合包', 'Start agent')
  pack = identity(pack_n)
  talk('合包', pack_n)
  released_note = spec_note(pack, '合包的说明（一）。', '合包的说明（二）。', 'c6')
  judge(:r14, {held_says_coming: held_note.include?("#{d1} 的答复将随放行到 K") && !held_note.include?("#{d1} 的答复已经到 K"),
               released_says_arrived: released_note.include?("#{d1} 的答复已经到 K") && !released_note.include?("#{d1} 的答复将随放行到 K")},
        ["while held:  #{held_note}", "after release: #{released_note}"])

  judge(:r7, {user_pending: user_block['user'] == true && user_block['waits_for'].nil?, user_label: !user_listed.nil?,
              back_to_wait: back['waits_for'], untouched_by_c1: !c10_touched, released: work_block('c10', 'm1').nil?},
        ["--user block: #{user_block.to_json}", "back to --wait c2: #{back.to_json}"])

  k7_note = received(workers['c7'], 'gsdv released the hold on c7', 60)
  judge(:r8, {after_three: after_three, after_c1: c7_after_c1, released: work_block('c7', workers['c7']).nil? && !k7_note.nil?},
        ["depend replies: #{depends.map { |d| d['waits_for'] }.to_json}", "#{workers['c7']} note: #{k7_note.lines.grep(/c7/).first.to_s.strip[0, 200]}"])

  m9 = received('m1', 'gsdv released the hold on c9', 60)
  judge(:r9, {left_after_c1: c9_after_c1, released: work_block('c9', 'm1').nil?, m_note: !m9.nil?},
        ["m1 note: #{m9.lines.grep(/c9/).first.to_s.strip}"])

  # r17. gsdv 停着时台账里多了 m1 在 c3 上的一条 --user 阻塞：入口 N 唯一等用户的事项，
  # 只在台账里（信箱随进程消失）。重启后它出现在入口 N 的启动补发里，gsdv 为它预备启动。
  hold_reason = '重启后请确认入口图标'
  rows_before = nil
  restart do
    data = JSON.parse(File.read(@store))
    data['workspaces'][0]['nmk']['changes']['c3']['blocks'] = [
      {'id' => 4242, 'action' => {'work' => {'agent' => 'm1'}}, 'reason' => hold_reason, 'since' => 0, 'user' => true}
    ]
    File.write(@store, data.to_json)
    rows_before = journal.size
  end
  prepared17 = until_true('entry N was not prepared for the hold after the restart', 60) do
    journal.drop(rows_before).find { |row| row['ev'] == 'prepare' && row['agent'] == entry_n && row['state'] == 'started' }
  end
  notice = received(entry_n, "c3 m1 需要你：#{hold_reason}", 60)
  sleep 4
  notices = digests(entry_n).sum { |digest| digest.scan("c3 m1 需要你：#{hold_reason}").size }
  judge(:r17, {prepared: !prepared17.nil?, notice_once: notices == 1,
               same_text_as_online: notice.include?("c3 m1 需要你：#{hold_reason}\nIt is in your pending list: only the user can clear it")},
        ["prepare row: #{prepared17.to_json}", "digest: #{notice.gsub("\n", ' ⏎ ')[0, 400]}", "times seen: #{notices}"])
  E2eCleanup.stop_tmux(@socket)

  # r13. 旧格式的 store：waits_for 是单个对象。
  old = File.join(root, 'old-store', 'store.json')
  FileUtils.mkdir_p(File.dirname(old))
  File.write(old, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                   workspaces: [{path: @workspace, agent_kind: 'codex', nmk: {enabled: true, managers: {m1: 'M1'},
                     changes: {c1: {source_n: 'n-ws', manager: 'm1', kind: 'development', text: 'old', workers: [],
                                    results: {}, blocks: [{id: 1, action: {work: {agent: 'm1'}}, reason: 'old', since: 0,
                                                           waits_for: {change: 'c2'}}]}}}}]}.to_json)
  original = File.binread(old)
  old_command = @command.sub(Shellwords.escape("GSDV_STORE_PATH=#{@store}"), Shellwords.escape("GSDV_STORE_PATH=#{old}"))
  tmux('new-session', '-d', '-x', '160', '-y', '40', '-c', @workspace, '-s', 'nmk', "exec #{old_command}")
  banner = until_true('no unreadable-store banner') { text = screen; text if text.include?('Store unreadable (file kept, nothing will be saved)') }
  sleep 2
  tmux('send-keys', '-t', 'nmk:0.0', 'C-q')
  sleep 1
  judge(:r13, {banner: banner.lines.first(3).join.include?('store.json'), file_kept: File.binread(old) == original},
        ["banner: #{banner.lines.first(2).map(&:strip).join(' ')}"])
  puts 'PASS all rows'
ensure
  unless @keep
    E2eCleanup.stop_tmux(@socket)
    E2eCleanup.remove_dir(@tmp)
  end
end
RUBY
