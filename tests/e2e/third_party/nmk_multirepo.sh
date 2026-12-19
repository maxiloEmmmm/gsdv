#!/bin/sh
# NMK 多仓库端到端（设计第 5 节 E2E 清单），一个独立 gsdv，私有 tmux + 桩 provider，不开窗口。
# 夹具：orbit 演示工作区的副本（非 git 顶层下 7 个仓库，均无 remote）；除 orbit-worker 外各仓库
# root.md 写 `目标分支：main` 并提交。验证按 v2：K 的开发 result 给 step 的每个 case 写 `--cmd`（默认
# `test -f <提交的文件>`），gsdv 在目标分支 + 分支的检出里跑，通过才记下交付；没有 Makefile Suite 夹具。
# 随 Suite 契约删掉的论证：O-16 里「Suite 无结果（invalid）-> Suite 阻塞项 -> 前置完成时 gsdv 自动重跑」
# 与 [前置完成] 的「门槛被挡，gsdv 重跑一次」状态（held-Suite 阻塞已不存在）；改为下面 O-16 的失败 --cmd。
#
# 论证（每段打印 PASS）：
# 1. 非 git 顶层发现多个仓库，每个仓库有规格检出；没写声明也没有 origin 的仓库（orbit-worker）的
#    工作被「无法确定默认分支」挡住（普通 agent submit、工作区 N add-task）。
# A. Agents 视图与 NMK 解耦（先跑的独立 gsdv，NMK_MR_ONLY=agent 只跑这段、=main 跳过）：从未需要 NMK 时
#    没有 M、没有规格检出；没有 ok 时 submit 被拒；git 过旧时 submit 报「NMK 无法启动」、界面提示、视图仍是
#    Agents；换回可用 git 后同一轮 submit 成功，M 按需拉起并派工；进出 N:M:K 视图不停止在跑的 K。
# X. 同意图跨仓库的混入检查（独立 gsdv，自建 alpha / beta 两个仓库，NMK_MR_ONLY=xrepo 只跑这段）：同一意图
#    的 step 在两个仓库里分支同名（nmk/main-shared-x）；alpha 的变更有 worktree 并提交，beta 的变更排队等
#    worktree（还没有车道）时，alpha 的 result 照常进门槛，不把 beta 的同名分支当成混入；同一仓库里分支真的
#    合进另一个变更的提交时仍被拒。
# B. 目标分支归 gsdv（独立 gsdv，自建仓库 bws，NMK_MR_ONLY=branch 只跑这段）：root 文档里旧的
#    `目标分支：release/1.0` 加载时导入台账，gsdv 在 release/1.0 上以一个规格提交删掉它（文档变更流一行，
#    作者 gsdv），c1 合入 release/1.0；工作区 N `nmk branch bws main` 后 TUI 工作区汇总的默认分支变成 main，
#    main 上的旧行被删且不重新导入，c2 合入 main。
# 0. 台账为空：N:M:K 视图加载完规格检出、git 检查结束后 M 不启动。
# 6. 普通 agent（主 Agent 终端，桩 provider 当 Claude）：没有 ok 时 `gsdv spec add-step|submit` 被拒；
#    用户在该终端（经典视图）输入 ok 回车、UserPromptSubmit hook 带上原文后，add-step 新 step 进该仓库
#    规格分支，submit 在经典视图里生成以 step N 为来源的变更并按需拉起 M；轮次结束（Stop）后再调被拒。
# 4. 同意图同名分支：fav-delete 在 orbit-api / orbit-config / orbit-web 的变更分支都叫
#    `nmk/main-fav-delete`；orbit-api 第二个同意图变更得到 `-<stepid>`；orbit-cli 预先存在的用户同名
#    分支让它的变更得到 `-<stepid>`，用户分支不动；车道写进台账与 K 的派工。
# 9. K 的分支改了 `gsdv-spec/` 时 `result` 被拒。
# 2+3. 引用与前置：--cmd 通过的开发交付由 gsdv 自动验收（journal auto_accept，没有人 accept）；orbit-web 的 [3]
#    先被验收 -> 以 `前置未完成：` 开头的 Land 阻塞项（N 的信箱，不在用户列表），同车道后面的变更照样合入；
#    仓库目录停在 feature（带未提交改动）时 main 只移动引用，目录分支和改动不变；[1]、[2] 交付、自动验收、
#    落地并勾选后，没有人 continue，被挡的 [3] 自动重做合入并勾选。
# 8. 发版线：orbit-api 的 7bajhf 写着旧的 `目标分支：release/1.0`，导入成这个 step 自己的设置（仓库仍是 main），
#    main 上的这一行被删：变更从 release/1.0 切出、合入 release/1.0，
#    勾选另起一个提交进 main；派给 orbit-config 的 K 时它以原会话在 orbit-api 的新 worktree 重启。
# 3b. 目标分支被用户的另一个工作树检出时，合入在那个工作树里一起前进（与仓库目录同一条路径）：发版线的干净
#    worktree 前进、文件是合入后的；orbit-cli 的 ext-cli 里有挡路的草稿时得到写明 ext-cli 的阻塞项、什么都不写、
#    改动都在；草稿删掉后 N continue，ext-cli 前进，不相干的改动留着。
# 7. 工作区 N `n-ws`：submit 被拒；add-project / add-task / add-step 在 orbit-deploy 新建节点（进规格分支），
#    handoff 给不在线的 task N，该 N 打开后第一条 digest 收到「[交接 from n-ws]」，只一次。
#    给工作区 N 的提议：task N `request n-ws` 进 n-ws 的信箱（proposal digest、show），不进用户列表，下层
#    step N 看不到；n-ws answer 立即生效，答复回到 task N。交接送达后离开台账。
# 5. 仓库重名：再放一个 `old/orbit-api`，`gsdv spec graph` 报冲突并列出路径、引用变为未解析；
#    Refresh 重新扫描后工作区汇总显示重名，`spec add-step orbit-api#…` 报重名并列出路径。
# O-01 工作区汇总有默认分支一列，orbit-worker 标「No default branch」并给补法；日志里是 WARN、不逐次重复。
# O-10 NMK 的 Codex 启动带一次性信任覆盖 `-c projects={"<cwd>"={trust_level="trusted"}}`；K 启动后停在
#    「对话框」（fixture 不 connect）时，连接检查生成 `ready` 阻塞项、journal `not_ready`、画布显示阻塞，
#    放行后会话连上、阻塞项自动消失、派工送达。
# O-11 cli 的 [4] 提交后不派工；[1]、[2] 落地后 M 收到 `[前置完成]`，列出 [4] 的变更「未派工」。
# O-06 工作区 N 交接已有的 orbit-worker 仓库节点（树上没有 Handoff 标记），送达前 `handoff --withdraw` 撤回。
# O-03 工作区 N 用 `nmk branch orbit-worker main` 设它的目标分支（不提交），之后能在它里面新建 task；
#    往它的 root.md 写 `目标分支：` 的 spec edit 不再是例外，照常被拒。
# O-08 step N 在连接轮次（Working）中被输入并排队的消息进入下一轮，submit development 立即生效。
# O-05 step N 的 cwd 是所在仓库根，工作区 N 是工作区根；N 的注入带 gsdv-wf（O-02）。
# 第二轮（orbit 体验）：
# O-12 gsdv 不往任何仓库目录写文件（没有 gsdv-spec/.gitignore）；O-19 仓库目录切到没有该节点的发版线、
#    视图切换与重新扫描后，交接仍在（需求树读规格检出）。
# O-15 仓库目录在 release/1.0 时 `gsdv spec graph` 仍读规格分支 main，图完整，`sources` 写明。
# O-22 普通 agent：轮次中输入的 ok 排队、在它开启的下一轮生效；该轮里一次失败的模型请求不清掉 ok。
# O-25 K `depend` 的变更合入后，阻塞项由 gsdv 自动放行（journal auto_continue，没有人点继续）。
# O-16 [4] 的 --cmd 要 orbit-api main 上已有 [1]：前置未合入时失败（journal verify failed），交付不记下，
#    K 收到哪个 case 没过；[前置完成] 列出部分下每个未完成的变更及状态（开发中、合入中）；前置合入后
#    K 再交同一个 result，--cmd 通过并自动验收。
# O-27 左下的回复区（待确认 · 进度）显示时 TUI 仍显示 M 标签。
# O-28 spec 提交信息取节点标题；task 片段可带 `## References` 标题行。
# G14=b（O-13）工作区 N 能改自己新建、尚未交接的节点；交接后被拒。
# O-14 step N `request` 上层 task 修改文档：进 task N 的信箱（离线补投），task N 的答复立即生效，回到
#    离线的请求方（下次启动补投）。
# 立即生效：N 在 gsdv 开启、用户没说话的一轮里 submit，立即成功（没有「用户开启」的门，没有 turn_check）。
# O-21 / O-26 provider 429：消费 digest 的那一轮失败 -> 这批消息带中断说明按退避重投、节点终端标题显示
#    「provider 繁忙」；不是 digest 开启的轮次失败（并发上限）-> K 收到继续说明。
# 第三轮（orbit 体验）：
# M 的 block --wait 在等的变更：该变更合入时自动放行（与 depend 一致）。
# O-30 N 的 Codex 启动即退出（连接前）：journal not_ready 带最后一行输出，终端标题显示「未就绪：启动失败」；
#    再次打开正常启动。
# O-36 / step 标题：step N 用 `仓库名#stepid` 指自己（同一节点），标题行作为片段首行时可改标题文字（ID 与
#    勾选框不变）；task N 的片段带 step 标题行时报错给出正确写法。O-28：add-step 的提交信息取 step 标题。
# O-29 K 的一轮没有任何协议调用就结束、手上派工未交付：M 的 digest 有「一轮结束但没交付」，K 卡片显示
#    「空闲 · 未交付」；下一轮有协议调用时不再报，标记消失。
# O-34 report 目标接受相对路径（infra/orbit-deploy、infra/orbit-deploy#x59z/zkbe）；task 与仓库 N 的开发说明不同；
#    O-32 report 话术区分「文档同步」与「开发」。
# 切 provider（Codex）：K 换 provider 后以新会话启动，启动参数里告诉它旧 session id 与 rollout 路径；
#    新会话注册后再启动是 resume，不再提示。
# 第四轮（orbit 体验）：
# O-40 / O-43 旧二进制切过 provider 的台账（只有 `inactive_codex_sessions.frank`，旧字段 `continue_sessions`
#    被忽略）：n-ws 第一次在当前 provider 启动时，developer_instructions 里有 frank 下的旧 session id 与 rollout
#    路径和「没处理完的消息照样处理」；它注册后再启动是 resume，不再提示。
# O-42 K `depend` 之后一轮没有任何命令：不报「未交付」（M 收不到，卡片不显示）。
# 第五轮（orbit 体验）：
# O-49 K 换 provider：旧记录最后的派工是当前变更才提示；是别的变更（c999）时不提旧会话。
# O-50 provider 表单底部只提示 Enter / Esc；焦点在 N 终端时 Ctrl+Q 退出 gsdv，N 收不到 0x11。
# 第七轮架构（O-44 段内）：O-59 各部分的 plan 快照带上沿 References 向上的协同 task 所在仓库的提交，派工与
#    show 给出读法；协同 task 改契约的 note 列出跨仓库的在途变更，等该 N 决策的那条写明答复将随放行到 K（O-58）。
# 第八轮（独立 gsdv，自建 delta 仓库 + 本地 bare 远端 + 同事克隆，NMK_MR_ONLY=r8 只跑这段）：
# O-65 task N 交接自己新建的 step（别的 N 不能）；O-63 模型不支持时不重试、节点未就绪、显示未发送的输入，
#    保存 NMK 设置记 stop（settings）并把被打断的一轮重投给 K；O-64 只读 fetch：远端有新提交时全局视图提示
#    落后；O-66 用户 `git pull --rebase` 改写 NMK 的规格提交：journal trunk_rewritten、在途 K 收到通知、不先合入
#    也能交付（不当成改了文档、不互相「含有对方的提交」）、快照经 refs/nmk/snap 保活（gc 后可读）；两个交付门槛
#    通过即自动验收（auto_accept）并合入，合入保留 main 的文档（O-69），快照引用清掉。
# 第九轮（接着第八轮的现场，同一段）：O-64 / O-68 自动验收时本地 main 已落后远端，N 收到的那一行写明「落后」；
#    O-71 rebase 之后 F7（NMK 视图切换）就识别改写；O-70 节点级 Set model 切断一轮时记 stop（settings / node）
#    并重投被切断的批次；O-63 保存 NMK 设置时被切断的批次同样重投。
# 新仓库首份规格（独立 gsdv，自建仓库，NMK_MR_ONLY=init 只跑这段）：工作区 N 对没有规格的仓库 init ->
#    add-project -> 立即 add-task，每条一次成功、不带 note；本地独有分支的 fetch 记 `remote: none`，不是失败。
# 运行在私有 tmux server 与隔离 HOME / GSDV_STORE_PATH 下，结束时清理（NMK_MR_KEEP=1 失败时保留现场）。
# 示例：sh tests/e2e/third_party/nmk_multirepo.sh target/debug/gsdv [orbit 目录]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require File.expand_path('tests/e2e/fixtures/nmk_why.rb')
require 'shellwords'
require 'timeout'
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require 'digest'

# 打印屏幕并结束（NMK_MR_KEEP=1 时保留 tmux 与临时目录）。示例：fail('x')。
def fail(message)
  screen = (TmuxCapture.capture(@socket, 'nmk:0.0') rescue '')
  @keep = ENV['NMK_MR_KEEP'] == '1'
  warn "kept: socket #{@socket}, dir #{@tmp}" if @keep
  abort "FAIL: #{message}\nscreen:\n#{screen}"
end

# 轮询直到块返回真值；超时打印屏幕。示例：until_true('x') { File.exist?(path) }。
def until_true(label, seconds = 30)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  fail("timed out: #{label}")
end

# 只对私有 tmux server 发命令。示例：tmux('send-keys', '-t', 'nmk:0.0', 'F8')。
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

# 左键点第一处可见文本的第 offset 个字符（0 起）。示例：click(']▾', 1) 点 ▾。
def click(text, offset = 0)
  frame = until_true("visible #{text}") { t = screen; t if t.include?(text) }
  row = frame.lines.index { |line| line.include?(text) }
  x = column(frame.lines[row], text) + 1 + offset
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
end

# 右键一个树上的标签并点菜单项（优先「标签 >_」那一行）。示例：node_menu('删除收藏接口', 'Start agent')。
def node_menu(label, item)
  # 先等树上那一行（「标签…>_」，窄列里标题会被截断）：列在重排时，同名文字可能先出现在待确认列表里。
  tree = /#{Regexp.escape(label)}[^ │]* >_/
  frame = (Timeout.timeout(10) { loop { text = screen; break text if text.lines.any? { |line| line.match?(tree) }; sleep 0.1 } } rescue nil)
  frame ||= until_true("missing #{label}") { text = screen; text if text.include?(label) }
  row = frame.lines.index { |line| line.match?(tree) } || frame.lines.index { |line| line.include?(label) }
  x = column(frame.lines[row], label) + 2
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<2;#{x};#{row + 1}M\e[<2;#{x};#{row + 1}m")
  # A stopped agent's terminal reads "Right-click → Start agent" (O-52); skip that hint line.
  entry = ->(line) { line.include?(item) && !line.include?("→ #{item}") }
  menu = until_true("menu lacks #{item}") { text = screen; text if text.lines.any?(&entry) || prepared_menu?(item, text) }
  return open_prepared(label) unless menu.lines.any?(&entry)
  row = menu.lines.index(&entry)
  x = column(menu.lines[row], item) + item.length / 2 + 1
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
end

# 「Start agent」的菜单却是「Stop agent」：gsdv 已因待处理项把这个 N 准备启动了。
# 示例：prepared_menu?('Start agent', "… Stop agent …") -> true。
def prepared_menu?(item, text)
  item == 'Start agent' && text.include?('Quick actions') && text.include?('Stop agent')
end

# 用户打开一个 gsdv 已准备启动的 N：关掉菜单，点它的 `>_`（结束准备，用户来了），再回到树。
# 示例：open_prepared('Delta 一')。
def open_prepared(label)
  tmux('send-keys', '-t', 'nmk:0.0', 'Escape')
  until_true('quick actions did not close') { !screen.include?('Quick actions') }
  open_terminal(label)
  until_true("#{label} terminal did not open") { screen.include?('[F7 Back]') }
  tmux('send-keys', '-t', 'nmk:0.0', 'F7')
  until_true("#{label} terminal did not close") { !screen.include?('[F7 Back]') }
end

# 右键 K 卡片（标签所在行）并点菜单项。示例：k_card_menu('K3', 'Restart agent')。
def k_card_menu(label, item)
  frame = until_true("K card #{label}") { text = screen; text if text.include?(label) }
  row = frame.lines.index { |line| line.include?(label) }
  x = column(frame.lines[row], label) + 2
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<2;#{x};#{row + 1}M\e[<2;#{x};#{row + 1}m")
  click(item)
end

# 顶栏所在行与第 nth 个 ▾ 的列（0 起；第 0 个是仓库，第 1 个是 project）。示例：top_picker(0) -> [1, 18]。
def top_picker(nth)
  frame = until_true('top bar missing') { t = screen; t if t.include?('[ ▤ ]') }
  row = frame.lines.index { |line| line.include?('[ ▤ ]') }
  line = frame.lines[row]
  at = -1
  (nth + 1).times { at = line.index('▾', at + 1) || fail("top bar lacks picker #{nth}: #{line}") }
  [row, column(line, line[at..]) + 1]
end

# 下拉里名字为 name 的一行：左栏（第一个 │ 之前）以 name 开头。示例：option_row?("orbit-api Handoff  │…", 'orbit-api') -> true。
def option_row?(line, name)
  left = line.split('│', 2).first.to_s
  # A reply-list title row (name, age, count) is not an option, nor a document change row
  # ("orbit-worker：<why> · 3 min ago").
  left.lstrip.start_with?(name) && !left.include?('▾') && !left.rstrip.match?(/\s\d+\z/) &&
    !left.lstrip.delete_prefix(name).start_with?('：')
end

# 打开顶栏第 nth 个下拉，返回以 name 开头的那一行（带标记），再点它关闭下拉。
# 示例：picker_line(0, 'orbit-worker') -> "orbit-worker Handoff No default branch"。
def picker_line(nth, name)
  pick(nth, name).tap { until_true('picker did not close') { screen.lines.none? { |l| option_row?(l, name) } } }
end

