#!/bin/sh
# NMK 阻塞项的等待流：M 的 `block CHANGE REASON [--worker K] (--wait ID... | --user)` 与 K 的 `depend`
# 在真实 TUI、私有 tmux server、隔离 HOME / GSDV_STORE_PATH 与桩 provider（nmk_provider.rb）下逐个转移论证。
#
# 夹具：仓库 demo-ui（main，root.md `意图：e2e`），task「功能」四个 step：组件甲（c1，K 甲）、组件乙（c2，K 乙）、
# 入口（c3，K 入口）、合包（c4..c10）：c4 手动出口、c5 K 等用户（--user）、c6 混合等待（K）、c7 depend（K）、c8 等撤回的
# 决策、c9 M 自己的两目标阻塞（原因里写了别的变更号）、c10 重新 block。一个意图一个 N：所有变更与问题都属于
# 意图的 N（n-i-e2e，回复列表标题「N · e2e」），用户从任一 step 行打开的都是它。
#
# 每一行打印 OBSERVED 与证据，再和 EXPECT 表比较（PASS rN）：
# r1  block c3 --worker K --wait c1 --wait c2：两个都记下；不在回复列表；没有为它预备启动意图的 N；K 卡片显示等待。
# r2  c1 合入：仍挡着，标签「（还剩 c2）」，谁也没收到放行消息（journal wait_done），回复列表里没有这条阻塞。
# r3  c2 合入：自动放行；K 恢复（让出过 worktree 的拿回 worktree，通知带重建说明）；M 收到放行；阻塞项消失。
# r4  c6 等 c2 与决策 d1（意图的 N 的 ask-user）：d1 先答复（plan_answers 当时记下），c2 合入时放行，K 的放行通知带 d1 的答复。
# r5  c8 等 c1 与决策 d2：c1 合入后 d2 被撤回 = 定下，最后一个目标，放行（M 收到「d2 已撤回」）。
# r6  拒绝：不带 --wait / --user、--wait K 号（提示它的变更）、--wait 与 --user 同时、--wait 已合入的变更，都被拒且不存；
#     REASON 里出现的编号不成为目标（c9 的原因写了 c10，只等 --wait 的 c1、c2）。
# r7  重新 block 整体替换：c10 --wait c1 -> --user（等一条转给意图的 N 的 kind user 问题）-> --wait c2（c1 合入不碰它），
#     c2 合入时放行。
# r8  depend c1、depend c2、depend c1：一个列表两项；c1 后还剩 c2，c2 后放行。
# r9  M 自己的阻塞（不带 --worker）等 c1、c2：两者都合入后放行 M。
# r10 c1 合入后重启 gsdv：列表原样持久化（各剩一项）；重启后交付 c2、合入，照常放行（c4 也在其中）。
# r11 用户列表只有问用户的问题：意图的 N 的 inbox 有它的问题，不含等 c2 的 c4；屏幕上没有 [Continue]；
#     回复标签上的计数等于它待答的 kind user 问题数。
# r12 M `block c5 --worker K --user`：台账里一条 kind user 的问题（给意图的 N、由 m1 转来、属于 c5），K 的阻塞等它，
#     它计入「N · e2e」的问题数；N `answer` 后 K 自动放行（auto_continue），放行通知带答复。
# r13 旧格式（waits_for 为单个对象）的 store：gsdv 报 store 不可读，不覆盖文件。
# r14 N 改合包 step 时 spec edit 的 note：K 还被挡着和放行后都说「K 会在下次派工读到」，只有作废 case 时才 amend --invalidates。
# r15 N 预备启动：没被打开过的 N 唯一的事项是等待项时不启动；M 的 --user 转成它的问题时 gsdv 为它预备启动，
#     问题在回复列表里，N 答复后阻塞放行。
# r16 交付 c1：每条 case 都用 `--cmd` 声明（gsdv 跑过并通过），gsdv 自动验收（auto_accept）并合入；N 没有待验收，
#     只收到「[自动验收] c1」。
# r17 重启：gsdv 停着时台账里多了一条旧式 `user: true`、不等任何东西的阻塞：它是意图的 N 信箱里 gsdv 的阻塞（不是
#     问用户的问题）；重启后 gsdv 为它预备启动，它的 digest 里恰好一次带这条阻塞（只有标签那一行，
#     怎么处理写在 skill 里）。
# r18 c10 的 --user 被 --wait c2 替换后，那条转给用户的问题被收掉，不残留在用户列表里。
# 台账只存给阻塞项的全部目标（waits_for 不缩短）；还剩哪些按台账算（脚本里的 left 同样算）。
# 验证 v2：交付按 case 声明验证方式（这里每条 case 都是 `--cmd "test -f <K 提交的文件>"`），仓库里不再有 Makefile Suite。
# 用例（E2E_ONLY=<用例>[,…] 只跑这些，E2E_ONLY=list 列出）：wait-flow（r1–r12、r14–r18：同一现场里交错推进的
# 一个序列）、old-store-format（r13，只要一个不可读的 store，不搭仓库现场）。
# NMK_BW_KEEP=1 失败时保留现场。示例：sh tests/e2e/third_party/nmk_block_wait.sh [gsdv 二进制]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require File.expand_path('tests/e2e/fixtures/lease_gate.rb')
require File.expand_path('tests/e2e/fixtures/nmk_why.rb')
require 'shellwords'
require 'timeout'
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'wait-flow' => 'r1-r12, r14-r18: block --wait/--user, depend, decisions, re-block, restart persistence, prepare start, auto-accept, relayed user question closed',
  'old-store-format' => 'r13: a store with the old single-object waits_for opens with the unreadable-store banner and is not overwritten',
})
require 'digest'

