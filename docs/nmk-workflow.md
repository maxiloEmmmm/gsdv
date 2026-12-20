# N:M:K 文档优先工作流

在工作区中用 `F8` 或工作区右键菜单切换到 N:M:K。展开需求树，点一个文档节点的 Agent 入口打开它所属意图的 N 的原生 Agent 终端。需求以各仓库规格分支上的 `gsdv-spec` 文档为准。

## 一个意图一个 N

N 按意图分，不按文档节点分：

- **意图的 N**（`n-i-<意图>`，标签「N · <意图>」）拥有这个意图的每一份文档（所有仓库的 project、task、step），和这个意图的 M 配对，用户谈这个意图时就在它里面。节点的意图与 M 用同一个规则从文档读出（`Graph::intent`：step、task、project 及引用它们的协同项上的 `意图：`，最后是仓库根文件）。节点属于哪个 N 由 `owner` 模块一处计算：有意图归该意图的 N，没有归工作区 N（`n-ws`）。需求投影里每个意图一行（`WorkflowAgentTargetKind::Intent`，文档里声明的意图、台账里有 M 的意图、台账还为它记着工作的意图），排在仓库树之后；文档节点不再是 agent，`launch` 拒绝它们。
- **任何 N 都可以写任何文档**（`spec edit` / `add-step` / `add-task` / `add-project` / `init` / `drop` / `fact`，规格提交照旧由 gsdv 串行），用户在文档变更流里看到每一次改动。两个意图共用的文档（例如公共契约）谁需要谁改；事实写在覆盖它的最窄一级。用户的一个决定影响几份文档时，同一个 N 把它们都改完，N 之间没有消息。
- **工作区 N** 拥有还没有意图的文档：和用户定意图 ID、在锚点写 `意图：<id>`。它的规格提交落在有意图的节点上时（规格加载含有这次提交之后），gsdv 给该意图的 N 一条「[接手 from n-ws] <节点>（<spec id>）：<--why>」信箱项（台账 `handoffs`，送达即删，journal `handoff`）：这让 gsdv 按准备启动的规则启动它，它读文档，不读工作区 N 的对话。
- 变更属于节点的 N（`source_n` 是意图的 N 或工作区 N，`node` 是节点）：提交、验收 / 退回、继续、取消、交付与问题都在那个 N。`amend` 任何 N 都可以发（它改了哪份文档就作废哪条 case）。
- **改属**（`nmk_rehome`，每次需求加载后、放行等意图的变更之前，是 `source_n` 改动的唯一写者）：开放的变更（含合入中的）`source_n` 与节点的 N 不同时改到节点的 N，跟着它的 M 问题和 `block --user` 问题一起走；按节点分 N 的旧台账一次迁移：旧变更补上 `node`、改到节点的 N，旧 N 未答的用户问题与 report 改到节点的 N，旧 N 的新闻与交接改到节点的 N，N 之间的 request 撤回（「N 之间的 request 已删除」）。每次改动记 journal `n_rehome`（`by` 为 `upgrade` 或 `intent`），收到的 N 在新闻里得到一行「[接手] c4、d7 现在归你」。没有意图的节点上的变更留在工作区 N；工作区 N 写下意图后，它们在同一次加载里改到意图的 N 再交给 M。旧的按节点 N 不再启动，它们的标签消失。

Agents 与 N:M:K 只是两种视图。每个工作区的 NMK 运行时（台账、车道、在跑的 N / M / K）由运行时单独持有，切换视图不停止、不暂停任何东西。NMK 第一次被需要时才检查 git（打开 N:M:K 视图、普通 agent 第一次 `gsdv spec submit`、恢复有在途工作的台账）：通过后从规格检出加载需求树、接续在途工作；失败时打开视图的弹窗、submit 的回复（「NMK 无法启动：…」）与界面提示写明原因，Agents 视图照常。M 按需启动：有需要它处理的事件（提交、K 的结果、问题等进入它的信箱）或台账里有它的在途工作时才拉起，按现有规则续接会话；没有工作时不挂空闲 M。N（工作区 N 与每个意图的 N）在用户打开时启动；没在跑、信箱里有未读事项的 N 由 gsdv 先启动去处理（见「投递与唤醒」）。K 随派工启动。普通 agent 只有在用户明确要求把工作交给 NMK 时才用 `gsdv-nmk-handoff` skill（`spec graph` 找位置、用户回复 ok 后 `spec add-step` / `spec submit`）。

## 多仓库

设计见 [nmk-multirepo-design.md](nmk-multirepo-design.md)。工作区（左侧栏打开的顶层目录）不必是 git 仓库；gsdv 从它递归发现仓库（有 `.git` 的目录，不再往下扫，跳过隐藏目录、符号链接和产物目录），只把有 `gsdv-spec` 的仓库放进需求树。单仓库工作区是特例。

- **规格分支与规格检出**：每个仓库的默认分支即规格分支：gsdv 台账里的设置（`NmkState::branches`，`gsdv nmk branch 仓库名 X`）> `origin/HEAD`；都没有时该仓库的 NMK 工作生成阻塞项并提示在 gsdv 里设置或 `git remote set-head origin -a`；仓库节点与工作区汇总显示「未定默认分支」。目标分支不写在文档里：旧文档里的 `目标分支：` 行在加载时导入台账（已设的不覆盖），再由 gsdv 每个仓库一个规格提交删掉（文档变更流里一行，作者 gsdv）。NMK 开启时，gsdv 为每个有 spec 的仓库维护一份只含 `gsdv-spec/` 的检出（`<store 目录>/nmk/<工作区哈希>/spec/<repo-key>`），始终在规格分支头；需求树、N 的文档路径、审计、编辑器和 case 读取都用它，编辑器保存即以用户身份提交到规格分支。仓库目录在哪个分支上都不影响。
- **目标分支与车道**：gsdv 给 step 另设的目标分支（`gsdv nmk branch 仓库名#stepid X`）决定变更合入哪个分支，没设用仓库默认分支。车道 = (仓库, 目标分支)：同一车道串行（一个 ref 一次 CAS），不同车道并行；`land_queue` 仍是一条按验收顺序的队列，每条车道取队列里第一个属于自己的变更。变更第一次拿到 worktree 时记下车道（`base`）；目标分支改了，从下一个 plan 起生效。
- **推进分支**：`advance` 用 `update-ref` CAS 移动分支，并在检出了它的每个工作树（仓库目录或该仓库的其他工作树）里用两树 `read-tree -m -u` 更新（没人检出时只动引用；任一检出的未提交改动与要写的路径重叠时什么都不写，生成写明该检出路径的阻塞项）。目标分支不是规格分支时，代码合入目标分支，勾选另起一个提交进规格分支。
- **前置**：协同项（列有部分的 task / project）的 References 里 `（前置：[a]）` 只挡合入：轮到某个变更合入时，它的 step（及其上层、引用它的协同项）还有未完成的前置，就生成合入阻塞项「前置未完成：…」并跳过它。每次重新加载需求图（某个部分被勾选后 gsdv 会触发）都对这类阻塞项重做一次合入，来源 N 也可 `continue`。前置部分完成时 gsdv 另给 M 一条 `[前置完成]`，列出因此解除前置、仍未派工或被 M `block` 的部分，由 M 决定是否现在派工（后者要前者产物才能开工时用）。
- **分支名**：有意图时为 `nmk/<line>-<意图>`（`<line>` 是目标分支最后一段），同一意图在各仓库同名；同仓库另一个在途变更占用或该名字已是用户自己的分支时追加 `-<stepid>`；没有意图为 `nmk/<变更>`。在途变更保留原分支名。
- **K worktree 与试用树**：K 的 worktree 来自活动变更所在的仓库，换到另一个仓库的变更时旧工作以 wip 留在旧分支、在新仓库重建 worktree，K 以原会话在新目录重启（K 不绑定仓库）。试用树每条车道一棵（`trial/<repo-key>/<分支>`），车道没有待验交付就删除。每次 `--cmd` 运行有自己的检出（`runs/<repo-key>/r<随机>`，运行结束即删除；不设并发上限，磁盘护栏是唯一保护），case 从规格分支读。K 的分支改动了 `gsdv-spec/` 时 `result` 拒绝交付。
- **构建状态**：gsdv 新建的树（K 的 worktree、试用树、`--cmd` 运行检出（每次新建））在开始构建前，从该仓库的共享检出把 git 忽略的条目（`git ls-files --others --ignored --exclude-standard --directory`：`target/`、`node_modules/`、`.venv/` 等，gsdv 不区分语言）写时复制克隆到相同的相对路径，文件与符号链接的 mtime 不变（macOS 上目录的 mtime 是克隆时刻）；K 在克隆完成后才启动，原地复用的树不再克隆。只做真克隆：macOS 用 clonefile(2)（APFS），Linux 用 `cp -a --reflink=always`（btrfs、XFS、bcachefs）；两边不在同一文件系统、文件系统不能克隆或其他系统时整体跳过，从不退化为逐字节复制（macOS 的 `cp -c` 在不能克隆的卷上会静默复制，所以不用它）。逐条跳过：含 git worktree 的条目（gsdv 自己的树、其他 agent 的检出）、嵌套仓库、树里已有的路径（在那里被跟踪）、树里没有其所在目录的、在另一个文件系统上的；某条克隆失败只丢这一条。gsdv 不设任何构建变量（不设 `CARGO_TARGET_DIR`），克隆就在项目自己的设置指向的位置。K worktree 的结果记在 journal `worktree_ready` 的 `seed`，每棵树都写 gsdv.log。机制见 `tests/e2e/third_party/cow_clone.sh`。
- **不联网**：NMK 只读写本地分支，不 fetch、不 push。

## v2 主流程