# 打开顶栏第 nth 个下拉并点名字为 name 的一项（下拉在顶栏下面，行首就是名字），返回点之前那一行。
# 示例：pick(0, 'orbit-web')。
def pick(nth, name)
  row, x = top_picker(nth)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
  frame = until_true("#{name} not in the picker") do
    t = screen
    t if t.lines.drop(row + 1).any? { |line| option_row?(line, name) }
  end
  option = frame.lines.each_index.find { |i| i > row && option_row?(frame.lines[i], name) }
  x = column(frame.lines[option], name) + 1
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{option + 1}M\e[<0;#{x};#{option + 1}m")
  frame.lines[option].strip
end

# 在 NMK 树上选一个仓库（顶栏 `[ ▤ ] <名字>` 的下拉；只有一个仓库时没有下拉）。示例：pick_repo('orbit-web')。
def pick_repo(name)
  until_true('top bar missing') { screen.include?('[ ▤ ]') }
  return if screen.lines.any? { |line| line.include?("[ ▤ ] #{name}▾") || line.include?("[ ▤ ] #{name} ") }
  pick(0, name)
  until_true("repository #{name} not selected") { screen.lines.any? { |line| line.include?("[ ▤ ] #{name}▾") } }
end

# fixture 记录的、ID 以 -<suffix> 结尾的 agent 环境。示例：agent_ending('av2kfp') -> {GSDV_AGENT_ID: n-…-av2kfp}。
def agent_ending(suffix)
  until_true("agent -#{suffix} did not start") do
    Dir.glob(File.join(@log, '*.json')).filter_map { |f| JSON.parse(File.read(f)) rescue nil }
       .find { |env| env['GSDV_AGENT_ID'].to_s.end_with?("-#{suffix}") }
  end
end

# argv 里 `-c projects={…}` 的信任覆盖。示例：trust_override(identity('m1')) -> 'projects={"/…"={trust_level="trusted"}}'。
def trust_override(facts)
  JSON.parse(facts.fetch('argv')).each_cons(2).find { |flag, value| flag == '-c' && value.start_with?('projects=') }&.last
end

# 读私有台账。示例：registry['changes']['c1']。
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# fixture 记录的 agent 环境。示例：identity('m1') -> {GSDV_NMK_TOKEN: …}。
def identity(id)
  path = prefix(id) + '.json'
  until_true("provider #{id} did not start") { JSON.parse(File.read(path)) if File.size?(path) }
end

# fixture 文件前缀。示例：prefix('m1') + '.messages'。
def prefix(id)
  File.join(@log, Digest::SHA256.hexdigest(id))
end

# 工作区 journal。示例：journal.select { |row| row['ev'] == 'spec_ok' }。
def journal
  path = File.join(@nmk_dir, 'events.jsonl')
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# agent 收到的 digest。示例：digests('m1').last。
def digests(id)
  path = prefix(id) + '.messages'
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# 等一条含 text 的 digest。示例：received('m1', 'submit c1').
def received(id, text, seconds = 30)
  until_true("#{id} never received #{text.inspect}; got #{digests(id).last(3).inspect}", seconds) do
    digests(id).find { |digest| digest.include?(text) }
  end
end

# 含 text 的 digest 条数。示例：count('n-…', '[交接') -> 1。
def count(id, text)
  digests(id).count { |digest| digest.include?(text) }
end

# 以 NMK agent 身份跑 `gsdv nmk`，失败即结束。示例：cli(m1, 'show')。
def cli(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkWhy.args(args))
  fail("nmk #{args.join(' ')} as #{env['GSDV_AGENT_ID']}: #{err}") unless status.success?
  JSON.parse(out)
end

# 期望 `gsdv nmk` 被拒且原因含 reason。示例：rejected(nws, '工作区 N', 'submit', 'smoke', 'x')。
def rejected(scope, reason, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  _, err, status = Open3.capture3(env, @binary, 'nmk', *NmkWhy.args(args))
  fail("#{args.join(' ')}: expected #{reason.inspect}, got #{err.inspect}") unless !status.success? && err.include?(reason)
  err
end

# 以普通 agent 身份跑 `gsdv spec`，返回 (成功?, stdout, stderr)。示例：spec(plain, 'submit', 'orbit-api#mbliyd', 'x')。
def spec(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_SPEC_TOKEN').merge('HOME' => @home)
  out, err, status = Open3.capture3(env, @binary, 'spec', *args)
  [status.success?, out, err]
end

# 普通 agent 的 spec 写命令必须成功；规格树刚提交还没重新加载时（解析不到新 step）重试。
# 示例：spec_ok(plain, 'submit', 'orbit-web#abc123', 'x') -> {"change_id" => "c5", …}。
def spec_ok(scope, *args)
  last = nil
  until_true("spec #{args.join(' ')}: #{last}") do
    ok, out, err = spec(scope, *args)
    last = err
    fail("spec #{args.join(' ')}: #{err}") if !ok && !err.match?(/not in the workflow|不存在|not found|没有对应|没有节点/)
    JSON.parse(out) if ok
  end
end

# 用测试 HOME 的全局配置在目录里跑 git。示例：git(dir, 'rev-parse', 'main')。
def git(dir, *args)
  out, err, status = Open3.capture3({'HOME' => @home, 'GIT_CONFIG_NOSYSTEM' => '1'}, 'git', '-C', dir, *args)
  fail("git #{args.join(' ')} in #{dir}: #{err}") unless status.success?
  out
end

# 分支头。示例：head(api, 'release/1.0') -> "4abc…"。
def head(dir, branch)
  git(dir, 'rev-parse', "refs/heads/#{branch}").strip
end

# 变更所在 step 的全部 case ID：读 plan 0 派工时记下的规格快照（K 的 worktree 与仓库共用对象）。
# 示例：step_cases(k, 'c3') -> ["qirb", "zaew"]。
def step_cases(k, change)
  snap = until_true("#{change} plan 0 snapshot") { registry.dig('changes', change, 'plan_specs', '0') }
  step = registry.dig('changes', change, 'source_n').to_s.split('-').last
  tree = registry.dig('worktrees', k.fetch('GSDV_AGENT_ID'), 'path')
  doc = git(tree, 'show', "#{snap['commit']}:#{snap['document']}")
  section = doc.split(/^(?=## )/).find { |part| part.match?(/\A## \[[ x]\]#{step} /) }
  ids = section.to_s.scan(/^#### .* \{#([0-9a-z]{4})\}\s*$/).flatten
  fail("#{change}: step #{step} has no cases in #{snap['document']}") if ids.empty?
  ids
end

# 开发 result 的参数：step 的每个 case 都用同一条 --cmd。示例：result_args(k, 'c3', 'test -f c3.txt')
# -> ['result', 'c3', 'c3 done', '--plan', '0', '--case', 'qirb', '--cmd', 'test -f c3.txt', …]。
def result_args(k, change, cmd)
  ['result', change, "#{change} done", '--plan', '0', *step_cases(k, change).flat_map { |id| ['--case', id, '--cmd', cmd] }]
end

# 在 K 的 worktree 里提交一个文件并交付：每个 case `--cmd "test -f 文件"`，等它通过、交付记下。
# 示例：deliver(k, 'c3', 'c3.txt')。
def deliver(k, change, file)
  tree = registry.dig('worktrees', k.fetch('GSDV_AGENT_ID'), 'path')
  File.write(File.join(tree, file), "#{change} work\n")
  git(tree, 'add', '--', file)
  git(tree, 'commit', '-q', '-m', "#{change} work")
  reply = cli(k, *result_args(k, change, "test -f #{file}"))
  fail("#{change} --cmd did not start: #{reply}") unless reply['verify'] == 'running'
  until_true("#{change} --cmd did not pass", 60) { registry.dig('changes', change, 'deliveries', k.fetch('GSDV_AGENT_ID'), 'verified') }
end

# 树上标签为 label 的一行（窄列里标题会被截断，例如带 Blocked 标记时 `fav-delete` 显示为 `fav-del`）：
# 返回 [行号, 标签起始列, 行文本]。示例：tree_row('fav-delete') -> [3, 1, "fav-del >_ Blocked c5 …"]。
def tree_row(label)
  prefixes = label.length.downto([5, label.length].min).map { |n| label[0, n] }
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

# 左键点树上一行的标签（进入它的下一列）。示例：browse('fav-delete')。
def browse(label)
  row, x, = tree_row(label)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x + 1};#{row + 1}M\e[<0;#{x + 1};#{row + 1}m")
end

# 右键树上一行的标签并点菜单项。示例：row_menu('fav-delete', 'Start agent')。
def row_menu(label, item)
  row, x, = tree_row(label)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<2;#{x + 2};#{row + 1}M\e[<2;#{x + 2};#{row + 1}m")
  menu = until_true("menu lacks #{item}") { text = screen; text if text.include?(item) || prepared_menu?(item, text) }
  return open_prepared(label) unless menu.include?(item)
  at = menu.lines.index { |line| line.include?(item) }
  mx = column(menu.lines[at], item) + item.length / 2 + 1
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{mx};#{at + 1}M\e[<0;#{mx};#{at + 1}m")
end

# 打开树上一行的终端（点它后面的 `>_`）。示例：open_terminal('fav-delete')。
def open_terminal(label)
  row, x, line = tree_row(label)
  x = column(line, line[line.index('>_', line.index(label[0, 5]))..]) + 1
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
end

# 用户在树上一行的 N 终端里说一句话，再回到树（N 的命令本来就立即生效，这只是一次用户输入）。
# 示例：talk('rwtask', 'n-…-td01')。
def talk(label, n_id)
  open_terminal(label)
  until_true("#{label} terminal did not open") { screen.include?('[F7 Back]') }
  input = prefix(n_id) + '.stdin'
  prior = File.size?(input).to_i
  tmux('send-keys', '-l', '-t', 'nmk:0.0', '看看')
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  until_true("#{n_id} did not get the line") { File.size?(input).to_i > prior && File.binread(input).byteslice(prior..).include?("看看\r".b) }
  tmux('send-keys', '-t', 'nmk:0.0', 'F7')
  until_true("#{label} terminal did not close") { !screen.include?('[F7 Back]') }
end

# `gsdv spec graph` 的 JSON（CLI 进程，与 agent 同样的环境）。示例：spec_graph['sources']。
def spec_graph
  out, err, status = Open3.capture3({'HOME' => @home, 'GSDV_WORKSPACE_DIR' => @workspace, 'GSDV_STORE_PATH' => @store},
                                    @binary, 'spec', 'graph')
  fail("spec graph: #{err}") unless status.success?
  JSON.parse(out)
end

# 仓库目录里没有 gsdv 写下的东西（未跟踪或改动的文件）。示例：clean_repo!(api)。
def clean_repo!(dir, *paths)
  dirty = git(dir, 'status', '--porcelain', '--untracked-files=all', '--', *paths)
  fail("gsdv wrote into #{dir}:\n#{dirty}") unless dirty.empty?
end

# 变更上的 Land 阻塞项。示例：land_block('c3') -> {"reason" => "前置未完成：…"}。
def land_block(change)
  registry.dig('changes', change, 'blocks').to_a.find { |block| block['action'] == 'land' }
end

# 一条意图线一个 M：没有意图的提交会挂起等意图。夹具仓库在 root.md 的标题后写仓库兜底意图 `意图：e2e`
# （已有的意图声明不动）。示例：with_repo_intent("# a\n\n目标分支：main\n") -> "# a\n\n意图：e2e\n\n目标分支：main\n"。
def with_repo_intent(text)
  return text if text.match?(/^意图[:：]/)
  text.sub("\n", "\n\n意图：e2e\n")
end

# 夹具仓库文档里出现的全部意图（加上 e2e），都归 m1，像旧账本一样：这些线的变更仍由 m1 调度，脚本照旧以
# m1 为 M。示例：m1_intents([api]) -> {"fav-delete" => "m1", "e2e" => "m1"}。
def m1_intents(dirs)
  ids = dirs.flat_map do |dir|
    Dir.glob(File.join(dir, 'gsdv-spec', '**', '*.md')).flat_map { |file| File.read(file).scan(/^意图[:：]\s*(\S+)\s*$/).flatten }
  end
  (ids + ['e2e']).uniq.to_h { |id| [id, 'm1'] }
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
orbit = File.expand_path(ARGV.fetch(1, '~/Downloads/code/_TEST/demo/orbit'))
abort "orbit fixture missing: #{orbit}" unless File.directory?(File.join(orbit, 'orbit-api'))
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
# 短路径：agent 的 Unix socket 路径有长度上限（SUN_LEN）。
@tmp = Dir.mktmpdir('gmr', '/tmp')
@socket = "gsdv-nmk-multirepo-#{Process.pid}"
@pane = 'nmk:0.0'
begin
  # A. Agents 视图与 NMK 解耦（独立 gsdv，存储为 Agents 视图、台账为空）：从未进入 N:M:K 视图时 NMK
  #    不启动任何东西；普通 agent 没有 ok 时 submit 被拒；git 过旧时 submit 报「NMK 无法启动」、界面提示、
  #    视图仍是 Agents；换回可用 git 后同一轮 submit 成功，M 被按需拉起、派工启动 K；进出 N:M:K
  #    视图不停止在跑的 K，回到 Agents 后 K 仍收到消息。
  unless %w[main parts r8 xrepo init branch].include?(ENV['NMK_MR_ONLY'])
    aroot = File.join(@tmp, 'a')
    aws = File.join(aroot, 'aws')
    @log = File.join(aroot, 'providers')
    @store = File.join(aroot, 'store', 'store.json')
    @home = File.join(aroot, 'home')
    @binary = File.join(aroot, 'gsdv')
    abin = File.join(aroot, 'bin')
    FileUtils.mkdir_p([aws, @log, File.dirname(@store), @home, abin], mode: 0o700)
    abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
    system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
    %w[codex claude].each { |name| File.symlink(fixture, File.join(abin, name)) }
    # git 包装：标记文件存在时 `git version` 报 2.20.1（过旧），其余命令交给真实 git。
    real_git = ENV.fetch('PATH').split(File::PATH_SEPARATOR).map { |dir| File.join(dir, 'git') }
                  .find { |path| File.file?(path) && File.executable?(path) } || abort('git missing')
    old_flag = File.join(aroot, 'old-git')
    File.write(File.join(abin, 'git'), <<~SH)
      #!/bin/sh
      if [ "$1" = version ] && [ -e #{Shellwords.escape(old_flag)} ]; then echo 'git version 2.20.1'; exit 0; fi
      exec #{Shellwords.escape(real_git)} "$@"
    SH
    File.chmod(0o755, File.join(abin, 'git'))
    File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = MR Fixture\n\temail = mr@example.test\n")
    abort 'copy orbit-api failed' unless system('cp', '-cRp', File.join(orbit, 'orbit-api'), aws)
    aapi = File.join(aws, 'orbit-api')
    FileUtils.rm_rf(File.join(aapi, '.git', 'worktrees'))
    git(aapi, 'worktree', 'prune')
    git(aapi, 'for-each-ref', '--format=%(refname)', 'refs/heads/nmk', 'refs/tags/nmk').lines.each { |ref| git(aapi, 'update-ref', '-d', ref.strip) }
    # 副本里目录分支上未提交的内容先提交在那个分支上，再回到 main。
    git(aapi, 'add', '-A')
    git(aapi, 'commit', '-q', '--allow-empty', '-m', 'fixture snapshot')
    git(aapi, 'switch', '-q', 'main')
    # The target branch lives in gsdv's ledger (seeded below), not in the documents.
    Dir.glob(File.join(aapi, 'gsdv-spec', '**', '*.md')).each do |doc|
      text = File.read(doc).gsub(/^目标分支[:：].*\n\n?/, '')
      text = with_repo_intent(text) if doc.end_with?('.root.md')
      File.write(doc, text)
    end
    git(aapi, 'add', '-A')
    git(aapi, 'commit', '-q', '--allow-empty', '-m', 'intent of the repository')
    File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                        nmk_defaults: {agent: 'codex'},
                        workspaces: [{path: aws, agent_kind: 'claude', nmk: {managers: {m1: 'M1'}, intents: m1_intents([aapi]),
                                                                           branches: {repos: {'orbit-api' => 'main'}}}}]}.to_json)
    env = ['env', '-i', "HOME=#{@home}", "PATH=#{abin}:#{ENV.fetch('PATH')}", "TMPDIR=#{aroot}",
           "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
           'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'NMK_FIXTURE_PLAIN_TURNS=1', 'GSDV_NMK_TICK_MS=200',
           'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600', 'GSDV_NMK_CONNECT_TIMEOUT_SECS=3']
    command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=claude'])
    tmux('new-session', '-d', '-x', '200', '-y', '50', '-c', aws, '-s', 'nmk', "exec #{command}")
    plain_file = File.join(@log, 'plain.json')
    plain = until_true('plain agent did not start in the Agents view') { JSON.parse(File.read(plain_file)) if File.size?(plain_file) }
    # 从未需要 NMK：没有 M、没有规格检出。
    sleep 2
    fail('M started although NMK was never needed') if File.exist?(prefix('m1') + '.json')
    # O-12：gsdv 不往仓库目录写任何文件（不论视图）。
    clean_repo!(aapi)
    needs_ok = '先请用户在本对话里回复 ok'
    ok, _, err = spec(plain, 'submit', 'orbit-api#mbliyd', 'no ok yet')
    fail("submit without ok in the Agents view: #{ok} #{err}") if ok || !err.include?(needs_ok)
    # 用户在 Agents 视图里回复 ok（桩 provider 当 Claude，UserPromptSubmit 带原文）。
    prompts = File.join(@log, 'plain.prompts')
    tmux('send-keys', '-l', '-t', 'nmk:0.0', 'ok')
    tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
    until_true('plain agent did not get ok') { File.file?(prompts) && File.readlines(prompts).size == 1 }
    @nmk_dir = until_true('journal folder missing') do
      Dir.glob(File.join(File.dirname(@store), '**', 'events.jsonl')).map { |f| File.dirname(f) }.first
    end
    until_true('ok not confirmed') { journal.find { |row| row['ev'] == 'spec_ok' && row['confirmed'] } }
    # git 过旧：submit 返回明确错误，界面提示，视图仍是 Agents，M 不启动。
    File.write(old_flag, '')
    ok, _, err = spec(plain, 'submit', 'orbit-api#mbliyd', 'with old git')
    fail("submit with old git: #{ok} #{err}") if ok || !err.include?('NMK 无法启动') || !err.include?('2.20.1')
    until_true('no notice for the old git') { screen.include?('NMK requires Git 2.40') }
    tmux('send-keys', '-t', 'nmk:0.0', 'Escape')
    until_true('old git notice not dismissed') { !screen.include?('NMK requires Git 2.40') }
    fail('the view left Agents after the failed check') if registry['enabled'] || screen.include?('[ ▤ ]')
    fail('M started despite the failed git check') if File.exist?(prefix('m1') + '.json')
    fail("plain agent restarted: #{File.readlines(prompts).size}") unless File.readlines(prompts).size == 1 && screen.include?('Workspace terminal')
    puts 'PASS Agents view: NMK starts nothing until needed; submit without ok is refused; with old git submit says 「NMK 无法启动」 (2.20.1), a notice shows and the Agents view stays'
    # 换回可用 git：同一轮（ok 仍有效）submit 成功，M 按需拉起并收到提交，视图仍是 Agents。
    File.delete(old_flag)
    reply = spec_ok(plain, 'submit', 'orbit-api#mbliyd', 'Implement mbliyd')
    change = reply.fetch('change_id')
    fail("submit reply #{reply}") unless reply['manager'] == 'm1' && reply['source_n'].to_s.end_with?('-mbliyd')
    am1 = identity('m1')
    received('m1', "submit #{change} development plan 0 from a plain agent")
    fail('the view left Agents after submit') if registry['enabled']
    # O-19：Agents 视图下需求树也从规格检出加载；仓库目录仍然干净。
    until_true('the Agents view did not load the tree from a spec checkout') do
      Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'spec', 'orbit-api-*', 'gsdv-spec')).any?
    end
    clean_repo!(aapi)
    k = identity(cli(am1, 'dispatch', change, 'Implement mbliyd', '--plan', '0').fetch('worker_id'))
    kid = k.fetch('GSDV_AGENT_ID')
    received(kid, change)
    File.write(File.join(@log, 'plain.stop'), '')
    puts "PASS Agents view: after ok a plain agent's submit opens #{change}, M is started on demand and dispatches #{kid}"
    # 进入再离开 N:M:K 视图：K 的进程不变，回到 Agents 后照常收到消息。
    pids = File.readlines(prefix(kid) + '.pids').map(&:to_i)
    tmux('send-keys', '-t', 'nmk:0.0', 'F8')
    until_true('NMK canvas not shown') { screen.include?('[ ▤ ]') && registry['enabled'] }
    tmux('send-keys', '-t', 'nmk:0.0', 'F8')
    until_true('Agents view not back') { !screen.include?('[ ▤ ]') && !registry['enabled'] }
    cli(am1, 'tell', kid, 'still running after the view switch', '--change', change)
    received(kid, 'still running after the view switch')
    fail("#{kid} restarted across the view switch") unless File.readlines(prefix(kid) + '.pids').map(&:to_i) == pids
    fail("#{kid} process gone") unless (Process.kill(0, pids.last) rescue false)
    puts "PASS view switch: entering and leaving N:M:K keeps #{kid} running; it still gets M's message in the Agents view"
    E2eCleanup.stop_tmux(@socket)
    @nmk_dir = nil
    exit if ENV['NMK_MR_ONLY'] == 'agent'
  end

  # X. 同意图跨仓库（独立 gsdv，自建 alpha / beta，NMK_MR_ONLY=xrepo 只跑这段）：变更的仓库取自它的节点，
  #    不取车道（车道在有 worktree 时才有）。最多 2 个 worktree：alpha 的 as0001、as0002 先占满，beta 的
  #    bs0001 排队（有分支名、没有车道）。as0001 的 result 进门槛（以前把 bs0001 的同名分支在 alpha 里解析成
  #    as0001 自己的分支，报「contains commit … of <bs0001 的变更>」）；as0002 合进 as0001 的分支后被拒。
  unless %w[main agent parts r8 init branch].include?(ENV['NMK_MR_ONLY'])
    xroot = File.join(@tmp, 'x')
    xws = File.join(xroot, 'xws')
    @log = File.join(xroot, 'providers')
    @store = File.join(xroot, 'store', 'store.json')
    @home = File.join(xroot, 'home')
    @binary = File.join(xroot, 'gsdv')
    xbin = File.join(xroot, 'bin')
    FileUtils.mkdir_p([xws, @log, File.dirname(@store), @home, xbin], mode: 0o700)
    abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
    system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
    %w[codex claude].each { |name| File.symlink(fixture, File.join(xbin, name)) }
    File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = MR Fixture\n\temail = mr@example.test\n")
    # 一个带验证 case 的 step；两个仓库的 task 都写同一个意图，于是分支同名（2.9）。
    xstep = ->(id) { "## [ ]#{id} Step #{id}\nWork of #{id}.\n\n### 需要验证如下\n#### Check #{id} case {#c#{id[-3..]}}\n\n" }
    xrepo = lambda do |name, root_id, steps|
      dir = File.join(xws, name)
      folder = File.join(dir, 'gsdv-spec', 'ps', 'px01.core')
      FileUtils.mkdir_p(folder)
      File.write(File.join(dir, 'gsdv-spec', "#{root_id}.root.md"), "# #{name}\n")
      File.write(File.join(folder, 'root.md'), "# core\n\nProject.\n")
      File.write(File.join(folder, 'tx01.task-share.md'), "# share\n\n意图：shared-x\n\n#{steps.map(&xstep).join}")
      git(dir, 'init', '-q', '-b', 'main')
      git(dir, 'add', '-A')
      git(dir, 'commit', '-q', '-m', 'fixture')
      dir
    end
    xrepo.('alpha', 'a1r1', %w[as0001 as0002])
    xrepo.('beta', 'b1r1', %w[bs0001])
    File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                        nmk_defaults: {agent: 'codex'},
                        workspaces: [{path: xws, agent_kind: 'claude', nmk: {managers: {m1: 'M1'}, intents: {'shared-x' => 'm1'},
                                                                           branches: {repos: {'alpha' => 'main', 'beta' => 'main'}}}}]}.to_json)
    xenv = ['env', '-i', "HOME=#{@home}", "PATH=#{xbin}:#{ENV.fetch('PATH')}", "TMPDIR=#{xroot}",
            "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
            'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'NMK_FIXTURE_PLAIN_TURNS=1', 'GSDV_NMK_TICK_MS=200',
            'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600']
    tmux('new-session', '-d', '-x', '200', '-y', '50', '-c', xws, '-s', 'nmk',
         "exec #{Shellwords.join([*xenv, @binary, 'tui', '--fps', '30', '--agent=claude'])}")
    xplain_file = File.join(@log, 'plain.json')
    xplain = until_true('plain agent did not start') { JSON.parse(File.read(xplain_file)) if File.size?(xplain_file) }
    tmux('send-keys', '-l', '-t', 'nmk:0.0', 'ok')
    tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
    @nmk_dir = until_true('journal folder missing') do
      Dir.glob(File.join(File.dirname(@store), '**', 'events.jsonl')).map { |f| File.dirname(f) }.first
    end
    until_true('ok not confirmed') { journal.find { |row| row['ev'] == 'spec_ok' && row['confirmed'] } }
    xchanges = {'as0001' => 'alpha#as0001', 'as0002' => 'alpha#as0002', 'bs0001' => 'beta#bs0001'}
               .transform_values { |target| spec_ok(xplain, 'submit', target, "Implement #{target}").fetch('change_id') }
    xm1 = identity('m1')
    xk = {} # K of each step, e.g. {'as0001' => 'k1'}; a K starts only once it has a worktree.
    xtree = ->(step) { registry.dig('worktrees', xk[step], 'path') }
    xdispatch = lambda do |step|
      reply = cli(xm1, 'dispatch', xchanges[step], "Implement #{step}", '--plan', '0')
      xk[step] = reply.fetch('worker_id')
      reply.fetch('branch')
    end
    # alpha 的两个各有 worktree；第二个同意图变更在 alpha 里得到 -<stepid>。
    {'as0001' => 'nmk/main-shared-x', 'as0002' => 'nmk/main-shared-x-as0002'}.each do |step, name|
      branch = xdispatch.(step)
      fail("#{step} branch #{branch}, expected #{name}") unless branch == name
      until_true("#{step} has no worktree") { xtree.(step) && File.directory?(xtree.(step)) }
      until_true("#{step} has no lane") { registry.dig('changes', xchanges[step], 'base') == {'repo' => 'alpha', 'branch' => 'main'} }
    end
    # beta 的 bs0001：同一个分支名，在 beta 里有自己的车道和 worktree。
    branch = xdispatch.('bs0001')
    fail("bs0001 branch #{branch}, expected nmk/main-shared-x") unless branch == 'nmk/main-shared-x'
    until_true('bs0001 branch not in the ledger') { registry.dig('changes', xchanges['bs0001'], 'branches')&.values == ['nmk/main-shared-x'] }
    until_true('bs0001 has no beta lane') { registry.dig('changes', xchanges['bs0001'], 'base') == {'repo' => 'beta', 'branch' => 'main'} }
    # as0001 提交并交付：beta 的同名分支不参与 alpha 的混入检查，result 的 --cmd 通过、交付记下。
    deliver(identity(xk['as0001']), xchanges['as0001'], 'as0001.txt')
    puts "PASS same intent across repositories: #{xchanges['as0001']} (alpha) delivers on nmk/main-shared-x while #{xchanges['bs0001']} (beta) holds the same name"
    # 对照：同一仓库里 as0002 的分支合进了 as0001 的提交 -> 仍被拒。
    ctree = xtree.('as0002')
    git(ctree, 'merge', '-q', '--no-edit', 'nmk/main-shared-x')
    File.write(File.join(ctree, 'as0002.txt'), "as0002 work\n")
    git(ctree, 'add', '--', 'as0002.txt')
    git(ctree, 'commit', '-q', '-m', 'as0002 work')
    err = rejected(identity(xk['as0002']), "of #{xchanges['as0001']} (nmk/main-shared-x)",
                   *result_args(identity(xk['as0002']), xchanges['as0002'], 'test -f as0002.txt'))
    fail("refusal: #{err}") unless err.include?('contains commit')
    puts "PASS same repository: #{xchanges['as0002']}'s branch carrying #{xchanges['as0001']}'s commit is still refused"
    system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL)
    @nmk_dir = nil
    exit if ENV['NMK_MR_ONLY'] == 'xrepo'
  end

  # B. 目标分支归 gsdv（独立 gsdv，自建仓库 bws，NMK_MR_ONLY=branch 只跑这段）：root 文档写着旧的
  #    `目标分支：release/1.0`。加载时导入台账（branches.repos[""] = release/1.0），gsdv 在 release/1.0 上以一个
  #    规格提交删掉这行（文档变更流一行：作者 gsdv）；c1 从 release/1.0 切出、合入 release/1.0。工作区 N
  #    `nmk branch bws main` 之后，TUI 工作区汇总的默认分支列从 release/1.0 变成 main，main 上还留着的旧行
  #    被删（不重新导入），c2 从 main 切出、合入 main。
  unless %w[main agent parts r8 xrepo init].include?(ENV['NMK_MR_ONLY'])
    broot = File.join(@tmp, 'b')
    bws = File.join(broot, 'bws')
    @workspace = bws
    @log = File.join(broot, 'providers')
    @store = File.join(broot, 'store', 'store.json')
    @home = File.join(broot, 'home')
    @binary = File.join(broot, 'gsdv')
    bbin = File.join(broot, 'bin')
    FileUtils.mkdir_p([bws, @log, File.dirname(@store), @home, bbin], mode: 0o700)
    abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
    system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
    %w[codex claude].each { |name| File.symlink(fixture, File.join(bbin, name)) }
    File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = MR Fixture\n\temail = mr@example.test\n")
    bstep = ->(id) { "## [ ]#{id} Step #{id}\nWork of #{id}.\n\n### 需要验证如下\n#### Check #{id} case {#c#{id[-3..]}}\n\n" }
    folder = File.join(bws, 'gsdv-spec', 'ps', 'pb01.rel')
    FileUtils.mkdir_p(folder)
    broot_md = 'gsdv-spec/b1r1.root.md'
    File.write(File.join(bws, broot_md), "# bws\n\n意图：e2e\n\n目标分支：release/1.0\n")
    File.write(File.join(folder, 'root.md'), "# rel\n\nProject.\n")
    File.write(File.join(folder, 'tb01.task-ship.md'), "# ship\n\n#{%w[rb0001 rb0002].map(&bstep).join}")
    File.write(File.join(bws, 'README.md'), "bws\n")
    git(bws, 'init', '-q', '-b', 'main')
    git(bws, 'add', '-A')
    git(bws, 'commit', '-q', '-m', 'fixture')
    git(bws, 'branch', 'release/1.0')
    bdev = ->(step) { {source_n: "n-root-b1r1-pb01-tb01-#{step}", manager: 'm1', intent: 'e2e', kind: 'development', text: "Implement #{step}", workers: [], results: {}} }
    File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                        nmk_defaults: {agent: 'codex'},
                        workspaces: [{path: bws, agent_kind: 'codex',
                                      nmk: {enabled: true, managers: {m1: 'e2e'}, intents: {e2e: 'm1'},
                                            changes: {c1: bdev.('rb0001'), c2: bdev.('rb0002')}}}]}.to_json)
    benv = ['env', '-i', "HOME=#{@home}", "PATH=#{bbin}:#{ENV.fetch('PATH')}", "TMPDIR=#{broot}",
            "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
            'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600']
    tmux('new-session', '-d', '-x', '200', '-y', '50', '-c', bws, '-s', 'nmk',
         "exec #{Shellwords.join([*benv, @binary, 'tui', '--fps', '30', '--agent=codex'])}")
    until_true('the N:M:K view did not show the workspace', 60) do
      tmux('send-keys', '-t', 'nmk:0.0', 'F8') unless screen.include?('Workspace bws')
      sleep 1
      screen.include?('Workspace bws')
    end
    @nmk_dir = until_true('journal folder missing') do
      Dir.glob(File.join(File.dirname(@store), '**', 'events.jsonl')).map { |f| File.dirname(f) }.first
    end
    why = '目标分支改由 gsdv 设置，不再写在文档里'
    feed = ->(repo) { registry['doc_changes'].to_a.select { |row| row['why'] == why && row['repo'] == repo } }
    # 导入与删行：台账记下 release/1.0，release/1.0 上的 root 不再有这行，main 不是规格分支、不动。
    main_head = head(bws, 'main')
    until_true('目标分支：release/1.0 was not imported and removed', 60) do
      registry.dig('branches', 'repos', '') == 'release/1.0' && feed.('').size == 1 &&
        !git(bws, 'show', "release/1.0:#{broot_md}").include?('目标分支')
    end
    row = feed.('').first
    fail("migration row #{row}") unless row['n'] == 'gsdv' && row['paths'] == [broot_md] && row['label'] == 'bws'
    fail('the migration touched main') unless head(bws, 'main') == main_head
    puts "PASS import: 目标分支：release/1.0 is in gsdv's ledger and removed on release/1.0 by one gsdv commit (#{row['commit'][0, 7]}), shown in the feed: #{row.slice('n', 'label', 'why')}"
    # The workspace summary (TUI) shows the default branch gsdv holds.
    click('Workspace bws')
    until_true('the workspace summary does not show release/1.0') { screen.lines.any? { |l| l =~ /\bbws\s+release\/1\.0\s/ } }
    bm1 = identity('m1')
    # 派工（gsdv 选 K），交付、自动验收、合入；返回合入的变更所在车道。示例：bland.('c1', 'c1.txt')。
    bland = lambda do |change, file|
      worker = cli(bm1, 'dispatch', change, "Implement #{change}", '--plan', '0').fetch('worker_id')
      # gsdv may reuse a free K: wait until its tree holds this change.
      until_true("#{change} has no worktree") { registry.dig('worktrees', worker).then { |t| t['path'] if t && t['change'] == change } }
      deliver(identity(worker), change, file)
      until_true("#{change} did not land", 90) { registry.dig('changes', change, 'landed_at') }
      registry.dig('changes', change, 'base')
    end
    lane1 = bland.('c1', 'c1.txt')
    fail("c1 lane #{lane1}") unless lane1 == {'repo' => '', 'branch' => 'release/1.0'}
    fail('release/1.0 lacks c1') unless git(bws, 'show', 'release/1.0:c1.txt') == "c1 work\n"
    fail('main got c1') if system('git', '-C', bws, 'cat-file', '-e', 'main:c1.txt', err: File::NULL)
    puts 'PASS landing after the import: c1 is cut from and lands on release/1.0; main does not get it'
    # 用户改主意：工作区 N 照用户的话设成 main。
    node_menu('Workspace bws', 'Start agent')
    bws_n = identity('n-ws')
    set = cli(bws_n, 'branch', 'bws', 'main')
    fail("branch reply #{set}") unless set['branch'] == 'main' && set['previous'] == 'release/1.0' && set['repo'] == 'bws'
    listed = cli(bws_n, 'branch')
    fail("branch list #{listed}") unless listed['repos'].to_a.any? { |r| r['repo'] == 'bws' && r['set'] == 'main' }
    until_true('the ledger does not hold main') { registry.dig('branches', 'repos', '') == 'main' }
    # main 是新的规格分支：它的 root 上还留着旧行，gsdv 删掉它，不重新导入 release/1.0。
    until_true('the old line on main was not removed', 60) { feed.('').size == 2 && !git(bws, 'show', "main:#{broot_md}").include?('目标分支') }
    fail("the line on main was imported again: #{registry['branches']}") unless registry.dig('branches', 'repos', '') == 'main'
    click('Workspace bws')
    summary = until_true('the workspace summary does not show main') { screen.lines.find { |l| l =~ /\bbws\s+main\s/ } }
    lane2 = bland.('c2', 'c2.txt')
    fail("c2 lane #{lane2}") unless lane2 == {'repo' => '', 'branch' => 'main'}
    fail('main lacks c2') unless git(bws, 'show', 'main:c2.txt') == "c2 work\n"
    fail('release/1.0 got c2') if system('git', '-C', bws, 'cat-file', '-e', 'release/1.0:c2.txt', err: File::NULL)
    puts "PASS nmk branch: after `branch bws main` the TUI summary reads #{summary.strip.squeeze(' ').inspect}, the old line on main is removed without a re-import, and c2 is cut from and lands on main"
    system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL)
    @nmk_dir = nil
    exit if ENV['NMK_MR_ONLY'] == 'branch'
  end

  # O-44（orbit 01:20:39 ner8「开始全部，四个都提交开发」）：协同 task 的 N 在用户开启的一轮里跑
  # `start-steps --parts`（独立 gsdv，自建 alpha / beta / gamma 三个仓库，NMK_MR_ONLY=parts 只跑这段）。
  # 本 task 自己的 step 照旧；step 部分本身、task 部分的未完成直接 step 各记授权（来源 = task N）并拉起
  # 不在线的 N，由它们各自提交；project 部分进 skipped，解析不了的进 failed，已勾选的不动；再跑一次时
  # 已提交、已有授权的都在 active，不重复投递。
  unless %w[main agent r8 init branch].include?(ENV['NMK_MR_ONLY'])
    proot = File.join(@tmp, 'p')
    pws = File.join(proot, 'pws')
    @log = File.join(proot, 'providers')
    @store = File.join(proot, 'store', 'store.json')
    @home = File.join(proot, 'home')
    @binary = File.join(proot, 'gsdv')
    pbin = File.join(proot, 'bin')
    FileUtils.mkdir_p([pws, @log, File.dirname(@store), @home, pbin], mode: 0o700)
    abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
    system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
    %w[codex claude].each { |name| File.symlink(fixture, File.join(pbin, name)) }
    File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = MR Fixture\n\temail = mr@example.test\n")
    # 一个 step（带一个验证 case：development 提交要求 step 有已提交的 case）。
    pstep = ->(box, id, title) { "## [#{box}]#{id} #{title}\n#{title}的说明。\n\n### 需要验证如下\n#### #{title} case {#c#{id[-3..]}}\n\n" }
    # 一个仓库：root.md、一个 project、若干 task 文件，提交在 main 上（目标分支 main 记在 gsdv 的台账里）。
    prepo = lambda do |name, root_id, project, tasks|
      dir = File.join(pws, name)
      folder = File.join(dir, 'gsdv-spec', 'ps', project)
      FileUtils.mkdir_p(folder)
      File.write(File.join(dir, 'gsdv-spec', "#{root_id}.root.md"), with_repo_intent("# #{name}\n"))
      File.write(File.join(folder, 'root.md'), "# #{project.split('.', 2).last}\n\n项目说明。\n")
      tasks.each { |file, text| File.write(File.join(folder, file), text) }
      git(dir, 'init', '-q', '-b', 'main')
      git(dir, 'add', '-A')
      git(dir, 'commit', '-q', '-m', 'fixture')
    end
    coord = "# coord\n\n协同任务。\n\n#{pstep.(' ', 'own0a1', '自己的部分')}## References\n" \
            "[1] beta#bs0001 — beta 的一个 step\n" \
            "[2] beta#pb01/tb01 — beta 的一个 task\n" \
            "[3] gamma#pg01 — gamma 的 project\n" \
            "[4] gamma#zz9999 — 不存在的 step\n" \
            "[5] gamma#gs0002 — 已勾选的 step\n" \
            "[6] gamma#gs0001 — gamma 的一个 step\n"
    prepo.('alpha', 'a1r1', 'pa01.core', {'tq01.task-coord.md' => coord})
    prepo.('beta', 'b1r1', 'pb01.lib', {'tb00.task-one.md' => "# one\n\n#{pstep.(' ', 'bs0001', 'Beta 单步')}",
                                        'tb01.task-two.md' => "# two\n\n#{pstep.(' ', 'bs0002', 'Beta 二')}#{pstep.('x', 'bs0003', 'Beta 三')}"})
    prepo.('gamma', 'g1r1', 'pg01.app', {'tg01.task-app.md' => "# app\n\n#{pstep.(' ', 'gs0001', 'Gamma 一')}#{pstep.('x', 'gs0002', 'Gamma 二')}"})
    File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                        nmk_defaults: {agent: 'codex'},
                        workspaces: [{path: pws, agent_kind: 'codex', nmk: {enabled: true, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'},
                                                                         branches: {repos: %w[alpha beta gamma].to_h { |name| [name, 'main'] }}}}]}.to_json)
    penv = ['env', '-i', "HOME=#{@home}", "PATH=#{pbin}:#{ENV.fetch('PATH')}", "TMPDIR=#{proot}",
            "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
            'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600']
    tmux('new-session', '-d', '-x', '200', '-y', '50', '-c', pws, '-s', 'nmk',
         "exec #{Shellwords.join([*penv, @binary, 'tui', '--fps', '30', '--agent=codex'])}")
    @nmk_dir = until_true('journal folder missing') do
      Dir.glob(File.join(File.dirname(@store), '**', 'spec')).map { |f| File.dirname(f) }.first
    end
    # 用户在协同 task 的 N 里说「全部开始」：这一轮里 N 跑 `start-steps --parts`（fixture 的 line-run）。
    File.write(File.join(@log, 'line-run-tq01'), ['start-steps', '--parts'].to_json)
    pick_repo('alpha')
    row_menu('coord', 'Start agent')
    task = agent_ending('tq01')
    task_n = task.fetch('GSDV_AGENT_ID')
    tmux('send-keys', '-t', 'nmk:0.0', 'F7') if screen.include?('[F7 Back]')
    say_start = lambda do |words|
      File.delete(prefix(task_n) + '.ran') rescue nil
      open_terminal('coord')
      tmux('send-keys', '-l', '-t', 'nmk:0.0', words)
      tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
      ran = until_true('start-steps --parts did not run in the user turn') do
        JSON.parse(File.read(prefix(task_n) + '.ran')) if File.exist?(prefix(task_n) + '.ran')
      end
      fail("start-steps --parts: #{ran}") unless ran['status'].zero?
      JSON.parse(ran['out'])
    end
    first = say_start.('全部开始')
    ends = ->(ids, *suffixes) { ids.size == suffixes.size && suffixes.all? { |s| ids.any? { |id| id.end_with?("-#{s}") } } }
    parts = first.fetch('parts')
    fail("own steps #{first}") unless ends.(first.fetch('queued'), 'own0a1') && first.fetch('active').empty?
    fail("parts queued #{parts}") unless ends.(parts.fetch('queued'), 'bs0001', 'bs0002', 'gs0001') && parts.fetch('active').empty?
    fail("project part not skipped #{parts}") unless parts.fetch('skipped').size == 1 && parts['skipped'].first.include?('pg01')
    fail("unresolved part not failed #{parts}") unless parts.fetch('failed').size == 1 && parts['failed'].keys.first.include?('zz9999')
    # 各部分不在线的 step N 被拉起，第一条 digest 就是授权（来源 = task N）；已勾选的 step 不动。
    part_ns = %w[bs0001 bs0002 gs0001].to_h { |s| [s, agent_ending(s)] }
    part_ns.each_value { |env| received(env.fetch('GSDV_AGENT_ID'), "开工：提交开发（来源 #{task_n}") }
    grants = registry['submit_grants'] || {}
    fail("grants #{grants.keys}") unless ends.(grants.keys, 'own0a1', 'bs0001', 'bs0002', 'gs0001') &&
                                         grants.values.all? { |grant| grant['by'] == task_n }
    %w[bs0003 gs0002].each do |s|
      fail("ticked step #{s} was started") if Dir.glob(File.join(@log, '*.json')).any? { |f| File.read(f).include?("-#{s}\"") }
    end
    # 各自提交：一轮不是用户开启的也放行（授权），用掉即止。
    submitted = part_ns.to_h { |s, env| [s, cli(env, 'submit', 'development', "#{s} 的工作").fetch('change_id')] }
    until_true("grants not used #{registry['submit_grants']}") { ends.((registry['submit_grants'] || {}).keys, 'own0a1') }
    # 再说一次：已提交的部分与已有授权的本 task step 都在 active，不重复投递。
    second = say_start.('再全部开始一次')
    fail("second own #{second}") unless second.fetch('queued').empty? && ends.(second.fetch('active'), 'own0a1')
    fail("second parts #{second['parts']}") unless second.dig('parts', 'queued').empty? &&
                                                   ends.(second.dig('parts', 'active'), 'bs0001', 'bs0002', 'gs0001')
    part_ns.each_value do |env|
      id = env.fetch('GSDV_AGENT_ID')
      fail("#{id} asked twice") unless count(id, '开工：提交开发') == 1
    end
    fail("changes #{submitted}") unless submitted.all? { |s, c| registry.dig('changes', c, 'source_n').to_s.end_with?("-#{s}") }
    puts "PASS O-44: start-steps --parts starts the task's own step and forwards to step parts and a task part's open steps (each submits for itself: #{submitted.values.join(', ')}); project part skipped, unresolved failed, ticked untouched; a repeat is all active"

    # O-59（第七轮：3538f0 写「格式见 task-due 协同契约」，c32 的 show 只给 orbit-common 一个提交）：每个
    # 部分的 plan 0 快照同时记下 step 所在仓库（beta / gamma）与沿 References 向上的协同 task（alpha 的
    # coord；bs0002 经 task 部分 tb01 再向上）所在仓库的提交；派工与 K 的 show 给出两种读法。
    pm1 = identity('m1')
    heads = %w[alpha beta gamma].to_h { |name| [name, git(File.join(pws, name), 'rev-parse', 'main').strip] }
    kids = submitted.to_h { |s, c| [s, cli(pm1, 'dispatch', c, "Implement #{s}", '--plan', '0').fetch('worker_id')] }
    submitted.each do |s, c|
      snap = until_true("#{c} plan 0 snapshot") { registry.dig('changes', c, 'plan_specs', '0') }
      repo = s.start_with?('bs') ? 'beta' : 'gamma'
      refs = snap['references'].to_a
      fail("#{c} snapshot #{snap}") unless snap['commit'] == heads[repo] && snap['repo'] == repo && refs.size == 1 &&
                                         refs[0]['node'].end_with?('tq01') && refs[0]['repo'] == 'alpha' &&
                                         refs[0]['commit'] == heads['alpha'] &&
                                         refs[0]['document'] == 'gsdv-spec/ps/pa01.core/tq01.task-coord.md'
      assignment = received(kids[s], "assignment #{c} plan 0")
      fail("#{c} assignment lacks the coordination node: #{assignment}") unless assignment.include?("Coordination node #{refs[0]['node']}")
      spec_view = cli(identity(kids[s]), 'show', c).fetch('spec')
      own = Open3.capture2(*Shellwords.split(spec_view.fetch('read'))).first
      contract = Open3.capture2(*Shellwords.split(spec_view.dig('references', 0, 'read'))).first
      fail("#{c} reads #{spec_view}: #{own} / #{contract}") unless own.include?(s) && contract.include?('协同任务。')
    end
    puts "PASS O-59: plan 0 of #{submitted.values.join(', ')} records its step's repository and alpha (the coordination task above it); the assignment and the K's show read both"

    # O-58 + O-59（第七轮 00:28:49：bftc 改契约的 note 只点了同仓库的 c34，还说「改动不会到 K」）：bs0001
    # 的 K 在等 coord N 的决策时，coord N 改契约；note 列出 beta / gamma 的三个在途变更（各自的 K 在下次
    # 派工读到；只有作废某条 case 时才由各自的 N 发 amend --invalidates）。
    bs = submitted.fetch('bs0001')
    # gsdv started bs0001's N; the user talks to it there so its request goes out at once.
    pick_repo('beta')
    browse('one')
    talk('Beta 单步', part_ns.fetch('bs0001').fetch('GSDV_AGENT_ID'))
    asked = cli(part_ns.fetch('bs0001'), 'request', task_n, 'due 的格式与时区写进契约？').fetch('decision_id')
    cli(identity(kids['bs0001']), 'depend', asked, '--change', bs, '--plan', '0')
    until_true("#{bs} does not wait for #{asked}") do
      registry.dig('changes', bs, 'blocks').to_a.any? { |block| block['waits_for'] == [{'decision' => asked}] }
    end
    # 协同 task 的改动：去掉 O-44 用过的未解析引用 [4]（规格写入只接受能解析的引用）。
    contract_old = File.join(proot, 'contract-old.md')
    contract_new = File.join(proot, 'contract-new.md')
    references = coord[coord.index('## References')..]
    File.write(contract_old, references)
    File.write(contract_new, references.sub("[4] gamma#zz9999 — 不存在的 step\n", '').sub('[5] ', '[4] ').sub('[6] ', '[5] '))
    note = cli(task, 'spec', 'edit', task_n, '--old-file', contract_old, '--new-file', contract_new)['note'].to_s
    submitted.each do |s, c|
      repo = s.start_with?('bs') ? 'beta' : 'gamma'
      line = note.lines.find { |l| l.start_with?("#{c}（#{repo}）正由 #{kids[s]} 开发") }
      fail("coord note lacks #{c}: #{note}") unless line&.include?("告诉 #{c} 的 N")
      fail("coord note for #{c}: #{line}") unless line.include?('K 会在下次派工读到') && line.include?("amend #{c} --invalidates")
    end
    puts "PASS O-59: the coordination task's edit note lists #{submitted.values.join(', ')} in beta / gamma; each reads it at its next dispatch, an amend only for a voided case"
    E2eCleanup.stop_tmux(@socket)
    @nmk_dir = nil
    exit if ENV['NMK_MR_ONLY'] == 'parts'
  end

  # 新仓库首份规格（独立 gsdv，NMK_MR_ONLY=init 只跑这段）：alpha 有规格；echo（没有远端）、juliet（嵌套在
  # svc/ 下）、golf / hotel（有 origin，`dev` 只在本地，目录分别停在 main / dev）都没有规格。工作区 N 对每个
  # 仓库先 `branch 仓库 分支`（目标分支归 gsdv，不写进文档）-> `spec init` -> `add-project` -> 立即
  # `add-task 仓库#新 project`：每条一次成功，回复不带 note，提交都在设置的分支上。打开 golf 新 task 的 N 时 fetch 它的车道：origin 没有 `dev` 记作
  # `remote_fetch {ok: true, remote: "none"}`，不是失败。
  unless %w[main agent parts r8 xrepo branch].include?(ENV['NMK_MR_ONLY'])
    iroot = File.join(@tmp, 'i')
    iws = File.join(iroot, 'iws')
    @workspace = iws
    @log = File.join(iroot, 'providers')
    @store = File.join(iroot, 'store', 'store.json')
    @home = File.join(iroot, 'home')
    @binary = File.join(iroot, 'gsdv')
    ibin = File.join(iroot, 'bin')
    FileUtils.mkdir_p([iws, @log, File.dirname(@store), @home, ibin], mode: 0o700)
    abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
    system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
    %w[codex claude].each { |name| File.symlink(fixture, File.join(ibin, name)) }
    File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = MR Fixture\n\temail = mr@example.test\n")
    # 一个只有 README 的仓库（main 上一个提交）。示例：irepo.('svc/juliet') -> /…/iws/svc/juliet。
    irepo = lambda do |rel, files = {'README.md' => "#{File.basename(rel)}\n"}|
      dir = File.join(iws, rel)
      files.each do |path, text|
        FileUtils.mkdir_p(File.dirname(File.join(dir, path)))
        File.write(File.join(dir, path), text)
      end
      git(dir, 'init', '-q', '-b', 'main')
      git(dir, 'add', '-A')
      git(dir, 'commit', '-q', '-m', 'fixture')
      dir
    end
    irepo.('alpha', {'gsdv-spec/a1r1.root.md' => "# alpha\n\n目标分支：main\n"})
    irepo.('echo')
    irepo.('svc/juliet')
    %w[golf hotel].each do |name|
      dir = irepo.(name)
      bare = File.join(iroot, "#{name}.git")
      git(iroot, 'clone', '-q', '--bare', dir, bare)
      git(dir, 'remote', 'add', 'origin', bare)
      git(dir, 'fetch', '-q', 'origin')
      git(dir, 'remote', 'set-head', 'origin', 'main')
      git(dir, 'branch', 'dev')
      git(dir, 'switch', '-q', 'dev') if name == 'hotel'
    end
    # kilo（真实现场的形状）：从本地 bare 远端 `--filter=blob:none` 克隆的部分克隆，开着 cone 模式的
    # sparse-checkout（只要 src/），目录停在不相关的第三个分支 fix/one（没有规格），origin/HEAD ->
    # origin/rel，本地另有 dev/two；规格分支 rel 的对象先取到本地，之后远端不可达。
    kseed = File.join(iroot, 'kilo-seed')
    FileUtils.mkdir_p(File.join(kseed, 'src'))
    5.times { |n| File.write(File.join(kseed, 'src', "base#{n}.txt"), "base #{n}\n") }
    git(kseed, 'init', '-q', '-b', 'rel')
    git(kseed, 'add', '-A')
    git(kseed, 'commit', '-q', '-m', 'base')
    git(kseed, 'branch', 'fix/one')
    git(kseed, 'branch', 'dev/two')
    5.times { |n| File.write(File.join(kseed, 'src', "rel#{n}.txt"), "rel only #{n}\n") }
    File.write(File.join(kseed, 'VERSION'), "1.15.0\n")
    git(kseed, 'add', '-A')
    git(kseed, 'commit', '-q', '-m', 'release work')
    kbare = File.join(iroot, 'kilo.git')
    git(iroot, 'clone', '-q', '--bare', kseed, kbare)
    git(kbare, 'config', 'uploadpack.allowFilter', 'true')
    git(kbare, 'config', 'uploadpack.allowAnySHA1InWant', 'true')
    kilo = File.join(iws, 'kilo')
    git(iroot, 'clone', '-q', '--filter=blob:none', '--no-checkout', "file://#{kbare}", kilo)
    git(kilo, 'switch', '-q', 'rel')
    git(kilo, 'switch', '-q', 'fix/one')
    git(kilo, 'branch', 'dev/two', 'origin/dev/two')
    git(kilo, 'sparse-checkout', 'set', 'src')
    fail('kilo origin/HEAD') unless git(kilo, 'symbolic-ref', 'refs/remotes/origin/HEAD').strip == 'refs/remotes/origin/rel'
    File.rename(kbare, "#{kbare}.gone")
    File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                        nmk_defaults: {agent: 'codex'},
                        workspaces: [{path: iws, agent_kind: 'codex', nmk: {enabled: true, managers: {m1: 'M1'}}}]}.to_json)
    ienv = ['env', '-i', "HOME=#{@home}", "PATH=#{ibin}:#{ENV.fetch('PATH')}", "TMPDIR=#{iroot}",
            "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
            'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600']
    tmux('new-session', '-d', '-x', '200', '-y', '50', '-c', iws, '-s', 'nmk',
         "exec #{Shellwords.join([*ienv, @binary, 'tui', '--fps', '30', '--agent=codex'])}")
    @nmk_dir = until_true('journal folder missing') do
      Dir.glob(File.join(File.dirname(@store), '**', 'spec')).map { |f| File.dirname(f) }.first
    end
    node_menu('Workspace iws', 'Start agent')
    nws = identity('n-ws')
    # Opening is not presence: the user talks to the workspace N, so its spec writes commit at once.
    talk('Workspace iws', 'n-ws')
    body = File.join(iroot, 'body.md')
    # 工作区 N 的一条命令，只跑一次（不重试）：失败或回复带 note 即结束。示例：ws_once.('spec', 'init', 'echo', …)。
    # 回复最多等 60 秒：等不到就杀掉这条命令并失败，不挂住整个脚本。示例：ws_reply.('spec', 'init', 'echo', …)。
    ws_reply = lambda do |*args|
      env = nws.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
      Open3.popen3(env, @binary, 'nmk', *NmkWhy.args(args)) do |stdin, stdout, stderr, waiter|
        stdin.close
        unless waiter.join(60)
          Process.kill('KILL', waiter.pid)
          fail("n-ws #{args.join(' ')} got no reply within 60 s")
        end
        fail("nmk #{args.join(' ')}: #{stderr.read}") unless waiter.value.success?
        JSON.parse(stdout.read)
      end
    end
    ws_once = lambda do |*args|
      reply = ws_reply.(*args)
      fail("n-ws #{args.join(' ')} replied with a note: #{reply}") if reply['note']
      reply
    end
    projects = {}
    # (仓库, gsdv 里设的目标分支（nil 不设）, 期望的规格分支)；kilo 不设，规格分支取 origin/HEAD。
    [['echo', 'main', 'main'], ['juliet', 'main', 'main'], ['golf', 'dev', 'dev'], ['hotel', 'dev', 'dev'],
     ['kilo', nil, 'rel']].each do |name, declared, branch|
      dir = name == 'juliet' ? File.join(iws, 'svc', 'juliet') : File.join(iws, name)
      set = declared && ws_once.('branch', name, declared)
      fail("#{name} branch reply #{set}") if declared && set['branch'] != declared
      File.write(body, "# #{name}\n\n首份规格。\n")
      ws_once.('spec', 'init', name, '--file', body)
      File.write(body, "# 运维\n\n部署运维。\n")
      project = ws_once.('spec', 'add-project', name, '--name', 'ops', '--file', body).fetch('node')
      projects[name] = project
      File.write(body, "# 灰度\n\n分批灰度发布。\n")
      task = ws_once.('spec', 'add-task', "#{name}##{project}", '--name', 'rollout', '--file', body)
      fail("#{name} task on #{task['branch']}") unless task['branch'] == branch
      files = git(dir, 'ls-tree', '-r', '--name-only', branch, '--', 'gsdv-spec').lines.map(&:strip)
      fail("#{name} #{branch} lacks the task: #{files}") unless files.include?("gsdv-spec/ps/#{project}.ops/#{task['node']}.task-rollout.md")
    end
    fail('kilo directory left its branch') unless git(kilo, 'symbolic-ref', '--short', 'HEAD').strip == 'fix/one'
    failed = journal.select { |row| row['ev'] == 'cmd' && !row['ok'] }
    fail("workspace N commands failed: #{failed}") unless failed.empty?
    puts 'PASS spec init: a repository without a spec (no remote, nested, origin with a local-only branch, a sparse partial clone on a third branch without a declaration) takes init, add-project and an immediate add-task into the new project, each answered once without a note'

    # 加载读不到规格分支时要说出来：kilo 的检出记录指向一个不存在的提交（同步必然出错）。新 project 的回复
    # 不挂住、不让重试，而是说明那次加载为什么读不到 kilo；日志有 WARN（仓库 + 原因），树里 kilo 仍是检出
    # 停留的内容并标明不是分支头（它的节点不消失）。
    kilo_head = Dir.glob(File.join(@nmk_dir, 'spec', 'kilo-*.head')).first || fail('kilo spec checkout missing')
    File.write(kilo_head, "#{'0' * 40}\n")
    File.write(body, "# 告警\n\n告警规则。\n")
    broken = ws_reply.('spec', 'add-project', 'kilo', '--name', 'alerts', '--file', body)
    note = broken['note'].to_s
    fail("unreadable kilo reply: #{broken}") unless note.include?("kilo##{broken['node']} is committed on rel") &&
                                                note.include?("could not read kilo's spec branch") &&
                                                note.include?('规格检出同步失败')
    # The load's warning is written by the background load, which may finish after the reply.
    log_path = File.join(File.dirname(@store), 'gsdv.log')
    warned = (Timeout.timeout(20) do
      loop do
        line = File.read(log_path).lines.find { |l| l.include?('WARN') && l.include?('kilo：规格检出同步失败') }
        break line if line
        sleep 0.2
      end
    end rescue nil)
    fail("no WARN for the unreadable kilo:\n#{File.read(log_path).lines.last(20).join}") unless warned&.include?("不是 rel 的最新提交")
    # The ops project read before the failure is still a node: add-task into it resolves.
    ws_reply.('spec', 'add-task', "kilo##{projects.fetch('kilo')}", '--name', 'probe', '--file', body)
    puts "PASS unreadable spec branch: kilo's broken checkout gives the add-project reply a note with the load's reason (#{note[0, 80]}…), a WARN in the log, and keeps kilo's nodes"

    # golf 的 `dev` 从没 push：打开它新 task 的 N 时 fetch 车道（golf, dev），远端没有这个分支不是失败。
    pick_repo('golf')
    browse('ops')
    row_menu('rollout', 'Start agent')
    lane = 'golf · dev'
    row = until_true('opening the golf task N did not fetch its lane') do
      journal.find { |r| r['ev'] == 'remote_fetch' && r['lane'] == lane }
    end
    fail("a local-only branch was journaled as a fetch failure: #{row}") unless row['ok'] && row['remote'] == 'none' &&
                                                                             row['tracking'] == 'origin/dev'
    puts "PASS remote fetch: #{lane} with dev only local is journaled ok with remote none (origin/dev), not as an error"
    system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL)
    @nmk_dir = nil
    exit if ENV['NMK_MR_ONLY'] == 'init'
  end


  # 第八轮（orbit 11:16–11:56，独立 gsdv，自建 delta 仓库 + 本地 bare 远端 + 同事克隆，NMK_MR_ONLY=r8 只跑这段）：
  # O-65 task N 交接自己新建的 step；O-63 模型不可用不重试、输入显示未发送，保存 NMK 设置记 stop 并重投
  # 被打断的一轮；O-66 用户 `git pull --rebase` 改写 NMK 的规格提交后在途 K 被通知、交付不被拒、快照
  # 由 refs/nmk/snap 保活、合入后清掉；O-64 只读 fetch：远端有新提交时提示落后，pull 之后待验交付被告知
  # 重新试用、试用目录按新头重建。
  unless %w[main agent parts init branch].include?(ENV['NMK_MR_ONLY'])
    wroot = File.join(@tmp, 'w')
    wws = File.join(wroot, 'wws')
    @log = File.join(wroot, 'providers')
    @store = File.join(wroot, 'store', 'store.json')
    @home = File.join(wroot, 'home')
    @binary = File.join(wroot, 'gsdv')
    wbin = File.join(wroot, 'bin')
    FileUtils.mkdir_p([wws, @log, File.dirname(@store), @home, wbin], mode: 0o700)
    abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
    system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
    %w[codex claude].each { |name| File.symlink(fixture, File.join(wbin, name)) }
    File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = MR Fixture\n\temail = mr@example.test\n")
    wstep = ->(id, title) { "## [ ]#{id} #{title}\n#{title}的说明。\n\n### 需要验证如下\n#### #{title} case {#c#{id[-3..]}}\n\n" }
    delta = File.join(wws, 'delta')
    folder = File.join(delta, 'gsdv-spec', 'ps', 'pd01.app')
    FileUtils.mkdir_p(folder)
    File.write(File.join(delta, 'gsdv-spec', 'd1r1.root.md'), with_repo_intent("# delta\n\n目标分支：main\n"))
    File.write(File.join(folder, 'root.md'), "# app\n\n项目说明。\n")
    task_doc = 'gsdv-spec/ps/pd01.app/td01.task-rwtask.md'
    File.write(File.join(delta, task_doc), "# rwtask\n\n第八轮任务。\n\n背景一。\n\n背景二。\n\n验收说明。\n\n#{wstep.('ds0001', 'Delta 一')}#{wstep.('ds0002', 'Delta 二')}")
    git(delta, 'init', '-q', '-b', 'main')
    git(delta, 'add', '-A')
    git(delta, 'commit', '-q', '-m', 'fixture')
    # 本地 bare 远端（G12=b 只读 fetch 的对象）与同事的克隆。
    remote = File.join(wroot, 'remote', 'delta.git')
    FileUtils.mkdir_p(File.dirname(remote))
    git(wroot, 'clone', '-q', '--bare', delta, remote)
    git(delta, 'remote', 'add', 'origin', remote)
    git(delta, 'fetch', '-q', 'origin')
    git(delta, 'branch', '-q', '-u', 'origin/main', 'main')
    mate = File.join(wroot, 'mate')
    git(wroot, 'clone', '-q', remote, mate)
    mate_push = lambda do |file|
      File.write(File.join(mate, file), "teammate #{file}\n")
      git(mate, 'add', '--', file)
      git(mate, 'commit', '-q', '-m', "teammate #{file}")
      git(mate, 'push', '-q', 'origin', 'main')
    end
    File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                        nmk_defaults: {agent: 'codex'},
                        workspaces: [{path: wws, agent_kind: 'codex', nmk: {enabled: true, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}}}]}.to_json)
    wenv = ['env', '-i', "HOME=#{@home}", "PATH=#{wbin}:#{ENV.fetch('PATH')}", "TMPDIR=#{wroot}",
            "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
            'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600',
            'GSDV_NMK_MAX_WORKTREES=12', 'GSDV_NMK_CONNECT_TIMEOUT_SECS=3', 'GSDV_NMK_PROVIDER_RETRY_SECS=1']
    tmux('new-session', '-d', '-x', '200', '-y', '50', '-c', wws, '-s', 'nmk',
         "exec #{Shellwords.join([*wenv, @binary, 'tui', '--fps', '30', '--agent=codex'])}")
    @nmk_dir = until_true('journal folder missing') do
      Dir.glob(File.join(File.dirname(@store), '**', 'spec')).map { |f| File.dirname(f) }.first
    end
    back = -> { tmux('send-keys', '-t', 'nmk:0.0', 'F7') if screen.include?('[F7 Back]') }
    # 重启过的 agent 换了令牌：先删旧的身份文件，再等新的。
    fresh = ->(id) { File.delete(prefix(id) + '.json') rescue nil }
    fragment = lambda do |old, new|
      File.write(File.join(wroot, 'old.md'), old)
      File.write(File.join(wroot, 'new.md'), new)
      ['--old-file', File.join(wroot, 'old.md'), '--new-file', File.join(wroot, 'new.md')]
    end
    pick_repo('delta')
    row_menu('rwtask', 'Start agent')
    task = agent_ending('td01')
    task_n = task.fetch('GSDV_AGENT_ID')
    # 打开不算用户在场：用户先和 task N 说一句，它的规格修改才立即提交。
    talk('rwtask', task_n)
    # NMK 在本地 main 上的规格提交（还没 push）。
    s1 = cli(task, 'spec', 'edit', task_n, *fragment.('第八轮任务。', '第八轮任务（e1）。')).fetch('commit')
    fail("spec commit #{s1} is not main") unless head(delta, 'main') == s1
    # 用户说「全部开始」：task N 在这一轮 start-steps，两个 step 的 N 各自提交，M 派给两个新 K。
    File.write(File.join(@log, 'line-run-td01'), ['start-steps'].to_json)
    open_terminal('rwtask')
    tmux('send-keys', '-l', '-t', 'nmk:0.0', '全部开始')
    tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
    ran = until_true('start-steps did not run in the user turn') do
      JSON.parse(File.read(prefix(task_n) + '.ran')) if File.exist?(prefix(task_n) + '.ran')
    end
    fail("start-steps: #{ran}") unless ran['status'].zero?
    File.delete(File.join(@log, 'line-run-td01'))
    back.call
    steps = %w[ds0001 ds0002].to_h { |s| [s, agent_ending(s)] }
    steps.each_value { |env| received(env.fetch('GSDV_AGENT_ID'), '开工：提交开发') }
    changes = steps.to_h { |s, env| [s, cli(env, 'submit', 'development', "#{s} 的工作").fetch('change_id')] }
    wm1 = identity('m1')
    kids = changes.to_h { |s, c| [s, cli(wm1, 'dispatch', c, "Implement #{s}", '--plan', '0').fetch('worker_id')] }
    changes.each do |s, c|
      k = kids[s]
      received(k, "assignment #{c} plan 0")
      snap = until_true("#{c} plan 0 snapshot") { registry.dig('changes', c, 'plan_specs', '0') }
      fail("#{c} snapshot #{snap} is not #{s1}") unless snap['commit'] == s1
      ref = until_true("#{c} snapshot ref") do
        git(delta, 'for-each-ref', '--format=%(refname) %(objectname)', "refs/nmk/snap/#{c}/").lines.first
      end
      fail("#{c} snapshot ref #{ref}") unless ref.start_with?("refs/nmk/snap/#{c}/0/delta-") && ref.strip.end_with?(" #{s1}")
      tree = until_true("#{k} worktree") { path = registry.dig('worktrees', k, 'path'); path if path && File.directory?(path) }
      until_true("#{k} branch not cut from #{s1}") { git(tree, 'rev-parse', 'HEAD').strip == s1 }
    end
    puts "PASS O-66: plan 0 of #{changes.values.join(', ')} records #{s1[0, 7]} and keeps it with refs/nmk/snap/<change>/0/<repo>"
    until_true('the dispatch did not fetch the remote') do
      journal.any? { |row| row['ev'] == 'remote_fetch' && row['ok'] && row['lane'] == 'delta · main' && row['behind'].zero? }
    end

    # O-65（11:47:01 gy4g task N 建了 085292 后 handoff 被拒，改用 request d36）：task N 交出自己刚建的 step。
    File.write(File.join(wroot, 'step3.md'), "Delta 三的说明。\n\n### 需要验证如下\n#### Delta 三 case\n")
    added = cli(task, 'spec', 'add-step', 'delta#pd01/td01', '--title', 'Delta 三', '--file', File.join(wroot, 'step3.md'))
    step3 = added.fetch('spec_id')
    until_true("#{step3} is not recorded as made by #{task_n}") { registry.dig('created', step3) == task_n }
    rejected(steps['ds0001'], 'handoff is for the workspace N', 'handoff', step3, '不是我建的')
    handed = cli(task, 'handoff', step3, '背景：第八轮拆出的第三步；组内顺序待定；下一步和用户定验收')
    fail("handoff #{handed}") unless handed['node'].to_s.end_with?(step3.split('/').last)
    until_true('the created mark stayed after the handoff') { registry.dig('created', step3).nil? }
    rejected(task, 'handoff is for the workspace N', 'handoff', step3, '再交一次')
    pick_repo('delta')
    browse('rwtask')
    # The handoff awaits the user in the step N, which is not running: gsdv starts it to prepare.
    step3_n = handed['node']
    note = received(step3_n, "[交接 from #{task_n}]")
    fail("handoff note #{note}") unless note.start_with?('[NMK prepare]') && note.include?('This is a handoff, not a decision') && note.include?('第八轮拆出的第三步')
    fail('the handoff became a decision') if (registry['decisions'] || {}).values.any? { |d| d['source_n'] == step3_n }
    until_true('the delivered handoff stayed in the ledger') { registry.dig('handoffs', step3_n).to_a.empty? }
    back.call
    puts "PASS O-65: the task N hands over the step it just added (#{step3}); another N may not; after the handoff it is the step N's"

    # O-63（11:19:24「The 'gpt-6.3' model is not supported…」显示 30 秒后重试，用户那句丢了）：不重试、未就绪、显示未发送。
    rows = journal.size
    File.write(File.join(@log, 'line-fail-td01'), "The 'gpt-6.3' model is not supported when using Codex with a ChatGPT account.")
    File.delete(prefix(task_n) + '.failed') rescue nil
    pick_repo('delta')
    open_terminal('rwtask')
    tmux('send-keys', '-l', '-t', 'nmk:0.0', '加一个优先级字段')
    tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
    until_true('the refused turn did not run') { File.exist?(prefix(task_n) + '.failed') }
    refused = until_true('no not_ready row for the refused model') do
      journal.drop(rows).find { |row| row['ev'] == 'not_ready' && row['agent'] == task_n && row['rejected'] }
    end
    fail("not_ready row #{refused}") unless refused['rejected'].include?('not supported') && refused['unsent'] == ['加一个优先级字段']
    until_true('the N terminal lacks the refusal and the unsent line') do
      text = screen
      text.include?('模型不可用') && text.include?('未发送：「加一')
    end
    sleep 2
    fail('a refused model was retried') if journal.drop(rows).any? { |row| %w[provider_retry provider_failed].include?(row['ev']) && row['agent'] == task_n }
    File.delete(File.join(@log, 'line-fail-td01'))
    back.call
    until_true('the tree row lacks the not-ready mark') { screen.match?(/rwt[a-z]* >_ (Not ready|⚠)/) }
    puts 'PASS O-63: a model the provider does not support is not retried; the N is not ready with the reason and shows 未发送：「加一个优先级字段」'

    # O-63（11:22:03 保存设置静默结束在跑的 n-ws）：保存 NMK 设置时在跑的 agent 记 stop（settings），一轮中的 K
    # 重启后收到被打断的那一轮。
    busy_k = kids['ds0001']
    rows = journal.size
    # 这一轮消费的批次：M 的一条 note 送到后 K 开始长轮次（第九轮：被切断的批次要随说明重投）。
    cut = "r8 设置保存前送到的 note #{busy_k}"
    cli(wm1, 'tell', busy_k, cut, '--change', changes['ds0001'])
    received(busy_k, cut)
    File.delete(prefix(busy_k) + '.busy-done') rescue nil
    publish_trigger(prefix(busy_k) + '.busy', '30')
    until_true("#{busy_k} did not start its long turn") { journal.drop(rows).any? { |row| row['ev'] == 'busy' && row['agent'] == busy_k } }
    (['m1', task_n, step3_n] + kids.values + steps.values.map { |env| env.fetch('GSDV_AGENT_ID') }).each { |id| fresh.(id) }
    back.call
    click('[NMK Settings]')
    lines = until_true('NMK settings table did not open') { text = screen; text if text.include?('Shared Codex provider') }.lines
    header = lines.index { |line| line.match?(/Agent\s+Model\s+Effort\s+Provider/) }
    x = lines.fetch(header).index('Effort') + 1
    y = header + 2 + 2
    tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{y}M\e[<0;#{x};#{y}m")
    sleep 0.5
    tmux('send-keys', '-t', 'nmk:0.0', 'Down')
    tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
    tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
    until_true('the K effort was not saved') { registry.dig('models', 'roles', 2, 'codex', 'effort') }
    stopped = until_true("no settings stop for #{busy_k}") do
      journal.drop(rows).find { |row| row['ev'] == 'stop' && row['agent'] == busy_k && row['reason'] == 'settings' }
    end
    fail("stop row #{stopped}") unless stopped['busy'] == true && stopped['scope'] == 'workspace'
    fail('the running m1 was stopped without a journal row') unless journal.drop(rows).any? { |row| row['ev'] == 'stop' && row['agent'] == 'm1' && row['reason'] == 'settings' }
    received(busy_k, '上一轮因 NMK 设置变更被结束', 60)
    until_true("#{busy_k} did not get the cut-off batch again") { count(busy_k, cut) >= 2 }
    puts "PASS O-63: saving NMK settings journals stop (reason settings, scope workspace) for every running agent; #{busy_k}, stopped mid-turn, gets that turn's batch back after a note"

    # O-66（11:49:28 用户 `git pull --rebase` 改写 NMK 的规格提交，11:52:37 k2 的交付被当成改了需求文档）。
    ks = kids.transform_values { |k| identity(k) }
    changes.each do |s, c|
      tree = registry.dig('worktrees', kids[s], 'path')
      File.write(File.join(tree, "#{c}.txt"), "#{c} work\n")
      git(tree, 'add', '--', "#{c}.txt")
      git(tree, 'commit', '-q', '-m', "#{c} work")
    end
    mate_push.('mate1.txt')
    # 打开 N 是取远端的时机之一：本地 main 落后 origin/main 1 个提交。
    row_menu('rwtask', 'Start agent')
    task = identity(task_n)
    until_true('the fetch did not see the remote ahead') do
      journal.any? { |row| row['ev'] == 'remote_fetch' && row['ok'] && row['lane'] == 'delta · main' && row['behind'] == 1 }
    end
    out, _, status = Open3.capture3(task.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN'),
                                    @binary, 'nmk', 'overview', '--markdown')
    fail("overview lacks the remote hint: #{out}") unless status.success? && out.include?('本地 main 落后 origin/main 1 个提交')
    puts 'PASS O-64: a read-only fetch when an N opens finds main 1 behind origin/main; the overview lists it'
    # The settings save started a new task N process: the user talks to it before its spec edits.
    talk('rwtask', task_n)
    before = head(delta, 'main')
    rows = journal.size
    git(delta, 'pull', '-q', '--rebase', 'origin', 'main')
    fail('pull --rebase kept the NMK commits') if system('git', '-C', delta, 'merge-base', '--is-ancestor', s1, 'main')
    # 规格加载是识别的时机：task N 在改写后的 main 上再改一处文档（像 11:51:04 的 f1efa9c）。
    cli(task, 'spec', 'edit', task_n, *fragment.('验收说明。', '验收说明（e2）。'))
    rewritten = until_true('no trunk_rewritten row') do
      journal.drop(rows).find { |row| row['ev'] == 'trunk_rewritten' && row['repo'] == 'delta' }
    end
    fail("trunk_rewritten #{rewritten}") unless rewritten['branch'] == 'main' && rewritten['told'].sort == kids.values.sort &&
                                              !system('git', '-C', delta, 'merge-base', '--is-ancestor', rewritten['old'], 'main', err: File::NULL)
    kids.each_value { |k| received(k, '[目标分支被改写]') }
    until_true('the fetch after the pull still says behind') do
      journal.drop(rows).any? { |row| row['ev'] == 'remote_fetch' && row['ok'] && row['lane'] == 'delta · main' && row['behind'].zero? }
    end
    # 快照提交只剩 gsdv 的引用（和 K 的分支）可达：清掉 reflog 并 gc 之后 show 的读法照旧可用。
    git(delta, 'reflog', 'expire', '--expire=now', '--all')
    git(delta, 'gc', '-q', '--prune=now')
    spec_view = cli(ks['ds0001'], 'show', changes['ds0001']).fetch('spec')
    read, _, ok = Open3.capture3(*Shellwords.split(spec_view.fetch('read')))
    fail("snapshot read #{spec_view['read']}: #{read}") unless ok.success? && read.include?('第八轮任务（e1）。') && !read.include?('（e2）')
    # 不先合入 main 就交付：两个分支都切自改写前的 main，交付不被拒（不当成改了文档，也不互相「含有对方的提交」）。
    # 每条 case 的 --cmd 通过即记下交付：gsdv 自动验收（journal auto_accept）并合入，N 只收到一行。
    changes.each do |s, c|
      reply = cli(ks[s], *result_args(ks[s], c, "test -f #{c}.txt"))
      fail("#{c} result after the rebase: #{reply}") unless reply['verify'] == 'running'
    end
    changes.each do |s, c|
      until_true("#{c} --cmd did not pass", 90) { registry.dig('changes', c, 'deliveries', kids[s], 'verified') }
    end
    fail('a result was refused') if journal.drop(rows).any? { |row| row['ev'] == 'merge' && row['outcome'] == 'refused' }
    changes.each do |s, c|
      until_true("#{c} was not auto-accepted", 90) { journal.drop(rows).any? { |row| row['ev'] == 'auto_accept' && row['change'] == c } }
      until_true("#{c} did not land", 120) { registry.dig('changes', c, 'landed_at') }
      # The N may be stopped (the settings save above): the line waits in its news, else it was mailed.
      n = steps[s].fetch('GSDV_AGENT_ID')
      until_true("#{n} has no auto-accept line for #{c}") do
        registry.dig('news', n).to_a.any? { |line| line.start_with?("[自动验收] #{c} 第 1 轮") } ||
          digests(n).any? { |digest| digest.include?("[自动验收] #{c} 第 1 轮") }
      end
      fail("#{c} not on main") unless git(delta, 'show', "main:#{c}.txt") == "#{c} work\n"
      until_true("#{c} snapshot refs stayed") { git(delta, 'for-each-ref', "refs/nmk/snap/#{c}/").empty? }
    end
    landed_doc = git(delta, 'show', "main:#{task_doc}")
    fail("a landing brought the old document back: #{landed_doc}") unless landed_doc.include?('验收说明（e2）。') && landed_doc.include?('第八轮任务（e1）。')
    fail('a delivery waited for a verdict') if changes.values.any? { |c| registry.dig('changes', c, 'reviews').to_a.any? { |r| r['status'] == 'pending' } }
    puts "PASS O-66: after pull --rebase rewrote #{before[0, 7]}, gsdv journals trunk_rewritten and tells #{kids.values.join(', ')}; both deliver without merging (no document or shared-commit refusal); the plan snapshot still reads after gc"
    puts "PASS auto-accept: #{changes.values.join(', ')} passed their --cmd cases, gsdv accepted them by itself (auto_accept), they landed on the pulled main keeping main's task document (O-69), their Ns got one line, the snapshot refs are gone"

    # O-64 / O-68（交付时本地 main 已落后远端）：自动验收那一行写明落后，用户不必看试用目录。
    c3k = nil
    wm1 = identity('m1')
    git(delta, 'push', '-q', 'origin', 'main')
    git(mate, 'pull', '-q', '--ff-only', 'origin', 'main')
    rows = journal.size
    mate_push.('mate3.txt')
    File.delete(prefix(task_n) + '.ran') rescue nil
    File.write(File.join(@log, 'line-run-td01'), ['start-steps'].to_json)
    pick_repo('delta')
    open_terminal('rwtask')
    tmux('send-keys', '-l', '-t', 'nmk:0.0', '开始 Delta 三')
    tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
    ran = until_true('start-steps for Delta 三 did not run') do
      JSON.parse(File.read(prefix(task_n) + '.ran')) if File.exist?(prefix(task_n) + '.ran')
    end
    fail("start-steps: #{ran}") unless ran['status'].zero?
    File.delete(File.join(@log, 'line-run-td01'))
    back.call
    received(step3_n, '开工：提交开发')
    c3 = cli(identity(step3_n), 'submit', 'development', 'Delta 三 的工作').fetch('change_id')
    k3 = cli(wm1, 'dispatch', c3, 'Implement Delta 三', '--plan', '0').fetch('worker_id')
    received(k3, "assignment #{c3} plan 0")
    until_true('the lane was not seen 1 behind before the delivery') do
      journal.drop(rows).any? { |row| row['ev'] == 'remote_fetch' && row['ok'] && row['lane'] == 'delta · main' && row['behind'] == 1 }
    end
    until_true("#{k3} worktree") { path = registry.dig('worktrees', k3, 'path'); path if path && File.directory?(path) }
    deliver(identity(k3), c3, "#{c3}.txt")
    note = received(step3_n, "[自动验收] #{c3} 第 1 轮", 60)
    fail("the auto-accept line lacks the remote state: #{note}") unless note.include?('本地 main 落后 origin/main 1 个提交')
    until_true("#{c3} did not land", 120) { registry.dig('changes', c3, 'landed_at') }
    puts "PASS O-64/O-68: main was 1 behind origin/main when #{c3} was auto-accepted; the line #{step3_n} reads says so"

    # O-71（16:40:29 orbit-web pull --rebase，F7 与换仓库树都没识别）：只按 F7 就识别改写。
    pick_repo('delta')
    open_terminal('rwtask')
    until_true('the task N terminal did not open') { screen.include?('[F7 Back]') }
    sleep 1
    rows = journal.size
    edited = head(delta, 'main')
    git(delta, 'pull', '-q', '--rebase', 'origin', 'main')
    fail('pull --rebase kept the local commits') if system('git', '-C', delta, 'merge-base', '--is-ancestor', edited, 'main', err: File::NULL)
    sleep 2
    fail('the rewrite was noticed before any view switch') if journal.drop(rows).any? { |row| row['ev'] == 'trunk_rewritten' }
    tmux('send-keys', '-t', 'nmk:0.0', 'F7')
    until_true('F7 did not notice the rewrite', 10) do
      journal.drop(rows).find { |row| row['ev'] == 'trunk_rewritten' && row['repo'] == 'delta' }
    end
    puts 'PASS O-71: after pull --rebase only F7 (an NMK view switch) noticed the rewrite (trunk_rewritten)'

    # O-70（18:01:45 k2 正处理通知时被节点级 Set model 重启：stop {}，通知没有重投）。
    k2 = kids['ds0002']
    rows = journal.size
    cut = "r9 Set model 前送到的 note #{k2}"
    cli(wm1, 'tell', k2, cut)
    received(k2, cut)
    File.delete(prefix(k2) + '.busy-done') rescue nil
    publish_trigger(prefix(k2) + '.busy', '30')
    until_true("#{k2} did not start its long turn") { journal.drop(rows).any? { |row| row['ev'] == 'busy' && row['agent'] == k2 } }
    fresh.(k2)
    label = registry.dig('workers', k2, 'label').to_s
    label = k2.upcase if label.empty?
    k_card_menu(label, 'Set model...')
    until_true('the model form did not open') { screen.include?('Value') }
    tmux('send-keys', '-l', '-t', 'nmk:0.0', 'gpt-r9')
    tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
    stopped = until_true("no settings stop for #{k2}") do
      journal.drop(rows).find { |row| row['ev'] == 'stop' && row['agent'] == k2 && row['reason'] == 'settings' }
    end
    fail("stop row #{stopped}") unless stopped['scope'] == 'node' && stopped['busy'] == true
    received(k2, '上一轮因这个节点的设置变更被结束', 60)
    until_true("#{k2} did not get the cut-off batch again") { count(k2, cut) >= 2 }
    fail("#{k2} did not restart on gpt-r9") unless identity(k2).fetch('argv').include?('gpt-r9')
    puts "PASS O-70: Set model on #{k2} mid-turn journals stop (settings, node, busy) and re-sends that turn's batch after a note"
    E2eCleanup.stop_tmux(@socket)
    @nmk_dir = nil
    exit if ENV['NMK_MR_ONLY'] == 'r8'
  end
  root = File.join(@tmp, 'r')
  @workspace = File.join(root, 'mrws')
  @log = File.join(root, 'providers')
  @store = File.join(root, 'store', 'store.json')
  @home = File.join(root, 'home')
  @binary = File.join(root, 'gsdv')
  bin = File.join(root, 'bin')
  FileUtils.mkdir_p([@workspace, @log, File.dirname(@store), @home, bin], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = MR Fixture\n\temail = mr@example.test\n")
  Dir.children(orbit).reject { |name| name.start_with?('.') }.each do |name|
    abort "copy #{name} failed" unless system('cp', '-cRp', File.join(orbit, name), @workspace)
  end
  api = File.join(@workspace, 'orbit-api')
  web = File.join(@workspace, 'apps', 'orbit-web')
  cli_repo = File.join(@workspace, 'apps', 'orbit-cli')
  config = File.join(@workspace, 'infra', 'orbit-config')
  deploy = File.join(@workspace, 'infra', 'orbit-deploy')
  worker_repo = File.join(@workspace, 'services', 'orbit-worker')
  repos = [api, web, cli_repo, worker_repo, deploy, config, File.join(@workspace, 'libs', 'orbit-common')]
  repos.each do |dir|
    # 副本可能带着上一次手动推进留下的 NMK 痕迹（链接 worktree 的登记、nmk/* 分支与归档 tag）：只清副本里的
    # 登记（原 worktree 目录不碰），再删这些引用，让夹具从干净的仓库开始。
    FileUtils.rm_rf(File.join(dir, '.git', 'worktrees'))
    git(dir, 'worktree', 'prune')
    git(dir, 'for-each-ref', '--format=%(refname)', 'refs/heads/nmk', 'refs/tags/nmk').lines.each do |ref|
      git(dir, 'update-ref', '-d', ref.strip)
    end
    # 夹具从 main 开始（orbit 目录可能停在别的分支，未提交的内容先提交在原分支上）；orbit 会继续推进，
    # 本脚本提交的 step 一律从未勾选开始。
    unless git(dir, 'status', '--porcelain').empty?
      git(dir, 'add', '-A')
      git(dir, 'commit', '-q', '-m', 'fixture snapshot')
    end
    git(dir, 'switch', '-q', 'main') unless git(dir, 'branch', '--show-current').strip == 'main'
    Dir.glob(File.join(dir, 'gsdv-spec', '**', '*.md')).each do |file|
      text = File.read(file)
      fresh = text.gsub(/^## \[x\](mbliyd|n51xrw|6r6z1y|mcbbp6|7bajhf) /) { "## [ ]#{$1} " }
      File.write(file, fresh) unless fresh == text
    end
    # 没有 origin 的仓库靠 root.md 的 `目标分支：` 引导；orbit-worker 故意不写（副本里已有的声明先去掉）。
    root_md = Dir.glob(File.join(dir, 'gsdv-spec', '*.root.md')).first
    text = File.read(root_md).gsub(/^目标分支[:：].*\n\n?/, '')
    text = text.sub("\n", "\n\n目标分支：main\n") unless dir == worker_repo
    File.write(root_md, with_repo_intent(text))
    git(dir, 'add', '-A')
    git(dir, 'commit', '-q', '--allow-empty', '-m', 'fixture: default branch and intent')
  end
  # 用户自己的同名分支（G5=a：不接管，另起 -<stepid>）。
  git(cli_repo, 'branch', 'nmk/main-fav-delete')
  user_branch = head(cli_repo, 'nmk/main-fav-delete')
  # orbit-web 的目录停在 feature，带未提交改动（NMK 不跟随目录分支）。
  git(web, 'switch', '-q', '-c', 'feature')
  File.write(File.join(web, 'style.css'), File.read(File.join(web, 'style.css')) + "/* user edit on feature */\n")
  File.write(File.join(web, 'notes.txt'), "user notes\n")
  web_feature = head(web, 'feature')

  # O-40：旧二进制切过 provider 的台账：n-ws 只在 frank 下有会话（`inactive_codex_sessions`），没有当前 provider
  # 的会话；旧字段 `continue_sessions` 加载时被忽略。旧会话的 rollout 里有一条没处理完的待处理项。
  legacy_thread = '01a25cf5-0000-4000-8000-00000000fa11'
  legacy_rollout = File.join(@home, '.codex', 'sessions', 'fixture', "rollout-#{legacy_thread}.jsonl")
  FileUtils.mkdir_p(File.dirname(legacy_rollout))
  File.write(legacy_rollout, {type: 'event_msg', payload: {type: 'user_message', message: '[NMK] d8 待处理'}}.to_json + "\n")
  nmk = {enabled: true, managers: {m1: 'M1'}, intents: m1_intents(repos),
         inactive_codex_sessions: {frank: {'n-ws' => legacy_thread}},
         continue_sessions: {'k77' => '01a25cf5-0000-4000-8000-0000000dead0'}}
  # 主 Agent 是 Claude（普通 agent 的 ok 走 UserPromptSubmit hook）；N/M/K 用 Codex 桩。
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'claude', nmk: nmk}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'NMK_FIXTURE_PLAIN_TURNS=1', 'GSDV_NMK_TICK_MS=200',
         'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600', 'GSDV_NMK_MAX_WORKTREES=12',
         'GSDV_NMK_CONNECT_TIMEOUT_SECS=3', 'GSDV_NMK_PROVIDER_RETRY_SECS=1']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=claude'])
  tmux('new-session', '-d', '-x', '200', '-y', '50', '-c', @workspace, '-s', 'nmk', "exec #{command}")
  # 空台账启动时还没有事件可记：以规格检出目录找到工作区的 NMK 目录。
  @nmk_dir = until_true('NMK folder missing') do
    Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'spec')).map { |f| File.dirname(f) }.first
  end

  # 1. 非 git 顶层；有声明的 6 个仓库各有一份规格检出（只含 gsdv-spec），orbit-worker 没有。
  fail('workspace root became a repository') if File.exist?(File.join(@workspace, '.git'))
  %w[orbit-api orbit-web orbit-cli orbit-config orbit-deploy orbit-common].each do |name|
    until_true("#{name} spec checkout missing") { Dir.glob(File.join(@nmk_dir, 'spec', "#{name}-*", 'gsdv-spec')).first }
  end
  fail('orbit-worker got a spec checkout without a default branch') if Dir.glob(File.join(@nmk_dir, 'spec', 'orbit-worker-*')).any?
  # 台账没有任何变更：进入 N:M:K 视图、git 检查与规格检出都完成后，M 不启动（按需）。
  until_true('git check still running') { !screen.include?('Checking git') }
  sleep 2
  fail('M started in a workspace without work') if File.exist?(prefix('m1') + '.json')
  puts 'PASS empty ledger: the N:M:K view loads every spec checkout and starts no M'
  (repos - [web]).each { |dir| clean_repo!(dir) }
  clean_repo!(web, 'gsdv-spec')
  puts 'PASS O-12: gsdv wrote nothing into any repository directory (no gsdv-spec/.gitignore)'
  # O-15：orbit-api 目录切到 release/1.0，spec graph 仍从规格分支 main 读。
  git(api, 'switch', '-q', 'release/1.0')
  graph = spec_graph
  ids = graph['nodes'].map { |node| node['id'] }
  fail("spec graph lost main's documents with the directory on release/1.0: #{ids.grep(/orbit-api/)}") unless
    ids.include?('orbit-api#cmyr/daux/mbliyd') && ids.include?('orbit-api#cmyr/daux')
  fail("spec graph sources #{graph['sources']}") unless graph.dig('sources', 'orbit-api') == {'spec_branch' => 'main'}
  docs = graph['nodes'].select { |node| node['repo'] == 'orbit-api' }.map { |node| node['document'] }
  fail("spec graph documents point into the repository directory: #{docs.first}") if docs.any? { |doc| doc.start_with?(api + '/') }
  clean_repo!(api)
  git(api, 'switch', '-q', 'main')
  puts 'PASS O-15: with orbit-api on release/1.0 spec graph still reads its spec branch main (sources says so); the directory stays clean'

  # 6. 普通 agent：主 Agent 终端（F8 切到经典视图）。
  tmux('send-keys', '-t', 'nmk:0.0', 'F8')
  plain_file = File.join(@log, 'plain.json')
  plain = until_true('plain agent did not start') { JSON.parse(File.read(plain_file)) if File.size?(plain_file) }
  fail("plain agent lacks its spec token: #{plain.keys}") unless plain['GSDV_SPEC_TOKEN'].to_s.size == 32
  body = File.join(root, 'step.md')
  File.write(body, "收藏列表按标题排序。\n\n### 需要验证如下\n#### 收藏按标题排序 case\n预置两条收藏，列表按标题升序。\n")
  needs_ok = '先请用户在本对话里回复 ok'
  ok, _, err = spec(plain, 'add-step', 'orbit-web#qkia/m8io', '--title', '收藏排序', '--file', body)
  fail("add-step without ok: #{ok} #{err}") if ok || !err.include?(needs_ok)
  ok, _, err = spec(plain, 'submit', 'orbit-api#mbliyd', 'no ok yet')
  fail("submit without ok: #{ok} #{err}") if ok || !err.include?(needs_ok)
  # 打一行回车：先是一句别的话（provider 确认不是 ok），再是 ok。
  type_line = lambda do |line|
    prompts = File.join(@log, 'plain.prompts')
    before = File.file?(prompts) ? File.readlines(prompts).size : 0
    rows = journal.size
    tmux('send-keys', '-l', '-t', 'nmk:0.0', line)
    tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
    until_true("plain agent did not get #{line}") { File.file?(prompts) && File.readlines(prompts).size > before }
    until_true("spec_ok not journaled for #{line}") { journal.drop(rows).find { |row| row['ev'] == 'spec_ok' } }
  end
  end_turn = lambda do
    stops = File.join(@log, 'plain.stops')
    before = File.file?(stops) ? File.readlines(stops).size : 0
    File.write(File.join(@log, 'plain.stop'), '')
    until_true('plain turn did not end') { File.file?(stops) && File.readlines(stops).size > before }
  end
  row = type_line.('please add a step')
  fail("a non-ok prompt confirmed: #{row}") unless row['confirmed'] == false
  ok, _, err = spec(plain, 'add-step', 'orbit-web#qkia/m8io', '--title', '收藏排序', '--file', body)
  fail("add-step after a non-ok prompt: #{ok} #{err}") if ok || !err.include?(needs_ok)
  # O-22：ok 在轮次进行中输入（provider 排队），这一轮结束后由它开启的下一轮算用户开启；那一轮里一次
  # 失败的模型请求（provider 重连）不结束轮次，ok 仍有效（下面的 add-step / submit 都在这一轮里）。
  File.write(File.join(@log, 'plain.flap'), '')
  rows = journal.size
  tmux('send-keys', '-l', '-t', 'nmk:0.0', 'ok')
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  sleep 0.5
  end_turn.()
  row = until_true('the queued ok was not confirmed') { journal.drop(rows).find { |r| r['ev'] == 'spec_ok' } }
  fail("ok was not confirmed: #{row}") unless row['confirmed'] == true && row['typed_ok'] == true
  until_true('the ok turn had no failed model request') { File.exist?(File.join(@log, 'plain.flapped')) }
  web_main = head(web, 'main')
  added = spec_ok(plain, 'add-step', 'orbit-web#qkia/m8io', '--title', '收藏排序', '--file', body)
  sort_step = added.fetch('node')
  board = 'gsdv-spec/ps/qkia.web/m8io.task-board.md'
  fail('orbit-web main did not move by one commit') unless git(web, 'rev-parse', 'main~1').strip == web_main
  fail('new step not on orbit-web main') unless git(web, 'show', "main:#{board}").include?("## [ ]#{sort_step} 收藏排序")
  fail('orbit-web directory left feature') unless git(web, 'symbolic-ref', '--short', 'HEAD').strip == 'feature'
  File.write(body, "删除收藏时写审计日志。\n\n### 需要验证如下\n#### 删除写审计日志 case\n删除一条收藏后审计日志多一行。\n")
  audit_step = spec_ok(plain, 'add-step', 'orbit-api#cmyr/daux', '--title', '删除审计日志', '--file', body).fetch('node')
  daux = git(api, 'show', 'main:gsdv-spec/ps/cmyr.api/daux.task-fav-delete.md')
  fail("audit step not before the References tail:\n#{daux}") unless daux.index("## [ ]#{audit_step}") < daux.index('## References')
  # 经典视图里照常 submit（NMK 运行时与视图无关）：变更来源是该 step 的 N；M 按需拉起。
  fail('N:M:K still shown in the classic view') if registry['enabled']
  log_file = File.join(File.dirname(@store), 'gsdv.log')
  submits = {
    'mbliyd' => 'orbit-api#mbliyd', 'n51xrw' => 'orbit-config#n51xrw', '6r6z1y' => 'orbit-web#6r6z1y',
    'mcbbp6' => 'orbit-cli#mcbbp6', audit_step => "orbit-api##{audit_step}", sort_step => "orbit-web##{sort_step}",
    '7bajhf' => 'orbit-api#7bajhf'
  }
  changes = {}
  sources = {}
  submits.each do |step, target|
    reply = spec_ok(plain, 'submit', target, "Implement #{step}")
    fail("submit #{target}: #{reply}") unless reply['source_n'].to_s.end_with?("-#{step}") && reply['manager'] == 'm1'
    changes[step] = reply.fetch('change_id')
    sources[step] = reply.fetch('source_n')
  end
  ok, _, err = spec(plain, 'submit', 'orbit-worker#ogbyv0', 'Implement ogbyv0')
  fail("orbit-worker submit without a default branch: #{ok} #{err}") if ok || !err.include?('无法确定默认分支')
  m1 = identity('m1')
  changes.each_value { |change| received('m1', "submit #{change} development plan 0 from a plain agent") }
  fail('submits left the classic view') if registry['enabled']
  end_turn.()
  ok, _, err = spec(plain, 'add-step', 'orbit-web#qkia/m8io', '--title', '再加一个', '--file', body)
  fail("add-step after the turn: #{ok} #{err}") if ok || !err.include?(needs_ok)
  ok, _, err = spec(plain, 'submit', 'orbit-web#kvv8ah', 'after the turn')
  fail("submit after the turn: #{ok} #{err}") if ok || !err.include?(needs_ok)
  rows = journal.select { |row| row['ev'] == 'spec_ok' }
  fail("spec_ok rows #{rows}") unless rows.map { |row| row['confirmed'] } == [false, true]
  puts 'PASS O-22: an ok typed during a turn opens the next turn; a failed model request inside it does not end the turn or its ok'
  puts "PASS plain agent: refused without ok (and after a non-ok prompt); ok + UserPromptSubmit lets add-step land on the repository's spec branch and submit open #{changes.size} changes from the step Ns in the classic view, starting M on demand; refused after Stop"
  # 回到 N:M:K 视图继续。
  tmux('send-keys', '-t', 'nmk:0.0', 'F8')
  until_true('NMK canvas not shown') { screen.include?('[ ▤ ]') && registry['enabled'] }
  puts 'PASS no default branch: orbit-worker (no declaration, no origin) has no spec checkout and its submit is refused with 无法确定默认分支'
  # O-01 界面：工作区汇总有默认分支一列，orbit-worker 标「No default branch」并给出补法；日志只记新出现的提示。
  click('Workspace mrws')
  until_true('workspace summary lacks the default branch column') { screen.include?('Default branch') }
  until_true('orbit-worker not marked in the summary') { screen.lines.any? { |l| l.include?('orbit-worker') && l.include?('No default branch') } }
  until_true('orbit-api default branch not shown') { screen.lines.any? { |l| l.include?('orbit-api ') && l.include?(' main ') } }
  until_true('no fix hint for orbit-worker') { screen.include?('No default branch: orbit-worker.') }
  log_lines = File.read(log_file).lines.grep(/orbit-worker：无法确定默认分支/)
  fail("default branch notice logged #{log_lines.size} times:\n#{log_lines.join}") unless log_lines.size.between?(1, 3) && log_lines.all? { |l| l.include?('WARN') }
  puts 'PASS O-01: the workspace summary shows each default branch and how to fix orbit-worker; the log has it as WARN once per appearance'

  # 4. 派工：同意图同名分支，同仓库第二个与用户同名分支追加 -<stepid>。
  workers = {}
  dispatch = lambda do |step, *how|
    reply = cli(m1, 'dispatch', changes.fetch(step), "Implement #{step}", '--plan', '0', *how)
    workers[step] = identity(reply.fetch('worker_id'))
  end
  # cli 的 [4]（mcbbp6）先不派工：等 [1]、[2] 完成时 M 收到的 [前置完成]（O-11）。
  %w[mbliyd n51xrw 6r6z1y].each { |step| dispatch.(step) }
  dispatch.(audit_step)
  dispatch.(sort_step)
  branch_of = ->(step) { registry.dig('changes', changes[step], 'branches').values.first }
  tree_of = ->(step) { registry.dig('worktrees', workers[step].fetch('GSDV_AGENT_ID'), 'path') }
  # 看板 task 被某个带意图的协同项列为部分时（orbit 夹具会继续演进），它的 step 继承那个意图；
  listed, = Open3.capture2({'HOME' => @home}, 'git', '-C', api, 'grep', '-l', 'orbit-web#qkia/m8io', 'main', '--', 'gsdv-spec')
  board_intent = listed.lines.filter_map { |line| git(api, 'show', line.strip)[/^意图[:：]\s*(\S+)/, 1] }.first
  # 否则它取 orbit-web 仓库的兜底意图 e2e（夹具写在 root.md）。
  sort_branch = "nmk/main-#{board_intent || 'e2e'}"
  expected = {
    'mbliyd' => [api, 'nmk/main-fav-delete'], 'n51xrw' => [config, 'nmk/main-fav-delete'],
    '6r6z1y' => [web, 'nmk/main-fav-delete'],
    audit_step => [api, "nmk/main-fav-delete-#{audit_step}"], sort_step => [web, sort_branch]
  }
  check_branch = lambda do |step, repo, name|
    until_true("#{step} has no worktree") { tree_of.(step) && File.directory?(tree_of.(step)) }
    fail("#{step} branch #{branch_of.(step)}, expected #{name}") unless branch_of.(step) == name
    tree = tree_of.(step)
    fail("#{step} worktree is not on #{name}") unless git(tree, 'branch', '--show-current').strip == name
    common = File.realpath(File.expand_path(git(tree, 'rev-parse', '--git-common-dir').strip, tree))
    fail("#{step} worktree belongs to #{common}") unless common == File.realpath(File.join(repo, '.git'))
    rel = repo.delete_prefix(@workspace + '/')
    base = registry.dig('changes', changes[step], 'base')
    fail("#{step} lane #{base}") unless base == {'repo' => rel, 'branch' => 'main'}
    fail("#{step} branch not cut from main") unless head(repo, name) == head(repo, 'main')
  end
  expected.each { |step, (repo, name)| check_branch.(step, repo, name) }
  fail('the user branch moved') unless head(cli_repo, 'nmk/main-fav-delete') == user_branch
  received(workers['6r6z1y'].fetch('GSDV_AGENT_ID'), "on branch nmk/main-fav-delete (made from main of the repository #{web})")
  puts "PASS same intent, same branch name in orbit-api/orbit-config/orbit-web (nmk/main-fav-delete); the second in orbit-api gets -<stepid>; lanes in the ledger and the K's assignment"
  # O-10：每个 NMK Codex 会话都带只信任自己 cwd 的一次性覆盖。
  [m1, workers['mbliyd'], workers[audit_step]].each do |facts|
    override = trust_override(facts)
    cwd = File.realpath(facts.fetch('cwd'))
    fail("#{facts['GSDV_AGENT_ID']} lacks the trust override: #{facts['argv']}") unless override&.include?("#{cwd.dump}={trust_level=\"trusted\"}")
  end
  puts 'PASS O-10: every NMK Codex launch carries -c projects={"<its cwd>"={trust_level="trusted"}} (no config write)'

  # 9. K 的分支改了 gsdv-spec/：result 被拒；撤掉后再交付。
  sort_k = workers[sort_step]
  tree = tree_of.(sort_step)
  File.write(File.join(tree, board), File.read(File.join(tree, board)) + "\nK edited the spec.\n")
  git(tree, 'commit', '-q', '-am', 'edit spec on the K branch')
  # O-66: judged by content — merged into main, the branch would change the document.
  rejected(sort_k, 'would change requirement documents', *result_args(sort_k, changes[sort_step], 'true'))
  git(tree, 'reset', '-q', '--hard', 'HEAD~1')
  puts 'PASS result refuses a K branch that changes gsdv-spec/ (merged into main it would change the document)'

  cli_change = changes['mcbbp6']
  # O-10：派 [4]（没有空闲 K，gsdv 新建 K），K 停在「对话框」（fixture 不 connect）：连接检查生成 ready 阻塞项。
  File.write(File.join(@log, 'hang-k'), '')
  hung = cli(m1, 'dispatch', cli_change, 'Implement mcbbp6', '--plan', '0').fetch('worker_id')
  until_true('the held K was not reported not ready', 30) { journal.any? { |row| row['ev'] == 'not_ready' && row['agent'] == hung } }
  block = until_true('no ready block on the change') do
    registry.dig('changes', cli_change, 'blocks').to_a.find { |b| b['action'] == {'ready' => {'agent' => hung}} }
  end
  fail("ready block reason #{block['reason']}") unless block['reason'].include?('agent 未就绪')
  held = JSON.parse(File.read(prefix(hung) + '.hang.json'))
  fail("held K lacks the trust override: #{held['argv']}") unless trust_override(held)&.include?(File.realpath(held['cwd']).dump)
  tmux('send-keys', '-t', 'nmk:0.0', 'F7') if screen.include?('[F7 Back]')
  pick_repo('orbit-cli')
  # 「Blocked c4」, or 「×c4」 when the title keeps its 10 cells (O-56).
  until_true('the cli step row does not show the block') { screen.match?(/(Blocked |×)#{cli_change}\b/) }
  fail('assignment reached a K that never connected') if digests(hung).any? { |d| d.include?("assignment #{cli_change}") }
  File.delete(File.join(@log, "hang-#{hung}"))
  workers['mcbbp6'] = identity(hung)
  received(hung, "assignment #{cli_change}")
  until_true('the ready block stayed after the K connected') { registry.dig('changes', cli_change, 'blocks').to_a.empty? }
  check_branch.('mcbbp6', cli_repo, 'nmk/main-fav-delete-mcbbp6')
  puts 'PASS O-10: a K held before nmk connect gets a ready block (journal not_ready, shown on the step); once it connects the block goes and the assignment arrives'
  # 交付先只有 web 两个（[1]、[2] 晚些交付：门槛通过的开发交付由 gsdv 自动验收并立即合入）。在 [4] 派工之后：
  # 那时没有空闲的 K，gsdv 为 [4] 新建 K。
  [sort_step, '6r6z1y'].each { |step| deliver(workers[step], changes[step], "#{changes[step]}.txt") }
  # O-16：[4] 的 --cmd 要 orbit-api main 上已有 [1] 的交付（像 web 的检查要真实 api）：前置没合入时这条
  # --cmd 失败，交付不记下，K 收到哪个 case 没过；前置合入后 K 再交同一个 result 就通过（见下）。
  ctree = tree_of.('mcbbp6')
  File.write(File.join(ctree, "#{cli_change}.txt"), "#{cli_change} work\n")
  git(ctree, 'add', '--', "#{cli_change}.txt")
  git(ctree, 'commit', '-q', '-m', "#{cli_change} work")
  needs_api = "test -f #{cli_change}.txt && git -C #{Shellwords.escape(api)} cat-file -e main:#{changes['mbliyd']}.txt"
  cli_result = result_args(workers['mcbbp6'], cli_change, needs_api)
  rows = journal.size
  reply = cli(workers['mcbbp6'], *cli_result)
  fail("#{cli_change} --cmd did not start: #{reply}") unless reply['verify'] == 'running'
  verdict = until_true('[4] --cmd did not finish', 60) do
    journal.drop(rows).find { |row| row['ev'] == 'verify' && row['change'] == cli_change && row.key?('verdict') }
  end
  told = received(hung, "Your result #{cli_change} plan 0 is not recorded")
  fail("[4] --cmd verdict #{verdict}") unless verdict['verdict'] == 'failed' && verdict['purpose'] == 'gate'
  fail("[4] failure digest #{told}") unless told.include?('的 --cmd 没有通过')
  fail('[4] was recorded although its --cmd failed') if registry.dig('changes', cli_change, 'deliveries', hung)
  puts "PASS O-16: #{cli_change}'s --cmd needs [1] on orbit-api main; before it landed the run fails (journal verify failed), #{hung} is told which case and nothing is recorded"
  # Its K waits for what its step's 前置 parts still lack without naming it: gsdv infers the open
  # changes of [1] and [2] (no change, plan or target in the command).
  inferred = cli(workers['mcbbp6'], 'depend')
  want = [changes['mbliyd'], changes['n51xrw']].map { |id| {'change' => id} }
  fail("depend without a target #{inferred}") unless inferred['change_id'] == cli_change && inferred['waits_for'].to_a.sort_by(&:to_s) == want.sort_by(&:to_s)
  puts "PASS depend without a target: #{hung} on #{cli_change} waits for the open changes of its unfinished 前置 parts #{want.map(&:values).flatten}"
  # O-25：audit 的 K 用 depend 等 [1]（mbliyd）的变更：生成记着它的阻塞项。
  audit_k = workers[audit_step]
  # The audit step has no 前置: `depend` without a target names none to infer.
  rejected(audit_k, 'no unfinished prerequisite', 'depend')
  held = cli(audit_k, 'depend', changes['mbliyd'])
  fail("depend reply #{held}") unless held['held'] == audit_k['GSDV_AGENT_ID']
  depend_block = until_true('depend block missing') do
    registry.dig('changes', changes[audit_step], 'blocks').to_a.find { |block| block['waits_for'] == [{'change' => changes['mbliyd']}] }
  end
  fail("depend block #{depend_block}") unless depend_block['action'] == {'work' => {'agent' => audit_k['GSDV_AGENT_ID']}}
  # M 的 block --wait [1] 的变更：它也记着等这个变更（合入时自动放行）。
  m_block = cli(m1, 'block', changes[audit_step], '审计依赖删除接口', '--wait', changes['mbliyd'])
  fail("M block reply #{m_block}") unless m_block['waits_for'] == [{'change' => changes['mbliyd']}]

  # 2+3. [3] 由 gsdv 自动验收（门槛通过，每条 case 有证据）：前置未完成的 Land 阻塞项；同车道的 sort_step
  # 也自动验收并照样合入（目录在 feature，只移引用）。没有人 accept。
  [sort_step, '6r6z1y'].each do |step|
    until_true("#{changes[step]} was not auto-accepted") { journal.any? { |row| row['ev'] == 'auto_accept' && row['change'] == changes[step] } }
  end
  fail('an N accepted by hand') if journal.any? { |row| row['ev'] == 'cmd' && row.dig('command', 'op') == 'accept' }
  puts "PASS auto-accept: #{changes[sort_step]} and #{changes['6r6z1y']} passed their --cmd cases and were accepted by gsdv (journal auto_accept); nobody ran accept"
  block = until_true('[3] was not held for its prerequisites') { land_block(changes['6r6z1y']) }
  fail("[3] reason #{block['reason']}") unless block['reason'].start_with?('前置未完成：') &&
    block['reason'].include?('orbit-api#cmyr/daux/mbliyd（orbit-api#cmyr/daux [1]）') &&
    block['reason'].include?('orbit-config#np4m/jusc/n51xrw（orbit-api#cmyr/daux [2]）')
  # O-27：左下的回复区（待确认 · 进度）显示时，M 标签仍在；[3] 的阻塞是它 N 的信箱，不在用户的列表里。
  until_true('the M tab is hidden by the reply area') do
    frame = screen
    frame.include?('Awaiting reply') && frame.include?('Progress') && frame.lines.any? { |line| line.match?(/\bM1\b/) }
  end
  fail('a hold reached the user\'s list') if screen.include?('[Continue]') || screen.include?('前置未完成')
  puts 'PASS O-27: with the reply area shown the M tab stays visible; the held landing is not in the user\'s list'
  until_true('the change behind [3] did not land') { registry.dig('changes', changes[sort_step], 'landed_at') }
  fail('[3] landed before its prerequisites') if registry.dig('changes', changes['6r6z1y'], 'landed_at')
  fail('sort change not on orbit-web main') unless git(web, 'show', "main:#{changes[sort_step]}.txt") == "#{changes[sort_step]} work\n"
  fail('sort step not ticked on main') unless git(web, 'show', "main:#{board}").include?("## [x]#{sort_step} 收藏排序")
  fail('orbit-web directory left feature') unless git(web, 'symbolic-ref', '--short', 'HEAD').strip == 'feature' && head(web, 'feature') == web_feature
  fail('orbit-web user edits touched') unless File.read(File.join(web, 'style.css')).end_with?("/* user edit on feature */\n") &&
    File.read(File.join(web, 'notes.txt')) == "user notes\n" && !File.exist?(File.join(web, "#{changes[sort_step]}.txt"))
  puts 'PASS prerequisite: [3] accepted first gets a Land block starting with 前置未完成： and the change behind it in the same lane lands'
  # 3b 的现场先摆好：[4] 在前置完成后再交付、--cmd 通过、自动验收并立即合入，这时 orbit-cli 的 main 已被外部工作树
  # 检出，里面有用户的改动：[4] 要新增的路径上的未跟踪草稿（挡路），以及不相干的 Makefile 改动和笔记（不挡路）。
  git(cli_repo, 'switch', '-q', '-c', 'side')
  external = File.join(root, 'ext-cli')
  git(cli_repo, 'worktree', 'add', '-q', external, 'main')
  File.write(File.join(external, "#{cli_change}.txt"), "user draft\n")
  ext_makefile = File.read(File.join(external, 'Makefile')) + "# user edit in ext-cli\n"
  File.write(File.join(external, 'Makefile'), ext_makefile)
  File.write(File.join(external, 'notes.txt'), "ext notes\n")
  cli_main = head(cli_repo, 'main')
  puts 'PASS directory on feature with uncommitted edits: main moves by ref only; branch, edits and files untouched'

  continues = journal.count { |row| row['ev'] == 'continue' }
  # [1]、[2] 交付：自动验收并合入。
  %w[mbliyd n51xrw].each { |step| deliver(workers[step], changes[step], "#{changes[step]}.txt") }
  until_true('[1] and [2] did not land') { %w[mbliyd n51xrw].all? { |step| registry.dig('changes', changes[step], 'landed_at') } }
  until_true('the depend hold was not released when its change landed') do
    registry.dig('changes', changes[audit_step], 'blocks').to_a.none? { |block| block['waits_for'] }
  end
  received(audit_k['GSDV_AGENT_ID'], "gsdv released the hold on #{changes[audit_step]}")
  fail('no auto_continue for the depend hold') unless journal.any? { |row| row['ev'] == 'auto_continue' && row['change'] == changes[audit_step] }
  fail('M hold not released') unless journal.any? { |row| row['ev'] == 'auto_continue' && row['change'] == changes[audit_step] && row['action'] == {'work' => {'agent' => 'm1'}} }
  received('m1', "gsdv released the hold on #{changes[audit_step]} (等 #{changes['mbliyd']} 合入")
  puts 'PASS O-25: a K waiting with depend is released by gsdv when that change lands (auto_continue, no [Continue])'
  puts "PASS M block naming #{changes['mbliyd']}: released by gsdv when it lands, like depend"
  fail('[1] not ticked') unless git(api, 'show', 'main:gsdv-spec/ps/cmyr.api/daux.task-fav-delete.md').include?('## [x]mbliyd')
  fail('[2] not ticked') unless git(config, 'show', 'main:gsdv-spec/ps/np4m.gate/jusc.task-routes.md').include?('## [x]n51xrw')
  until_true('[3] did not land by itself after its prerequisites', 45) { registry.dig('changes', changes['6r6z1y'], 'landed_at') }
  fail("[3] kept its block: #{land_block(changes['6r6z1y'])}") if land_block(changes['6r6z1y'])
  fail('[3] not on orbit-web main') unless git(web, 'show', "main:#{changes['6r6z1y']}.txt") == "#{changes['6r6z1y']} work\n"
  fail('[3] not ticked') unless git(web, 'show', "main:#{board}").include?('## [x]6r6z1y')
  fail('someone pressed [Continue]') unless journal.count { |row| row['ev'] == 'continue' } == continues
  fail('orbit-web directory left feature') unless git(web, 'symbolic-ref', '--short', 'HEAD').strip == 'feature'
  puts 'PASS prerequisites done (landed and ticked): the held [3] lands by itself without [Continue] (G4=b)'

  # O-11 / O-16：[1]、[2] 完成 -> M 收到 [前置完成]，列出部分下每个未完成的变更及状态（[4] 的交付没记下，
  # 仍在开发中）；[4] 的 K 再交同一个 result，--cmd 这回通过。
  released = received('m1', '[前置完成]', 45)
  # 列出的是这次刚完成、解除了 [4] 最后一个前置的那一个（[2] 后验收）。
  # [4]'s K waited for [1] and [2] with `depend`: its line says 开发中 or, before the release, 等待中.
  fail("[前置完成] lacks [4]: #{released}") unless (released.include?("mcbbp6：#{cli_change} 开发中（#{hung}）") ||
                                                  released.include?("mcbbp6：#{cli_change} 等待中")) &&
    released.include?('orbit-config#np4m/jusc/n51xrw 已完成')
  fail("[前置完成] lacks the held landing of [3]: #{released}") unless released.include?("6r6z1y：#{changes['6r6z1y']} 合入中")
  fail('no released row in the journal') unless journal.any? { |row| row['ev'] == 'released' }
  received(hung, "gsdv released the hold on #{cli_change}")
  rows = journal.size
  reply = cli(workers['mcbbp6'], *cli_result)
  fail("#{cli_change} --cmd did not start again: #{reply}") unless reply['verify'] == 'running'
  until_true('[4] --cmd did not pass after the prerequisites landed', 60) { registry.dig('changes', cli_change, 'deliveries', hung, 'verified') }
  verdict = journal.drop(rows).find { |row| row['ev'] == 'verify' && row['change'] == cli_change && row.key?('verdict') }
  fail("[4] --cmd verdict #{verdict}") unless verdict&.dig('verdict') == 'passed'
  until_true('[4] was not auto-accepted') { journal.any? { |row| row['ev'] == 'auto_accept' && row['change'] == cli_change } }
  fail('someone pressed [Continue]') unless journal.count { |row| row['ev'] == 'continue' } == continues
  puts 'PASS O-11/O-16: prerequisites done -> M gets [前置完成] with every open change of the released parts and its state; the same result of [4] now passes its --cmd and is auto-accepted'


  # 8. 发版线：7bajhf 派给 gsdv 选的空闲 K（编号最小的已落地 K）。它原来的 worktree 在别的仓库时，换到 orbit-api
  #    的 worktree 并以原会话重启；在 orbit-api 时原地换分支，进程不重启。
  release_head = head(api, 'release/1.0')
  ks_before = registry['workers'].keys
  trees_before = registry['worktrees'].to_h
  sessions_before = ks_before.to_h { |k| [k, File.file?(prefix(k) + '.sessions') ? File.readlines(prefix(k) + '.sessions').size : 0] }
  config_k = cli(m1, 'dispatch', changes['7bajhf'], 'Implement 7bajhf', '--plan', '0').fetch('worker_id')
  fail("7bajhf went to a new K #{config_k} although #{ks_before} had free ones") unless ks_before.include?(config_k)
  until_true('7bajhf tree not ready') { registry.dig('worktrees', config_k).then { |t| t && t['change'] == changes['7bajhf'] } }
  moved = trees_before.dig(config_k, 'repo') != 'orbit-api'
  if moved
    until_true('K did not restart') { File.readlines(prefix(config_k) + '.sessions').size > sessions_before[config_k] }
    restarted = JSON.parse(File.readlines(prefix(config_k) + '.sessions').last)
    first = JSON.parse(File.readlines(prefix(config_k) + '.sessions').first)
    fail("K was not resumed with its session: #{restarted}") unless restarted['resumed'] && restarted['thread'] == first['thread']
  end
  # 换仓库后的环境（新 token、新 cwd），或原进程。
  workers['7bajhf'] = identity(config_k)
  rtree = tree_of.('7bajhf')
  fail("release worktree not in orbit-api: #{rtree}") unless File.realpath(File.expand_path(git(rtree, 'rev-parse', '--git-common-dir').strip, rtree)) == File.realpath(File.join(api, '.git'))
  rbranch = branch_of.('7bajhf')
  fail("release branch #{rbranch} not cut from release/1.0") unless head(api, rbranch) == release_head
  fail("release lane #{registry.dig('changes', changes['7bajhf'], 'base')}") unless registry.dig('changes', changes['7bajhf'], 'base') == {'repo' => 'orbit-api', 'branch' => 'release/1.0'}
  # The step's old `目标分支：release/1.0` became its own setting in gsdv, not the repository's; the
  # line is gone from the task on main.
  step_set = registry.dig('branches', 'steps').to_h.select { |id, _| id.end_with?('/7bajhf') }.values
  fail("step setting #{registry['branches']}") unless step_set == ['release/1.0'] && registry.dig('branches', 'repos', 'orbit-api') == 'main'
  fail('the step line is still on main') if git(api, 'show', 'main:gsdv-spec/ps/cmyr.api/zmcw.task-tasks.md').match?(/^目标分支[:：]/)
  fail("K cwd #{workers['7bajhf']['cwd']} is not the new worktree") unless File.realpath(workers['7bajhf']['cwd']) == File.realpath(rtree)
  received(config_k, "on branch #{rbranch} (made from release/1.0 of the repository #{api})")
  release_change = changes['7bajhf']
  # 用户按开发分支建的 worktree：release/1.0 干净地检出在 ext-api-release，合入时与分支一起前进。
  release_tree = File.join(root, 'ext-api-release')
  git(api, 'worktree', 'add', '-q', release_tree, 'release/1.0')
  api_main = head(api, 'main')
  deliver(workers['7bajhf'], release_change, "#{release_change}.txt")
  until_true('release change was not auto-accepted') { journal.any? { |row| row['ev'] == 'auto_accept' && row['change'] == release_change } }
  until_true('release change did not land') { registry.dig('changes', changes['7bajhf'], 'landed_at') }
  until_true('release check-off not on main') { git(api, 'show', 'main:gsdv-spec/ps/cmyr.api/zmcw.task-tasks.md').include?('## [x]7bajhf') }
  fail('release/1.0 lacks the change') unless git(api, 'show', "release/1.0:#{changes['7bajhf']}.txt") == "#{changes['7bajhf']} work\n"
  fail('release/1.0 is not one squash on its old head') unless git(api, 'rev-parse', 'release/1.0~1').strip == release_head
  fail('main got the release code') if system('git', '-C', api, 'cat-file', '-e', "main:#{changes['7bajhf']}.txt", err: File::NULL)
  fail('the check-off is not its own commit on main') unless git(api, 'rev-parse', 'main~1').strip == api_main
  puts "PASS release line: cut from release/1.0, squashed into release/1.0, check-off as a separate commit on main; gsdv gave it the free #{config_k} (#{moved ? 'moved repositories with its session' : 'already in orbit-api'})"
  fail("release landing held: #{land_block(release_change)}") if land_block(release_change)
  fail('ext-api-release not at release/1.0') unless git(release_tree, 'rev-parse', 'HEAD').strip == head(api, 'release/1.0')
  fail('ext-api-release lacks the change') unless File.read(File.join(release_tree, "#{release_change}.txt")) == "#{release_change} work\n"
  fail("ext-api-release not clean: #{git(release_tree, 'status', '--porcelain')}") unless git(release_tree, 'status', '--porcelain').strip.empty?
  git(api, 'worktree', 'remove', release_tree)
  puts 'PASS a clean worktree of the user on the target branch moves with the landing: its files show the change, no block'

  # 3b. orbit-cli 的 main 检出在 ext-cli，草稿挡住 [4] 要写的路径：阻塞项写明 ext-cli，什么都不写，改动都在。
  block = until_true('[4] was not held by the draft in ext-cli') { land_block(cli_change) }
  fail("[4] reason #{block['reason']}") unless block['reason'].include?('uncommitted edits in ') &&
                                               block['reason'].include?('ext-cli (checked out on main)') &&
                                               block['reason'].include?("#{cli_change}.txt")
  fail('orbit-cli main moved') unless head(cli_repo, 'main') == cli_main && git(external, 'rev-parse', 'HEAD').strip == cli_main
  fail('ext-cli draft lost') unless File.read(File.join(external, "#{cli_change}.txt")) == "user draft\n"
  fail('ext-cli other edits lost') unless File.read(File.join(external, 'Makefile')) == ext_makefile &&
                                          File.read(File.join(external, 'notes.txt')) == "ext notes\n"
  puts 'PASS a dirty worktree whose edits touch the landed paths: the block names that worktree, nothing is written, the edits stay'
  # 用户丢掉草稿、留着其他改动，[4] 的 N continue：合入连同 ext-cli 一起前进，不相干的改动留着。
  File.delete(File.join(external, "#{cli_change}.txt"))
  cli(identity(sources['mcbbp6']), 'continue', cli_change)
  until_true('[4] did not land after continue', 45) { registry.dig('changes', cli_change, 'landed_at') }
  fail("[4] kept its block: #{land_block(cli_change)}") if land_block(cli_change)
  fail('ext-cli not at main') unless git(external, 'rev-parse', 'HEAD').strip == head(cli_repo, 'main') && head(cli_repo, 'main') != cli_main
  fail('ext-cli lacks [4]') unless File.read(File.join(external, "#{cli_change}.txt")) == "#{cli_change} work\n"
  fail('ext-cli other edits lost') unless File.read(File.join(external, 'Makefile')) == ext_makefile &&
                                          File.read(File.join(external, 'notes.txt')) == "ext notes\n"
  fail('orbit-cli directory left side') unless git(cli_repo, 'symbolic-ref', '--short', 'HEAD').strip == 'side'
  puts 'PASS a dirty worktree whose edits do not touch the landed paths: it moves with the landing and keeps its edits'

  # 7. 工作区 N。
  node_menu('Workspace mrws', 'Start agent')
  nws = identity('n-ws')
  # The fixture appends its session right after it writes its identity.
  until_true('n-ws session not recorded') { File.size?(prefix('n-ws') + '.sessions') }
  # O-40 / O-43：当前 provider 下没有会话、frank 下有：新会话的 developer_instructions 告诉它旧 thread 与 rollout。
  first = JSON.parse(File.readlines(prefix('n-ws') + '.sessions').last)
  fail("n-ws resumed a thread it does not have on this provider: #{first}") if first['resumed']
  told = JSON.parse(nws.fetch('argv')).find { |arg| arg.start_with?('developer_instructions=') }.to_s
  fail("n-ws not told its frank thread: #{told[-500..]}") unless told.include?(legacy_thread) && told.include?(legacy_rollout) &&
                                                               told.include?('还没处理完的消息')
  # 用户的 Codex 配置里没有 developer_instructions：只有 gsdv 的（角色规则 + 接续提示）；节点由 digest 开工，没有 `goon`。
  told_text = JSON.parse(told.delete_prefix('developer_instructions='))
  fail("n-ws instructions do not start with its role: #{told_text[0, 200]}") unless told_text.start_with?('Your gsdv NMK role is')
  fail('n-ws got the plain agent prompt goon') if JSON.parse(nws.fetch('argv')).include?('goon')
  until_true('n-ws session not registered') { registry.dig('sessions', 'n-ws', 'codex') == first['thread'] }
  fail('the legacy continue_sessions field survived a save') if registry.key?('continue_sessions')
  fail('the frank thread left the ledger') unless registry.dig('inactive_codex_sessions', 'frank', 'n-ws') == legacy_thread
  # 注册之后再启动：resume 自己的新会话，不再提示旧 thread。
  starts = File.readlines(prefix('n-ws') + '.sessions').size
  node_menu('Workspace mrws', 'Stop agent')
  until_true('n-ws not stopped') { registry.dig('agent_configs', 'n-ws', 'stopped') }
  node_menu('Workspace mrws', 'Start agent')
  again = until_true('n-ws did not start again') do
    lines = File.readlines(prefix('n-ws') + '.sessions')
    JSON.parse(lines.last) if lines.size > starts
  end
  fail("n-ws did not resume its own session: #{again}") unless again['resumed'] && again['thread'] == first['thread']
  nws = identity('n-ws')
  retold = JSON.parse(nws.fetch('argv')).find { |arg| arg.start_with?('developer_instructions=') }.to_s
  fail('n-ws was told its old thread again after registering') if retold.include?(legacy_thread)
  puts "PASS O-40/O-43: a node switched by an older gsdv (only inactive_codex_sessions.frank) is told its frank thread #{legacy_thread[0, 8]}… and rollout on its first start (pending items included); once registered it resumes without the note"
  fail("n-ws cwd #{nws['cwd']}") unless File.realpath(nws['cwd']) == File.realpath(@workspace)
  rejected(nws, '工作区 N', 'submit', 'development', 'Not mine')
  File.write(body, "# 运维\n\n部署运维。\n")
  rejected(nws, '无法确定默认分支', 'spec', 'add-task', 'orbit-worker#putf', '--name', 'daily', '--file', body)

  # O-06：交接已有的 orbit-worker 仓库节点（交接是给它 N 的消息，树上不再标 Handoff；顶栏仍有 No default
  # branch），送达前撤回。
  # gsdv starts the handed-over N to prepare; it hangs before connecting, so the note waits.
  worker_hang = File.join(@log, 'hang-n-' + File.basename(Dir.glob(File.join(worker_repo, 'gsdv-spec', '*.root.md')).first, '.root.md'))
  File.write(worker_hang, '')
  handed = cli(nws, 'handoff', 'orbit-worker', '请和用户定默认分支。')
  worker_n = handed.fetch('node')
  # The reply names the node by its readable path (repo name, no `repos/`-style prefix).
  fail("handoff reply lacks the readable path: #{handed}") unless handed['path'] == 'orbit-worker'
  until_true('worker handoff not in the ledger') { registry.dig('handoffs', worker_n).to_a.size == 1 }
  fail('worker handoff marked as created') if registry.dig('handoffs', worker_n).first['created']
  tmux('send-keys', '-t', 'nmk:0.0', 'F7') if screen.include?('[F7 Back]')
  pick_repo('orbit-worker')
  until_true('top bar lacks orbit-worker') { screen.lines.any? { |l| l.include?('[ ▤ ] orbit-worker▾') } }
  option = picker_line(0, 'orbit-worker')
  fail("picker row lacks No default branch: #{option}") unless option.include?('No default branch')
  fail("a handoff mark on the tree: #{option}") if option.include?('Handoff') || screen.lines.any? { |l| l.include?('[ ▤ ] orbit-worker') && l.include?('Handoff') }
  withdrawn = cli(nws, 'handoff', '--withdraw', 'orbit-worker')
  fail("withdraw #{withdrawn}") unless withdrawn['withdrawn'] == 1
  until_true('withdrawn handoff stayed in the ledger') { registry.dig('handoffs', worker_n).to_a.empty? }
  File.delete(worker_hang)
  puts 'PASS O-06: handing over an existing repository node puts no mark on the tree (it is a message for the N); handoff --withdraw removes it before delivery'

  # O-19：交接给 orbit-api 的 fav-delete task（N 未打开），仓库目录切到没有它的 release/1.0，切视图、重新扫描：
  # 需求树读规格检出，交接仍在；仓库目录不被写。
  daux_hang = File.join(@log, 'hang-n-daux')
  File.write(daux_hang, '')
  handed = cli(nws, 'handoff', 'orbit-api#cmyr/daux', '协同 task 的契约请和用户再确认一次。')
  daux_n = handed.fetch('node')
  git(api, 'switch', '-q', 'release/1.0')
  tmux('send-keys', '-t', 'nmk:0.0', 'F8')
  until_true('Agents view not shown') { !screen.include?('[ ▤ ]') && !registry['enabled'] }
  tmux('send-keys', '-t', 'nmk:0.0', 'F8')
  until_true('NMK canvas not back') { screen.include?('[ ▤ ]') && registry['enabled'] }
  quick = 'source tests/e2e/fixtures/tui_quick_action.sh; tui_quick_action "$0" "$1" "$2"'
  fail('Refresh quick action failed') unless system('bash', '-c', quick, @socket, 'nmk:0.0', 'Refresh')
  sleep 3
  fail('the handoff was dropped while the directory was on release/1.0') unless registry.dig('handoffs', daux_n).to_a.size == 1
  fail('handoff dropped in the journal') if journal.any? { |row| row['ev'] == 'handoff' && row['dropped'] }
  clean_repo!(api)
  git(api, 'switch', '-q', 'main')
  withdrawn = cli(nws, 'handoff', '--withdraw', 'orbit-api#cmyr/daux')
  fail("daux withdraw #{withdrawn}") unless withdrawn['withdrawn'] == 1
  File.delete(daux_hang)
  puts 'PASS O-19: with orbit-api on release/1.0, a view switch and a rescan keep the handoff (tree from the spec checkout); the directory stays clean'

  # O-03：目标分支归 gsdv：工作区 N `branch orbit-worker main`（用户定的），之后规格分支即 main、仓库能建 task；
  # 往 root.md 写 `目标分支：` 的 spec edit 不再是例外。
  worker_root = git(worker_repo, 'ls-tree', '-r', '--name-only', 'HEAD', '--', 'gsdv-spec').lines.map(&:strip).find { |f| f.end_with?('.root.md') }
  first = git(worker_repo, 'show', "HEAD:#{worker_root}").lines.first
  old_file = File.join(root, 'old.md')
  new_file = File.join(root, 'new.md')
  worker_main = head(worker_repo, 'main')
  set = cli(nws, 'branch', 'orbit-worker', 'main')
  fail("branch reply #{set}") unless set['branch'] == 'main' && set['repo'] == 'orbit-worker'
  fail('nmk branch committed to orbit-worker') unless head(worker_repo, 'main') == worker_main
  until_true("ledger branches #{registry['branches']}") { registry.dig('branches', 'repos', 'services/orbit-worker') == 'main' }
  until_true('orbit-worker spec checkout missing') { Dir.glob(File.join(@nmk_dir, 'spec', 'orbit-worker-*', 'gsdv-spec')).first }
  until_true('picker still says No default branch') { !picker_line(0, 'orbit-worker').include?('No default branch') }
  File.write(old_file, first)
  File.write(new_file, "#{first}\n目标分支：main\n")
  # The bootstrap exception is gone: the workspace N edits only what it created.
  rejected(nws, '工作区 N 只能修改自己新建', 'spec', 'edit', 'orbit-worker', '--old-file', old_file, '--new-file', new_file)
  File.write(body, "# 运维\n\n部署运维。\n")
  deploy_main = head(deploy, 'main')
  project = cli(nws, 'spec', 'add-project', 'orbit-deploy', '--name', 'ops', '--file', body).fetch('node')
  File.write(body, "# 灰度\n\n分批灰度发布。\n")
  # 新节点要等规格树重新加载后才能被下一条命令解析：只对「没有节点」重试。
  create = lambda do |*args|
    last = nil
    until_true("n-ws #{args.join(' ')}: #{last}") do
      out, err, = Open3.capture3(nws.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN'),
                                   @binary, 'nmk', *NmkWhy.args(args))
      last = err
      fail("n-ws #{args.join(' ')}: #{err}") unless err.empty? || err.include?('没有节点') || err.include?('没有对应的节点')
      (JSON.parse(out)['node'] rescue nil)
    end
  end
  File.write(body, "# 按天\n\n按天统计。\n")
  daily = create.('spec', 'add-task', 'orbit-worker#putf', '--name', 'daily', '--file', body)
  fail('orbit-worker task not on main') unless git(worker_repo, 'ls-tree', '-r', '--name-only', 'main', '--', 'gsdv-spec').include?("#{daily}.task-daily.md")
  puts 'PASS O-03: the workspace N sets orbit-worker\'s target branch with `nmk branch` (no commit); the repository then takes new tasks; writing 目标分支 into its root.md is no longer an exception'
  File.write(body, "# 灰度\n\n分批灰度发布。\n")
  # O-56（第七轮 00:17:11 add-task bftc，2 秒后 add-step 被拒「没有节点」，13 秒后重试才成功）：创建节点的
  # spec 命令等到规格树重新加载出新节点才回复，紧跟着的 add-step 一次成功，不重试。
  task = cli(nws, 'spec', 'add-task', "orbit-deploy##{project}", '--name', 'rollout', '--file', body).fetch('node')
  File.write(body, "按比例放量。\n\n### 需要验证如下\n#### 按比例放量 case\n放量 10% 时只有一成流量到新版。\n")
  step = cli(nws, 'spec', 'add-step', "orbit-deploy##{project}/#{task}", '--title', '按比例放量', '--file', body).fetch('node')
  puts 'PASS O-56: add-task answers once the new task is loaded; add-step into it right away succeeds without a retry'
  # O-28：add-step 的提交信息取新 step 的标题，不是 task 名。
  subject = git(deploy, 'log', '-1', '--format=%s').strip
  fail("add-step commit subject #{subject}") unless subject == "spec(#{step}): 按比例放量"
  files = git(deploy, 'ls-tree', '-r', '--name-only', 'main', '--', 'gsdv-spec').lines.map(&:strip)
  task_file = files.find { |f| f.include?("#{project}.ops/#{task}.task-rollout.md") }
  fail("new nodes not on orbit-deploy main: #{files}") unless task_file && files.any? { |f| f.end_with?("#{project}.ops/root.md") } &&
    git(deploy, 'show', "main:#{task_file}").include?("]#{step} 按比例放量")
  fail('orbit-deploy main did not move by three commits') unless git(deploy, 'rev-parse', 'main~3').strip == deploy_main
  # G14=b（O-13）：工作区 N 还能修改自己新建、尚未交接的 task；O-28：提交信息取标题；task 片段可带
  # `## References` 标题行（old 与 new 都带），只带一边时报清楚的错。
  task_id = "orbit-deploy##{project}/#{task}"
  # The ledger records which N created each node (O-65: `created`, node -> creator).
  fail("created lacks the task: #{registry['created']}") unless registry.dig('created', task_id) == 'n-ws'
  File.write(old_file, '')
  File.write(new_file, "## References\n[1] https://example.com/rollout\n")
  cli(nws, 'spec', 'edit', task_id, '--old-file', old_file, '--new-file', new_file)
  fail("spec commit subject #{git(deploy, 'log', '-1', '--format=%s')}") unless git(deploy, 'log', '-1', '--format=%s').strip == "spec(#{task}): rollout"
  File.write(old_file, "## References\n[1] https://example.com/rollout\n")
  File.write(new_file, "## References\n[1] https://example.com/rollout\n[2] https://example.com/rfc\n")
  cli(nws, 'spec', 'edit', task_id, '--old-file', old_file, '--new-file', new_file)
  fail('References edit with the heading did not land') unless git(deploy, 'show', "main:#{task_file}").include?('[2] https://example.com/rfc')
  File.write(old_file, "[2] https://example.com/rfc\n")
  File.write(new_file, "## References\n[2] https://example.com/rfc2\n")
  rejected(nws, '标题行要么 old 与 new 都以它开头', 'spec', 'edit', task_id, '--old-file', old_file, '--new-file', new_file)
  puts 'PASS G14=b/O-28: the workspace N edits a task it created (References with their heading); the commit is titled by the node; a one-sided heading is refused clearly'
  handed = cli(nws, 'handoff', "orbit-deploy##{project}/#{task}", '先和用户确认放量比例。')
  fail("handoff #{handed}") unless handed['delivered'].to_s.include?('opens')
  task_n = handed.fetch('node')
  until_true('handoff not in the ledger') { registry.dig('handoffs', task_n).to_a.size == 1 }
  rejected(nws, '工作区 N', 'submit', 'smoke', 'Not mine either')
  fail('the handed-off task is still owned by the workspace N') if registry.dig('created', task_id)
  rejected(nws, '工作区 N 只能修改自己新建', 'spec', 'edit', task_id, '--old-file', new_file, '--new-file', old_file)
  puts 'PASS G14=b: after handoff the task belongs to its N and the workspace N may no longer edit it' 
  pick_repo('orbit-deploy')
  pick(1, 'ops') unless screen.include?('>_ ops▾')
  until_true('ops project not selected') { screen.include?('>_ ops▾') }
  # The handoff awaits the user in the task N, which is not running: gsdv starts it to prepare.
  identity(task_n)
  received(task_n, '[交接 from n-ws] 先和用户确认放量比例。')
  fail("created-node handoff wording: #{digests(task_n).first}") unless digests(task_n).first.include?('created your node')
  fail("handoff not in the first digest: #{digests(task_n).first}") unless digests(task_n).first.include?('[交接 from n-ws]')
  until_true('the delivered handoff stayed in the ledger') { registry.dig('handoffs', task_n).to_a.empty? }
  until_true('sessions of the rollout N') { File.size?(prefix(task_n) + '.sessions') }
  sessions = File.readlines(prefix(task_n) + '.sessions').size
  node_menu('rollout', 'Stop agent')
  until_true('rollout N not stopped') { registry.dig('agent_configs', task_n, 'stopped') }
  node_menu('rollout', 'Start agent')
  until_true('rollout N did not start again') { File.readlines(prefix(task_n) + '.sessions').size > sessions }
  sleep 2
  fail("handoff delivered #{count(task_n, '[交接 from n-ws]')} times") unless count(task_n, '[交接 from n-ws]') == 1
  puts 'PASS workspace N: submit refused; add-project/add-task/add-step land on orbit-deploy main; handoff reaches the offline task N in its first digest, once'

  # O-08 / O-05 / O-02：打开 deploy 的 step N，它在连接轮次（Working）里时输入「提交开发」并回车：
  # provider 排队，连接轮一结束就开始的那一轮收到它，submit development 立即生效。
  File.write(File.join(@log, 'connect-turn-av2kfp'), '6')
  File.write(File.join(@log, 'line-run-av2kfp'), ['submit', 'development', '实现 status 显示版本与提交'].to_json)
  tmux('send-keys', '-t', 'nmk:0.0', 'F7') if screen.include?('[F7 Back]')
  pick_repo('orbit-deploy')
  pick(1, 'deploy') unless screen.include?('>_ deploy▾')
  until_true('deploy project not selected') { screen.include?('>_ deploy▾') }
  step_title = 'status 显示'
  node_menu(step_title, 'Start agent')
  until_true('deploy step N did not enter its connect turn') do
    journal.any? { |row| row['ev'] == 'busy' && row['agent'].to_s.end_with?('-av2kfp') }
  end
  frame = screen
  row = frame.lines.index { |line| line.include?(step_title) } || fail("#{step_title} not visible")
  line = frame.lines[row]
  open_at = line.index('>_', line.index(step_title)) || line.index(step_title)
  x = column(line, line[open_at..]) + 1
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
  tmux('send-keys', '-l', '-t', 'nmk:0.0', '提交开发')
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  typed_at = (Time.now.to_f * 1000).to_i
  deploy_n = agent_ending('av2kfp')
  ran_file = prefix(deploy_n.fetch('GSDV_AGENT_ID')) + '.ran'
  ran = until_true('the queued turn did not run', 30) { JSON.parse(File.read(ran_file)) if File.size?(ran_file) }
  fail("submit in the queued user turn: #{ran}") unless ran['status'] == 0 && ran['out'].include?('change_id')
  # Never dispatched, so it stays open: O-42 below waits on it.
  deploy_change = ran['out'][/"change_id"\s*:\s*"([^"]+)"/, 1] or fail("no change_id in #{ran['out']}")
  # The Enter really went in during the connect turn: that turn ended (idle) only after it.
  turn_end = journal.find { |row| row['ev'] == 'idle' && row['agent'] == deploy_n['GSDV_AGENT_ID'] }
  fail("connect turn ended before the typing: #{turn_end} vs #{typed_at}") unless turn_end && turn_end['at'] > typed_at
  fail("deploy step N cwd #{deploy_n['cwd']}") unless File.realpath(deploy_n['cwd']) == File.realpath(deploy)
  instructions = JSON.parse(deploy_n['argv']).find { |arg| arg.start_with?('developer_instructions=') }.to_s
  fail('step N injection lacks gsdv-wf') unless instructions.include?('Declarations and references')
  tmux('send-keys', '-t', 'nmk:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
  puts "PASS O-08: a message typed during the N's connect turn reaches the next turn; submit development takes effect at once"
  puts 'PASS O-05/O-02: a step N runs in its repository root (the workspace N in the workspace root) and gets the current gsdv-wf'

  # 给工作区 N 的提议（第 23 节）：rollout task N 要一个还没有的 task，`request n-ws`（以前被拒「has no
  # document」）。它进 n-ws 的信箱：digest 是 proposal（不是 change your document）、show 列出，不进用户的
  # 列表；下面的 step N（av2kfp）看不到它（上层在途决策只到仓库）；n-ws answer 立即生效，答复回到 rollout N。
  pick_repo('orbit-deploy')
  pick(1, 'ops') unless screen.include?('>_ ops▾')
  until_true('ops project not selected') { screen.include?('>_ ops▾') }
  rollout = identity(task_n)
  # A second line of detail: the answer quotes only the first line back (the N wrote it).
  detail = '细节：' + '失败后等 1s、2s、4s 再重试，超过 3 次给用户报错，并记录每次失败的状态码与耗时。' * 3
  proposal = cli(rollout, 'request', 'n-ws', "新建 task：上传重试（orbit-web 上传失败重试 3 次）\n#{detail}")
  asked = proposal.fetch('decision_id')
  fail("proposal reply #{proposal}") unless proposal['source_n'] == 'n-ws' && proposal['next'].to_s.include?('已交给工作区 N') &&
                                            proposal['next'].include?('不要自己建')
  until_true("#{asked} is not a request in the ledger") { registry.dig('decisions', asked, 'kind') == 'request' }
  told = received('n-ws', "proposal #{asked} from #{task_n}; reply_to=#{task_n}")
  fail("n-ws got the document wording: #{told}") if told.include?('change your document')
  fail("proposal repeats the skill: #{told}") if told.include?('gsdv nmk handoff') || told.include?('Decide it within the intent')
  pending = cli(nws, 'show').fetch('pending_decisions')
  fail("n-ws show pending_decisions #{pending}") unless pending.dig(asked, 'kind') == 'request' && pending.dig(asked, 'from') == task_n
  fail('rollout N does not see its own proposal') unless cli(rollout, 'show').dig('decisions_in_flight', asked, 'scope') == 'own'
  below = cli(deploy_n, 'show').fetch('decisions_in_flight')
  fail("the step N below sees the proposal to n-ws: #{below}") if below.key?(asked)
  tmux('send-keys', '-t', 'nmk:0.0', 'F7') if screen.include?('[F7 Back]')
  sleep 1
  fail("the proposal reached the user's list:\n#{screen}") if screen.include?('新建 task：上传重试')
  answered = cli(nws, 'answer', asked, '已建 orbit-web 的 task upload-retry 并交接给它的 N')
  fail("answer did not take effect: #{answered}") unless answered['answered']
  until_true('proposal not answered') { registry.dig('decisions', asked, 'answer') }
  told = received(task_n, "answer #{asked} to your request from n-ws")
  # The answer item quotes the request's first line (at most 60 characters) and gives the answer
  # in full; the request body is not echoed back.
  item = told[told.index("answer #{asked}")..].split(/\n\d+\. /).first
  fail("answer item echoes the request: #{item}") if item.include?('Request:') || item.include?(detail[0, 20])
  fail("answer item lacks the quote or the answer: #{item}") unless item.include?('「新建 task：上传重试') &&
                                                                    item.include?('已建 orbit-web 的 task upload-retry 并交接给它的 N')
  fail("answer item is #{item.bytesize} bytes: #{item}") unless item.bytesize < 300
  puts "SIZE answer item #{item.bytesize} B (request #{registry.dig('decisions', asked, 'question').bytesize} B)"
  puts "PASS workspace N proposal: a task N's request n-ws (#{asked}) is in the workspace N's inbox (proposal digest, show), not in the user's list, not seen below; its answer takes effect at once and returns to the task N"

  # O-14：step N（mbliyd）请上层 task（fav-delete）修改文档。task N 不在线：请求是它打开后的第一条
  # digest 里的信箱项；请求方随后下线，task N 的答复（立即生效）在请求方下次启动时补投。
  tmux('send-keys', '-t', 'nmk:0.0', 'F7') if screen.include?('[F7 Back]')
  pick_repo('orbit-api')
  browse('fav-delete')
  node_menu('删除收藏接口', 'Start agent') unless (Process.kill(0, File.readlines(prefix(sources['mbliyd']) + '.pids').last.to_i) rescue false)
  requester = identity(sources['mbliyd'])
  request = cli(requester, 'request', 'orbit-api#cmyr/daux', '契约：删除接口成功返回 204，写进 task 的流程')
  decision = request.fetch('decision_id')
  daux_n = request.fetch('source_n')
  fail("request #{request}") unless daux_n.end_with?('-daux')
  until_true("decision #{decision} is not a request in the ledger") { registry.dig('decisions', decision, 'kind') == 'request' }
  rejected(requester, 'your own node', 'request', sources['mbliyd'], 'x')
  node_menu('删除收藏接口', 'Stop agent')
  until_true('requester not stopped') { registry.dig('agent_configs', sources['mbliyd'], 'stopped') }
  row_menu('fav-delete', 'Start agent')
  daux = identity(daux_n)
  received(daux_n, "request #{decision} from #{sources['mbliyd']}")
  answered = cli(daux, 'answer', decision, '已写进 task 流程：删除成功返回 204')
  fail("answer did not take effect: #{answered}") unless answered['answered']
  until_true('request not answered') { registry.dig('decisions', decision, 'answer') }
  pick_repo('orbit-api')
  browse('fav-delete')
  # O-30：这次启动时 Codex 打印一行错误就退出（连接 gsdv 之前）：节点显示未就绪与原因。
  fail_start = File.join(@log, 'fail-start-mbliyd')
  File.write(fail_start, 'account/read failed: workspace routing discovery timed out (code -32603)')
  rows = journal.size
  node_menu('删除收藏接口', 'Start agent')
  not_ready = until_true('no not_ready row for the failed start') do
    journal.drop(rows).find { |row| row['ev'] == 'not_ready' && row['agent'] == sources['mbliyd'] }
  end
  fail("not_ready row #{not_ready}") unless not_ready['output'].to_s.include?('account/read failed') && not_ready['exited']
  # O-55（第六轮 22:05:17 routes 行仍是 ✓）：树上该行带「Not ready」，不打开也看得到；放不下整个标题
  # 加这个词时用 ⚠，标题不为它让位（截成「删除」就分不清是哪个 step；窄栏本来就截的照旧）。
  until_true('the tree row lacks the not-ready mark') { screen.match?(/删除收藏接[^ ]* >_ (Not ready|⚠)/) }
  # 打开它的终端（再启动一次，仍失败）：原因完整显示在终端上方（标题栏放不下，O-55：曾被 [F7 Back] 截掉后半句）。
  open_terminal('删除收藏接口')
  failed = until_true('the terminal lacks the full failed start') do
    t = screen
    t if t.include?('agent 未就绪：启动失败：account/read failed') && t.include?('再次打开会重新启动')
  end
  File.write(File.join(@tmp, 'o55-not-ready.txt'), failed)
  File.delete(fail_start)
  tmux('send-keys', '-t', 'nmk:0.0', 'F7') if screen.include?('[F7 Back]')
  open_terminal('删除收藏接口')
  received(sources['mbliyd'], "answer #{decision} to your request from #{daux_n}")
  tmux('send-keys', '-t', 'nmk:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
  puts 'PASS O-30: a Codex N that exits before connecting is not ready (journal not_ready with its last line; its tree row is marked, the full reason shows above its terminal, O-55); opening it again starts it'
  # O-36 / step 标题：step N 用 `仓库名#stepid` 指自己；片段以标题行开头时改标题文字（ID 与勾选框不变）。
  requester = identity(sources['mbliyd'])
  daux_doc = 'gsdv-spec/ps/cmyr.api/daux.task-fav-delete.md'
  heading = git(api, 'show', "main:#{daux_doc}").lines.find { |line| line.match?(/\A## \[[ x]\]mbliyd /) }.chomp
  renamed = heading.sub('删除收藏接口', '删除收藏接口（204）')
  old_frag = File.join(root, 'title-old.md')
  new_frag = File.join(root, 'title-new.md')
  File.write(old_frag, heading)
  File.write(new_frag, renamed)
  edited = cli(requester, 'spec', 'edit', 'orbit-api#mbliyd', '--old-file', old_frag, '--new-file', new_frag)
  fail("rename #{edited}") unless edited['node'] == 'mbliyd'
  fail('step title not renamed on main') unless git(api, 'show', "main:#{daux_doc}").include?(renamed)
  File.write(new_frag, renamed.sub('mbliyd', 'zzzzzz'))
  rejected(requester, '只改标题文字', 'spec', 'edit', 'mbliyd', '--old-file', old_frag, '--new-file', new_frag)
  File.write(old_frag, renamed)
  File.write(new_frag, heading)
  rejected(daux, '正确写法', 'spec', 'edit', 'orbit-api#cmyr/daux', '--old-file', old_frag, '--new-file', new_frag)
  fail('ID or checkbox changed') unless git(api, 'show', "main:#{daux_doc}").include?(renamed)
  puts 'PASS O-36: a step N names itself as 仓库名#stepid and renames its step with the heading line (ID and checkbox kept); other heading edits and a task N quoting a step heading get the right way to write it'
  puts 'PASS O-14: a step N requests a change of its task document; the offline task N gets it as a pending item, and its answer reaches the offline requester on its next start'

  # 立即生效：task N 在 gsdv 开启、用户没说话的一轮里 submit，立即成功（没有「用户开启」这道门）。
  rows = journal.size
  publish_trigger(prefix(daux_n) + '.busy-run', ['submit', 'smoke', '按删除流程走一遍'].to_json)
  until_true('task N turn did not start') { File.exist?(prefix(daux_n) + '.busy-running') }
  File.write(prefix(daux_n) + '.go', '')
  ran = until_true('the in-turn submit did not run') { JSON.parse(File.read(prefix(daux_n) + '.ran')) if File.size?(prefix(daux_n) + '.ran') }
  fail("submit in a gsdv turn without the user: #{ran}") unless ran['status'] == 0 && ran['out'].include?('change_id')
  fail('a turn_check ran for an N') if journal.drop(rows).any? { |row| row['ev'] == 'turn_check' }
  until_true('task N turn did not end') { !File.exist?(prefix(daux_n) + '.busy-running') }
  puts 'PASS immediate effect: a submit inside a gsdv turn the user never spoke in takes effect at once (no user-turn gate, no turn_check)'

  # O-21：消费 digest 的那一轮被 provider 以 429 结束 -> 这批消息带中断说明按退避重投；终端标题显示原因。
  akid = audit_k.fetch('GSDV_AGENT_ID')
  publish_trigger(prefix(akid) + '.fail-next', 'exceeded retry limit, last status: 429 Too Many Requests')
  cli(m1, 'tell', akid, 'provider failure probe', '--change', changes[audit_step])
  until_true('the failing turn did not run') { File.exist?(prefix(akid) + '.failed') }
  retry_row = until_true('no provider_retry row') { journal.find { |row| row['ev'] == 'provider_retry' && row['agent'] == akid } }
  fail("provider_retry #{retry_row}") unless retry_row['kind'] == 'provider 繁忙' && retry_row['events'].to_i >= 1
  again = until_true('the batch was not re-delivered', 30) do
    probes = digests(akid).select { |digest| digest.include?('provider failure probe') }
    probes.last if probes.size >= 2
  end
  fail("re-delivery lacks the note: #{again}") unless again.include?('上一轮被 provider 中断（provider 繁忙')
  # 打开这个 K 的终端：标题带 provider 繁忙与原因。
  tmux('send-keys', '-t', 'nmk:0.0', 'F7') if screen.include?('[F7 Back]')
  quick_open = audit_k['GSDV_AGENT_ID']
  label = registry.dig('workers', quick_open, 'label').to_s
  label = quick_open.upcase if label.empty?
  click(label)
  until_true('the K terminal header lacks the provider status') { screen.include?('provider 繁忙') && screen.include?('429') }
  tmux('send-keys', '-t', 'nmk:0.0', 'F7') if screen.include?('[F7 Back]')
  puts 'PASS O-21: a digest turn failed with 429 -> the same messages come back after the backoff with a note; the K terminal header names the provider failure'
  # O-26：不是 digest 开启的轮次（长时间工作）被账号并发上限打断 -> K 收到继续说明，不静默停摆。
  publish_trigger(prefix(akid) + '.fail-turn', 'stream disconnected before completion: Concurrency limit exceeded for account, please retry later')
  note = until_true('no continue note after the interrupted turn', 30) do
    digests(akid).find { |digest| digest.include?('Concurrency limit exceeded') }
  end
  fail("continue note #{note}") unless note.include?('上一轮被 provider 中断')
  puts 'PASS O-26: a work turn interrupted by the account concurrency limit -> the K gets a note to continue after the backoff'

  # O-29：K 的一轮没有任何协议调用就结束（派工还没交付）：M 的 digest 有一行，K 卡片显示「空闲 · 未交付」。
  audit_change = changes[audit_step]
  rows = journal.size
  publish_trigger(prefix(akid) + '.busy', '0.5')
  quiet = until_true('no undelivered row after the quiet turn', 30) do
    journal.drop(rows).find { |row| row['ev'] == 'undelivered' && row['agent'] == akid }
  end
  fail("undelivered row #{quiet}") unless quiet['change'] == audit_change
  received('m1', "#{akid} 一轮结束但没交付 #{audit_change}")
  tmux('send-keys', '-t', 'nmk:0.0', 'F7') if screen.include?('[F7 Back]')
  until_true('the K card does not show 空闲 · 未交付') { screen.include?('空闲 · 未交付') }
  # 下一轮有协议调用（progress）：不再报，标记消失。
  File.delete(prefix(akid) + '.ran') rescue nil
  rows = journal.size
  publish_trigger(prefix(akid) + '.run', ['progress', audit_change, '继续补齐审计用例', '--plan', '0'].to_json)
  ran = until_true('the progress turn did not run') { JSON.parse(File.read(prefix(akid) + '.ran')) if File.size?(prefix(akid) + '.ran') }
  fail("progress in the K turn: #{ran}") unless ran['status'] == 0
  until_true('the K card still shows 空闲 · 未交付') { !screen.include?('空闲 · 未交付') }
  sleep 3
  fail('a turn with a protocol call was reported as quiet') if journal.drop(rows).any? { |row| row['ev'] == 'undelivered' }
  puts "PASS O-29: #{akid} ended a turn on #{audit_change} without any gsdv command -> m1 reads 「#{akid} 一轮结束但没交付 #{audit_change}」 and its card shows 空闲 · 未交付; a turn with progress clears it"

  # O-34 / O-32：report 目标写相对路径；task N 与仓库 N 收到的开发说明不同，话术区分文档同步与开发。
  to_task = cli(m1, 'report', audit_change, 'infra/orbit-deploy#x59z/zkbe', '审计日志要进部署清单：先确认是文档同步还是开发')
  fail("report to infra/orbit-deploy#x59z/zkbe: #{to_task}") unless to_task['source_n'].to_s.end_with?('-x59z-zkbe')
  to_repo = cli(m1, 'report', audit_change, 'infra/orbit-deploy', '部署仓库需要知道审计日志的位置')
  fail("report to infra/orbit-deploy: #{to_repo}") unless to_repo['source_n'].to_s.end_with?('-fztu')
  task_question = until_true('task report not saved') { registry.dig('decisions', to_task['decision_id'], 'question') }
  repo_question = until_true('repo report not saved') { registry.dig('decisions', to_repo['decision_id'], 'question') }
  fail("task report note: #{task_question}") unless task_question.include?('开发：在本 task 下建 step')
  fail("repo report note: #{repo_question}") unless repo_question.include?('step 只能建在 task 下') && repo_question.include?('request')
  if to_task['running']
    digest = received(to_task['source_n'], "report #{to_task['decision_id']} from m1")
    fail("report digest #{digest}") unless digest.include?('文档同步') && digest.include?('开发') && digest.include?("not the user's instruction")
  end
  puts 'PASS O-34/O-32: report takes the relative path (infra/orbit-deploy, infra/orbit-deploy#x59z/zkbe); the task N is told to add the step, the repository N to pass it to a task; the digest separates 文档同步 from 开发'

  # 切 provider（Codex）：K 换 provider -> 新会话；启动参数里告诉它旧 session id 与 rollout 路径。
  # O-49：K 只在旧会话最后的派工就是当前派工时收到提示（像真 Codex 那样把派工记进旧 rollout）。
  old_thread = JSON.parse(File.readlines(prefix(akid) + '.sessions').last)['thread']
  starts = File.readlines(prefix(akid) + '.sessions').size
  rollout = File.join(@home, '.codex', 'sessions', 'fixture', "rollout-#{old_thread}.jsonl")
  fail("fixture rollout missing: #{rollout}") unless File.file?(rollout)
  File.open(rollout, 'a') do |file|
    file.puts({type: 'event_msg', payload: {type: 'user_message',
      message: "[NMK digest for #{akid}]\nassignment #{audit_change} plan 0 from m1; source_n=x; kind=development"}}.to_json)
  end
  label = registry.dig('workers', akid, 'label').to_s
  label = akid.upcase if label.empty?
  # 用户自己的顶层 developer_instructions：新会话里排在 gsdv 的前面（gsdv 的 `-c` 会盖掉配置里的值）。
  user_config = File.join(@home, '.codex', 'config.toml')
  File.write(user_config, "developer_instructions = \"USER RULES\"\n")
  # K 卡片右键 -> Set model provider -> Other...（自由输入），表单底部只提示它真能用的键（O-50）。
  switch_provider = lambda do |name, erase|
    frame = until_true("K card #{label}") { text = screen; text if text.include?(label) }
    row = frame.lines.index { |line| line.include?(label) }
    x = column(frame.lines[row], label) + 2
    tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<2;#{x};#{row + 1}M\e[<2;#{x};#{row + 1}m")
    click('Set model provider')
    until_true('provider submenu lacks openai and Other...') { text = screen; text.include?('openai') && text.include?('Other...') }
    click('Other...')
    # 等表单画到底部提示行（任一种提示）再断言提示内容。
    form = until_true('provider form') { text = screen; text if text.include?('Value') && text.match?(/Enter: Submit|Tab: Next|↑↓: Choose/) }
    fail("provider form hint names keys it does not use: #{form}") if form.include?('↑↓') || !form.include?('Enter: Submit  Esc: Cancel')
    tmux('send-keys', '-t', 'nmk:0.0', *(['BSpace'] * erase)) if erase.positive?
    tmux('send-keys', '-l', '-t', 'nmk:0.0', name)
    tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  end
  switch_provider.('next', 0)
  fresh = until_true("#{akid} did not start a new session on the other provider", 30) do
    lines = File.readlines(prefix(akid) + '.sessions')
    JSON.parse(lines.last) if lines.size > starts
  end
  fail("#{akid} resumed instead of a new session: #{fresh}") if fresh['resumed'] || fresh['thread'] == old_thread
  argv = JSON.parse(identity(akid).fetch('argv'))
  fail("#{akid} launch lacks the new provider: #{argv}") unless argv.include?('model_provider="next"')
  instructions = argv.find { |arg| arg.start_with?('developer_instructions=') }.to_s
  fail("new session not told the old thread: #{instructions[-400..]}") unless instructions.include?(old_thread) && instructions.include?(rollout)
  instructions_text = JSON.parse(instructions.delete_prefix('developer_instructions='))
  fail("#{akid} instructions do not start with the user's: #{instructions_text[0, 200]}") unless instructions_text.start_with?("USER RULES\n\nYour gsdv NMK role is")
  fail("#{akid} got the plain agent prompt goon") if argv.include?('goon')
  File.delete(user_config)
  until_true('the new session did not register') { registry.dig('sessions', akid, 'codex') == fresh['thread'] }
  fail('the old thread is not kept with its provider') unless registry['inactive_codex_sessions'].to_h.values.any? { |threads| threads[akid] == old_thread }
  # 注册之后再启动：resume 新会话，不再提示旧 thread。
  starts = File.readlines(prefix(akid) + '.sessions').size
  k_card_menu(label, 'Restart agent')
  click('Resume session')
  confirm = until_true('restart confirmation') { text = screen; text if text.include?('resume its session') }
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter') if confirm
  again = until_true("#{akid} did not restart", 30) do
    lines = File.readlines(prefix(akid) + '.sessions')
    JSON.parse(lines.last) if lines.size > starts
  end
  fail("#{akid} did not resume its new session: #{again}") unless again['resumed'] && again['thread'] == fresh['thread']
  argv = JSON.parse(identity(akid).fetch('argv'))
  retold = argv.find { |arg| arg.start_with?('developer_instructions=') }.to_s
  fail("#{akid} was told its old thread again after registering") if retold.include?(old_thread)
  puts "PASS provider switch: #{akid} starts a new session on 'next' and its launch tells it the old thread #{old_thread[0, 8]}… and its rollout; once registered a restart resumes it without the note"
  # O-49（orbit 17:22:44 k2：旧会话做的是早已合入的 c3，当前派工 c23）：最新的旧记录最后的派工是别的变更
  # -> 新会话不提旧会话（N 和普通 agent 照旧提示，见 O-40 段与 tui_agent_provider_switch.sh）。
  next_rollout = File.join(@home, '.codex', 'sessions', 'fixture', "rollout-#{fresh['thread']}.jsonl")
  File.open(next_rollout, 'a') do |file|
    file.puts({type: 'event_msg', payload: {type: 'user_message',
      message: "[NMK recovery for #{akid}]\nContinue this assignment from your saved progress:\n- c999 plan 0 (development): 早已合入的旧活"}}.to_json)
  end
  starts = File.readlines(prefix(akid) + '.sessions').size
  switch_provider.('third', 'next'.length)
  other = until_true("#{akid} did not start a new session on 'third'", 30) do
    lines = File.readlines(prefix(akid) + '.sessions')
    JSON.parse(lines.last) if lines.size > starts
  end
  fail("#{akid} resumed instead of a new session: #{other}") if other['resumed']
  argv = JSON.parse(identity(akid).fetch('argv'))
  fail("#{akid} launch lacks 'third': #{argv}") unless argv.include?('model_provider="third"')
  told = argv.find { |arg| arg.start_with?('developer_instructions=') }.to_s
  fail("#{akid} was told an old record of another assignment: #{told[-400..]}") if told.include?('这是新会话') || told.include?(fresh['thread'])
  until_true('the third session did not register') { registry.dig('sessions', akid, 'codex') == other['thread'] }
  puts "PASS O-49: a K whose newest old record last worked on c999 (now #{audit_change}) starts on 'third' without the continue note; the same change (#{audit_change}) above got it; the provider form hint names only Enter / Esc"

  # O-42：K 用 depend 等别的变更（O-08 那个没派工的变更；[4] 已合入）之后，一轮没有任何命令不算「未交付」（第三轮的 c7 那种仍报，见 O-29 段）。
  waited = cli(identity(akid), 'depend', deploy_change, '--change', audit_change, '--plan', '0')
  fail("depend reply #{waited}") unless waited['held'] == akid
  until_true('the depend hold is missing') do
    registry.dig('changes', audit_change, 'blocks').to_a.any? { |block| block['waits_for'] == [{'change' => deploy_change}] }
  end
  rows = journal.size
  undelivered_before = count('m1', "#{akid} 一轮结束但没交付")
  File.delete(prefix(akid) + '.busy-done') rescue nil
  publish_trigger(prefix(akid) + '.busy', '0.5')
  until_true('the quiet turn after depend did not run') { File.exist?(prefix(akid) + '.busy-done') }
  until_true('the quiet turn after depend did not end') do
    journal.drop(rows).any? { |row| row['agent'] == akid && row['ev'] == 'idle' }
  end
  sleep 3
  fail('a quiet turn of a K held by depend was reported as undelivered') if journal.drop(rows).any? { |row| row['ev'] == 'undelivered' }
  fail('m1 was told a held K left its work undelivered') if count('m1', "#{akid} 一轮结束但没交付") > undelivered_before
  tmux('send-keys', '-t', 'nmk:0.0', 'F7') if screen.include?('[F7 Back]')
  fail('the held K card shows 空闲 · 未交付') if screen.include?('空闲 · 未交付')
  puts "PASS O-42: after #{akid} depends on #{deploy_change}, a turn without any command is not reported as undelivered (no journal row, no M line, no card mark)"

  # 5. 仓库重名：old/orbit-api。
  dup = File.join(@workspace, 'old', 'orbit-api')
  FileUtils.mkdir_p(dup)
  File.write(File.join(dup, 'README.md'), "old api\n")
  git(dup, 'init', '-q', '-b', 'main')
  git(dup, 'add', '-A')
  git(dup, 'commit', '-q', '-m', 'old')
  out, err, status = Open3.capture3({'HOME' => @home, 'GSDV_WORKSPACE_DIR' => @workspace, 'GSDV_STORE_PATH' => @store},
                                    @binary, 'spec', 'graph')
  fail("spec graph: #{err}") unless status.success?
  graph = JSON.parse(out)
  collision = graph['collisions']
  fail("graph collisions #{collision}") unless collision.to_s.include?('old/orbit-api') && collision.to_s.include?('orbit-api')
  unresolved = graph['problems'].to_a.select { |p| p.to_s.include?('orbit-api#mbliyd') }
  fail("references to orbit-api not unresolved: #{graph['problems']}") unless unresolved.any? && unresolved.to_s.include?('重名')
  quick = 'source tests/e2e/fixtures/tui_quick_action.sh; tui_quick_action "$0" "$1" "$2"'
  fail('Refresh quick action failed') unless system('bash', '-c', quick, @socket, 'nmk:0.0', 'Refresh')
  click('Workspace mrws')
  until_true('workspace summary lacks the collision') { screen.include?('orbit-api -> old/orbit-api, orbit-api') }
  File.write(body, "重名后的 step。\n")
  err = rejected(nws, '重名', 'spec', 'add-step', 'orbit-api#cmyr/daux', '--title', '重名', '--file', body)
  fail("collision error lacks the paths: #{err}") unless err.include?('old/orbit-api') && err.include?('orbit-api')
  puts 'PASS duplicate repository name: spec graph lists both paths and leaves references unresolved; after Refresh the summary shows it and spec add-step reports it with the paths'

  # O-50（orbit 18:37:30：焦点在 N 终端时 Ctrl+Q 按 3 次无效）：Ctrl+Q 在终端之前由 TUI 处理，gsdv 退出，
  # N 收不到 0x11。放在最后：它结束整个 gsdv。
  # orbit-web（上一段让 orbit-api 重名，不用它）。
  pick_repo('orbit-web')
  browse('board')
  open_terminal('收藏排序')
  until_true('the N terminal did not take the keyboard') { screen.include?('[F7 Back]') }
  input = prefix(sources[sort_step]) + '.stdin'
  prior = File.size?(input).to_i
  gsdv_pid = tmux('display-message', '-p', '-t', 'nmk:0.0', '#{pane_pid}').to_i
  tmux('send-keys', '-t', 'nmk:0.0', 'C-q')
  until_true('Ctrl+Q in the N terminal did not quit gsdv', 30) do
    Process.kill(0, gsdv_pid)
    false
  rescue Errno::ESRCH
    true
  end
  typed = File.size?(input).to_i > prior ? File.binread(input).byteslice(prior..) : ''
  fail("the N terminal received Ctrl+Q: #{typed.inspect}") if typed.include?("\x11")
  puts 'PASS O-50: Ctrl+Q with an N terminal holding the keyboard quits gsdv (the N never gets 0x11)'
ensure
  unless @keep
    E2eCleanup.stop_tmux(@socket)
    E2eCleanup.remove_dir(@tmp)
  end
end
RUBY