# 每一行的期望。键是该行观察到的事实。示例：EXPECT[:r1][:stored] -> [{'change'=>'c1'}, {'change'=>'c2'}]。
EXPECT = {
  r1: {stored: [{'change' => 'c1'}, {'change' => 'c2'}], reply_waits_for: [{'change' => 'c1'}, {'change' => 'c2'}],
       in_reply_list: false, entry_n_prepared: false, k_card: true},
  r2: {stored: [{'change' => 'c1'}, {'change' => 'c2'}], left: [{'change' => 'c2'}], label_left: true, release_mail: 0, wait_done: true, in_reply_list: false},
  r3: {released: true, auto_continue: true, k_note: true, rebuild_note: true, worktree_back: true, m_note: true},
  r4: {left_after_answer: [{'change' => 'c2'}], answer_recorded: true, released: true, k_note_answer: true},
  r5: {left_after_c1: true, released_on_withdraw: true, m_note_withdrawn: true},
  r6: {free_text: true, k_hint: true, both: true, landed: true, nothing_stored: true, reason_ids_ignored: true},
  r7: {user_waits_for_question: true, user_question: true, back_to_wait: [{'change' => 'c2'}], untouched_by_c1: true, released: true},
  r8: {after_three: [{'change' => 'c1'}, {'change' => 'c2'}], after_c1: [{'change' => 'c2'}], released: true},
  r9: {left_after_c1: [{'change' => 'c2'}], released: true, m_note: true},
  r10: {persisted: true, released_after_restart: true},
  r11: {no_continue: true, waiting_hold_listed: false, inbox_has: true, waiting_in_inbox: false, count_matches_reply_tab: true},
  r12: {user_kind: true, addressed_to_pack: true, relayed_by_m1: true, hold_waits_for_it: true, listed: true,
        released: true, auto_continue: true, k_note_answer: true},
  r13: {banner: true, file_kept: true},
  r14: {held_reads_next: true, released_reads_next: true},
  r15: {waiting_only_prepared: false, user_block_prepared: true, relayed_listed: true, released_by_answer: true,
        waiting_still_held: true},
  r16: {auto_accept: true, landed: true, no_review_for_n: true, n_told: true},
  r17: {prepared: true, notice_once: true, same_text_as_online: true, not_a_question: true},
  r18: {relayed_question_closed: true},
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

# 从树上一行的菜单启动它所属的 N（意图的 N）；它已在跑（菜单是 Stop agent）时关掉菜单即可。
# 示例：start_n('甲')。
def start_n(label)
  row, x, = tree_row(label)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<2;#{x + 2};#{row + 1}M\e[<2;#{x + 2};#{row + 1}m")
  menu = until_true("#{label}: no agent menu") do
    text = screen
    text if text.include?('Start agent') || text.include?('Stop agent')
  end
  at = menu.lines.index { |line| line.include?('Start agent') && !line.include?('→ Start agent') }
  if at
    click_at(at, column(menu.lines[at], 'Start agent') + 6)
  else
    tmux('send-keys', '-t', 'nmk:0.0', 'Escape')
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
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkWhy.args(args))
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