- **默认自治，事后 diff**：N 的每条命令立即生效，与用户是否在场无关；用户通过文档变更流与进度纠偏，只回答 agent 用 `ask-user` 提的问题（N、M、K 都可以问，只有 N 和用户对话：M、K 的问题交给意图的 N 去问）：产品问题，和文档没定的架构级决定（见「角色分工」的设计确认）。N 提交变更：`submit development STEP TEXT` 绑定该 step 和已提交的验证用例，`submit smoke|research NODE TEXT` 用于任何 step、task、project。N 用 `spec edit` 改任何节点、用 `spec add-step` / `add-task` / `add-project` / `init` 建文档，每次规格写入都带 `--why`（一行人话，≤120 字）。gsdv 分配 case ID，并在用例变更时取消旧勾选。spec 命令的回复要等工作流加载含有这次提交才返回（按该仓库装入的规格分支头判定，不数加载次数；新建节点还要等节点出现），所以紧接着的 `amend` 取到的 plan 规格快照一定含新规格，紧接着的 `add-step` 也找得到新节点。
- M 写派工文本，gsdv 选 K（见「调度」）。派工从变更的目标分支切出变更分支（见「多仓库」的分支名）。换 K 时同一分支交给新 K。K 在分支里正常提交，交付时 gsdv 校验分支和提交内容。
- **交付与验证**：development 的 `result` 给 step 的每条 case 各写一次 `--case ID`（也可写 `STEP/ID` 或完整标题），后面跟三种证明之一：`--cmd "CMD"`（gsdv 在「目标分支 + 分支压成一个提交」的检出里跑 `sh -c CMD`，环境去掉 `GSDV_*` / `NMK_*` / `CODEX_*`，退出码 0 才算过）、`--on MACHINE --evidence FILE...`（K 在部署了自己分支的测试机上取的证据，gsdv 只记下机器和证据文件，见「测试环境」）、`--note TEXT`（只靠读代码确认，M 合入前读 diff）。缺 case、写了不存在的 case 或同一条写两次都被拒。唯一的判定是通过：没做到就接着做，机器上不是自己的构建就自己部署，卡在别人那里用 `depend` / `ask`，都不交付。有 `--cmd` 时 gsdv 先把运行记进台账（`change.verify`），立即回复 `verify: running`，后台跑完通过才记录 result 并送验，不过作为 digest 回到 K（「case X 的 --cmd 没有通过：…」）；gsdv 自己跑不起来时重试两次，第三次暂停 NMK。没有 `--cmd` 时当场记录（回复 `recorded`）。重启后台账里的运行重新排队；同一 result 重发按重复处理，运行在途时重交被拒。`gsdv nmk run` 已删除。K 用 `depend [ID...]` 声明要等的变更或决策（阻塞项的 `waits_for` 记着这些目标；再 `depend` 别的目标加进同一条；全部合入或定下时 gsdv 自动放行一次，journal `auto_continue`）。不写 ID 时目标是它 step（或上层节点）未完成的前置部分里还没合入的变更；没有未完成的前置、或某个未完成的前置部分里没有在途变更时被拒（要写明目标，或 `ask` M）。
- **自动验收**：开发交付的每个 K 都在本 plan 给每条 case 交了证明（台账 `delivery.verified`），且没有冲突时，gsdv 在生成验收轮次的同一刻替来源 N 验收（journal `auto_accept`），N 的信箱只得到一行「[自动验收] cN 第 R 轮…」（ledger `news`，送达即删）。gsdv 只确定判断两件事：`--cmd` 的退出码、diff 改了哪些路径；所以三类交付先由变更的 M 读 diff（journal `manager_review`，M 收到「[看 diff] cN 第 R 轮 …」）：改动全在非产品路径（`tests/**`、`*_test.*`、`test_*.*`、`*.test.*`、`*.spec.*`、`e2e/`、`gsdv-spec/`、`docs/`、根 `Makefile`），有 `--on` 的 case（M 读消息里列出的证据文件），或有 `--note` 的 case。M 答 `accept cN R` 或 `return cN R "原因"`（原因原样转给 K，派回同一个 K）；这一轮 N 的 `accept` / `return` 被拒（「This round is decided by m1 after reading the diff」）。其余交付（smoke / research、冲突、没有验证结论的旧交付）进 N 的信箱，由 N 对照文档 `accept` / `return`，文档无法判定时才 `ask-user`。用户永远不会被问「通过还是退回」。验收通过后，变更进合入队列：压成一个提交，目标分支就是规格分支时勾选提交叠在它上面、一次推进，否则勾选另起一个提交进规格分支。候选树与 `--cmd` 通过时的树不同、且差异不只在其他 step 的文档里时，先在候选上复跑 `--cmd` case（journal `verify` 的 `purpose: land`）；没有 `--cmd` case 的交付直接合入。step 文档本身有未提交改动时只合代码，勾选延后到下一次合入、继续或启动时补。连续三次 `--cmd` 失败（交付和合入复跑一起算，只在合入或撤回时清零）唤醒 M。
- 合入队列严格按验收顺序：队首在复跑 `--cmd` 时后面的等它；被挡住的变更（阻塞项）跳过，不挡后面的。
- **阻塞项**：gsdv 不理解阻塞原因，只记「哪个变更的哪个动作、原因文本、解除后重做的动作」。来源：合入被检出了目标分支的工作树（仓库目录或其他工作树）里的未提交改动挡住、前置未完成、worktree 无法在变更的仓库建立（没有目标分支等）、M 的 `block`、K 的 `depend`。测试机不是阻塞项来源：被占时 K 自己决定等、换一台或接管（见「测试环境」）。不等目标的阻塞项进该变更来源 N 的**信箱**（不是用户的列表），画布上被挡的 step 和它所在的 task 显示阻塞，进度视图里该变更显示「受阻：原因」。N 在原因消失后 `continue CHANGE`，gsdv 把该变更上所有不等目标的阻塞项各重做一次（journal `continue`）；仍被挡就保留并更新原因，成功就消失。原因只有用户能消除时（用户仓库目录里的未提交改动、要插的设备）N `ask-user`，答复后再 `continue`。gsdv 只在与阻塞项结构上绑定的事件发生时自己重做一次（journal `auto_continue`）：`depend` 记下的变更合入；变更所在部分的前置完成（被前置挡住的合入）。M 的 `block` 二选一：`--wait ID`（可重复，未合入的变更或待答决策）与 `depend` 一样等全部目标；`--user`（只有用户能亲手做的事）由 gsdv 记成一个问给该变更来源 N 的用户问题（`NmkDecisionKind::User`，`manager` 为该 M），阻塞项等这个问题的答复：它出现在用户的问题列表里，N 答复（`answer`）后自动放行并把答复带给 M 和 K。两者都没有、目标已合入或已定、目标是 K 号都被拒，不存。再 `block` 同一份工作整体替换。`waits_for` 记着给它的全部目标，阻塞项在时不缩短；哪些已完成按台账算（变更已合入、决策已答复或撤回）。每次合入或决策定下都检查：还有没完成的只刷新（journal `wait_done`，不通知任何人，标签「等 c11、c13 合入（还剩 c13）：原因」）；全部完成时自动放行，放行通知带上其间定下的决策答复（O-58 的答复在答复发出时记入 plan）。等待中的阻塞项不在 N 的信箱里、不触发 N 准备启动，K 卡片、画布与进度视图照常显示。原因只给人看，gsdv 不检测原因、不轮询。旧台账里 `user: true` 的阻塞项按普通阻塞项进 N 的信箱。
- **等待（三类事项共用）**：N 的信箱里只放 N 现在能处理的事。会「等别的东西」的事项有三类，共用同一套目标（`WaitTarget`：未合入的变更、待答决策）与同一条完成规则（变更已合入、决策已答复或撤回，按台账算）：① M / K 被挡的工作（`block --wait`、`depend`）；② gsdv 自己的阻塞项（合入、未就绪）：M 用 `block CHANGE --hold land|ready[:K] --wait ID...` 挂上目标（不写 REASON，原因仍是 gsdv 的；再挂整体替换），全部完成时 gsdv 把被挡的动作重做一次（与 N 的 `continue` 相同），仍被挡就清掉等待、带新原因回到 N 的信箱并通知 N（「c2 已完成，gsdv 重做了一次，仍被挡…」），标签「c12 合入等 c2 合入：<原因首行>」；重做未完时重启，gsdv 恢复后照样重做；③ N 的待决问题：被问的 N 用 `depend ID... --decision dX` 挂上目标（只有 dX 指向的 N 可以；同样校验，不能等自己、等已完成的；再挂整体替换；常见用法：N 把 M 的问题转成 `ask-user`，再 `depend <用户问题> --decision dX`），等待期间 dX 不在 N 的信箱、不触发准备启动，`show` 的 `pending_decisions` 里带 `waiting`（「d40 等 d46 答复」）与 `waits_for`；全部完成时 dX 回到信箱，N 收到一次带结果（各决策的答复、已合入的变更）的消息（问题原文加「[等待结束]」，在线投递与补发同一文本），没在跑时 gsdv 为它准备启动。等待中的事项都不在信箱里；完成一项只刷新（journal `wait_done`）。**单一所有者**：阻塞项还有没完成的目标时只由等待放行或重做，前置完成的重做（前置挡住的合入重试）都跳过它。**一张等待图、一个环检查**：任何挂目标的写法（`block --wait`、`depend`、`block --hold`、`depend --decision`）都在三类事项共同的等待图上找环（决策指向它的 N 挂的目标；变更指向它上面每条阻塞项的目标，工作和 gsdv 的都算，因为被挡着的变更合不进去），会回到被挂的事项就拒绝并写出环，例如「d2 → c7 → d1 → d2 would wait in a circle」。
- **取消**：`cancel CHANGE REASON` 只由变更所属的 N 发出，立即生效；已合入、已取消的被拒，K / M / 别的 N 被拒。变更进入终态 `cancelled`（`reason`、`at`、`by`；唯一写者 `nmk_cancel::apply`）：不合入、不删除，分支、提交和历史保留，step 不勾选、规格不动，之后可以重新提交。`NmkChange::open()`（既没验收也没取消）是「开放」的唯一定义，派工、队列、试用树、恢复与 overview 都由它推出。台账同时清掉：它的阻塞项、`--cmd` 运行、它对测试机的使用、待验收轮次（superseded）、合入队列、M 的 await、在做它的 K 的活动标记，它的待决问题以「cN 已取消」撤回（撤回照常投给被问的 N）。随后 gsdv：在做它且在跑的 K 收到「cN 已取消：<原因>，停止这项工作」，有下一项就照常交接（树切换、wip 留在 cN 的分支、进程不结束），没有就经删除路径释放它的树（进程随之停下）并离开 worktree 排队；等 cN 的阻塞项与决策按已完成放行（说明「cN 已取消：<原因>」），再放行等它那些决策的；试用树重建；M 收到一条 `[NMK cancel]` 列出处理结果。正在被 squash 的合入不能取消（稍后重试）。台账事件 `change_cancelled`。
- 仓库不定时探测：启动、N 的一轮结束、N 的 `continue` 时看一次各车道分支头和有在途工作的仓库目录的未提交路径（用于提示和让试用树跟上用户的提交）。仓库目录在哪个分支上都不暂停 NMK。

设计与验收项见 [NMK v2](nmk-v2-design.md)。

## 用户输入

N、M、K 终端的按键、粘贴和右键快捷回复，在 GUI 和 TUI 里都只经一个入口：前端投递 `RuntimeEvent::Input`，由事件 drain 交给节点，节点在 CLI 能接收时按到达顺序写进 PTY。输入不改变任何命令的效果：N 的命令无论用户是否在场都立即生效，没有输入口令。

## Workflow 树和调度标签

GUI 与 TUI 都沿用 Workflow 的文档层级。TUI 按 Repo、Project、Task、Step 分列，点一行查看下一层，按 Enter 或点选中行末尾的 ↵ 打开这一行所属的 N（意图的 N，没有意图时工作区 N）。工作区行（GUI 树上方、TUI 列上方）在「◆ 工作区 <名字> >_」之后列出每个意图的 N 的标签「N · <意图>」（有问题时带标记），点它打开那个 N。节点右键菜单的 Agent 操作作用于这一行所属的 N。选择 M 标签可以查看它的 K，点击标签内的终端入口打开 M 会话。需求行在归属其他 M 时显示标记。

K 的每行数量随右侧区域宽度调整。打开 Agent 后，右侧显示原生终端，按 F7 返回浏览。N、M、K 各自显示运行状态，节点右键沿用 Agent 操作。

**用户面前只有三样**（TUI 下半屏左侧、GUI 树下方的同一块回复区，三个页签「待确认 N │ 进度 │ 文档变更 M」；列窄时分隔符变成「│」、第三个页签叫「文档」，三个页签都点得到）：

- **问题**（唯一会打断用户的东西）：只来自任一 N、M、K 的 `ask-user "一句话问题" [--option A]... [--recommend A] [--detail-file F] [--change cN]` 和 M 的 `block --user` 转成的问题（`NmkDecisionKind::User`；旧台账的 `local_question` 读成它）。只有 N 和用户对话：M、K 的 `ask-user` 由 gsdv 转给意图的 N（K 的按它当前的派工，`worker` 为该 K、`change_id` 为该变更；M 的按 `--change` 的变更，不带时按它唯一的意图线，拥有几条意图线时被拒，`manager` 为该 M），N 收到「[待你问用户] dN 来自 <提问者>（cN）：…」，在自己的对话里问用户。`--detail-file` 是 Markdown（架构级决定的精炼伪代码或设计），CLI 读入（≤32 KiB）随问题存进台账（`detail`）。每个有问题的 agent 一行标题（N 为「N · <意图>」或「工作区 <名字>」，M / K 为它在树里的标题如「M2 · dark-mode」「K1 <标签>」；先 N 按工作流顺序，再 M、K 按编号；放不下时保留结尾；最老的问题已等多久与问题数），一行「问题 <一句话>（推荐：A）」，有详情时紧跟「问题」写「[详情]」（行被截断也看得到），末尾一段写有谁在等它（「d42 → 挡住 c2」）；悬停列出每个问题的 ID、选项、已等多久与完整的挡住列表。点击把答复它的 N 带到中间（原生终端），同时在右侧的回复面板显示它的问题（标题「问题 · K1」）：每个问题一个标题、选项与推荐、详情 Markdown（代码块照常渲染），问题答复或撤回时面板随台账更新。用户在 N 的对话里回答，N `answer <id> 结论` 关闭它（只有这个 N 能答；N 和提问者都能 `withdraw`），转来的问题的结论作为「dN 用户答复：…」回到提问的 M / K（它挂着等这个问题的阻塞时，结论随放行通知带到，不另发），等它的 K / M 随之放行（`depend` 机制）。答复改变了需求时，K 告诉 M，M 交给 N 写进文档。台账里决策的 `answerer`（旧台账叫 `source_n`，照样读入）是用 `answer` 定下它的 agent：被问的 N，或问用户的那个 N（更早的台账里也有 M、K 自己答的问题）。问题清空后回复面板和终端保留（用户看得到回复），该 N 离开工作流时面板自己收起。左侧工作区栏在名字后显示问题数（「问题 2」），有问题的 N、M、K 在树里的标签带标记。
- **文档变更**（第三个页签，不打断、不用清）：待确认只放要用户动作的问题，文档变更从不进待确认。这个页签时间倒序列出最近 50 条，一行一个「<节点>：<--why> · 3 分钟前」，未读加粗，页签标题带未读数 M（为 0 时不显示）。点一行：把**提交这次改动的 N**（行的 `n`，例如另一个意图的 N 改了共用文档时就是它）带到中间，并在右侧回复面板显示改动，同时标为已读（`NmkState::mark_doc_change_read` 是 `read` 的唯一写者，journal `doc_change_read`）。行由 N 的规格提交在 drain 里写入台账 `doc_changes`（`record_doc_change` 唯一写者，保留最近 200 条）。
- **改动视图**（修订模式，`nmk_doc_diff`，TUI 与 GUI 同一份 Markdown）：后台读出这次提交写的每个文件的前后两版（`commit^:path`、`commit:path`），取被改节点（`## [ ]id 标题` 那一节，找不到时整份文件），把**新文档**照常渲染成 Markdown（标题、列表、段落样子不变），插入的文字绿色、删除的文字红色加删除线、留在原处；只标真正改了的字符：先按行比，改了的行内再按字符比，相隔不超过 2 个字符的改动合成一段，一行改了六成以上时整行旧的划掉、新的标绿；整行、整段、整节的增删整块标色；围栏代码里不标。顶上只有 N 的一句话理由（粗体）和节点 · 时间（弱化），没有路径、哈希、`@@`、`+/-` 或原始 diff。标记写成行内 HTML `<ins>…</ins>` / `<del>…</del>`，写法与识别只在 `markdoc::track`；GUI 预览把插入画成成功色、删除画成危险色加删除线，终端渲染（termframe Markdown）用零宽标记字符分段，插入 SGR 绿色、删除红色加 SGR 9，折行时标记跨行延续。面板分两个块（理由与改动前未变的部分、从第一处改动所在的块起），前面部分超过 12 行时发 `scroll` 把面板滚到第一处改动。
- **回复面板**：问题与文档变更共用一个右侧 Live Panel（`nmk-reply`），唯一的控制者是 controller 的 `reply_panel`。回复区的每一行都是一个 `ReplyItem`（`Questions(n)` 或 `Doc { id, n }`），前端只走一条点击路径：把 `item.n()` 带到中间（与在树上点它相同的 `Select`），再发 `ReplyPanelEvent::Open`；面板原地换成新的一项，已在显示的同一项再点不变；改动经 `ReplyPanelEvent::Diff` 回到 drain。
- **进度**（只读）：每条意图线一个标题，每个变更一行「<step 标题> · 开发中 / 验证中 / 验收中 / 合入中 / 等派工 / 等 c13 合入 / 等 d7 答复 / 等意图 / 受阻：原因 / 失败：<case> / 已合入 / 已取消」（`nmk_progress::lines`，由台账算出、不存；每条线保留开放的全部变更和最近 5 个已结束的）。失败、受阻标红。N 的 `show` 也带同样的 `progress`：用户问「X 怎么还在」时 N 先从这里回答。

回复区的行数由内容决定，最多占左下区域的一半，M 标签和 K 卡片留在下面；三个页签都没有内容时不显示。F7 可收起终端，标签仍可重开。

「NMK 设置」是一张表：项目部分为 N、M、K 各一行，列为 Agent、模型、推理强度和 Codex Provider（Claude 行显示 `-`）；全局默认部分同样按 N、M、K 分行，分别给出 Codex 和 Claude 的模型与推理强度，另有全局 Agent 和全局 Codex Provider。`D` 表示继承下一级：项目 → 全局 → 内置。内置模型 Codex N、M 为 `gpt-6.2-astra`，K 为 `gpt-6.2-sol`，Claude 为 `claude-opus-5-5`（Claude CLI 认可的完整模型名）；内置推理强度 Codex N、M 为 `xhigh`，其余为 `high`。推理强度只有 `medium`、`high`、`xhigh` 三档，Claude 没有 `xhigh`。角色切换 Agent 时，另一种 Agent 的设置保留在表里。点列头可以一次设置所有适用的角色。Codex 开启 Fast。台账里的设置按角色存成数组（`roles`）。更早的平铺字段（`codex_k_effort` 等）和全局旧分组（`codex_nm`、`codex_k`、`claude`）不再读取，载入时按空值处理，即继承下一级。

节点用哪种 Agent 依次取：用户在节点右键菜单的选择、角色设置、全局 Agent、工作区 Agent。

Codex Provider 在单个节点的右键菜单中设置。留空时依次继承：NMK 设置里保存的值、工作区 Agent 的 Provider（工作区 Agent 也是 Codex 时）、gsdv 启动配置。Claude 节点没有单独的 Provider，跟随工作区 Agent 的 Claude Provider 配置（工作区 Agent 也是 Claude 时）。切换 Provider 只重启该节点，切回时可继续该节点在原 Provider 的会话。保存角色设置后，M 重新检查当前派工并恢复未完成的 K。

台账为每个会话记下它建立时的 Provider（`session_providers`，空串表示 CLI 默认）。续接已有会话一律用这个 Provider，新会话才按上面的继承链取值；两者不一致时写台账事件 `session_provider` 并弹出提示。没有记录的旧 Codex 会话，启动前从它的 rollout（`session_meta.model_provider`）读出 Provider 并补记。当前打开的 N 会重新挂载，其他 N 仍按需启动。

切换 Provider 后 Codex 开的新会话（N、M、K 和普通 agent 一样）会在 developer instructions 里收到一句接续提示：旧 session id 与它的 rollout 路径，让它先读记录再接着做。Claude 跨 Provider 续接同一会话，不需要这句。gsdv 给 Codex 的 developer instructions 统一这样拼：用户自己的值、空一行、gsdv 的内容（节点的角色规则，再接续提示）。用户的值取自 `$CODEX_HOME/config.toml`（默认 `~/.codex/config.toml`）：启动参数里的 `-c developer_instructions=…` 优先，其次是当前 profile 的 `[profiles.<名字>].developer_instructions`，再次是顶层的 `developer_instructions`；当前 profile 是启动参数的 `-p` / `--profile`，没有时是配置里的 `profile = "…"`。因为 `-c developer_instructions` 会盖掉配置里的值，gsdv 没有内容要加时（续接旧会话的普通 agent）不传它；配置读不了或解析失败时只用 gsdv 的内容，日志里警告一次。developer instructions 不会开启一轮，所以普通 agent 另外收到一条可见的首条消息 `goon`，立即开工；节点仍由 digest 开工。Claude 节点的角色规则走 `--append-system-prompt`，追加在系统提示后面，不覆盖用户配置。

## 角色分工

用户是架构师，只在 N 中讨论文档、决定架构。多条需求线并行：

- **N**：和用户对话、写文档、处理信箱、问用户产品问题和架构级决定；在用户的意图内自己决定并写进文档，不上机、不部署、不跑测试、不改代码。一个意图一个 N（见「一个意图一个 N」），它写这个意图在所有仓库、所有层级（仓库 root → 项目 → task → step）的文档；step 是 task 文件里的 `## [ ]<6位id> 标题`，最小需求单元，没有子 step，只有 step 能提交 development（「开发变更只为 step 提交」）。出现第二个可独立验收的范围、或 smoke 只覆盖部分验收时，N 在同一 task 下新增并列 step 各自提交。

  需求文档只写结论：当前的行为、边界、约束、验收标准和已定结论。变更号、轮次、执行者、证据和拍板经过不进文档：它们已在台账（`events.jsonl`）和 git 里，给用户看的验证结果在 N 的对话里展示。step 的勾选由 gsdv 在合入时完成，修订需求时直接改规定本身。
- **M**：为每个 development 变更写派工文本（`dispatch CHANGE TEXT --plan P`，K 由 gsdv 选）、需要并行时请 N 拆 step、裁决跨 K 接口、按文档回答 K 的问题；只把产品问题（改变文档已定的东西）和文档没定的架构级决定 `escalate` 给 N，不批准架构级设计。
- **K**：在自己变更的分支上开发和测试，`result` 交付时给每条 case 写明证明（`--cmd` / `--on` / `--note`），测试机按工作区的「测试机租约」占用、部署自己的分支、测完释放；环境与测试细节全归 K；问题都用 `ask` 问 M（K 直接问 N 的 `ask-n` 已删除）。

**设计确认**（全局规则「非简单后端改动先给精炼伪代码、由用户确认」在 NMK 里的落地；skill 只写一句：架构级决定附精炼伪代码问用户，任何角色都可以 `ask-user`）：

| 类别 | 谁定 | 路径 |
|---|---|---|
| 架构级：架构、跨模块或跨包的分层、复杂算法、性能设计；技术栈、语言、框架；新组件或依赖、替换或改动第三方组件与引擎；存储、数据模型、持久化、迁移；跨仓库或跨服务的接口与协议 | 用户 | K `ask` 附伪代码 → M 查文档，已定就引用答复，否则 `escalate` → N `ask-user --detail-file` → 用户在 N 里答 → N 写进文档后 `answer`，放行 `depend` 它的 K |
| 产品行为（改变文档已定的行为、指标、交付范围） | N，推不出时用户 | M `escalate` → N 按文档与意图定，推不出 `ask-user` |
| 单个模块内的实现细节、执行与环境细节 | K | 直接做，在 `result` 里说明 |

写进文档的决定不再问；同一阶段的几个架构级问题同时问（每题一条），规划项目的 N 把意图定不了的架构级选择连同完整方案一次提出。

机械调度由 gsdv 确定性完成，见下表。角色细则在 [gsdv-wf-view](../assets/skills/gsdv-wf-view/SKILL.md)（`n.md`、`m.md`、`k.md` 按角色注入），文档规范在 [gsdv-wf](../assets/skills/gsdv-wf/SKILL.md)。

## 投递与唤醒

- 每个 agent 有一个 gsdv 侧信箱。事件先进信箱，agent 空闲且会话已注册时，gsdv 把全部待投事件合成**一条** `[NMK digest for ID · N events]`，一轮一条。300ms 内到达的事件合并；投递后 2s 内视为忙。
- 多行的消息（digest 都是）不直接进 agent 的终端：gsdv 把全文写进 `/tmp/gsdv/<工作区哈希>/<随机 ID>.agent.md`（0600），只投一行 `消息在 <路径>`；启动说明（角色提示词、续接说明）同样写成文件，启动参数只带一行 `说明在 <路径>，先读完再做`。一行的消息原样投递。这个目录只归 `agent_files` 管：每次写入和每次 NMK tick 删掉修改时间超过 24 小时的文件，agent 不用删。识别 gsdv 信封（清理 Codex 队列、判断用户输入）时，这一行和旧的 `[NMK …]` 多行信封都算。
- M 的 digest 附 `Ledger delta`（自上一条 digest 以来变化的变更行）和 K 之间的抄送。
- 投递前丢弃过期事件：所属变更已验收或 plan 已变。同一批里既有某个提问、又有它的撤回时，两条都不投（收件人没见过这个提问，无需回答也无需解释），台账事件 `cancelled` 记下被抵消的提问。
- 同一 agent 的同一条消息（内容哈希）最多投递一次，已投递哈希持久化在台账（每 agent 最近 256 条）。同一消息重复超过 2 次、同一批投递失败超过 2 次、或 agent 连续 3 轮空转（这一轮开始前没有新的 digest 或用户输入，这一轮也没发出自上次输入以来没发过的写命令；规则只在 `nmk_turn_loop`，provider 复读即此类），都会触发熔断：停进程、结束进程树，信箱里的信保留。工作依赖它的 M / K（信箱有信或有未完成变更）由 gsdv 立即自动重启一次（journal `breaker` 带 `restart: true`，恢复摘要后附一条「[NMK 熔断重启]」）；重启后它有一轮真实进展（发出新的写命令）、或用户 Start/Restart，才恢复这一次额度。额度用完后再熔断、或熔断的是 N：标记 `unhealthy`、通知 M，只有用户在节点菜单 Start/Restart 或停滞行的「[重启]」能解除。
- 停滞（`nmk_stall` 一处判定，tick 与熔断后由运行时检查，journal `stall`）：gsdv 不运行（熔断、进程退出、启动失败、没连上）而信件或未完成变更依赖它的 agent，立即算停滞；没有这种原因时，有未完成工作而什么都不动（没有忙的 agent、可投递的信、lane / gate / worktree 作业、计时器、给用户或 N 的待办）持续 2 分钟也算。停滞在「待确认」里排在问题之后、取代「没有要你回答的问题」，在「进度」里排第一，N 的 `show` 带 `stalls`；例：「M1 已被熔断停止 [重启]」/「挡住 6 封信、5 项变更」。
- 命令立即返回，不等 provider 确认（`queued: true`）。台账是唯一事实。
- **provider 失败不丢消息**（Codex）：交给 provider 的一批消息在消费它的那一轮结束、且 rollout 的 `task_complete` 不带 `error` 之前，留作「待确认」（同哈希的新消息仍按重复处理）。这批消息从交给 provider 的那一刻起就在途，而不是等 `codex queue` 的回执：provider 瞬间失败的一轮可能先于回执被判定。放回信箱只有一个入口：回执失败（什么都没送到）与失败的轮次谁先到，谁把这批放回一次，后到的什么也找不到，不会重投两次也不会丢；回执还没回来时正常结束的一轮不确认这批（那可能是用户的一轮），由回执与下一轮的判定处理。轮次以 provider 错误结束（429、过载、账号并发上限、流中断）时，这批消息连同一句「上一轮被 provider 中断，先看台账与现状再继续」回到信箱最前；M、K 即使这一轮不是 digest 开启的也会收到这句。重投按退避（`GSDV_NMK_PROVIDER_RETRY_SECS`，默认 30 s 起翻倍，最长 10 min）只靠一次性定时，不轮询；节点状态显示「provider 繁忙 / provider 轮次失败，N 秒后重试（第 n 次）：原因」，journal `provider_retry`。用户中断（`turn_aborted`）和正常结束都算已处理。N 自己由用户开启的轮次失败时只显示状态，由用户重发。轮次的起止看 Codex 标题：终端 drain 按标题顺序给每次进入运行态计数，gsdv 读标题再晚（例如 provider 失败的一轮瞬间开始又结束），也照样补上这一轮的开始与结束（两次读之间的多轮算一轮）；轮次怎么结束从 rollout 里上次判定的结束记录之后读（进程刚启动时从启动时刻读），不取决于 gsdv 何时看到标题。
- **普通 agent 的 ok**：普通 agent 的 `spec` 写命令要用户在这一轮说 ok。busy 时按下的 Enter，provider 可能排到下一轮，也可能并进当前这一轮（Codex 插话）；输入路由判不出时读一次 provider 记录：该 Enter 之后有用户输入（不是 gsdv 信封）就算确认 ok（journal `turn_check`）。普通 agent 的忙闲只认轮次边界（UserPromptSubmit / Stop）。NMK 节点没有这一层：它们的命令立即生效。
- `show` 每轮最多 3 次。轮次以 provider 的忙闲信号和每次 digest 投递为界。

N 启动（或恢复会话）后，第一个空闲点收到一条 digest，列出当时信箱里的全部事项和它的新闻（`requirement_backlog`）。每项的文本与在线投递时相同，按同一内容哈希去重：已投过的不再投，重启 N 也不会重复。

没在跑的 N 收到的信箱事项（问题、交付、阻塞项）不进 gsdv 侧信箱，启动时从台账补发（上段）；其他消息留在信箱，启动后随第一条 digest 送达。

**树上的开工**：step 右键「开始调度」与 task 右键「调度全部未完成 step」给这些 step 所属的 N（每个 N 一条）投一项「[开工] 用户从树上开始了：<step>（<spec id>）…」并替用户打开它（journal `start_steps`）；已有开放 development 变更的 step 跳过。那个 N 读规格后逐个 `submit development`。

**信箱与问题**各有一个定义（`nmk_replies`）。N 的信箱 `inbox`：问给该 N 且不在等目标的待决问题（M 的问题、report、它自己的用户问题）、它的待验收交付（没被自动验收的）、不等目标的阻塞项、等意图的变更（工作区 N 的，每个锚点一项）、还没送达的接手。每项带类别、ID、变更、一行描述和 N 读到的消息全文（`decision_entry` / `review_entry` / `hold_entry` / `intent_entry` / `handoff_entry`，在线投递与补发同一文本、同一去重哈希）和它从何时开始等。用户的问题 `questions` 是信箱里 `kind = user` 的那些：回复列表与标签（`pending_tabs`、`has_pending`）、画布角标、工作区栏计数都只由它推出；N 的 `show` 列出 `inbox` 与 `progress`；启动补发与准备启动候选（`inbox_owners`）由信箱推出。接手、改属说明、自动验收与升级说明是新闻（台账 `handoffs` / `news`），送达即删（`drop_delivered_news`），不需要任何人确认。

**准备启动**：N 进程的打开（`opened`，只管调度）：用户点它、`>_`、菜单 Start / Restart、它的设置引起的重启，它立即启动、不占准备名额，之后的 digest 不带准备说明；它随进程结束（或 gsdv 重启）失效。打开与否不影响任何命令的效果。gsdv 不存排队：每当节点启停、退出、未连上、轮次结束、信箱事项到达、暂停恢复、需求树加载时，按当前事实重算——

- 候选：没有进程（自己退出的、启动失败的都保留失败状态、只提示一次，等用户再打开）、没被用户停掉、没被熔断，且有 M 的 `tell` 在等它、或信箱里有事项且其中有它还没读过的（新闻本身不启动它，等它下次启动时读）。
- 准备中：用户没打开、进程在跑、没卡在连接前（`未就绪`）、第一个 digest 轮次还没结束且有要读的。准备中的最多 3 个；候选按需求树顺序启动补满（journal `prepare` `started`）。

所以 gsdv 重启、暂停恢复后无需恢复什么，重算即可；用户打开 N 从不受名额限制（journal `prepare` `opened`，`read` 表示它已做过准备）。准备过的 N 继续运行。