# N 用 spec edit 改 step 文档里的一段，返回 note 里某个变更的那一行。
# 示例：spec_note(n, 'pack01', '合包的说明。', '合包的说明（一）。', 'c6') -> "c6（demo-ui）正由 k4 按 plan 0 …"。
def spec_note(n, node, old, new, change)
  files = [old, new].each_with_index.map do |text, i|
    path = File.join(@tmp, "spec-#{i}-#{Digest::SHA256.hexdigest(text)[0, 8]}.md")
    File.write(path, text)
    path
  end
  reply = cli(n, 'spec', 'edit', node, '--old-file', files[0], '--new-file', files[1])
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

# 从 step 那一行打开它的 N（意图 e2e 的 N），说一句话，fixture 在这一轮（用户开启）里跑
# `gsdv nmk submit development STEP TEXT`。示例：submit_in_turn('entr01', '入口', '入口外壳') -> "c3"。
def submit_in_turn(step, title, text)
  run = File.join(@log, 'line-run-e2e')
  File.write(run, ['submit', 'development', step, text].to_json)
  n = agent_ending('e2e').fetch('GSDV_AGENT_ID')
  File.delete(prefix(n) + '.ran') rescue nil
  open_terminal(title)
  # Type once the N's terminal is open (keys sent before it are lost).
  until_true("#{title} terminal did not open") { screen.include?('[F7 Back]') }
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "提交开发：#{text}")
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  ran = until_true("#{title} submit did not run") { JSON.parse(File.read(prefix(n) + '.ran')) if File.size?(prefix(n) + '.ran') }
  File.delete(run)
  fail("#{title} submit: #{ran}") unless ran['status'].zero?
  tmux('send-keys', '-t', 'nmk:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
  JSON.parse(ran['out']).fetch('change_id')
end

# 让 agent 在收到派工后自己干一轮（不跑命令），之后它空闲：被挡且空闲的 K 才会让出 worktree。
# 示例：turn('k3')。
def turn(id)
  take_turn(prefix(id))
  sleep 1.5
end

# 反复读台账，直到 read 读到的值让块为真（store writer 在命令生效后稍晚才落盘），最多 seconds 秒；
# 不管成不成都返回最后一次读到的值交给 judge 比较。
# 示例：stored(-> { work_block('c10', 'm1') }) { |b| b.to_h['waits_for'] == [{'change' => 'c2'}] } -> {…}。
def stored(read, seconds = 15)
  deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + seconds
  loop do
    value = read.call
    return value if yield(value) || Process.clock_gettime(Process::CLOCK_MONOTONIC) > deadline
    sleep 0.1
  end
end

# K 在自己的 worktree 里提交一个文件并交付（唯一的 case 用 `--cmd "test -f FILE"` 验证），等 gsdv 跑完命令、
# 交付送验。示例：deliver(k1, 'c1', 'a.txt', 'ch01')。
def deliver(k, change, file, case_id)
  tree = until_true("#{change}: no worktree") { registry.dig('worktrees', k.fetch('GSDV_AGENT_ID'), 'path') }
  File.write(File.join(tree, file), "#{change} work\n")
  git(tree, 'add', '--', file)
  git(tree, 'commit', '-q', '-m', "#{change} work")
  reply = cli(k, 'result', "#{change} 完成", '--case', case_id, '--cmd', "test -f #{file}")
  fail("#{change} --cmd did not start: #{reply}") unless reply['verify'] == 'running'
  until_true("#{change} did not reach review", 60) { registry.dig('changes', change, 'reviews').to_a.any? }
end

# 一个仓库：root.md 声明目标分支、一个 project、一个 task 文件。
# 示例：make_repo(dir, 'r001', 'main', 'p001.app', 't001.task-x.md' => text)。
def make_repo(dir, root_id, branch, project, tasks)
  folder = File.join(dir, 'gsdv-spec', 'ps', project)
  FileUtils.mkdir_p(folder)
  File.write(File.join(dir, 'gsdv-spec', "#{root_id}.root.md"), "# #{File.basename(dir)}\n\n目标分支：#{branch}\n意图：e2e\n")
  File.write(File.join(folder, 'root.md'), "# #{project.split('.', 2).last}\n\n项目说明。\n")
  tasks.each { |file, text| File.write(File.join(folder, file), text) }
  File.write(File.join(dir, 'README.md'), "#{File.basename(dir)}\n")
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
  # gsdv and every agent it started exit before anything else happens: a stub still alive
  # would take a trigger meant for its successor.
  procs = E2eCleanup.tree(pid)
  tmux('send-keys', '-t', 'nmk:0.0', 'C-q')
  until_true('gsdv did not quit', 30) do
    Process.kill(0, pid)
    false
  rescue Errno::ESRCH
    true
  end
  E2eCleanup.wait_exited(procs)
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

  # 非 git 顶层下一个仓库 demo-ui（main），一个 task 四个 step，各一条 case（ID 由 case_of 给出）。
  case_of = ->(id) { "c#{id[-3..]}" }
  step = ->(id, title) { "## [ ]#{id} #{title}\n#{title}的说明。\n\n### 需要验证如下\n#### #{title} case {##{case_of.(id)}}\n\n" }
  steps = {'alph01' => '组件甲', 'beta01' => '组件乙', 'entr01' => '入口', 'pack01' => '合包'}
  ui = File.join(@workspace, 'demo-ui')
  make_repo(ui, 'r001', 'main', 'p001.app',
            {'t001.task-feature.md' => "# feature\n\n功能：两个组件、入口与合包。\n\n" + steps.map { |id, title| step.(id, title) }.join})
  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: true, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}}}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1',
         'GSDV_NMK_PARK_AFTER_SECS=600', 'GSDV_NMK_MAX_WORKTREES=3', 'GSDV_NMK_EVICT_IDLE_SECS=1']
  @command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  if E2eCases.run?('wait-flow')
    launch

    # 意图的 N 在用户开启的轮次里逐个提交开发（顺序决定 ID）；step 行的 Start agent 启动的就是它。
    start_n('组件甲')
    intent_n = agent_ending('e2e').fetch('GSDV_AGENT_ID')
    sources = %w[alph01 beta01 entr01 pack01].to_h { |id| [id, intent_n] }
    [%w[alph01 组件甲], %w[beta01 组件乙], %w[entr01 入口]].each do |id, title|
      submit_in_turn(id, title, "#{title}的实现")
    end
    pack_n = sources['pack01']
    %w[手动出口 用户阻塞 混合等待 依赖累积 等撤回 两目标 重新阻塞].each { |text| submit_in_turn('pack01', '合包', text) }
    until_true("changes #{registry['changes'].to_h.keys}") { registry['changes'].to_h.keys.sort_by { |c| c[1..].to_i } == (1..10).map { |i| "c#{i}" } }
    entry_n = sources['entr01']
    # 回复列表里意图的 N 的标题。
    tab = 'N · e2e' 
    puts 'PASS setup: c1 组件甲, c2 组件乙, c3 入口, c4..c10 合包 (手动出口, 用户阻塞, 混合等待, 依赖累积, 等撤回, 两目标, 重新阻塞)'

    # 重启一次：之后没人打开的 N 都不在运行，「没有为它预备启动」才有意义。
    restart
    m1 = identity('m1')
    workers = {}
    %w[c1 c2 c3].each { |c| workers[c] = cli(m1, 'dispatch', c, "实现 #{c}", '--plan', '0').fetch('worker_id') }
    workers.each { |change, worker| received(worker, "assignment #{change} plan 0") }
    k = workers.transform_values { |id| identity(id) }
    ke = workers['c3']

    # r1. block c3 等 c1、c2（k 做完了外壳，还没交付）。
    File.write(File.join(registry.dig('worktrees', ke, 'path'), 'shell.txt'), "entry shell, not delivered\n")
    turn(ke)
    rows = journal.size
    reply = cli(m1, 'block', 'c3', '外壳已完成，合包要等两个组件', '--worker', ke, '--wait', 'c1', '--wait', 'c2')
    block = until_true('c3 block missing') { work_block('c3', ke) }
    sleep 2
    card = until_true('the K card lacks 等 c1、c2', 15) { text = screen; text if text.include?('等 c1、c2') }
    entry_rows = journal.drop(rows).select { |row| row['agent'] == entry_n && %w[prepare start].include?(row['ev']) }
    judge(:r1, {stored: block['waits_for'], reply_waits_for: reply['waits_for'], in_reply_list: in_reply_list?(tab),
                entry_n_prepared: !entry_rows.empty?, k_card: card.lines.any? { |line| line.include?('等 c1、c2') }},
          ["reply: #{reply.to_json}", "ledger block: #{block.to_json}", "journal rows of #{entry_n} (prepare/start): #{entry_rows.to_json}",
           "card line: #{card.lines.find { |line| line.include?('等 c1、c2') }.to_s.strip}"])

    # r15. N 预备启动：重启后意图的 N 没被打开过、唯一的事项是 c3 上的等待项（r1：没有 prepare / start）；M 在 c3 上
    # 自己的工作 `block --user` 时，gsdv 把它作为问题转给意图的 N（kind user），立即为它预备启动；N 答复后
    # 这条阻塞自动放行。
    rows = journal.size
    blocked = cli(m1, 'block', 'c3', '请确认入口的配色', '--user')
    q15 = blocked['waits_for'].to_a.first.to_h['decision']
    prepared = until_true('entry N was not started to prepare for a --user question', 30) do
      journal.drop(rows).find { |row| row['ev'] == 'prepare' && row['agent'] == entry_n && row['state'] == 'started' }
    end
    listed15 = until_true('the relayed question is not in the reply list', 15) { screen.include?('Question 请确认入口的配色') }
    cli(identity(entry_n), 'answer', q15, '配色按设计稿')
    until_true('c3 m1 hold not released by the answer') { work_block('c3', 'm1').nil? }
    judge(:r15, {waiting_only_prepared: !entry_rows.empty?, user_block_prepared: !prepared.nil?,
                 relayed_listed: listed15, released_by_answer: work_block('c3', 'm1').nil?,
                 waiting_still_held: !work_block('c3', ke).nil?},
          ["before (only the waiting hold): #{entry_rows.to_json}", "after the --user block: #{prepared.to_json}",
           "block reply: #{blocked.to_json}"])

    # 用户从合包行打开意图的 N：它用 ask-user 登记两个问用户的问题 d1、d2（立即生效）。
    start_n('合包')
    pack = identity(pack_n)
    d1 = cli(pack, 'ask-user', '合包要不要带调试符号？', '--option', '带', '--option', '不带', '--recommend', '带').fetch('decision_id')
    d2 = cli(pack, 'ask-user', '合包放哪个目录？').fetch('decision_id')
    # c6、c7 各派一个 K（最多 3 个 worktree：被挡且空闲的 K 让出）。
    workers['c6'] = cli(m1, 'dispatch', 'c6', '实现 c6', '--plan', '0').fetch('worker_id')
    received(workers['c6'], 'assignment c6 plan 0')
    turn(workers['c6'])
    cli(m1, 'block', 'c6', '合包配置等组件乙与 d1', '--worker', workers['c6'], '--wait', 'c2', '--wait', d1)
    sleep 1.5
    workers['c7'] = cli(m1, 'dispatch', 'c7', '实现 c7', '--plan', '0').fetch('worker_id')
    received(workers['c7'], 'assignment c7 plan 0')
    kd = identity(workers['c7'])
    depends = [%w[c1], %w[c2], %w[c1]].map { |(fix)| cli(kd, 'depend', fix) }
    after_three = stored(-> { work_block('c7', workers['c7']).to_h['waits_for'] }) { |waits| waits == EXPECT[:r8][:after_three] }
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

    # r7（前半）。c10 先等 c1，再换成 --user（转成问用户的问题），再换成等 c2。
    cli(m1, 'block', 'c10', '先等组件甲', '--wait', 'c1')
    user7 = cli(m1, 'block', 'c10', '请在测试机上装好证书', '--user')
    q7 = user7['waits_for'].to_a.first.to_h['decision']
    user_block = stored(-> { work_block('c10', 'm1').to_h }) { |b| b['waits_for'] == [{'decision' => q7}] }
    user_listed = registry.dig('decisions', q7).to_h
    cli(m1, 'block', 'c10', '最后只等组件乙', '--wait', 'c2')
    back = stored(-> { work_block('c10', 'm1').to_h }) { |b| b['waits_for'] == EXPECT[:r7][:back_to_wait] }
    # r18：c10 不再等 q7，q7 还挂在用户列表里吗（残留）。
    q7_after = registry.dig('decisions', q7).to_h

    # r16. 交付 c1：唯一的 case 用 --cmd 验证并通过，gsdv 自动验收（journal auto_accept）并合入；组件甲 N 不收到待验收，
    # 只收到一行「[自动验收]」。
    alpha_n = sources['alph01']
    watched = [ke, workers['c6'], workers['c7'], 'm1', entry_n]
    released_before = watched.to_h { |id| [id, digests(id).count { |d| d.include?('released the hold') }] }
    rows = journal.size
    deliver(k['c1'], 'c1', 'alpha.txt', case_of.('alph01'))
    until_true('c1 did not land', 60) { registry.dig('changes', 'c1', 'landed_at') }
    auto_accept = journal.drop(rows).find { |row| row['ev'] == 'auto_accept' && row['change'] == 'c1' }
    reviews = registry.dig('changes', 'c1', 'reviews').to_a
    alpha_news = until_true('組件甲 N was not told', 15) do
      told = registry.dig('news', alpha_n).to_a + digests(alpha_n)
      told if told.any? { |text| text.include?('[自动验收] c1') }
    end
    judge(:r16, {auto_accept: !auto_accept.nil?, landed: !registry.dig('changes', 'c1', 'landed_at').nil?,
                 no_review_for_n: reviews.none? { |review| review['status'] == 'pending' },
                 n_told: !alpha_news.nil?},
          ["auto_accept row: #{auto_accept.to_json}", "c1 reviews: #{reviews.to_json}",
           "news / digest: #{alpha_news.grep(/自动验收/).first.to_s[0, 200]}"])

    # r2 / r5（前半）/ r8（前半）/ r9（前半）：c1 合入之后。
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
                in_reply_list: screen.include?('外壳已完成')},
          ["c3 block: #{c3_now.to_json}", "overview row: #{overview.lines.grep(/还剩/).first.to_s.strip}",
           "wait_done rows: #{wait_done.to_json}", "auto_continue since c1 landed: #{journal.drop(rows).count { |r| r['ev'] == 'auto_continue' }}"])

    # r12. c1 合入后，M 把 c5 派给空出来的 K，再挡住它（只有用户能做的事）：一条 kind user 的问题转给合包 N，K 等它；合包 N 答复后 K 放行。
    # c1 已合入，它的 K 空出来接 c5。
    workers['c5'] = cli(m1, 'dispatch', 'c5', '实现 c5', '--plan', '0').fetch('worker_id')
    received(workers['c5'], 'assignment c5 plan 0')
    turn(workers['c5'])
    count_before = reply_count(tab).to_i
    blocked12 = cli(m1, 'block', 'c5', '请把测试设备接到构建机', '--worker', workers['c5'], '--user')
    q12 = blocked12['waits_for'].to_a.first.to_h['decision'].to_s
    question = until_true("#{q12} not in the ledger") { registry.dig('decisions', q12) }
    # The row names 合包 N's oldest question; this one adds to its count.
    listed12 = until_true('c5 question did not add to the N\'s reply count', 15) { reply_count(tab) == count_before + 1 }

    # r11. 用户列表只有问用户的问题：合包 N 的 inbox 是 d1、d2、q12（以及 r7 若残留的 q7），c4 这类等待项不在；
    # 屏幕上没有 [Continue]；回复标签上的计数等于合包 N 待答的 kind user 问题数。
    sleep 1
    pane = screen
    inbox = cli(pack, 'show').fetch('inbox')
    pending_user = registry.fetch('decisions').count do |_, d|
      d['kind'] == 'user' && d['answerer'] == pack_n && d['answer'].nil? && d['withdrawal_reason'].nil?
    end
    judge(:r11, {no_continue: !pane.include?('[Continue]'), waiting_hold_listed: pane.include?('c4 m1'),
                 inbox_has: [d1, d2, q12].all? { |id| inbox.any? { |item| item['id'] == id } },
                 waiting_in_inbox: inbox.any? { |item| item['change'] == 'c4' },
                 count_matches_reply_tab: reply_count(tab) == pending_user},
          ['reply area:', *pane.lines.grep(/N · e2e|Question|Awaiting/).map { |line| "| #{line.rstrip}" },
           "show inbox: #{inbox.to_json}", "reply tab count: #{reply_count(tab)} / pending user questions: #{pending_user}",
           "c4 still held: #{work_block('c4', 'm1').to_json}"])

    cli(pack, 'answer', q12, '设备已接好')
    until_true('c5 K hold not released by the answer') { work_block('c5', workers['c5']).nil? }
    k5_note = received(workers['c5'], 'gsdv released the hold on c5')
    auto12 = journal.any? { |row| row['ev'] == 'auto_continue' && row['change'] == 'c5' }
    judge(:r12, {user_kind: question['kind'] == 'user', addressed_to_pack: question['answerer'] == pack_n,
                 relayed_by_m1: question['manager'] == 'm1' && question['change_id'] == 'c5',
                 hold_waits_for_it: blocked12['waits_for'] == [{'decision' => q12}], listed: listed12,
                 released: work_block('c5', workers['c5']).nil?, auto_continue: auto12,
                 k_note_answer: k5_note.include?("#{q12} 已答复") && k5_note.include?('设备已接好')},
          ["block reply: #{blocked12.to_json}", "ledger question: #{question.to_json}",
           "#{workers['c5']} note: #{k5_note.gsub("\n", ' ⏎ ')[0, 300]}"])
    # c5 到此为止：合包 N 取消它，k1 的 worktree 名额让给后面被放行的 K（上限 3）。
    cli(pack, 'cancel', 'c5', '设备测试改到下个版本')
    until_true("#{workers['c5']} worktree not released") { registry.dig('worktrees', workers['c5']).nil? }

    # r6（后半）：c1 已合入后再 --wait c1（c4 仍开放；c5 已取消）。
    landed = nmk(m1, 'block', 'c4', '等组件甲', '--wait', 'c1')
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
    judge(:r5, {left_after_c1: c8_left == [{'decision' => d2}], released_on_withdraw: work_block('c8', 'm1').nil?, m_note_withdrawn: !withdrawn.nil?},
          ["m1 told: #{withdrawn.lines.grep(/c8|#{d2}/).first(2).map(&:strip).join(' / ')}"])

    # r4（前半）：d1 先答复（N 自己问用户的问题，answer 即时生效）。
    cli(pack, 'answer', d1, '带调试符号')
    until_true('d1 not answered') { registry.dig('decisions', d1, 'answer') }
    c6_left = left(work_block('c6', workers['c6']))
    answers = registry.dig('changes', 'c6', 'plan_answers')
    # r14（前半）：c6 的 K 还被挡着（还剩 c2），合包 N 改自己的 step：note 说 K 会在下次派工读到。
    held_note = spec_note(pack, 'pack01', '合包的说明。', '合包的说明（一）。', 'c6')

    # r10：c1 合入之后、c2 交付之前重启。
    holds = %w[c3 c4 c6 c7 c9 c10].to_h { |c| [c, registry.dig('changes', c, 'blocks')] }
    holds_left = holds.transform_values { |b| b.to_a.map { |x| left(x) } }
    c7_after_c1 = left(work_block('c7', workers['c7']))
    c9_after_c1 = left(work_block('c9', 'm1'))
    c10_touched = journal.any? { |row| row['ev'] == 'wait_done' && row['change'] == 'c10' }
    restart
    persisted = %w[c3 c4 c6 c7 c9 c10].to_h { |c| [c, registry.dig('changes', c, 'blocks')] }
    persisted_left = persisted.transform_values { |b| b.to_a.map { |x| left(x) } }
    m1 = identity('m1')

    # c2 交付：自动验收、合入；r3、r4、r7、r8、r9。
    rows = journal.size
    deliver(identity(workers['c2']), 'c2', 'beta.txt', case_of.('beta01'))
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

    # r14（后半）：c6 的 K 已放行，再改一次：note 同样说 K 会在下次派工读到，不再推 amend。
    start_n('合包')
    pack = identity(pack_n)
    released_note = spec_note(pack, 'pack01', '合包的说明（一）。', '合包的说明（二）。', 'c6')
    reads_next = ->(note) { note.include?('K 会在下次派工读到') && note.include?('amend c6 --invalidates') && !note.include?('要 K 按') }
    judge(:r14, {held_reads_next: reads_next.(held_note), released_reads_next: reads_next.(released_note)},
          ["while held:  #{held_note}", "after release: #{released_note}"])

    judge(:r7, {user_waits_for_question: user_block['waits_for'] == [{'decision' => q7}],
                user_question: user_listed['kind'] == 'user' && user_listed['answerer'] == pack_n,
                back_to_wait: back['waits_for'], untouched_by_c1: !c10_touched, released: work_block('c10', 'm1').nil?},
          ["--user block: #{user_block.to_json}", "relayed question: #{user_listed.to_json}", "back to --wait c2: #{back.to_json}"])

    k7_note = received(workers['c7'], 'gsdv released the hold on c7', 60)
    judge(:r8, {after_three: after_three, after_c1: c7_after_c1, released: work_block('c7', workers['c7']).nil? && !k7_note.nil?},
          ["depend replies: #{depends.map { |d| d['waits_for'] }.to_json}", "#{workers['c7']} note: #{k7_note.lines.grep(/c7/).first.to_s.strip[0, 200]}"])

    m9 = received('m1', 'gsdv released the hold on c9', 60)
    judge(:r9, {left_after_c1: c9_after_c1, released: work_block('c9', 'm1').nil?, m_note: !m9.nil?},
          ["m1 note: #{m9.lines.grep(/c9/).first.to_s.strip}"])

    # r17. gsdv 停着时台账里多了 m1 在 c3 上的一条旧式 `user: true` 阻塞（不等任何东西）：它是入口 N 信箱里
    # gsdv 的阻塞，只在台账里（信箱随进程消失）。重启后它出现在入口 N 的启动补发里，gsdv 为它预备启动。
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
    label17 = "c3 m1 的工作被挡：#{hold_reason}"
    notice = received(entry_n, label17, 60)
    sleep 4
    notices = digests(entry_n).sum { |digest| digest.scan(label17).size }
    judge(:r17, {prepared: !prepared17.nil?, notice_once: notices == 1,
                 same_text_as_online: notice.lines.any? { |line| line.chomp.end_with?(". #{label17}") } &&
                                       !notice.include?('It is in your inbox'),
                 not_a_question: registry.fetch('decisions').none? { |_, d| d['question'] == hold_reason }},
          ["prepare row: #{prepared17.to_json}", "digest: #{notice.gsub("\n", ' ⏎ ')[0, 400]}", "times seen: #{notices}"])
    E2eCleanup.stop_tmux(@socket)
  end

  if E2eCases.run?('old-store-format')
    # r13. 旧格式的 store：waits_for 是单个对象。
    old = File.join(root, 'old-store', 'store.json')
    FileUtils.mkdir_p(File.dirname(old))
    LeaseGate.local(@workspace)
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
  end

  # r18. 替换掉 --user 之后，转给用户的那个问题不该残留在用户列表里。
  if E2eCases.run?('wait-flow')
    judge(:r18, {relayed_question_closed: q7_after['answer'] || q7_after['withdrawal_reason'] ? true : false},
          ["#{q7} after `block c10 --wait c2` replaced the --user hold: #{q7_after.to_json}"])
  end
  puts 'PASS all rows'
ensure
  unless @keep
    E2eCleanup.stop_tmux(@socket)
    E2eCleanup.remove_dir(@tmp)
  end
end
RUBY