gsdv 启动、用户还没打开的 N，每条 digest 都以 `[NMK prepare]` 开头：告诉它用户不在这个会话里，按文档与意图自己处理每一项（命令照常立即生效），处理完结束本轮；只有产品问题才 `ask-user`。

**升级旧台账**：旧台账里的草稿（`drafts`，以前等用户 `done` 的动作）不执行。工作区打开时（`restore_nmk_mode`）每个有草稿的 N 在新闻里得到一条「升级说明：…以下动作当时没有发出，已经丢弃；仍需要的就重新做」（逐项列出，优先用当时的 `for_user` 文字），草稿删除、不再写回（journal `drafts_dropped`）。

| 谁 | 会唤醒 | 不会唤醒 |
|---|---|---|
| M | N 提交 development、amend、没有验证结论或有冲突的结果、「[看 diff]」轮次、`await` 的结果、K 的 `ask`、连续 3 次 `--cmd` 失败、前置变更落地、熔断、提交失败 | smoke/research 提交、自动验收的结果、退回、K 之间 `tell`、验收通过、N 轮次结束时共享目录的改动（只在下一条 digest 里点名） |
| K | 派工（活动的那个；排队的在上一个交付后才送达）、`tell`、答复、冲突退回 | 其他 K 的工作 |
| N | 信箱事项：没被自动验收的交付、待决问题（含 M 的问题与缺陷报告）、问题撤回、阻塞项、等意图的变更、接手（不在跑时按准备启动的规则，见上） | 自动验收、改属说明等新闻（随下一条 digest 送达） |

## 确定性调度

| 事件 | gsdv 的处理 |
|---|---|
| N 提交 smoke / research | gsdv 直接派工，选 K 的规则见「调度」 |
| N 提交 development | 提交消息投给 M，M 写派工文本 `dispatch CHANGE TEXT --plan P` |
| K 的结果每条 case 都有证明（`--cmd` 已通过）、可合入、M 没有 `await` | 进入试用树后生成验收轮次：只改非产品路径或有 `--note` 的交给 M 读 diff（`manager_review`），其余 gsdv 自动验收（`auto_accept`）并合入；没有验证结论的送来源 N 的信箱 |
| 其他结果 | 唤醒 M |
| N 退回 | 从试用树移除；同一个 K 新 plan（它在做别的变更时排在后面），退回意见原样转交 |
| 验收通过（自动或 N） | 变更进合并队列，压成一个提交合入主干，成功后通知依赖它的变更；冲突或 `--cmd` 复跑失败时本轮改为退回 |
| 变更换 K（持有分支的 K 被熔断或停止后再派、被依赖的变更挪走） | 分支交给新 K；原 K 只在这个变更是它当前活动的工作时才停下，并转到它队列里的下一个 |
| 派给已有活动变更的 K（amend、退回给持有分支的 K） | 排进该 K 的队列（按优先级）；上一个交付后再送达，worktree 切到新变更 |
| K 空闲超过 `GSDV_NMK_PARK_AFTER_SECS`（默认 1200） | 停放：结束它启动的全部进程，删除 worktree 和 `TMPDIR` |
| 重启、每次恢复工作区、保存角色设置 | provider 队列中的 gsdv 信封全部删除（保留用户输入）；M 收到一条恢复摘要（只列未验收的变更，下一条 digest 的台账增量从摘要算起），并写明 gsdv 接续哪些 K、哪些不接续及原因（被熔断、被用户停止、等前置变更），最后列出它意图线上每个 agent（意图的 N、它的 K）的最后一条命令与结果（「N n-i-dl 最后：21:28 branch branch=feat/x node=aria2 → 失败：…」「k1 最后：21:27 result change_id=c2 … → ok」；台账 `last_commands`，由记 journal `cmd` 的同一处写入，读命令不算），谁停在失败或半路由 M 判断并 `tell` 它；接续的 K 先拿到私有 worktree（受上限约束），再启动并各收到一条恢复摘要。M 每次重启都会按同一判定接续 K，所以摘要与实际一致 |

M 保留：写派工文本、需要并行时请 N 拆 step、跨 K 接口裁决、回答 `ask`、判断哪些问题送 N、读「[看 diff]」交付的 diff 并 `accept` / `return`、处理验证之外的结果。

## 调度（gsdv 选 K、排队与预算）

调度是 gsdv 的确定性工作，M 不选 K（`--to` / `--new` / `--label` / `--provider` 与 K 画像、`show --workers` 已删除：真实机器上 M 约 88% 的选 K 本来就按固定规则，43% 的 tell 在手工排机器）。

`dispatch CHANGE TEXT --plan P`（以及 gsdv 直接派的 smoke / research）按序选 K：

1. 持有该变更分支、没被熔断或用户停止的 K（amend、退回、再派）；它在做别的变更时排进它的队列。
2. 否则该 M 名下空闲的 K（没有活动或排队的工作）：结果没人在裁定的优先，运行中优先于停放，编号小的优先。
3. 否则新建 K。用户设了 worktree 上限且已满时，用可让出的树（规则同 O-47；空闲的 K 立即让出），排 worktree 的已开工 K 不低于它的优先级时先给它们。
4. 否则（只在上述上限下）派工留在台账（`change.queued`，journal `dispatch_queued`），回复 `queued: true`；之后每个事件后 gsdv 按优先级把等 K 的派工交给空出来的 K 或新 K。变更在等待期间被 amend、取消或验收时这条派工作废（`dispatch_dropped`）。

**优先级**（`nmk_priority`，所有队列共用：K 自己的队列、worktree 队列与等 K 的派工（用户设了上限时））：先比有多少未完成变更直接或间接等它（`前置` References 与 `depend` / `block --wait` 的目标），再比它后面最长的等待链（关键路径位置），最后先来后到（变更编号）。被依赖的变更不会排在没人依赖的后面。K 的下一个工作在交接时按优先级重排。被依赖的变更排在忙 K 的非依赖工作后面时，gsdv 把它连同分支挪给空闲或新的 K（`blocker_moved`，派工署名 gsdv）。

**不设并发上限**：每个可做的变更立即拿到 K（空闲的或新建的），K 和 worktree 都没有默认数量上限；`GSDV_NMK_MAX_WORKTREES` 只在用户显式设置时生效（满了才让派工等 K）。磁盘护栏（空闲空间低于 `GSDV_NMK_MIN_FREE_MB` 时暂停）是故障保护，不是并发限制。provider 的并发超限照旧逐轮退避重投，反复失败显示为停滞行。测试机由 K 按工作区的「测试机租约」占用，gsdv 不排队。长时间空闲、没有工作的 K 照旧停放。

## 每个变更一个分支，每个 K 一个 worktree

NMK 只看提交：用户没提交的东西对 K、`--cmd` 和试用树都不存在（git 忽略的构建状态除外，见「构建状态」）。下文的「主干」指变更所在车道的目标分支；文档提交、勾选提交和变更合入都经同一个原语 `nmk_trunk::advance(repo, branch, old, new)` 推进（按检出情况，见「多仓库」）。与用户未提交改动重叠的路径不会被覆盖。

- 变更的分支（如 `nmk/main-fav-delete` 或 `nmk/c84`）在第一次准备 worktree 时从目标分支头切出（目标分支只在 `origin/<b>` 有时先建本地分支）；换 K 时同一分支交给新 K。
- K 的 worktree 位于 `<store 目录>/nmk/<工作区哈希>/worktrees/kN`（默认 `~/.gsdv/nmk/…`），检出当前变更的分支，K 用用户的 git 身份在里面正常提交。K 的进程在其中启动，`TMPDIR` 指向同级 `tmp/kN`。
- **一个 K 同一时间只有一个活动变更。** 派给手里已有活动变更的 K 的工作进入该 K 的队列（按优先级，同级按派工顺序；同一变更重复派工保持原位），`dispatch` 返回 `queued_behind`。活动变更交付或失效、且该 K 不在轮次中时，下一个才生效：worktree 换到那个分支，K 的会话不变。切换前未提交的改动由 gsdv 提交为 `wip (gsdv)` 留在原分支上。排队中的变更不能 `result`、`ask`、`depend`。
- 同一个变更进入新 plan（amend、退回）时，gsdv 在 K 的 worktree 里把主干合入分支；合并留下冲突标记时 K 另收到一条说明。
- 同时存在的 worktree 默认不设上限，`GSDV_NMK_MAX_WORKTREES` 是用户可选的上限（试用树不计入）。设了上限、有 K 要 worktree 而已满时，一个空闲 K 让出它的 worktree（O-47）：候选按序是没有未完成派工的 K、所有未完成派工都被 hold 的 K、手里有未 hold 的未完成派工但空闲的 K，同一类里空闲最久的先让。候选都不能在忙、不能有等 M / N 裁定的结果、后两类不能有下一轮在即（信箱有待投项、有在途批次或轮次核对、空闲以来交过 digest）；没有工作的 K 立即让出（新工作经派工到它），后两类运行中的要空闲满 `GSDV_NMK_EVICT_IDLE_SECS`（默认 120），没在跑的（用户停止的）直接算空闲；被熔断的 K 保留 worktree 给用户查看。让出 = 结束它的进程树、未提交的改动由 gsdv 提交为 `wip (gsdv)` 留在分支上、删 worktree；它不停放、不算用户停止，台账记下它让出时的变更（`yielded`），journal `worktree_yield`（`cause`：`held` / `idle`，`idle_ms`）。没有可让的就排队（按优先级），状态显示排队位置。让出过的 K 只在有东西到它时回来：信箱有了要唤醒的邮件（M 的 tell、答复、放行），或用户对它点 Start agent；它按普通排队的 K 等 worktree，worktree 从分支重建（合入目标分支）后启动，并收到一条说明：worktree 在它空闲（或等 hold）时被收回、`wip (gsdv)` 在哪个分支上、已合入目标分支。重启、暂停恢复、其他 K 的放行都不会让它回来（M 的恢复摘要写明原因）。K 停放时同样删除其 worktree 和 `TMPDIR`。
- 非 git 工作区里的 K 没有私有 worktree，直接在共享目录工作，没有分支、`--cmd` 运行和试用树，验收只记台账。

## 交付、试用与合入

- **result**：gsdv 先校验 K 的分支：全部已提交、只含自己的提交（不含其他在途分支独有的提交）、新增文件里没有被 `.gitignore` 忽略却强制加入的文件。与主干冲突时 gsdv 把主干合入 K 的 worktree 并留下冲突标记，命令被拒，K 解决后再交。development 变更随后核对每条 case 的证明（见「v2 主流程」的交付与验证）：`--cmd` 在 `merge-tree` 算出的候选（主干 + 分支）上运行，不过就拒绝交付，连续 3 次（含合入前复跑的失败）唤醒 M；`--on` 只复制证据文件，交给 M 读（见「测试环境」）。
- **路由**：验证通过、可合入且 M 没有 `await` 的结果直接生成验收轮次（gsdv 自动验收、交给 M 读 diff 或送来源 N，见「v2 主流程」）；其他结果（smoke / research、冲突、M 在等）唤醒 M。
- **试用树**（原集成 worktree，每条车道一棵，`<store 目录>/nmk/<工作区哈希>/trial/<repo-key>/<分支>`，车道没有待验交付时删除）：该车道目标分支 + 车道里所有已验证、待裁决的分支，按进入顺序用 `merge-tree` 算出树，一次 `checkout -f`；只改内容变了的文件。与先进入的冲突的显示为等待，挡住它的变更退回或落地后再试。送 N 的交付写明这个路径，用户在里面构建、试用。
- **accept**：变更进合并队列，逐个合入：分支压成一个提交（`c84 <step>: <标题>`，用户身份）放到主干头上；主干自验证后变过时先在新候选上只复跑 `--cmd` case（没有 `--cmd` 的直接合入），失败退回 K；推进主干时与用户未提交改动重叠就停在「等用户」，N 收到说明，用户提交或还原后自动重试。成功后 gsdv 追加勾选提交（step 的全部用例通过时），分支打 tag `nmk/archive/<变更>` 后删除，通知依赖它的变更。
- **return / amend**：从试用树移除，分支保留；同一个 K 新 plan（它在做别的变更时排在后面）。
- **重启恢复**：台账保存各车道（分支头、试用树）、每个交付的分支头、合并队列；启动时先做 git 检查（git ≥ 2.40、有 `user.name` / `user.email`，每个探测 10 秒超时），通过且第一次加载完需求图后 M、K 和车道任务才开始。仓库有没有提交、目标分支是否可用在第一次用到该仓库时检查，失败只成为该变更的阻塞项。检查期间状态行显示进度，N 照常可用。
- **磁盘**：试用树一份工作树，计入磁盘护栏。证据目录 `<store 目录>/nmk/<工作区哈希>/evidence/<变更>/<运行>/`（`--on` 的 `--evidence` 文件复制到这里），变更合入（或离开台账）7 天后清理。
- 测试机只有工作区选了 gsdv 的租约时由 gsdv 记占用（下节），桌面、设备等资源不归 gsdv 管。gsdv 只在停放、熔断、暂停时结束 agent 的整棵进程树（SIGTERM，3s 后 SIGKILL）。

## 测试环境

测试机的占用按工作区定（工作区粒度，项目里不放租约代码），记在工作区 `AGENTS.md` 的 `## gsdv` 段一行「测试机租约：…」，K 按它用机器：占用，部署自己的分支，测试，释放，再 `result --case ID --on lab1 --evidence FILE...` 交付。gsdv 不排队、不部署、不为机器挂阻塞项，也不核对机器上跑的是什么构建。

**租约闸门**（`workspace_env.rs` 是 gsdv 写工作区根目录的唯一一处，`gsdv lease setup` 也走它）：每次加载 NMK 工作区（规格加载完且 git 检查通过）在后台检查一次：

- `## gsdv` 已有「测试机租约：」一行 -> 通过（选了 gsdv 的这一套时顺带保持 `.gsdv/lease.mk` 最新）；旧版记的「工作区 Makefile（自行提供，进行中）」当作没选。
- 工作区 `Makefile` 自己有全部四个目标（`lease-acquire`、`lease-release`、`lease-take`、`lease-list`）-> 记「测试机租约：工作区 Makefile（自带）」并通过，别的什么都不写。只有其中几个的不算自带。
- 都没有 -> 闸门不开（讨论中），界面上不提问：每次运行第一次查到时给工作区 N（`n-ws`）发一条「[测试机租约]」说明（没在跑就启动它），让它和用户讨论三种做法（gsdv 开箱即用、只在本机测试、工作区 Makefile 自带四个目标），定了运行 `gsdv lease setup gsdv|local`，或和用户把四个目标写进 `Makefile`；之后每次规格加载和任一 N 的一轮结束都再查一次。
- `gsdv lease setup gsdv`：写 `.gsdv/lease.mk`，`Makefile` 没有就建、有就在末尾追加 `include .gsdv/lease.mk`（已有自己的 lease-* 目标时不 include，记的那行改说 `make -f .gsdv/lease.mk lease-*`，绝不覆盖用户的目标），记 gsdv 那行；`gsdv lease setup local`：只记「测试机租约：只在本机测试」。都记在 `## gsdv`（没有就在文件末尾新建段，文件不存在就新建），打印记下的那行。
- 闸门通过前 gsdv 不启动 M 和 K（停滞检查也不把它们算作停滞），用户打开的 N 照常运行；通过后有活的 M、K 照常恢复。

**gsdv 的租约**（`lease.rs`，运行中的 gsdv 是工作区租约的唯一 owner）：机器登记在 `<ws>/.gsdv/machines.json`（用户或工作区 N 写，gsdv 只读），如 `{"lab1": {"address": "10.0.0.1", "usage": "svc-a 联调"}}`，`usage` 可选、一句粗略用途。租约是「机器 + 资源」：每台机器上每个占用人一份租约，`claims` 记它占的资源和模式（`shared` / `exclusive`，`*` 是整台机器）。占用在内存里，变了在后台写 `<ws>/.gsdv/leases.json`（机器 -> 占用人列表；旧版每台一份、没有 `claims` 的读成 `{"*": "exclusive"}`），写完才回复，重启后读回。租约永不过期，没有排队：

- `--resources LIST`（make 的 `RESOURCES`）：逗号分隔的 `name[:shared|:exclusive]`，不写模式是独占，不写 LIST 是 `*`。空项、未知模式、`*` 配 shared 都报错。
- 冲突：同一台、同一资源只有 shared+shared 能并存；不同资源互不冲突；`*` 与别人在这台的任何资源冲突，别人的 `*` 与一切冲突。
- `gsdv lease acquire MACHINE [--resources LIST] [--info JSON]`：未登记的机器被拒并列出已登记的；全有或全无：任一项冲突整个请求失败、什么都不变，错误逐个列出冲突的资源和占用人、开始时间、整份 INFO。同一占用人再申请并进自己的租约：已占的幂等成功（回复带 `already`），shared -> exclusive 只在没有别人占这项时升级，已独占再要 shared 仍是独占。INFO 是占用人自己写的 JSON 对象，原样保存，只有 `holder` 必需（缺省 `<工作区目录名>/$GSDV_AGENT_ID`），其余如在做的变更、部署了什么、怎么联系它都随意。
- `release MACHINE [--resources LIST] [--holder H]`：只有占用人能释放；不带 LIST 放掉它在这台的全部，带了只放那几项，放了不占的报错；占空的租约删掉。`take MACHINE --from H [--resources LIST] [--info JSON]`：`H` 必须正占着这些资源（不带 LIST 取它的全部），按原模式移到新占用人的租约，记下 `taken_from`，其他共享者不动。`list`：每台登记的机器的地址、用途（有才显示）、`leases`（空闲的也列，每个占用人一条：`info`、`since`、`claims`、有才显示的 `taken_from`）。
- 经 gsdv 的 hook socket 发给运行中的 gsdv（与 `gsdv nmk` 同一个），不用文件锁；工作区取 `GSDV_WORKSPACE_DIR`，没有时取当前目录。`.gsdv/lease.mk` 把它包成 `make lease-acquire MACHINE=… RESOURCES=… INFO='{…}'`、`lease-take … FROM=…`、`lease-release MACHINE=…`、`lease-list`；RESOURCES 为空时不传 `--resources`。
- 冲突时由 K 按占用人的 INFO 和它是否还在做事决定：等这台（比如性能回归要同一台作基线）、换一台，或确认它已不再使用后 take。


- **`--on` 交付**：gsdv 记下机器名，把证据文件复制进证据目录（台账 `verified.cases.<case>.on`：`machine`、`evidence`），这一轮交给 M 读 diff 和证据（见「v2 主流程」的自动验收）。证明里旧台账的 `builds` 在加载时忽略。
- **`env` 已删除**：`env`、`env set`（含 `--probe`）、`env use` 等一律被拒，一行说明「gsdv 不核对测试机，按工作区的租约（AGENTS.md `## gsdv`，gsdv 的这一套是工作区根目录的 `make lease-*`）占用、部署、测试、释放后 `--on` 交付」。旧台账的 `envs` 在加载时忽略。`--cmd` 需要的变量写进命令本身。

## 字节精确

NMK 的检出、合并、提交和推进主干只搬运用户的字节，结果不受用户 git 配置影响（第五轮 I-29：用户全局 `core.autocrlf=true` 让 worktree 检出成 CRLF）。每条 gsdv 的 git 命令都这样运行：

| 会改字节或执行代码的来源 | 处理 |
|---|---|
| 全局 / 系统配置（`core.autocrlf`、LFS 过滤器、hooks、gpg 签名…） | 不读：`GIT_CONFIG_GLOBAL=/dev/null`、`GIT_CONFIG_NOSYSTEM=1` |
| 仓库自己的 `.git/config` 里同类设置 | `-c` 覆盖：`core.autocrlf=false`、`core.eol=lf`、`core.safecrlf=false`、`core.hooksPath=/dev/null`、`core.fsmonitor=false`、`commit.gpgSign=false`、`merge.renormalize=false`、`merge.ff=true`、`core.quotePath=false` 等 |
| `.gitattributes`（`text`、`eol`、`filter`、`ident`、`working-tree-encoding`），含仓库里的和全局的 | 属性从空树读（`GIT_ATTR_SOURCE`，需 git ≥ 2.40）；`core.attributesFile=/dev/null`；`GIT_ATTR_NOSYSTEM=1` |
| gsdv 继承的 `GIT_*` 环境变量（`GIT_DIR`、`GIT_INDEX_FILE`、`GIT_CONFIG_PARAMETERS`…） | 除 `GIT_EXEC_PATH` 外全部去掉；消息用 `LC_ALL=C` |

保留用户的：仓库的文件系统事实（`core.fileMode`、`core.ignorecase`、`core.symlinks`、`core.precomposeunicode`）；全局配置里的 `core.excludesFile`、`safe.directory` 和提交身份 `user.name` / `user.email`，以 `-c` 转交。K 自己在 worktree 里跑的 git 仍用用户配置。机制由 `tests/e2e/third_party/git_byte_exact.sh` 与 `git_trunk_advance.sh` 论证。

## 环境护栏

- 后台每 `GSDV_NMK_TICK_MS`（默认 5000）检查一次各 NMK 工作区所在卷和 NMK 目录（worktree、各 K 的 `TMPDIR`）所在卷的剩余空间，取较低者，低于 `GSDV_NMK_MIN_FREE_MB`（默认 8192）时自动 `environment_pause`。快照写盘、provider 投递、worktree 和合并的写失败只要是磁盘满，也同样暂停。暂停会停掉该工作区所有 agent 及它们启动的全部进程，恢复由用户在任一 M 标签确认（暂停是工作区级的，台账里记下的 M 只是记录）。
- `halt` 只用于让所有 agent 都无法工作的共享环境故障（磁盘耗尽、共享目录不可写、工具链整体失效）。只挡住某项工作的条件（缺某类测试设备、某个依赖不可用、需要授权）由卡住的 agent 自己设法解决，仍不行就 `ask-user`，见 `SKILL.md`「问用户」。
- agent 自己 `halt` 时，其他 M、K 立即停，发起者留到本轮结束（provider 报告轮次结束，最长 60s），命令结果因此能进它的记录，随后再停它及它的进程。台账记下暂停时间和被停的 agent；用户恢复后，每个被停的 M、K 恰好收到一次说明：下次启动时写进恢复摘要（仍在运行的直接收到一条消息），内容是“工作区曾于 T 被 X 以原因 Y 暂停，已由用户恢复，不要为此再 halt”。
- **任何暂停都不停 N**（halt、磁盘护栏、写盘失败、用户暂停）。N 只写文档、处理信箱，停它保护不了什么，却会截断用户正在进行的对话（第五轮 I-28：k14 的 halt 截断了正在按用户指令改文档的 N，而那条指令正是处理该故障的）。在线的 N 在当前轮次结束后收到一条 `[NMK workspace paused]`（时间、发起者、原因；暂停期间 submit、amend、accept、return、answer 会被拒）；暂停期间打开的 N 启动时收到同一条。这些 N 记在暂停的 `informed` 里，恢复时各收到一次 `[NMK workspace resumed]`（不含 halt 劝告）。N 的进程和它启动的进程不被结束。
- 结束进程分两步：先 SIGTERM，3s 后只对第一步选中的进程（同一 PID 和标记）及它们期间派生的子进程 SIGKILL。3s 是给进程收尾的宽限。这 3s 内因恢复而启动的新一代 agent 不受影响。
- 用户也可以随时暂停：任一节点的右键菜单（GUI 和 TUI，TUI 画布空白处的菜单也有）里有「暂停工作区」，暂停后同一位置变为「恢复工作区」，等同于在 M 标签确认恢复。
- 一条意图线一个 M，由 gsdv 定（LLM 不能选、不能改）：提交时 gsdv 从文档读出变更的意图（`意图：` 依次查 step、task、project 及各自唯一引用方链，最后是仓库根文件），查台账 `intents`（意图 → M）交给那个 M；没有时，m1 还没有任何意图和变更（新工作区）就交给 m1，否则新建下一个（`m2`、`m3`…）；标签是意图名，tab「M1 · standalone」「M2 · dark-mode」；`route_intent` 是 `intents` 与 `managers` 意图名的唯一写者。变更记下 `manager` 与 `intent`，此后不变：文档里改意图不移动已有变更，分支名优先用冻结的 `intent`。别的 M 对它的命令一律被拒（「c7 belongs to m2」），K 属于创建它的 M（「k1 belongs to m1」）；worktree 名额、测试机、合入顺序仍归 gsdv，跨线的重叠走集成等待。`[前置完成]` 与规格目录改动提醒按变更的 M 分别发。没有未完成变更的 M 空闲超过停放时限（`GSDV_NMK_PARK_AFTER_SECS`，与 K 相同）就停下（会话保留，journal `stop` 带 `reason: "no open change"`），下一条信到时续上。gsdv 准备启动、用户没打开过的 N 也一样：空闲超过停放时限且信箱空了就停下（`stop` 带 `reason: "idle"`），信箱有了新的一项时准备启动续上同一个会话；用户打开的 N 不受这条影响。m1 始终存在。
- 没有意图的变更入账但不交给任何 M（`manager` 为空），带一个 `Route` 阻塞（锚点 + 工作区 N）。锚点是从 step 沿父边到顶层 project、再沿唯一引用方链到头的那个节点（不在图里的仓库根为仓库根）。同一锚点下所有这样的变更合成一条信箱项，挂在工作区 N：「shop-web#p003 没有意图：c8、c11 在等」，`continue` 不放行它；工作区 N 按项目起一个意图 ID 并 `spec edit --why` 写进锚点正文（只有实在推不出时才 `ask-user`）。只有规格加载放行：加载后能解析出意图的挂起变更先改属到该意图的 N，再交给该意图的 M（作为 submit，带当前 plan 与等待期间的 amend，journal `route` `by: load`），意图的 N 收到「cN 已按意图 X 交给 mN」；锚点变了的挂起项随锚点迁移。挂起期间的 amend 只记账、不通知任何 M。进度视图里它们显示「等意图」。
- 旧账本：已有变更全部留在 m1；每次加载对还没有 `intent` 的变更逐个补种（节点能解析时 `intents.entry(意图).or_insert(它的 M)`，journal `intent_seeded`），没有全局标志，某仓库一次读不到之后照样补上。
- 新建 / 删除调度器与需求指派已删除。每个工作区另有一个工作区 N（`n-ws`），拥有还没有意图的文档（见「一个意图一个 N」）。TUI 菜单只响应菜单框内的左键：点在菜单外（包括菜单右侧同一行）只关闭菜单。
- TUI 画布的键盘只做导航：方向键、Tab、PageUp/PageDown、Home/End、Enter 打开，M 标签上的空格切换标签，没有单字母热键。确认恢复和 NMK 设置只在菜单或可点击的控件里（底部提示行右侧的「[NMK Settings]」、暂停时的「[Confirm recovery]」），误打进画布的文字因此不会写台账。画布有焦点时键入文字，底行提示文字被忽略。
- 回复面板里的 N 的问题清空后，面板和它的终端保留，只是回复列表里不再有它：用户看得到 N 的回复，键入照常进这个 N；F7 收起。该 N 离开工作流（节点被删除）时面板自己收起，按键暂停：底行提示面板已收起，之后的按键和粘贴既不进画布也不进上方终端，按 Esc 或点击后恢复。用户自己按 F7 收起时不暂停。
- 每个 agent 进程的环境里有 `GSDV_NMK_PROC=<工作区哈希>/<节点>/<代>`，子进程经 fork/exec、`nohup`、`setsid`、双重 fork 都会继承。停放、熔断、暂停和回收 worktree 时，gsdv 扫描本用户的进程表（macOS 用 libproc + `KERN_PROCARGS2`，Linux 用 `/proc`），结束带该标记的进程及其仍存活的后代（覆盖清空了环境的子进程）：先 SIGTERM，3s 后对仍在的再 SIGKILL。进程组和会话都会被 `setsid` 改掉，环境标记不会，所以选它。
- 任一 NMK agent 忙时 gsdv 持有一个 `caffeinate -d -i -s -w <gsdv pid>`，全部空闲时释放。桌面、设备等资源不归 gsdv：没有桌面队列；测试机由 K 按工作区的「测试机租约」占用（见「测试环境」）。

## 日志与台账事件

- 时间基准统一为**带 UTC 偏移的本地时间**，如 `2026-12-02T12:19:50.123+08:00`：`gsdv.log` 每行开头、`events.jsonl` 每行的 `time`、暂停和恢复说明里的时间都用它，对时不用换算；`events.jsonl` 另保留 `at`（Unix 毫秒）用于计算延迟，两者是同一时刻。
- gsdv（GUI、TUI）的日志写到 store 同级的 `gsdv.log`（默认 `~/.gsdv/gsdv.log`），超过 8 MiB 轮转为 `gsdv.log.1`。gsdv 自己的记录默认 `info` 级，依赖库只记 `warn` 以上；`GSDV_LOG=debug|info|warn|error|off` 调整。
- 每个 NMK 工作区的时间线写到 `<store 目录>/nmk/<工作区哈希>/events.jsonl`，一行一个事件，`at` 为毫秒时间戳、`time` 为同一时刻的本地时间，同样按大小轮转。事件包括：`mail`（事件进信箱；`mention: true` 为只随下一条 digest 送达、不唤醒的点名）、`digest`（合成并交给 provider）、`delivered` / `delivery_failed`、`busy` / `idle`、`start` / `stop`、`cmd`（每条 agent 命令及结果，读命令除外）、`worktree_prepare` / `worktree_ready`（新树的 `seed`：克隆的 `seeded`、跳过的 `skipped`（`path`、`reason`）、`ms`；复用的树为 null）/ `worktree_queued` / `worktree_removed` / `worktree_failed` / `worktree_yield`（K 让出 worktree）、`merge`（K 的结果提交：`integrated` / `empty` / `conflict` / `markers` / `waiting`，等待后进入集成时再记一条 `integrated` 带 `after: waiting`）、`integration`（集成 worktree 重建：基线、头、补丁、冲突、其中等待的 `waiting`）、`bounce`（已集成的补丁不再适用，退回 K）、`landing` / `land`（验收后写进共享目录）、`merge_failed`、`park`、`breaker`、`reaped`、`pause`（`draining` 为留到本轮结束的发起者）/ `resume`（`notify` 为要收到暂停说明的 agent）、`session_provider`（续接会话的 Provider 与配置不一致）、`cancelled`（同批抵消的提问）、`spec` / `spec_untick`（N 的 spec 命令提交了文档 / 因此取消了勾选：`agent`、`node`、`commit`）、`notify`（非 step 的 N 通知下层：`notified` 为收到的 N，`not_running` 为没在跑、不补发的 N）、`report`（M 把另一个 step 的缺陷告知那个 step 的 N：`change` 为发现它的变更，`step` 为目标 N，`decision` 为报告 ID，`running` 为当时目标 N 是否在跑）、`dispatch_queued` / `dispatch_dropped`（派工等 K / 等待中作废：`change`、`plan`）、`blocker_moved`（被依赖的变更挪到别的 K：`change`、`from`、`to`、`dependents`）、`request`（N 请另一个文档的 N 修改它）、`auto_continue`（gsdv 因结构上绑定的事件自动重做一次阻塞项：`change`、`block`、`why`）、`wait_done`（多目标阻塞项的一个目标完成、其余还在等：`change`、`block`、`done`、`left`）、`ask_user`（N、M 或 K 问用户：`agent`、`decision`、`question`）、`auto_accept`（gsdv 自动验收：`change`、`round`、`n`）、`manager_review`（交给 M 读 diff：`change`、`round`、`manager`、`why`）、`verify`（`--cmd` 运行：`change`、`purpose` 为 `gate` / `land`、`agent`、`plan`，`state` 为 `queued` / `running` 或 `verdict` 为 `passed` / `failed` / `conflict` / `error`，`tree`、`case`）、`doc_change_read`（用户打开文档变更：`id`、`commit`、`n`）、`drafts_dropped`（升级时丢弃旧草稿：`agent`、`drafts`）、`provider_retry`（provider 失败了一轮：`failures`、`delay_ms`、`kind`、`reason`、重投的 `events`）、`turn_check`（读 provider 记录判定普通 agent 的 ok：`user_prompts`）、`change_cancelled`（来源 N 取消变更：`change`、`by`、`reason`、`working`、`workers`、`withdrawn`、`released` 等）、`route`（变更交给它意图的 M：`change`、`intent`、`manager`、`by` 为 `submit` 或 `load`）、`manager_created`（新意图新建的 M：`manager`、`intent`、`change`）、`intent_seeded`（旧账本的变更补种意图：`change`、`intent`、`manager`）。M 因没有未完成变更而停下时 `stop` 带 `reason: "no open change"`，用户没打开的 N 空闲停下时带 `reason: "idle"`。`start` 的 `model_provider` 是进程实际使用的 Provider：没有记录的旧会话先从 rollout 读出再记，空串表示 CLI 默认。`pause` 的 `informed` 是被告知的 N。事件名在代码里是枚举 `NmkEvent`。投递延迟 = `mail` 到 `delivered`，派工延迟 = `cmd submit/dispatch` 到 K 的 `start` / `digest`，K 忙闲 = `busy` 到 `idle`。
- 写入都在后台任务里做，UI drain 只往通道里放一行。

## Provider hook

- NMK 的 Codex 会话另带一次性 `-c 'projects={"<cwd>"={trust_level="trusted"}}'`：Codex 先按 cwd、再按链接 worktree 的主仓库根判断目录信任，K worktree 与仓库 N 的目录多半从未被信任，会停在「Trust this folder?」。覆盖只对这次启动生效，不写 `~/.codex/config.toml`（`-c` 的键按 `.` 切分、不认引号，只能整表内联）。任何节点启动后 `GSDV_NMK_CONNECT_TIMEOUT_SECS`（默认 60 s）内没有 `nmk connect`，gsdv 只检查一次：记 journal `not_ready`、提示并在状态里写原因；K 有活动变更时在该变更上生成 `Ready` 阻塞项（N 的 `continue` 重启一次），会话随后连上即自动消失。Claude 的信任规则相同（cwd 向上到仓库根；链接 worktree 看主仓库根），但没有一次性参数，只靠这个检查提示用户。
- N 的 cwd：工作区根（意图的 N 跨仓库写文档）。N 的启动注入带它是谁（工作区 N 或哪个意图的 N）、它现在拥有的文档（路径 · spec id）、仓库清单，以及当前版本的 gsdv-wf。Codex 节点的启动连接（`! "$GSDV_BIN" nmk connect`）是不调用模型的 shell 轮次，这一轮里提交的行可能被并进去而得不到回复：节点启动期间用户打的字照常进输入框，回车（及其后的输入）由 gsdv 留到这一轮结束（会话注册后的第一个空闲边沿）才交给 Codex；节点在连接前卡住（连接检查判为未就绪，多半是对话框）时立即放行。Claude 没有这样的启动轮次，只等 CLI 进入原始模式。
- NMK 的 Codex 会话以 `-c features.hooks=false` 启动：它的忙闲来自终端标题，会话由 `nmk connect` 绑定，全局 gsdv hook 在这里本来就立即返回。不关掉的话，每次模型请求前后 Codex 都要起一次 `$SHELL -c` 加 gsdv 进程，高负载下就是 `hook timed out after 5s` 的来源。代价是这些会话也不跑用户自己装的 Codex hook。
- NMK 的 Codex 会话还以 `-c agents.enabled=false -c features.sleep_tool=false` 启动：NMK agent 靠结束本轮来等，gsdv 在轮次结束时投递下一封信。Codex 默认带的子 agent 工具（`wait_agent` 最长等一小时）和 `sleep` 会让它在本轮里干等、信投不进去；NMK 没有子 agent，这组工具整组去掉。
- Claude 节点的 `--nmk` hook（会话绑定、轮次忙闲）是单向信号：gsdv 收到入队后立即应答，不等 UI drain 处理。

## 全局视图

`gsdv nmk overview [--panel ID] [--markdown]`（任何 gsdv 终端，含 N / M / K；只读，不需要 NMK 身份）、TUI 右键快捷操作里的「NMK overview」、GUI 工作区节点的右键菜单和它的汇总页按钮，都打开当前工作区的 NMK 全局视图面板（默认 id `nmk-overview`）：

- **需求与引用**（G6）：仓库 > project > task 是逐层嵌套的矩形 combo，step（圆）是 task 里的节点；双击任一 combo 按 G6 `collapse-expand` 折叠成一个节点（填充为状态色，标记子元素数），再双击展开。引用边连协同项与部分（可连到 combo），前置边为琥珀虚线；颜色表示状态（未开始 / 进行中 / 待验 / 阻塞 / 完成：combo 是边框色与浅底），只有阻塞或「有在途变更但前置未完成」的 step 呼吸。
- **车道**（G2）：每条车道（仓库, 目标分支）的在途 / 待验 / 合入中堆叠条，轴标签带已合入数。**K 忙闲**（G2）：近 2 小时 events.jsonl 的 `busy` → `idle` / `stop` / `start` 区间。
- **阻塞清单**（阻塞项 + 前置未完成的在途变更）与**在途变更表**；顶部四个统计（在途、待验、阻塞 / 未就绪、K 忙 / 总数）。

数据由 `nmk_overview`（core，纯函数）从台账、需求投影、引用图和 events.jsonl 尾部算出。更新是事件驱动的：drain 看到台账写入（`ledger_rev`）或 journal 新行（`nmk_journal::revision`）、或需求重载时标脏；面板可见（工作区在前台、它是前台且未收起的面板）时，合并 500 ms 后拷快照、后台读 journal 计算，再对变了的块原地 `set`（图按节点 / 边 id 过渡，图表按 key 过渡）。不可见时不计算，重新可见后补算一次；用户关掉面板即停止更新。`--markdown` 返回同样内容（```g6 / ```chart 块可用 `chart-check --strict` 校验）。

## 命令（新旧对照）

所有角色：`show [CHANGE]`。M 关于变更的写命令带 `--plan P`。

K 的 `result`、`ask`、`depend` 作用于 gsdv 交给它的派工（`workers[k].active`），不写变更号和 plan：plan 取该变更的当前 plan；这个变更的派工消息还在 K 的信箱里没送出时被拒（「…has not reached you yet: end this turn」），K 不会按没读到的 plan 交付。写了 CHANGE（`result CHANGE TEXT`、`ask CHANGE QUESTION`、`depend … --change CHANGE`）或 `--plan P` 时照旧按它校验，旧 plan 照旧被拒。gsdv 没交给它派工时不写变更号的命令被拒。

| 旧命令 | 新命令 | 说明 |
|---|---|---|
| `list` | `show [CHANGE]` | 只返回调用者自己的切片；每轮 ≤3 次 |
| `send TARGET TEXT` | `tell K TEXT [--change C]` | 只允许 M→自己的 K 或自己意图线的 N（`n-i-<意图>`，没在跑时 gsdv 为它准备启动）、K→同一 M 的 K；抄送台账不唤醒 M。`--change` 只是上下文（可以是发送者自己的变更），不过滤收件人：这个变更已合入、取消或换了 plan，note 照样送达。K→M、N↔M 自由消息取消 |
| `submit KIND TEXT` | `submit development STEP TEXT` · `submit smoke\|research NODE TEXT` | 节点写 6 位 step ID 或 `仓库名#…`；变更属于节点的 N；development 只为 step；smoke/research 自动派工 |
| `notify`、`request`、`handoff`、`start-steps` | — | 删除（一个意图一个 N：没有要交接、请求、通知的别的 N）；CLI 报错说明改用 `spec edit` / `submit` |
| `create-k`、`rename-k`、`park-k` | `dispatch CHANGE TEXT --plan P` | gsdv 选 K、新建、恢复；停放自动 |
| `dispatch CHANGE WORKER [TEXT] [--plan]` | `dispatch CHANGE TEXT --plan P` | plan 必填；K 由 gsdv 选（见「调度」） |
| `resume-work` | — | 重启时 gsdv 自动接续 |
| `ready-for-review` | `review CHANGE SUMMARY --plan P` | 验证通过的结果自动送验 |
| M 的 `ask` | `escalate CHANGE QUESTION` | K 的 `ask QUESTION` 仍是问 M |
| `wait-for-change` | `block CHANGE REASON [--worker K] (--wait ID... \| --user)` | 生成一条阻塞项：`--wait` 的目标全部合入或定下后 gsdv 自动放行（同 `depend`）；`--user` 转成经该变更 N 问用户的问题，答复后放行；原来的 `block CHANGE BLOCKER` 在启动时转成阻塞项 |
| — | `block CHANGE --hold land\|ready[:K] --wait ID...` | `suite` 随验证 v2 删除。M：gsdv 在 CHANGE 上的阻塞项要等别的变更或决策才能解除时挂上目标；等待期间不在 N 的信箱，全部完成时 gsdv 重做一次，仍被挡就带新原因回到 N 的信箱 |
| — | `cancel CHANGE REASON` | 变更所属的 N：取消变更，见「v2 主流程」的取消；M 要取消时 `escalate` 给那个 N |
| — | `depend ID... --decision DECISION` | N：问给自己的待决问题要等别的变更或决策（如它转问用户的问题、转出去的请求）才能答时挂上目标；等待期间不在信箱，全部完成时带着结果回来 |
| `ask-n CHANGE QUESTION [--plan P]` | `ask-user QUESTION [--option A]... [--recommend A] [--detail-file F]` | 任一 N、M、K：问用户一个产品问题或架构级决定（一行现象、选项、推荐，详情 Markdown 在右侧面板读）；它是用户列表里唯一的东西，N 在用户回答后 `answer`；M、K 的转给意图的 N（M 可加 `--change cN`），结论作为消息回到提问者。K 的 `ask-n --plan` 删除：K 只用 `ask` 问 M |
| 回复列表 [继续] / `done` | `continue CHANGE` | N：重做自己变更上不等目标的 gsdv 阻塞项一次 |
| `--for-user TEXT`、`discard TARGET`、`done` | — | 删除：命令立即生效，没有待发出 |
| `spec …` | `spec … --why TEXT` | N 的每次规格写入都带一行人话理由（≤120 字），进文档变更流 |
| `reserve-resource`、`release-resource RES GRANT`；第一轮的 `dispatch --needs RES`、`release RES` | — | 第四轮删除：资源改走项目 Makefile 的租约协议；验证 v2 又删除了租约协议；现在测试机租约按工作区定（项目里不放租约代码），见「测试环境」 |
| `report-environment-failure` | `halt REASON` | |
| — | `await CHANGE` | M 登记后结束本轮，结果到达时唤醒 |
| `result … [--plan]`；`result … --case NAME=passed\|failed` | `result TEXT (--case ID (--cmd CMD \| --on MACHINE --evidence FILE... \| --note TEXT))...` | step 的每条 case 一次，唯一判定是通过；见「v2 主流程」的交付与验证 |
| `depend FIX --change CHANGE --plan P` | `depend [ID...]` | K：等变更合入或决策答复；不写 ID 时等 step 未完成前置里的在途变更 |
| `progress CHANGE TEXT --plan P` | — | 删除（被拒：「progress is not needed」）：K 的进展由 gsdv 自己看到（忙闲、分支上的提交、最近的命令） |
| `run CHANGE --plan P` | — | 验证 v2 删除（被拒并说明）：K 在自己的 worktree 里测，交付时用 `--cmd` |
| — | `report CHANGE STEP TEXT` | M：做 CHANGE 时发现另一个节点的缺陷，告知那个节点所属的 N（正文前加「关于 <节点路径>（<spec id>）：」）。STEP 是 6 位 step ID 或 `仓库名#…`（同一 step ID 出现在多个 task 时写全）。报告作为待决项（`kind: report`）投给那个 N，离线时它打开后的第一条 digest 补齐；N 的 `answer` 回到 M。CHANGE 自己的 step、非 step 节点、非 M 调用被拒；同一报告重复提交返回原 ID |
| `env [MACHINE]`、`env set MACHINE [COMPONENT --probe CMD] [KEY=VALUE]...` | — | 删除（被拒并说明）：gsdv 不核对测试机，K 自己部署、测试后 `--on` 交付，M 读证据 |
| — | M 的 `accept CHANGE ROUND` / `return CHANGE ROUND FEEDBACK` | 只用于 gsdv 交给 M 读 diff 的轮次（只改非产品路径，或有 `--on` / `--note`）；这些轮次 N 的 `accept` / `return` 被拒 |

Unix socket 协议不变：一次连接一条请求，4 字节大端长度 + `nmk:` + JSON，`command` 的 `op` 为上表命令名（连字符换成下划线，如 `ask_user`），服务端回一行 `{"Ok":…}` 或 `{"Err":"…"}`。

## 改了什么、为什么

**验证 v2 与测试环境**（依据 154 项目分析）：Suite 门槛用 K 自己写的脚本验 K 自己的话，测的是机器上碰巧装着的构建，与这次改动是否部署无关。改动：删除 Makefile Suite 契约（`nmk-catalog` / `nmk-run`、Catalog、failed / missing / invalid、`--hold suite`）、资源租约协议、`nmk run` 与 `实测` / `benchmark` 标题；`result` 给每条 case 写明证明（`--cmd` / `--on` / `--note`），唯一判定是通过；`--on` 的证据按内容绑定在当场探测的部署上，测试机成为 gsdv 拥有的测试环境对象（K 登记一次部署与探测命令，`env use` 后由 gsdv 合并、部署、放行）；只改测试或有 `--note` 的交付由 M 读 diff；合入只复跑 `--cmd`。

**默认自治，事后 diff**（依据用户在一个五仓项目两天里对 N 说的 190 句话）：用户一次给意图和约束就放手，只在产品行为上表态，看结果和 diff；最让他爆炸的是被问执行细节、agent 越出范围、说不清、把 agent 的事推给他、系统噪音（13 次「已确认 交接」、出现又消失的待确认）。根因是用户列表 = 所有落到 N 的内部消息的投影，又靠「在场 / 草稿 / done」压住它们。改动：删除在场、草稿、待发出、`done`、`--for-user`、草稿面板与 N 面板，N 的命令立即生效；用户面前只剩问题（`ask-user` 与 `block --user` 的转问）、文档变更流（`--why` + diff）与进度；M 的问题、request、report、交付、gsdv 阻塞、交接都进 N 的信箱由 N 自治处理（阻塞用 `continue`）；每条 case 都有通过证据的开发交付由 gsdv 自动验收；skill 改成「只问产品问题、结论先行、最小范围、N 不上机、环境细节不问」。

**架构级决定归用户**：自治之后用户反馈到他面前的太少：M 批准的伪代码里很多是架构级决定（存储、技术栈、新依赖、跨模块分层），按他的全局规则这些要他看伪代码拍板。改动：「设计确认」表把架构级（定义见上）从 M 移到用户，路径 K `ask` 附伪代码 → M 查文档（已定就引用答复）→ `escalate` → N `ask-user --detail-file` → 用户在 N 里答 → 结论写进文档后 `answer`；单个模块内的实现细节仍由 K 自定；同一阶段的问题同时问，规划时一次给完整方案。`ask-user` 加 `--detail-file`，点问题在右侧回复面板读详情（与文档变更共用一个面板）。同一轮里文档变更移到自己的页签，点一行把提交它的 agent 带到中间、右侧用修订模式显示改动（新文档照常渲染，只把改了的字符标绿 / 红加删除线），不再显示原始 diff。下表是更早各轮的记录。

依据 me-nsh 实例诊断（11-29 至 12-01）：

| 诊断 | 数字 | 改动 |
|---|---|---|
| 磁盘写满后队首消息被反复投递，无熔断 | 约 7.4h 有效 K=0；k1 同一消息 1557 次，M 1593 次；`report-environment-failure` 0 次 | 磁盘阈值自动暂停；按哈希去重；重复/复读/投递失败熔断 |
| M 是串行中继，一轮一条消息且轮内轮询 | 2197 个 M 轮每轮 1 条、合并 0 次；K→M 排队 p50 14min；轮内轮询最长 3.1h | 信箱合并成一条 digest 并附台账增量；`await`；`show` 每轮 ≤3 |
| K 间协作靠 M 转发，k1 集中合入共享目录 | K→M send 574（其中“请转 kX” 72）；K 22% 时间在协调 | K↔K `tell` 抄送不唤醒 M；取消 K→M 自由消息；`progress` 静默；每 K worktree + 确定性合并队列（第四轮改为先进集成 worktree，验收后才进共享目录） |
| 全局“伪代码须确认”规则被逐条上送用户 | 17 条 M 问题中 8 条是调用链审定；`ask-n` 0 次 | 确认映射写进 gsdv-wf-view：架构/分层→用户，算法/性能→M，其余 K 自决；给出 `ask-n` 正反例 |
| N 不拆 step，smoke 只覆盖部分验收，串行提交 | 叶子勾选 4/15 而变更验收 67/68；证据占 step 文档 29–77% | N 拆分条件、规格与 `acceptance/` 分离、`--node` 并行提交（第七轮纠正：拆成并列 step，删除 `--node`；第八轮纠正：文档只放结论，删除 `acceptance/` 记录） |
| 锁屏、宿主休眠 | K 等桌面约 15.5h；宿主休眠 16:52–19:17 | 忙时持有 `caffeinate -d -i`；派工自动排桌面队列；授权前唤醒显示器；10 分钟租约（第四轮删除桌面队列，见下） |
| 重启后积压逐条重放 | m1-recovery 64 条，每条 80–100s，排空 1.5–2.8h | 删除 provider 中的旧信封，每个 agent 一条恢复摘要，K 自动接续 |
| 机械决策占用 M | smoke/research 派工、送验、退回重派由 M 逐条处理 | 见“确定性调度” |

第二轮依据 me-nsh 狗粮（12-02，见狗粮记录 I-03…I-19）：

| 诊断 | 数字 | 改动 |
|---|---|---|
| 同一 K 第二次 `result` 必定假冲突 | 冲突退回 2 次，真实冲突 0 | 合入后基线前移到合入的提交 |
| worktree 上限不生效 | 上限 3，实际 7 | 准备中的计入上限；超限排队，空出后按序启动 |
| warn 无处可见，台账无时间 | 延迟只能靠外部 5s 采样 | `gsdv.log` 与带毫秒时间戳的 `events.jsonl` |
| 暂停后 K 的 nohup 进程仍在写盘；`/private/tmp` 40G+ | 13 分钟的 PPID 1 测试进程 | 按环境标记结束后代进程；每个 K 私有 `TMPDIR`，停放时删除并计入磁盘护栏 |
| 高负载下 Codex hook 5s 超时 | load 495–772 | NMK Codex 会话不跑 hook；Claude 的 hook 信号入队即应答 |
| 用户想停工只能让 M 代跑 `halt` | — | 节点菜单「暂停 / 恢复工作区」 |

第三轮依据同一狗粮（12-02，I-20…I-27）：

| 诊断 | 改动 |
|---|---|
| `halt` 在回复前停掉发起者，工具结果丢失；恢复后 M 立即再 halt | 发起者留到本轮结束；恢复说明写清时间、发起者和原因，要求不要重复 halt |
| 同一进程第二次恢复不再接续 K，M 摘要却说“正在接续” | 每次全部停止（暂停、改设置）后都重新接续；M 每次重启也按同一判定接续；摘要逐个写出接续与不接续 |
| TUI 第二排 K 左右键无反应；菜单外的点击触发菜单项（误启 M1、误建 M2） | 无终端时不保留终端区域；菜单只认框内点击；可删多余调度器。GUI 的菜单在次键松开时打开、只认主键点击，没有同类问题 |
| N 离线时的交付和问题，打开 N 后收不到 | N 启动后的第一条 digest 补齐，同一哈希只投一次 |
| 会话不记 Provider，旧 example-provider 会话被 openai 续接 | 会话记 Provider，续接按记录，不一致告警；旧会话从 rollout 补记 |
| 升级前的 worktree 第二次 `result` 仍假冲突 | 合并前按台账迁移基线 |
| 交结果后立即被回收，M 再派时排队重建 | 裁决中不回收；最短空闲时间；优先空闲最久的；退回同一 K 原地重置 |

第四轮依据同一狗粮（I-13、I-18、I-05、I-10、I-12），用户拍板：

| 诊断 | 改动 |
|---|---|
| I-18：结果在送验前就写进共享目录，退回不回滚；共享目录混着未验收的工作 | 结果先进集成 worktree，用户在那里试用；验收通过才写进共享目录（工作树，不提交），退回只把该变更移出集成，其余待验变更保留 |
| I-13：一个 K 挂多个变更、按整个 worktree 提交，半成品随别的变更合入 | 合并粒度是变更：每个变更的补丁 = 它的基线到 K 的提交，单独应用 / 移除；一个 K 同时只有一个活动变更，后派的排进该 K 的队列，上一个交付后生效，worktree 切换前把未交付的工作存进引用 |
| I-05、I-10、I-12：资源只有 `desktop` 一种，K 不能自己申请；设备时段靠 M 用自然语言协调 | 删除 gsdv 内置的桌面队列（`--needs`、`release`、10 分钟时间片、授权前唤醒、锁屏探测、台账 `resources`）。资源归项目：K 按需用 Makefile 的 `lease-acquire` / `lease-hold` / `lease-release`（租约协议，验证 v2 已删除）。gsdv 只结束进程树，宽限从 1.5s 改为协议要求的 3s |
| 第三轮遗留：停放是否保护裁决中的 K | 不保护。结果已在集成目录，验收不依赖 K；退回时从引用恢复 worktree |

第五轮依据同一狗粮（I-28、I-29、I-30 及小点）：

| 诊断 | 改动 |
|---|---|
| I-29：用户全局 `core.autocrlf=true`，K worktree 与集成目录检出成 CRLF，落地把 CRLF 写进共享目录（打包脚本、签名文件因此失败） | NMK 的 git 一律字节精确：不读全局 / 系统配置，`-c` 覆盖仓库配置里的同类项，属性从空树读，去掉继承的 `GIT_*`，补丁用 plumbing，落地改为两树 `read-tree -m -u`；保留 `core.excludesFile`、`safe.directory` 和仓库的文件系统事实。v1 时的一次性 CRLF 修复已随 v1 流程删除 |
| I-28：K 的 `halt` 停掉了正在和用户对话的 N，N 写文档写到一半被截断；恢复说明不发给 N；K 因缺模拟器 halt 整个工作区 | 暂停不停 N，N 在轮次结束后收到暂停说明、恢复时收到恢复说明；`halt` 收窄为让所有 agent 都无法工作的环境故障，缺设备或依赖走 `ask` / 带缺口的 `result` / `escalate` |
| I-30：同一条 digest 里同时投递提问和它的撤回 | 合成 digest 时成对抵消，都不投，记 `cancelled` |
| `start` 首次启动的 `model_provider` 是空串 | rollout 探测之后再记 `start` |
| `gsdv.log` 是 UTC、`events.jsonl` 是毫秒时间戳，对时要换算 | 都用带偏移的本地时间（journal 另留 `at`） |
| 角色、事件名、合入结果等靠字符串字面量区分 | `NmkRole`（`NmkRole::of` 是从 ID 读角色的唯一入口）、`NmkEvent`、合入结果枚举，其余判别值改为常量；持久化和输出的字符串不变 |

第六轮依据同一狗粮（I-31…I-36）：

| 诊断 | 改动 |
|---|---|
| I-36：冲突时 K worktree 合入集成头，原地退回只改基线，别人的内容（含已退回的 c71 plan 2）留在 c70 的补丁里，验收 c70 就会以 c70 的名义落地 | K 的 worktree 只合入共享快照，基线永远是合入的快照；只和待验变更重叠的结果改为「等待」它们的裁定；每次 `result` 和每次启动检查历史里的其他交付并在快照上重建（备份引用保留原状态），补丁变了就退回 K。狗粮副本：c70 去掉 35 个 c71 文件，88 个自己的路径逐字节保留 |
| I-31：同一变更跨多轮时 worktree 停在旧快照，后来加入共享目录的 `Makefile` 对 4 个 K 不可见 | 进入新 plan 时原地合入最新共享快照；worktree 记录对齐的 plan，旧 worktree 下次准备时补一次 |
| 启动修复约 68s，TUI 没有任何提示 | 启动检查、升级修复、重启后第一轮集成工作在 TUI / GUI 状态区显示步骤和进度，做完消失；检查期间 M、K 不启动、不切 worktree |
| I-35：一个 N 每轮都自己复验，越来越慢，上下文将尽 | `n.md`：N 把 K 的证据整理给用户并记录决定，只有证据不足或用户要求时才复验，且优先用 K 固定的构建和脚本；上下文紧张时把进行中的决定写进需求文档 |
| I-33、I-34：只用 `NOWAIT=1` 申请、不 hold、不释放；有 agent 不申请租约就在真实桌面跑 GUI | `k.md` / `m.md`：真实或虚拟桌面上的 GUI / E2E 必须持有租约，测试入口自己申请时直接用入口，`lease-hold` 用会话后台任务运行，用完释放，排队等待是协议本意；M 不把构建产物放进共享目录 |
| N 直接写共享目录里的需求文档和验收记录 | `n.md` 写明这是允许的（N 代表用户维护它们），K、M 不直接写共享目录（第八轮删除验收记录，只剩需求文档） |

第七轮依据用户定的层级规则（狗粮中 Migration 项目 N 用 `--node` 替 step 提交了 c70、c71、c77、c78、c79，交付与问题都回到项目 N，step 的 N 看不到）：

| 诊断 | 改动 |
|---|---|
| 第一轮重写把「拆子 step」「父 N 用 `--node` 一次提交多个叶子」写进 gsdv-wf / gsdv-wf-view，与「step 是最小需求单元、没有子 step」矛盾 | gsdv-wf 删除嵌套 step 示例和 `###` 描述，「When to split」改为同一 task 下的并列 step；n.md、SKILL.md 写清两类 N 的职责、step N 提议新增并列 step、非 step N 用 `notify` |
| 祖先 N 可替后代提交，development 的交付和问题回到祖先 | `submit` 删除 `--node`（CLI 报错点名 `--node`，旧协议的 `node` 字段因 `deny_unknown_fields` 被拒）；`development` 只接受 step 的 N（`NmkRequirement.kind` 用已有的 `WorkflowAgentTargetKind` 判别），否则「开发变更由 step 的 N 提交」 |
| 非 step 的 N 改了文档，下层正在做的 N 不知道 | `notify TEXT`：只投后代中在跑的 N，不投不在跑的和非后代；step 的 N 调用被拒；记 `notify` 事件。工作区暂停时照常可用（它只给 N 投信，不改动工作） |
| 旧台账里 `--node` 提交的未验收变更仍归祖先 N | 工作流首次加载后一次迁移（台账标记 `steps_own_changes`）：未验收、`node` 是 step 且 `source_n` 不是它的变更，`source_n` 改为该 step 的 N、清掉 `node`，未答的待决问题随之改过去，记 `source_moved`（这次一次性迁移后来已移除：旧台账不再迁移，`node` 只作为目标读取）。step 的 N 不在线时，按离线 N 上线收 digest 的现有机制拿到交付和问题；在线时立即投 |
| N:M:K 投影把 step 正文里 `###` 复选框标题当成子需求节点（5df8ce0 起） | 删除该投影：step 正文里的 `###` 只是正文，task 下的 step 一律是叶子。旧台账里这类节点的会话和变更保留但加载时忽略 |

狗粮 store 副本上的结果（工作流取自 me-nsh 的 `gsdv-spec` 副本）：当前 store 里 c70、c71、c77、c78 已验收，不动；迁移的是 c79（→ `n2yo` 的 step `h9iidr` 的 N）和 c83（→ `qeyi` 的 step `lpsjl1` 的 N），它们没有未答的问题（c79 的 d14 已撤回、d15 已答，不动）。第六轮前的 store 副本上迁移 c70（→ `58d7ey`）、c71（→ `n3n2dy`）、c77（→ `vmgc6v`）、c79（→ `h9iidr`）。

第八轮依据用户定的文档规则和同一狗粮（I-39、I-40、I-41）：

| 诊断 | 改动 |
|---|---|
| I-41：step 正文混满开发过程（Migration 项目里变更号数百次，另有 K 编号、PID、调用链审定），已完成的 step 第一行就是“c71 第 4 轮验收通过”；按 step 写的验收记录几乎没有 | 文档只放结论。`gsdv-wf` 删除 `acceptance/<task>.<step>.md` 验收记录（目录表、格式示例、证据写进记录、记录全过才勾选），改为：文档写当前规定（行为、边界、约束、验收标准、已定结论），不写变更号、轮次、执行者、证据、拍板经过和来历；验收通过就勾 `[x]`，勾选本身就是结论；修订直接改规定，不追加修订记录。`n.md`：登记验收、回答问题、修订时只把结论改进规格，证据在对话里展示；`k.md`：证据放在仓库之外（`$TMPDIR` 或被忽略的路径），关键读数直接写进 `result`，不往仓库加证据目录；`m.md` 和公共协议：不往共享目录写过程记录。gsdv 里唯一提到验收记录的文案（落地失败时给 N 的说明）改为“若已为这一轮勾选 step，取消勾选” |
| I-39：回复面板随待办清空自动收起，焦点回到画布，用户接着打的中英文被当成画布热键：`m` 新建了 M3，`a` + Enter 会改指派，`r` 会确认恢复，`s` 打开设置 | 画布键盘只导航，删除 `m`、`a`、`r`、`s` 四个单字母热键（`a` 的指派选择器随之删除）：新建调度器、指派、确认恢复、设置只在菜单和可点击控件里。确认框解决不了：它的 `y` 就是确认键，同样会被误打。回复面板在用户输入时自己收起后按键暂停并在底行提示，Esc 或点击后恢复，文字不会落进画布或上方另一个 agent 的终端；画布有焦点时键入文字也有提示 |
| I-40：c86（ylcsil）做到一半发现已验收的 c83（lpsjl1）公共租约缺陷，M 只能把修复以 c86 的名义派给 k1，lpsjl1 的 N 不知道 | M 新命令 `report CHANGE STEP TEXT`：缺陷作为待决项（`NmkDecision.kind = report`）投给那个 step 的 N（在线立即投，离线打开时补齐，回复面板和节点计数照常显示），由它和用户决定是否修、提交自己的 development；它的 `answer` 回到 M，M 要等修复时用 `block`。CHANGE 不承载这个修复（`m.md` 写明）。记 `report` 事件 |

v2 第 4 批（[nmk-v2-design.md](nmk-v2-design.md) 第 5、6 节）：

| 设计 | 实现 |
|---|---|
| 5.3 K 画像随 development 提交附给 M | 已删除：gsdv 选 K（见「调度」） |
| 5.4 `dispatch --new`、development 必填 `--to` / `--new` | 已删除：gsdv 选 K |
| 5.4 `show --workers CHANGE` | 已实现，计入每轮 3 次 |
| 5.4 `--to` 另一个 K 为改派（分支随之交接） | 改由 gsdv 换 K（持有者被熔断或停止、被依赖的变更挪走），分支随之移交 |
| 5.5 m.md 派工引导 | 已删除：M 只写派工文本 |
| 6 n.md 引导 | 已写「对话范围」：同一 step 反复多轮、范围扩大、处理别的节点的事时向用户指出并提议拆并列 step 或去对应的 N；非 step 的 N 被要求做 step 级的事时引导去那个 step 的 N；替用户记录决定，不替用户做决定。待确认与 `done` 属第 3 批 |
| 3.2 step 只描述 case | n.md「验证 case」与 gsdv-wf 的 step 正文规则：`### 需要验证如下` / `#### xxx case` / `#### benchmark zzz case 需要达到 qqq`，不写 suite 实现（验证 v2 删除了 `benchmark` 前缀，case 只有标题和正文） |

## 共享执行环境不可用时

整个工作区的 NMK 执行暂停：所有 M 和 K 停止，N 照常运行并收到说明，改动工作的命令被拒。M 标签显示工作区级「待确认」和上报者。环境恢复后由用户在 M 确认，M 收到恢复摘要后接续未完成的派工。工作区快照写盘失败时 `show` 返回 `storage_paused: true`，gsdv 每两秒重试保存；写入成功后清除该错误，但执行仍需用户确认。

## 验证

`tests/e2e/third_party/nmk_immediate.sh`（TUI + 私有 tmux + 桩 provider）论证一个意图一个 N：按节点分 N 的旧台账加载后，旧 step N 的变更、给用户的问题与新闻改属意图的 N（`n_rehome`），N 之间的 request 撤回；点 step 的 `>_` 打开意图的 N；用户的一个决定由这一个 N 写进 task 与两个 step，没有任何 N 之间的消息；`request` / `notify` / `handoff` / `start-steps` 被拒。`crates/gsdv-gui/tests/nmk_workspace_kittest.rs` 在 GUI 里看到工作区行上的「N · <意图>」标签，step 的 Agent 入口打开意图的 N。

`tests/e2e/third_party/nmk_schedule.sh` 逐行论证调度：忙 K 之外的派工开新 K、被依赖的变更先拿到 K、amend 回到持有分支的 K、N 个就绪变更同时开工。`tests/e2e/third_party/nmk_protocol.sh`（TUI + 私有 tmux + 桩 provider，不开窗口）覆盖恢复摘要（只列未验收、尾句一次、重启在途派工进私有 worktree）、Provider 继承与关闭 Codex hook、批量 digest、`show` 上限、`await`、确定性送验和退回、smoke 路由、K↔K 抄送、去重和两类熔断（含结束脱离的后台进程）、批量派工超过 worktree 上限时排队并按序启动、回收 worktree 时删除 `TMPDIR`、节点菜单暂停 / 恢复工作区、磁盘护栏、事件时间线和 `gsdv.log`。第三轮另覆盖：`halt` 结果回到发起者后它才停、两次恢复都接续有派工的 K 且 M 摘要点名、暂停说明只给被停的 agent 一次、离线 N 打开后一次收到交付和问题且不重复、会话 Provider 记录与 rollout 补记、升级前 worktree 的基线迁移、待验收的 K 不被回收且退回原地复用。第四轮另覆盖：新 K 的 worktree 与新试用树带共享检出忽略的 `target/`、`node_modules/`（mtime 不变），树里被跟踪的同名路径不被覆盖，`worktree_ready` 的 `seed` 列出克隆与跳过；结果进集成目录而不进共享目录、送验带集成路径、验收后写进共享目录、退回只移除该变更而其他待验变更保留、同一 K 的第二个变更排队且上一个交付后才生效（补丁不含上一个变更）、冲突退回时 worktree 合入集成头（第六轮改为只合入共享快照）、共享目录被改后重建时把不再适用的补丁退回对应 K、重启后集成状态保留且验收照常落地、旧 store 的桌面队列字段被忽略、`--needs` 被拒。第五轮另覆盖：隔离 HOME 的全局配置设 `core.autocrlf=true`、`apply.whitespace=fix`、`diff.noprefix`，仓库带 `* text=auto` 和 `eol=crlf` 属性时，K worktree、集成目录、落地后的共享目录与原文件逐字节一致（CRLF 文件、混合行尾、二进制、新增二进制）；升级修复（未改动文件恢复、K 的 CRLF 编辑保留内容改回 LF、blob 带 CR 的文件和二进制不动、集成目录恢复、只执行一次）；M 的 halt 不停不截断正在长轮次中的 N，N 轮次结束后才收到暂停说明、恢复时收到恢复说明、暂停期间 N 的 submit 被拒；同批的提问与撤回都不投；首次启动的 `start` 记 rollout 里的 Provider；journal 的 `time` 与 `at` 一致、`gsdv.log` 用同一格式。第六轮另覆盖：冲突退回时 K 的 worktree 只合入共享快照（不含待验的 feature A），补丁只有自己的文件；和待验变更重叠的结果进入等待、不送验、K 的 worktree 没有对方的文件，对方被退回后它进入集成并送验、补丁只有自己的文件，验收后被退回的那个变更的文件不落地；amend 后重派同一 K 时 worktree 原地合入共享目录新加的 `Makefile` 并保留 K 的改动；重启时一份被旧 gsdv 污染的交付（合入了集成头、又改了别人的文件）被重建：自己的文件和被改的别人文件保留并报告、其他交付的文件去掉、备份引用指向原提交、交付退回 K；重启时状态行显示启动检查、期间 M 不启动、结束后状态行消失。第七轮另起一个独立的 gsdv（自带 workflow 与旧台账，`NMK_PROTOCOL_ONLY=round7` 可单独运行）覆盖：不在跑的 step N 打开后第一条 digest 收到自己待验收的交付和未答问题，项目 N 的 `show` 不列出它们；task N 提交 development 被拒、提交 smoke 成功；step N 提交 development 成功，M 派工、K 交付后交付回到 step N；`--node` 被拒；项目 N 的 `notify` 只投给后代中在跑的 N（task N、一个 step N），不投不在跑的 step N、在跑的仓库 N 和另一个项目的 N，被通知列表与之一致，那个 step N 之后打开也不补发；step N 调 `notify` 被拒；`notify` 事件。第八轮在同一个独立 gsdv 里另覆盖：M 用 step ID 把 keyboard 变更中发现的缺陷报告给不在跑的 mouse step 的 N；K 调用、变更自己的 step、项目 ID、task N 都被拒，重复报告返回原 ID，台账记 `kind: report`，变更的 K 不变，keyboard N 收不到，记 `report` 事件；mouse N 打开后第一条 digest 收到一次，`show` 列出 `kind: report`，它提交自己的修复变更并 `answer`，答复带原报告回到 M。第九轮在同一个独立 gsdv 里另覆盖：gsdv 选 K（`--to` 被拒、提交给 M 的 digest 没有 K 画像、`show --workers` 被拒、过期 plan 的派工被拒且不留下 K），七个 mouse 修复各得一个 K、没有排在别人后面，再派同一个修复留在原 K 与原分支。`git_byte_exact.sh` 论证 git 机制本身（含对照组）。`tui_nmk_menu.sh` 覆盖各排 K 的左右键、菜单外点击不触发菜单项、删除多余调度器；第八轮另覆盖：暂停中的画布上光标在需求行时键入“Remember marjie and macOS”再回车，不新建调度器、不改指派、不确认恢复，并提示文字被忽略；上方开着仓库 N 的终端、下方回复面板因 N 登记答复而收起时显示提示，之后键入的文字和回车不进上方终端也不写台账，Esc 后提示消失、输入回到上方终端（桩 provider 像真实 CLI 一样进入字符模式并记录收到的字节）。`nmk_storage_failure.sh` 的恢复确认改为点击「[Confirm recovery]」，并验证键入 `r` 不会确认恢复。`nmk_storage_failure.sh` 覆盖写盘失败暂停、自动接续与停放、投递失败熔断和 `halt`。
