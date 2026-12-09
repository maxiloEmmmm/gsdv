# N:M:K 文档优先工作流

在工作区中用 `F8` 或工作区右键菜单切换到 N:M:K。展开需求树，点对应的 N 打开它的原生 Agent 终端。需求以 workspace 中的 `gsdv-spec` 文档为准。

## v2 主流程

- N 在用户开启的轮次提交变更。开发变更绑定该 step 和已提交的验证用例。N 用 `spec edit` 改自己的节点，用 `spec add-step` 新建同一 task 的 step。gsdv 分配 case ID，并在用例变更时取消旧勾选。
- M 为开发变更选一个 K。派工从主干切出 `nmk/<变更>`。改派会把同一分支交给目标 K。K 在分支里正常提交，交付时 gsdv 校验分支和提交内容。
- `gsdv nmk run CHANGE --plan PLAN` 在 K 分支头自测（只做自测）。development 的 `result` 先把门槛记进台账（`change.suite`），立即回复 `gate: queued`，再在后台对「主干 + 交付」的候选跑 Suite；通过后才记录 result 并送验，失败作为 digest 回到 K。重启后台账里的门槛重新排队跑一次；同一 result 重发按重复处理，门槛在途时换文本重交被拒。K 用 `depend FIX --change CHANGE --plan PLAN` 声明其他 step 的前置修复（生成一条阻塞项）。[Suite 契约](nmk-suite-contract.md)
- N 的验收、退回、修订和回答先保存在「待发出」。用户在该 N 的终端输入 `done` 后，gsdv 确认 provider 收到原文，并按输入当刻的快照执行。验收通过后，变更进合入队列：压成一个提交，勾选提交叠在它上面，一次 CAS 推进主干。候选树与通过的门槛树不同、且差异不只在其他 step 的文档里时，先跑合入 Suite。step 文档本身有未提交改动时只合代码，勾选延后到下一次合入、继续或启动时补。连续三次 Suite 失败（门槛和合入一起算，只在合入或撤回时清零）唤醒 M。
- 合入队列严格按验收顺序：队首在跑合入 Suite 时后面的等它；被挡住的变更（阻塞项）跳过，不挡后面的。
- **阻塞项**：gsdv 不理解阻塞原因，只记「哪个变更的哪个动作、原因文本、解除后重做的动作」。来源：合入被共享目录的未提交改动或别的分支挡住、Suite 环境故障（自动重试一次后仍无有效证据）、M 的 `block`、K 的 `depend`。阻塞项进该变更来源 N 的待确认区（与待验收、待答问题同一列表，带 [继续]），画布上被挡的 step 和它所在的 task 显示阻塞，左侧工作区栏在名字后显示阻塞数量。解除只有一种方式：用户点 [继续] 或在该 N 里输入 `done`，gsdv 把被挡的动作重做一次；仍被挡就保留并更新原因，成功就消失。M / K 的工作被挡时，[继续] 直接解除并通知它们。gsdv 不检测、不轮询、不自动解除。
- 共享目录不定时探测：启动、N 的一轮结束、[继续] 时看一次分支、主干头和未提交路径（用于提示和让集成跟上用户的提交）。共享目录切到别的分支不暂停 NMK：只有写共享目录的动作需要它在主干上，各自在写之前检查（合入生成阻塞项，spec 修改直接报错）。
- 从旧版本升级时，先提交共享目录，再迁移开放变更。旧改动应用失败时保留补丁并退回。新台账保存后才清理旧引用。

下文的快照和补丁流程记录 v1 行为，v2 的设计与验收项见 [NMK v2](nmk-v2-design.md)。

## Workflow 树和调度标签

GUI 与 TUI 都沿用 Workflow 的文档层级。TUI 按 Repo、Project、Task、Step 分列，点一行查看下一层，按 Enter 或点选中行末尾的 ↵ 打开 Agent。选择 M 标签可以查看它的 K，点击标签内的终端入口打开 M 会话。需求行在归属其他 M 时显示标记。

K 的每行数量随右侧区域宽度调整。打开 Agent 后，右侧显示原生终端，按 F7 返回浏览。N、M、K 各自显示运行状态，节点右键沿用 Agent 操作。

TUI 有待确认的决定或待验收的交付时，Workflow 和当前 Agent 或 M/K 显示在上半屏。下半屏左侧每个来源 N 一条标签，标出待回复总数。点击标签打开该 N 的原生终端。顶部先按编号显示待答问题，问题答完后显示待验收的变更和轮次。追问或先跑 smoke 时保留当前问题。N 登记回复或验收结论后，下方立即显示该 N 的下一项。F7 可收起终端，标签仍可重开。所有 N 的待回复处理完后，工作区恢复全高。

「NMK 设置」可以为 N、M、K 分别选择默认 Agent，以及各角色的 Codex 和 Claude 模型。角色 Agent 默认继承工作区。Codex 默认给 N、M 用 `gpt-6.2-astra`，给 K 用 `gpt-6.2-sol`。Claude 默认用 `opus-5.5`。Codex N、M 的思考等级默认 `xhigh`，K 默认 `high`。Claude 三个角色默认 `high`，共用一个覆盖设置。选回默认会清除覆盖。Codex 开启 Fast。

Codex Provider 在单个节点的右键菜单中设置。留空时依次继承：NMK 设置里保存的值、工作区 Agent 的 Provider（工作区 Agent 也是 Codex 时）、gsdv 启动配置。Claude 节点没有单独的 Provider，跟随工作区 Agent 的 Claude Provider 配置（工作区 Agent 也是 Claude 时）。切换 Provider 只重启该节点，切回时可继续该节点在原 Provider 的会话。保存角色设置后，M 重新检查当前派工并恢复未完成的 K。

台账为每个会话记下它建立时的 Provider（`session_providers`，空串表示 CLI 默认）。续接已有会话一律用这个 Provider，新会话才按上面的继承链取值；两者不一致时写台账事件 `session_provider` 并弹出提示。没有记录的旧 Codex 会话，启动前从它的 rollout（`session_meta.model_provider`）读出 Provider 并补记。当前打开的 N 会重新挂载，其他 N 仍按需启动。

## 角色分工

用户是架构师，只在 N 中讨论文档、决定架构。多条需求线并行：

- **N**：和用户讨论一个节点的目标、行为和验收，先写文档再提交；展示交付，登记通过或退回；回答待决问题。层级是仓库 root → 项目 → task → step；step 是 task 文件里的 `## [ ]<6位id> 标题`，最小需求单元，没有子 step。N 分两类：
  - **step 的 N**：唯一可以提交 development 的 N，且只为自己这个 step 提交；交付、验收、待决问题都回到它。出现第二个可独立验收的范围、或 smoke 只覆盖部分验收时，它提议在同一 task 下新增并列 step（新 step 由它自己的 N 提交）。
  - **仓库 / 项目 / task 的 N**：对话只用于修改文档、描述背景、为自己这个节点提交 smoke / research 论证；提交 development 被拒（「开发变更由 step 的 N 提交」）。唯一的协调职责是文档改动后 `notify TEXT`：gsdv 给它所有后代里有进程在跑的 N 各投一条「[文档变更 from <N>] TEXT」，合进下一条 digest，返回被通知的 N；没在跑的不补发，它们启动时读最新文档。

  需求文档只写结论：当前的行为、边界、约束、验收标准和已定结论。变更号、轮次、执行者、证据和拍板经过不进文档：它们已在台账（`events.jsonl`）和 git 里，给用户看的证据在 N 的对话里展示。验收通过就把 step 勾为 `[x]`，修订需求时直接改规定本身。
- **M**：为每个 development 变更挑 K（`dispatch --to K` 或 `--new`，依据 gsdv 附上的 K 画像）、裁决跨 K 接口、回答 K 的执行问题、决定哪些问题送回 N。
- **K**：在自己的 worktree 里开发和测试，带证据清单交付；需求细节可直接问来源 N（`ask-n`），其他问 M。

机械调度由 gsdv 确定性完成，见下表。角色细则在 [gsdv-wf-view](../assets/skills/gsdv-wf-view/SKILL.md)（`n.md`、`m.md`、`k.md` 按角色注入），文档规范在 [gsdv-wf](../assets/skills/gsdv-wf/SKILL.md)。

## 投递与唤醒

- 每个 agent 有一个 gsdv 侧信箱。事件先进信箱，agent 空闲且会话已注册时，gsdv 把全部待投事件合成**一条** `[NMK digest for ID · N events]`，一轮一条。300ms 内到达的事件合并；投递后 2s 内视为忙。
- M 的 digest 附 `Ledger delta`（自上一条 digest 以来变化的变更行）和 K 之间的抄送。
- 投递前丢弃过期事件：所属变更已验收或 plan 已变。同一批里既有某个提问、又有它的撤回时，两条都不投（收件人没见过这个提问，无需回答也无需解释），台账事件 `cancelled` 记下被抵消的提问。
- 同一 agent 的同一条消息（内容哈希）最多投递一次，已投递哈希持久化在台账（每 agent 最近 256 条）。同一消息重复超过 2 次、同一批投递失败超过 2 次、或 agent 在没有新输入时连续开始超过 3 轮（provider 复读），都会触发熔断：标记 `unhealthy`、停进程、通知 M。只有用户在节点菜单 Start/Restart 能解除。
- 命令立即返回，不等 provider 确认（`queued: true`）。台账是唯一事实。
- `show` 每轮最多 3 次。轮次以 provider 的忙闲信号和每次 digest 投递为界。

N 按需启动，离线时到达的交付和待决问题不进信箱。N 启动（或恢复会话）后，第一个空闲点收到一条 digest，列出当时所有待验交付和待答问题。每项的文本与在线投递时相同，按同一内容哈希去重：已投过的不再投，重启 N 也不会重复。

| 谁 | 会唤醒 | 不会唤醒 |
|---|---|---|
| M | N 提交 development（画像算好后与提交消息一起投递）、amend、多 K 结果到齐、`await` 的结果、K 的 `ask`、退回时该轮有多个 K（含 gsdv 因冲突退回）、前置变更落地、熔断、提交失败 | smoke/research 提交、单 K 证据结果、单 K 退回、K 之间 `tell`、`progress`、验收通过 |
| K | 派工（活动的那个；排队的在上一个交付后才送达）、`tell`、答复、冲突退回 | 其他 K 的工作 |
| N | 交付、待决问题（含 M 的缺陷报告）、问题撤回（离线时不投，见下） | — |

## 确定性调度

| 事件 | gsdv 的处理 |
|---|---|
| N 提交 smoke / research | 派给最近在同一节点交付过且空闲的 K；否则空闲 K（运行中优先于停放）；否则新建 K |
| M 为 smoke / research `dispatch` 不带 `--to` / `--new` | 同上规则；停放的 K 自动恢复并按 `--label` 改名。development 不带两者被拒 |
| N 提交 development | 后台算 K 画像，与提交消息合成一条给 M（见下节） |
| 单 K 结果带完整证据清单（至少一项 `- [x]`，没有 `- [ ]`） | 进入集成 worktree 后直接生成验收轮次送来源 N，附集成目录路径 |
| 多 K | 当前 plan 的结果全部到齐后唤醒 M 汇总 |
| 用户退回，该轮只有一个 K | 从集成 worktree 移除；同一个 K 新 plan（它在做别的变更时排在后面），用户原话原样转交 |
| 用户验收通过 | 该变更写进共享目录工作树（不提交），成功后通知依赖它的变更；写不进去时本轮改为退回 |
| 派给已有活动变更的 K | 排进该 K 的队列；上一个交付后再送达，worktree 切到新变更 |
| K 空闲超过 `GSDV_NMK_PARK_AFTER_SECS`（默认 1200） | 停放：结束它启动的全部进程，删除 worktree 和 `TMPDIR` |
| 重启、每次恢复工作区、保存角色设置 | provider 队列中的 gsdv 信封全部删除（保留用户输入）；M 收到一条恢复摘要（只列未验收的变更，下一条 digest 的台账增量从摘要算起），并写明 gsdv 接续哪些 K、哪些不接续及原因（被熔断、被用户停止、等前置变更）；接续的 K 先拿到私有 worktree（受上限约束），再启动并各收到一条恢复摘要。M 每次重启都会按同一判定接续 K，所以摘要与实际一致 |

M 保留：为 development 挑 K、跨 K 接口裁决、回答 `ask`、判断哪些问题送 N、多 K 汇总。

## K 画像（v2 第 4 批）

development 由 M 派工，gsdv 只提供全局信息，决定权在 M：M 看的是“谁最适合接这份工作”，而不是谁空闲。N 提交 development 时，gsdv 在后台算画像（git diff、读 step 文档），算好投 `AppEvent::NmkProfiled`，handler 把画像接在提交消息后面放进 M 的信箱；画像算好前 M 的 digest 不发出，同一窗口里的其他事件仍合成一条。后台任务 20 秒超时，超时或失败时 M 照常收到提交，画像位置写明不可用和重取命令。`show --workers CHANGE` 随时重取（只给该变更的 M，计入每轮 3 次 show）。

画像只列该 M 的 K，最多 6 行（其余合成“另有 N 个 K 未列出”一行），每行一个 K：

| 字段 | 内容 | 来源 |
|---|---|---|
| K | ID、卡片名（默认名不重复显示）、Agent / 模型、状态（忙 / 空闲 / 停放 / 熔断 / 用户停止） | 台账、运行时 |
| 手上 | 活动变更（开发中），否则已交付待集成（集成中）或待裁定（待验）的那个；队列 | 台账 |
| 本 step / 同 task | 参与过本 step 的变更及结论（进行中 / 已交付 / 待验 / 通过 / 退回 / 作废）；参与过同 task 其他 step 的变更 | 台账 |
| 相关 | 本 step 相关文件与该 K 最近 10 个变更改过文件的重合，按目录前两级聚合，最多 3 组，如 `src/keys/ 1 · keys.txt 1` | 见下 |
| worktree | 无，或落后主干几个提交 | 台账、git |
| 上下文 | 最近一轮输入 token / 上下文窗口 | provider transcript 明确报告的窗口与最近用量 |

画像之后：在途冲突（其他未验收、改到相关文件的变更，只列真正改到的 K，最多 4 条）、本 step 的 case 实现情况（当前主干树有 Catalog 缓存时按 Feature 匹配）、gsdv 按 smoke 规则会选的 K（标“仅供参考”）。排序为（参与过本 step 的变更数、相关重合数、空闲、编号）。

本 step 的相关文件 = 同 step、同 task 的历史变更改过的文件 ∪ step 正文提到且在仓库里存在的路径（目录按前缀匹配）。一份（变更, K）工作改过的文件按当前台账模型取：已集成或已合入的文件清单，否则已交付的 `base..head`，否则该 K worktree 里还没交付的改动（含未跟踪文件）；v2 用主干与交付头的共同祖先计算文件差异，并以当前主干分支计算 worktree 落后数。

`dispatch`：development 必须写 `--to K` 或 `--new`（D9），两者互斥；不写时报错并提示看画像。`--new` 先校验 plan，过期的 plan 不会留下空 K。smoke / research 仍由 gsdv 直接派工，M 补派时可以不写。M↔K 的 `tell` 不变。记 `profile` 事件（`change`、`ms`、`rows`、`error`）。

模块：`nmk_profile.rs`（输入、组装、渲染，纯函数）、`nmk_profile_facts.rs`（后台取数）、`app_nmk_profile.rs`（从台账拷输入、请求、回投、`show --workers`）。

## 每个 K 一个 worktree

工作区是 git 仓库时（`GSDV_NMK_WORKTREES=0` 可关闭），gsdv 用临时 index 为共享目录的当前工作树（含未提交和未跟踪、不含忽略文件）生成快照提交，不动用户的 HEAD 和 index。快照之间串成链，引用保存在 `refs/gsdv-nmk/snapshot`；工作树和上一个快照相同时沿用上一个快照，不新建提交。

- K 的 worktree 位于 `<store 目录>/nmk/<工作区哈希>/worktrees/kN`（默认 `~/.gsdv/nmk/…`），检出当前变更的分支。K 的进程在其中启动，`TMPDIR` 指向同级 `tmp/kN`。
- gsdv 的 git 操作（快照、检出、合并、提交、补丁、落地）只搬运字节，与用户的 git 配置无关，见下文“字节精确”。
- **一个 K 同一时间只有一个活动变更。** 派给手里已有活动变更的 K 的工作进入该 K 自己的队列（按派工顺序；同一变更重复派工保持原位），`dispatch` 返回 `queued_behind`。活动变更交付（`result` 已提交）或失效（amend 后的旧 plan）、且该 K 不在轮次中时，下一个才生效：gsdv 发出派工消息，worktree 切到这个变更。K 的会话不变，上下文保留。排队中的变更不能 `progress`、`result`、`ask`、`ask-n`。
- worktree 只装当前活动变更。切到别的变更时，未交付的改动先提交并记在 `refs/gsdv-nmk/work/<变更>/<K>`，再从最新共享快照检出；回到某个变更（退回、amend 后重派、冲突退回）时从这个引用检出，再合入最新共享快照，基线是合入的那个快照；worktree 还装着这个变更时原地合入。一个变更的补丁 = 基线到 K 最新提交的差异，只含这个变更的工作，跨多轮累积（为什么成立见下文“补丁只含本 K 的工作”）。`result` 时 gsdv 提交 worktree 并移动该引用。升级前的 worktree 若基线之后还有 gsdv 为该 K 提交、且已写进共享目录的其他变更（`<变更> plan <P> by <K>`），提交时基线先前移到其中最新的一个。
- 同一个变更进入新的 plan（amend 后重派、退回、gsdv 退回）时，worktree 先原地合入最新共享快照，再把新 plan 交给 K：K 的改动保留，共享目录后来加的文件（如项目根 `Makefile`）随之可见（第六轮 I-31）。worktree 记下它对齐到的 plan（台账 `worktrees.<K>.plan`）；K 正在一轮里时等它空闲再合，合完才投递新 plan 的消息。合并留下冲突标记时，K 另收到一条说明，列出这些文件。没有记录 plan 的旧 worktree 在下一次准备时合入一次。
- 同时存在的 worktree 上限 `GSDV_NMK_MAX_WORKTREES`（默认 6，集成 worktree 不计入），准备中的也计入，一批派工不能越过。超限时回收一个空闲 K 的 worktree：没有未完成派工（含队列）、没在提交、没在忙，结果不在裁决中（待验收，或该 plan 的 K 都已交付、正等 M 处理；还在等同 plan 其他 K 的结果不算，否则排队的 K 永远等不到），运行中的还要空闲满 `GSDV_NMK_EVICT_IDLE_SECS`（默认 120）。先选没在运行的，再选空闲最久的。回收时停掉该 K 及它启动的进程，删除 worktree 和 `TMPDIR`（工作由引用保存）。用户退回给同一个 K 且它的 worktree 还装着这个变更时原地合入最新共享快照，不排队、不重启。没有可回收的就排队：该 K 不启动（也不会在共享目录启动），状态显示排队位置；有 K 空出来时按派工顺序依次分配。K 停放时同样删除其 worktree 和 `TMPDIR`。

## 集成 worktree：验收通过才进共享目录

共享目录只放用户验收过的变更。K 的结果先进本工作区唯一的集成 worktree，用户在那里试用；验收通过后 gsdv 才把这一个变更写进共享目录，退回则只把它从集成 worktree 拿掉，其余待验变更保留。

- 位置：`<store 目录>/nmk/<工作区哈希>/integration`，分离 HEAD。内容 = 最新共享快照 + 所有待裁决变更的补丁，按进入顺序各一个提交（`<变更> plan <P> by <K>`）。NMK 只使用工作区自身的 Git 仓库或 linked worktree，集成目录根是试用入口。送 N 的交付写明这个路径：在里面像在共享目录一样构建、运行。
- 集成目录由 gsdv 管理：每次重建用 `checkout -f` 切到新算出的提交，只改内容变了的文件（未变文件保留 mtime，增量编译仍有效），不跟踪的文件保留；在里面直接改的已跟踪文件会被覆盖。
- 重建：快照共享目录得到 S；在临时 index 里 `read-tree S`，按顺序对每个补丁 `git apply --cached --check`，通过就应用并 `commit-tree`，不通过的记为冲突、跳过；全部算完后集成目录一次 `checkout -f`。S 和补丁序列都没变时什么都不做。

### 状态机（每个变更的每个 K）

```text
派工 ─(K 有别的活动变更或正在轮次中)─▶ 排队 ─(上一个交付/失效且 K 空闲)─┐
  └─────────────────────────────────────────────────────────────▶ 活动
活动 ─result─▶ 提交（K worktree 提交，移动 work 引用）
  ├─ 留有冲突标记 ─────────────────▶ 活动（冲突退回 K）
  ├─ 没有改动 ─────────────────────▶ 无改动（照常路由，不进集成）
  └─ 应用到集成头 ─ 成功 ─▶ 已集成 ─▶ 照常路由：送验 N / 等 M 汇总；K 的下一个排队变更生效
                  └ 失败 ─ 共享快照上单独也失败 ─▶ 活动（冲突退回 K，worktree 合入最新共享快照）
                         └ 单独能应用（只和待验变更重叠）─▶ 等待（不送验；K 的下一个排队变更生效）
等待 ─ 重建时能应用了（重叠的变更退回或被 amend）─▶ 已集成 ─▶ 照常路由
     └ 重建时共享快照上也失败（重叠的变更已落地）─▶ 退回 K（重新排进该 K 队列）
已集成 ─ 重建时不再适用 ─ 共享快照上也失败 ─▶ 退回 K（待验收的轮次改为 returned，N 收到说明；否则重新排进该 K 队列）
                      └ 只和更早的待验变更重叠、且不在验收中 ─▶ 等待
已集成 ─ return / amend ─▶ 从集成移除；单 K 退回时同一 K 新 plan 重新排队（从 work 引用接着做）
已集成 ─ accept ─▶ 落地中 ─ 写进共享目录 ─ 成功 ─▶ 已进共享目录（集成在新的 S 上重建，不再含它）
                               └ 失败 ─▶ 本轮改为 returned，退回 K（worktree 合入最新共享快照），N 收到说明
```

- **result**：gsdv 在后台提交 K 的 worktree，补丁进集成；成功后才按原规则路由（单 K 完整证据直接送 N，否则唤醒 M）。应用不上时先看它在共享快照上单独能不能应用：
  - 不能：和共享目录（用户验收过的内容）冲突，退回该 K，worktree 合入最新共享快照，解决标记后再交。
  - 能：只和其他待裁决补丁改了同一处，状态为「等待」（台账 `waiting`，`behind` 列出挡住它的变更），不送验也不唤醒 M；K 收到一条说明（M 在下一条 digest 里看到抄送），K 的下一个排队变更照常生效。挡住它的变更退回或被 amend 后，下一次重建时它进入集成并照常路由；挡住它的变更验收落地后，它在新快照上不再适用，退回 K 在已验收的内容上解决冲突。等待中的结果不能 `review`。
- **accept**：台账立即记为通过，变更标为「落地中」（`accept` 返回 `landing: true`）。gsdv 在后台重新快照共享目录，把该变更所有 K 的补丁依次应用到临时 index；全部通过后用快照自己的 index 做一次两树 `read-tree -m -u 快照 结果`，写进共享目录的**工作树**：只写这个变更涉及的路径，逐字节；不提交、不动用户的 index，用户未提交的改动保留。快照之后用户又改过的涉及文件会被拒绝而不是覆盖（算冲突）。已经在共享目录里的补丁（`apply -R --check` 通过）跳过，所以重复落地是幂等的。成功后状态为「已进共享目录」，删除该变更的 work 引用，通知依赖它的变更（`block` 的前置在落地完成前仍算未通过），集成在新快照上重建。失败（用户在共享目录改了同一处）时本轮改为 returned，按退回规则回到 K，N 收到一条说明（若已为这一轮勾选 step，取消勾选）。
- **return / amend**：变更的补丁从集成移除，其余待验变更保留。单 K 退回仍回到同一个 K 的新 plan；该 K 正在做别的变更时排在后面。
- **共享目录被用户改动**：不定期轮询。每次集成操作（交付、验收落地、退回、amend、重启后第一次）都重新快照，S 变了就在新 S 上重建；已集成的补丁在新 S 上不再适用时退回对应 K。新 K worktree 和每次切换变更都从最新共享快照检出。
- **重启恢复**：台账保存集成状态（基线快照、头、补丁顺序、上次重建要求的全部交付 `tried`）、每个 K 每个变更交付的基线和提交、落地中标记、待提交的结果队列、每个 K 当前活动的变更。启动后先做启动检查（见“补丁只含本 K 的工作”和“字节精确”的升级修复），再续做落地（幂等），再续做待提交的结果，然后做一次重建核对：内容没变时什么都不做，集成目录被删了就重建。交付的提交和中途保存的工作由 `refs/gsdv-nmk/work/…` 保持可达，K 的 worktree 被回收或停放后也能恢复。
- **启动时的状态行**：启动检查和重启后的第一轮集成工作（落地、提交结果、重建）进行时，M 和 K 都等着；TUI 在 M 标签下一行、打开终端时在终端上方的控制行左侧，GUI 在 M 标签下方，显示正在做什么和进度，例如 `NMK startup · Checking each change's patch · k8 c70 (3/7) · agents wait`。做完即消失。检查期间 M、K 不启动、不切换 worktree，N 照常可用。
- **磁盘**：集成目录一份工作树，位于 NMK 目录下，计入磁盘护栏。补丁和 work 引用只占 git 对象；变更落地后删除它的引用。
- **停放不保护裁决中的 K**：结果已在集成目录，用户验收不依赖 K 的进程和 worktree；退回时从 work 引用恢复 worktree、按原规则启动 K。所以 K 空闲超时照常停放。（回收 worktree 给排队的 K 时仍跳过裁决中的 K，为的是退回时原地复用。）
- 没有私有 worktree 的 K（非 git 工作区、`GSDV_NMK_WORKTREES=0`、节点设了工作目录）直接在共享目录工作，没有集成这一步，验收只记台账；单活动变更的队列照常。
- 升级前的台账：`merges` 里已有的 `merged` 表示早已写进共享目录，不进集成、验收时也不再落地；旧 store 里桌面队列的 `resources` 字段读取时忽略。
- 资源（真实桌面、虚拟桌面、设备）不归 gsdv 管：agent 通过项目根 Makefile 的 `lease-acquire` / `lease-hold` / `lease-release` 申请，见 [资源租约协议](lease-protocol.md)。gsdv 只在停放、熔断、暂停时结束 agent 的整棵进程树（SIGTERM，3s 后 SIGKILL），`lease-hold` 借此释放租约。

## 补丁只含本 K 的工作

不变量：一个变更的补丁只含做这个变更的 K 为它做的改动；任何其他变更（尤其已退回、已撤回的）的内容都不会出现在它的补丁里，也不会因它落地。

第五轮暴露的反例（I-36）：冲突时 gsdv 把集成头（共享快照 + 其他待验变更）合入 K 的 worktree；之后原地退回只把基线改回共享快照，合进来的别人的内容却留在 worktree，成了补丁的一部分。k8 的 c70 就因此带上了已被退回的 c71 plan 2 的证据。

怎么保证：

- **K 的 worktree 只合入共享快照。** 检出、切换、原地退回、新 plan 刷新、冲突退回、落地失败，合入的一律是最新共享快照（只有用户验收过的内容），基线就是合入的那个快照，补丁 = 快照到 K 提交的差异，所以除了快照以外的内容都是 K 自己写的。集成头（含待验变更）从不进入 K 的 worktree。
- **和待验变更重叠不再靠合并解决**，而是等待（见上文 result）：两个都待验的变更改了同一处时，后到的等先到的裁定。先到的退回，后到的原样进集成；先到的落地，后到的在已验收的内容上解决冲突。代价是后到的变更晚一点送验，换来它的补丁不依赖未验收的工作。
- **提交时自检**：每次 `result` 提交后，gsdv 检查这次提交的历史里有没有 gsdv 为其他交付建的集成提交（`<变更> plan <P> by <K>`，经合并的第二个父提交进入）。有就在它包含的最新快照上重建这份工作：内容恰好等于其中某个集成提交版本的路径还原成快照，其余（K 的改动）保留；K 在别人内容上又改过的路径保留原样并退回 K，请它只留自己的部分。原状态留在 `refs/gsdv-nmk/backup/<变更>/<K>/<提交前缀>`。
- **启动检查**（每次启动，在任何 M、K 和集成任务之前）：对每个未验收（或落地中）变更的 K worktree、work 引用和交付做同样的检查和重建。worktree 改到重建后的提交（未提交的改动和进行中的合并一并计入，未跟踪的其他变更文件被清掉，忽略的文件不动），work 引用和交付跟着改，台账事件 `strip_foreign` 记下其他交付、去掉的路径、需要 K 处理的路径和备份引用。交付的补丁内容没变（只是基线从集成提交换成快照）时照常待验；变了（去掉了别人的内容或有需要 K 处理的路径）时，待验收的轮次撤回并退回 K（N 收到说明），落地中的验收改为退回，其余交付退回 K 的队列。M 在下一条 digest 里看到抄送，K 正在做这个变更时也收到同一说明。

狗粮 store 副本上的结果（第六轮）：k8 的 c70 当时已停放（只剩 work 引用和交付），历史里有 6 个其他交付的集成提交（c71 plan 2/3、c78 plan 2/3）。重建后基线从集成提交 `545b160` 换成快照 `8c1c6b6`，补丁仍是 k8 的 88 个路径（87 个 c70 证据 + 侧栏修复脚本），内容逐字节不变；去掉的是 35 个 `acceptance/macos/c71/k3/plan2|plan3/…` 文件（若像 I-36 那样把基线改回快照，补丁会有 123 个路径）。没有需要 K 处理的路径，c70 的待验轮次保留；集成目录在新基线上重建，5 个待验交付全部应用。

## 字节精确

NMK 的快照、K worktree 和集成目录的检出、合并、提交、补丁和落地，是在共享目录、K 和集成目录之间搬运用户工作树的字节，所以结果只取决于字节本身，不受用户 git 配置影响（第五轮 I-29：用户全局 `core.autocrlf=true` 让 worktree 检出成 CRLF，落地又把 CRLF 写回共享目录）。每条 gsdv 的 git 命令都这样运行：

| 会改字节或执行代码的来源 | 处理 |
|---|---|
| 全局 / 系统配置（`core.autocrlf`、`apply.whitespace=fix`、LFS 过滤器、`diff.noprefix`、hooks、gpg 签名…） | 不读：`GIT_CONFIG_GLOBAL=/dev/null`、`GIT_CONFIG_NOSYSTEM=1` |
| 仓库自己的 `.git/config` 里同类设置 | `-c` 覆盖：`core.autocrlf=false`、`core.eol=lf`、`core.safecrlf=false`、`core.hooksPath=/dev/null`、`core.fsmonitor=false`、`commit.gpgSign=false`、`apply.whitespace=nowarn`、`apply.ignoreWhitespace=no`、`merge.renormalize=false`、`merge.ff=true`、`core.quotePath=false`，以及 gsdv 的提交身份 |
| `.gitattributes`（`text`、`eol`、`filter`、`ident`、`working-tree-encoding`），含仓库里的和全局的 | 属性从空树读（`GIT_ATTR_SOURCE`，需 git ≥ 2.40，更老的 git 在 `gsdv.log` 里告警一次）；`core.attributesFile=/dev/null`；`GIT_ATTR_NOSYSTEM=1` |
| gsdv 继承的 `GIT_*` 环境变量（`GIT_DIR`、`GIT_INDEX_FILE`、`GIT_CONFIG_PARAMETERS`…） | 除 `GIT_EXEC_PATH` 外全部去掉；消息用 `LC_ALL=C`，便于识别冲突和磁盘满 |
| 补丁格式（前缀、颜色、外部 diff、textconv） | 用 plumbing `diff-tree -p --binary --full-index --no-textconv --no-ext-diff` |
| 写共享目录的工作树 | 不用 `git apply`（git 2.50 在设了 `GIT_ATTR_SOURCE` 时对工作树 apply 会崩溃），改为两树 `read-tree -m -u` |

保留用户的：仓库的文件系统事实（`git init` 写在 `.git/config` 的 `core.fileMode`、`core.ignorecase`、`core.symlinks`、`core.precomposeunicode`）；全局配置里决定仓库内容和信任的 `core.excludesFile`（快照与用户 `git status` 看到的文件一致）和 `safe.directory`，它们以 `-c` 转交。LFS 文件按工作树里的实际内容进快照，不再经过过滤器。K 自己在 worktree 里跑的 git 仍用用户配置，不受影响。机制由 `tests/e2e/third_party/git_byte_exact.sh` 论证（含不加前缀的对照组）。

**升级修复（一次）**：旧版在用户配置下检出的 K worktree 和集成目录里，LF 文件可能被写成了 CRLF；那时的提交是干净的（`add` 时又转回了 LF），坏的只是工作树文件。台账里没有 `trees_byte_exact` 标记时，gsdv 在启动任何 agent 和集成任务之前（启动检查的第一步，状态行显示进度），在后台检查 `<store 目录>/nmk/<工作区哈希>/` 下的每个 K worktree 和集成目录（期间不建、不删、不切 worktree）：已跟踪、无冲突、不含 NUL 的文件，若 index 里的 blob 没有 CR 而工作树文件有 CRLF，就把每个 CRLF 换成 LF。未改动的文件因此恢复原样，K 未交付的改动（编辑器按文件原有 CRLF 写入）保留内容、改回 LF；blob 本身带 CR 的文件、二进制、未跟踪文件不动。结果写进台账事件 `eol_repair` 和 `gsdv.log`，然后打上标记，以后不再执行。共享目录属于用户，不自动改。

## 环境护栏

- 后台每 `GSDV_NMK_TICK_MS`（默认 5000）检查一次各 NMK 工作区所在卷和 NMK 目录（worktree、各 K 的 `TMPDIR`）所在卷的剩余空间，取较低者，低于 `GSDV_NMK_MIN_FREE_MB`（默认 8192）时自动 `environment_pause`。快照写盘、provider 投递、worktree 和合并的写失败只要是磁盘满，也同样暂停。暂停会停掉该工作区所有 agent 及它们启动的全部进程，恢复由用户在 M 标签确认。
- `halt` 只用于让所有 agent 都无法工作的共享环境故障（磁盘耗尽、共享目录不可写、工具链整体失效）。只挡住某项工作的条件（缺某类测试设备、某个依赖不可用、需要授权）由 K `ask` 或在 `result` 里写明缺口，M `escalate`，见 `k.md`、`m.md`。
- agent 自己 `halt` 时，其他 M、K 立即停，发起者留到本轮结束（provider 报告轮次结束，最长 60s），命令结果因此能进它的记录，随后再停它及它的进程。台账记下暂停时间和被停的 agent；用户恢复后，每个被停的 M、K 恰好收到一次说明：下次启动时写进恢复摘要（仍在运行的直接收到一条消息），内容是“工作区曾于 T 被 X 以原因 Y 暂停，已由用户恢复，不要为此再 halt”。
- **任何暂停都不停 N**（halt、磁盘护栏、写盘失败、用户暂停）。N 只在用户输入时行动、在共享目录里写文档，停它保护不了什么，却会截断用户正在进行的对话（第五轮 I-28：k14 的 halt 截断了正在按用户指令改文档的 N，而那条指令正是处理该故障的）。在线的 N 在当前轮次结束后收到一条 `[NMK workspace paused]`（时间、发起者、原因；暂停期间 submit、amend、accept、return、answer 会被拒）；暂停期间打开的 N 启动时收到同一条。这些 N 记在暂停的 `informed` 里，恢复时各收到一次 `[NMK workspace resumed]`（不含 halt 劝告）。N 的进程和它启动的进程不被结束。
- 结束进程分两步：先 SIGTERM，3s 后只对第一步选中的进程（同一 PID 和标记）及它们期间派生的子进程 SIGKILL。3s 是租约协议要求的宽限，让 `lease-hold` 来得及释放租约。这 3s 内因恢复而启动的新一代 agent 不受影响。
- 用户也可以随时暂停：任一节点的右键菜单（GUI 和 TUI，TUI 画布空白处的菜单也有）里有「暂停工作区」，暂停后同一位置变为「恢复工作区」，等同于在 M 标签确认恢复。
- 没有变更也没有 K 的多余调度器（如误建的 M2）在 TUI 的 M 节点菜单里有「Delete scheduler」；它的需求指派回到 m1。M1 不能删。TUI 菜单只响应菜单框内的左键：点在菜单外（包括菜单右侧同一行）只关闭菜单。
- TUI 画布的键盘只做导航：方向键、Tab、PageUp/PageDown、Home/End、Enter 打开，M 标签上的空格切换标签，没有单字母热键。新建调度器、指派调度、确认恢复和 NMK 设置只在菜单或可点击的控件里（底部提示行右侧的「[NMK Settings]」、暂停时的「[Confirm recovery]」），误打进画布的文字因此不会写台账。画布有焦点时键入文字，底行提示文字被忽略。
- 回复面板在用户输入时自己收起（该 N 的最后一项已登记）后，按键暂停：底行提示面板已收起，之后的按键和粘贴既不进画布也不进上方终端，按 Esc 或点击后恢复。用户自己按 F7 收起时不暂停。
- 每个 agent 进程的环境里有 `GSDV_NMK_PROC=<工作区哈希>/<节点>/<代>`，子进程经 fork/exec、`nohup`、`setsid`、双重 fork 都会继承。停放、熔断、暂停和回收 worktree 时，gsdv 扫描本用户的进程表（macOS 用 libproc + `KERN_PROCARGS2`，Linux 用 `/proc`），结束带该标记的进程及其仍存活的后代（覆盖清空了环境的子进程）：先 SIGTERM，3s 后对仍在的再 SIGKILL。进程组和会话都会被 `setsid` 改掉，环境标记不会，所以选它。gsdv 不管理资源，这就是[资源租约协议](lease-protocol.md)依赖的“gsdv 只杀进程树”。
- 任一 NMK agent 忙时 gsdv 持有一个 `caffeinate -d -i -s -w <gsdv pid>`，全部空闲时释放。桌面、设备等独占资源不归 gsdv：没有桌面队列，agent 用项目 Makefile 的租约入口。

## 日志与台账事件

- 时间基准统一为**带 UTC 偏移的本地时间**，如 `2026-12-02T12:19:50.123+08:00`：`gsdv.log` 每行开头、`events.jsonl` 每行的 `time`、暂停和恢复说明里的时间都用它，对时不用换算；`events.jsonl` 另保留 `at`（Unix 毫秒）用于计算延迟，两者是同一时刻。
- gsdv（GUI、TUI）的日志写到 store 同级的 `gsdv.log`（默认 `~/.gsdv/gsdv.log`），超过 8 MiB 轮转为 `gsdv.log.1`。gsdv 自己的记录默认 `info` 级，依赖库只记 `warn` 以上；`GSDV_LOG=debug|info|warn|error|off` 调整。
- 每个 NMK 工作区的时间线写到 `<store 目录>/nmk/<工作区哈希>/events.jsonl`，一行一个事件，`at` 为毫秒时间戳、`time` 为同一时刻的本地时间，同样按大小轮转。事件包括：`mail`（事件进信箱）、`digest`（合成并交给 provider）、`delivered` / `delivery_failed`、`busy` / `idle`、`start` / `stop`、`cmd`（每条 agent 命令及结果，读命令除外）、`worktree_prepare` / `worktree_ready`（含种子化跳过的路径）/ `worktree_queued` / `worktree_removed` / `worktree_failed`、`merge`（K 的结果提交：`integrated` / `empty` / `conflict` / `markers` / `waiting`，等待后进入集成时再记一条 `integrated` 带 `after: waiting`）、`integration`（集成 worktree 重建：基线、头、补丁、冲突、其中等待的 `waiting`）、`bounce`（已集成的补丁不再适用，退回 K）、`landing` / `land`（验收后写进共享目录）、`merge_failed`、`park`、`breaker`、`reaped`、`pause`（`draining` 为留到本轮结束的发起者）/ `resume`（`notify` 为要收到暂停说明的 agent）、`session_provider`（续接会话的 Provider 与配置不一致）、`manager_deleted`、`eol_repair`（升级修复）、`cancelled`（同批抵消的提问）、`strip_foreign`（从 K 的工作里去掉其他交付的内容）、`notify`（非 step 的 N 通知下层：`notified` 为收到的 N，`not_running` 为没在跑、不补发的 N）、`report`（M 把另一个 step 的缺陷告知那个 step 的 N：`change` 为发现它的变更，`step` 为目标 N，`decision` 为报告 ID，`running` 为当时目标 N 是否在跑）、`source_moved`（第七轮一次性迁移：`moved` 列出每个变更从哪个 N 改到哪个 step 的 N，以及随之改过去的待决问题）、`profile`（K 画像：`change`、`ms`、`rows`，失败时 `error`）。`start` 的 `model_provider` 是进程实际使用的 Provider：没有记录的旧会话先从 rollout 读出再记，空串表示 CLI 默认。`pause` 的 `informed` 是被告知的 N。事件名在代码里是枚举 `NmkEvent`。投递延迟 = `mail` 到 `delivered`，派工延迟 = `cmd submit/dispatch` 到 K 的 `start` / `digest`，K 忙闲 = `busy` 到 `idle`。
- 写入都在后台任务里做，UI drain 只往通道里放一行。

## Provider hook

- NMK 的 Codex 会话以 `-c features.hooks=false` 启动：它的忙闲来自终端标题，会话由 `nmk connect` 绑定，全局 gsdv hook 在这里本来就立即返回。不关掉的话，每次模型请求前后 Codex 都要起一次 `$SHELL -c` 加 gsdv 进程，高负载下就是 `hook timed out after 5s` 的来源。代价是这些会话也不跑用户自己装的 Codex hook。
- Claude 节点的 `--nmk` hook（会话绑定、轮次忙闲）是单向信号：gsdv 收到入队后立即应答，不等 UI drain 处理。

## 命令（新旧对照）

所有角色：`show [CHANGE]`；M 另有 `show --workers CHANGE`（K 画像）。写命令关于变更时一律带 `--plan P`。

| 旧命令 | 新命令 | 说明 |
|---|---|---|
| `list` | `show [CHANGE]` | 只返回调用者自己的切片；每轮 ≤3 次 |
| `send TARGET TEXT` | `tell K TEXT [--change C]` | 只允许 M→自己的 K、K→同一 M 的 K；抄送台账不唤醒 M。K→M、N↔M 自由消息取消 |
| `submit KIND TEXT` | `submit KIND TEXT` | 只作用于提交者自己的节点；development 只由 step 的 N 提交；smoke/research 自动派工。第一轮的 `--node LEAF` 在第七轮删除 |
| — | `notify TEXT` | 仓库 / 项目 / task 的 N：通知后代中在跑的 N 文档已改；step 的 N 调用被拒 |
| `create-k`、`rename-k`、`park-k` | `dispatch … [--to K] [--label] [--provider]` | 新建、改名、恢复随派工完成；停放自动 |
| `dispatch CHANGE WORKER [TEXT] [--plan]` | `dispatch CHANGE TEXT --plan P (--to K \| --new)` | plan 必填；development 必须写 `--to` 或 `--new`（v2 第 4 批），smoke / research 可都不写；K 已有活动变更时进它的队列 |
| `resume-work` | — | 重启时 gsdv 自动接续 |
| `ready-for-review` | `review CHANGE SUMMARY --plan P` | 单 K 证据结果自动送验 |
| M 的 `ask` | `escalate CHANGE QUESTION` | K 的 `ask` 仍是问 M，plan 必填 |
| `wait-for-change` | `block CHANGE REASON [--worker K]` | 生成一条阻塞项，只有用户能解除（[继续] 或 `done`）；原来的 `block CHANGE BLOCKER` 在启动时转成阻塞项 |
| `reserve-resource`、`release-resource RES GRANT`；第一轮的 `dispatch --needs RES`、`release RES` | — | 第四轮删除：资源走项目 Makefile 的租约协议，见 [lease-protocol.md](lease-protocol.md) |
| `report-environment-failure` | `halt REASON` | |
| — | `await CHANGE` | M 登记后结束本轮，结果到达时唤醒 |
| `result … [--plan]` | `result … --plan P [--evidence CHECKLIST]` | |
| — | `report CHANGE STEP TEXT` | M：做 CHANGE 时发现另一个 step 的缺陷，告知那个 step 的 N。STEP 是 6 位 step ID 或 N 的 ID（同一 step ID 出现在多个 task 时要用 N 的 ID）。报告作为待决项（`kind: report`）投给目标 N，离线时它打开后的第一条 digest 补齐；N 的 `answer` 回到 M。CHANGE 自己的 step、非 step 节点、非 M 调用被拒；同一报告重复提交返回原 ID |

Unix socket 协议不变：一次连接一条请求，4 字节大端长度 + `nmk:` + JSON，`command` 的 `op` 为上表命令名（连字符换成下划线，如 `ask_n`），服务端回一行 `{"Ok":…}` 或 `{"Err":"…"}`。

## 改了什么、为什么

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
| I-05、I-10、I-12：资源只有 `desktop` 一种，K 不能自己申请；设备时段靠 M 用自然语言协调 | 删除 gsdv 内置的桌面队列（`--needs`、`release`、10 分钟时间片、授权前唤醒、锁屏探测、台账 `resources`）。资源归项目：K 按需用 Makefile 的 `lease-acquire` / `lease-hold` / `lease-release`（[租约协议](lease-protocol.md)）。gsdv 只结束进程树，宽限从 1.5s 改为协议要求的 3s |
| 第三轮遗留：停放是否保护裁决中的 K | 不保护。结果已在集成目录，验收不依赖 K；退回时从引用恢复 worktree |

第五轮依据同一狗粮（I-28、I-29、I-30 及小点）：

| 诊断 | 改动 |
|---|---|
| I-29：用户全局 `core.autocrlf=true`，K worktree 与集成目录检出成 CRLF，落地把 CRLF 写进共享目录（打包脚本、签名文件因此失败） | NMK 的 git 一律字节精确：不读全局 / 系统配置，`-c` 覆盖仓库配置里的同类项，属性从空树读，去掉继承的 `GIT_*`，补丁用 plumbing，落地改为两树 `read-tree -m -u`；保留 `core.excludesFile`、`safe.directory` 和仓库的文件系统事实。旧树启动时一次性修复（CRLF→LF，保留 K 的改动），见“字节精确” |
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
| 旧台账里 `--node` 提交的未验收变更仍归祖先 N | 工作流首次加载后一次迁移（台账标记 `steps_own_changes`）：未验收、`node` 是 step 且 `source_n` 不是它的变更，`source_n` 改为该 step 的 N、清掉 `node`，未答的待决问题随之改过去，记 `source_moved`。step 的 N 不在线时，按离线 N 上线收 digest 的现有机制拿到交付和问题；在线时立即投 |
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
| 5.3 K 画像随 development 提交附给 M | 已实现，见「K 画像」。上下文余量、case 状态依赖第 3、2 批，显示“未知”；文件集与主干暂按快照模型取，第 1 批后改分支 |
| 5.4 `dispatch --new`、development 必填 `--to` / `--new` | 已实现 |
| 5.4 `show --workers CHANGE` | 已实现，计入每轮 3 次 |
| 5.4 `--to` 另一个 K 为改派（分支随之交接） | v2 已接入改派，原分支包含的提交及未提交编辑随分支移交 |
| 5.5 m.md 派工引导 | 已写：先看在途冲突、再看本 step / 相关模块、上下文高可 `--new`、没有合适接续者才用空闲 K；描述不规定 |
| 6 n.md 引导 | 已写「对话范围」：同一 step 反复多轮、范围扩大、处理别的节点的事时向用户指出并提议拆并列 step 或去对应的 N；非 step 的 N 被要求做 step 级的事时引导去那个 step 的 N；替用户记录决定，不替用户做决定。待确认与 `done` 属第 3 批 |
| 3.2 step 只描述 case | n.md「验证 case」与 gsdv-wf 的 step 正文规则：`### 需要验证如下` / `#### xxx case` / `#### benchmark zzz case 需要达到 qqq`，不写 suite 实现 |

## 共享执行环境不可用时

整个工作区的 NMK 执行暂停：所有 M 和 K 停止，N 照常运行并收到说明，改动工作的命令被拒。M 标签显示工作区级「待确认」和上报者。环境恢复后由用户在 M 确认，M 收到恢复摘要后接续未完成的派工。工作区快照写盘失败时 `show` 返回 `storage_paused: true`，gsdv 每两秒重试保存；写入成功后清除该错误，但执行仍需用户确认。

## 验证

`tests/e2e/third_party/nmk_protocol.sh`（TUI + 私有 tmux + 桩 provider，不开窗口）覆盖恢复摘要（只列未验收、尾句一次、重启在途派工进私有 worktree）、Provider 继承与关闭 Codex hook、批量 digest、`show` 上限、`await`、确定性送验和退回、smoke 路由、K↔K 抄送、去重和两类熔断（含结束脱离的后台进程）、批量派工超过 worktree 上限时排队并按序启动、回收 worktree 时删除 `TMPDIR`、节点菜单暂停 / 恢复工作区、磁盘护栏、事件时间线和 `gsdv.log`。第三轮另覆盖：`halt` 结果回到发起者后它才停、两次恢复都接续有派工的 K 且 M 摘要点名、暂停说明只给被停的 agent 一次、离线 N 打开后一次收到交付和问题且不重复、会话 Provider 记录与 rollout 补记、种子化跳过现场目录和嵌套 target、升级前 worktree 的基线迁移、待验收的 K 不被回收且退回原地复用。第四轮另覆盖：结果进集成目录而不进共享目录、送验带集成路径、验收后写进共享目录、退回只移除该变更而其他待验变更保留、同一 K 的第二个变更排队且上一个交付后才生效（补丁不含上一个变更）、冲突退回时 worktree 合入集成头（第六轮改为只合入共享快照）、共享目录被改后重建时把不再适用的补丁退回对应 K、重启后集成状态保留且验收照常落地、旧 store 的桌面队列字段被忽略、`--needs` 被拒。第五轮另覆盖：隔离 HOME 的全局配置设 `core.autocrlf=true`、`apply.whitespace=fix`、`diff.noprefix`，仓库带 `* text=auto` 和 `eol=crlf` 属性时，K worktree、集成目录、落地后的共享目录与原文件逐字节一致（CRLF 文件、混合行尾、二进制、新增二进制）；升级修复（未改动文件恢复、K 的 CRLF 编辑保留内容改回 LF、blob 带 CR 的文件和二进制不动、集成目录恢复、只执行一次）；M 的 halt 不停不截断正在长轮次中的 N，N 轮次结束后才收到暂停说明、恢复时收到恢复说明、暂停期间 N 的 submit 被拒；同批的提问与撤回都不投；首次启动的 `start` 记 rollout 里的 Provider；journal 的 `time` 与 `at` 一致、`gsdv.log` 用同一格式。第六轮另覆盖：冲突退回时 K 的 worktree 只合入共享快照（不含待验的 feature A），补丁只有自己的文件；和待验变更重叠的结果进入等待、不送验、K 的 worktree 没有对方的文件，对方被退回后它进入集成并送验、补丁只有自己的文件，验收后被退回的那个变更的文件不落地；amend 后重派同一 K 时 worktree 原地合入共享目录新加的 `Makefile` 并保留 K 的改动；重启时一份被旧 gsdv 污染的交付（合入了集成头、又改了别人的文件）被重建：自己的文件和被改的别人文件保留并报告、其他交付的文件去掉、备份引用指向原提交、交付退回 K；重启时状态行显示启动检查、期间 M 不启动、结束后状态行消失。第七轮另起一个独立的 gsdv（自带 workflow 与旧台账，`NMK_PROTOCOL_ONLY=round7` 可单独运行）覆盖：旧 store 中 `--node` 提交的未验收变更和它的未答问题迁到 step 的 N（已验收的、`node` 不是 step 的、已答的问题不动，只迁一次），step 的 N 打开后第一条 digest 收到交付和问题、项目 N 的 `show` 不再列出它；task N 提交 development 被拒、提交 smoke 成功；step N 提交 development 成功，M 派工、K 交付后交付回到 step N；`--node` 被拒；项目 N 的 `notify` 只投给后代中在跑的 N（task N、一个 step N），不投不在跑的 step N、在跑的仓库 N 和另一个项目的 N，被通知列表与之一致，那个 step N 之后打开也不补发；step N 调 `notify` 被拒；`notify`、`source_moved` 事件。第八轮在同一个独立 gsdv 里另覆盖：M 用 step ID 把 keyboard 变更中发现的缺陷报告给不在跑的 mouse step 的 N；K 调用、变更自己的 step、项目 ID、task N 都被拒，重复报告返回原 ID，台账记 `kind: report`，变更的 K 不变，keyboard N 收不到，记 `report` 事件；mouse N 打开后第一条 digest 收到一次，`show` 列出 `kind: report`，它提交自己的修复变更并 `answer`，答复带原报告回到 M。第九轮（v2 第 4 批）在同一个独立 gsdv 里另覆盖：development 提交给 M 的 digest 带 K 画像（还没有 K 时写明）；不带 `--to` / `--new` 的 development 派工、`--to` 与 `--new` 同时给、过期 plan 的 `--new` 都被拒且不留下 K；task N 的 smoke 仍由 gsdv 直接派工、不进 M；step 正文写明 `src/keys/`，7 个 `--new` 的 K 做 mouse 修复，其中 k2 改 keyboard 变更改过的 `keys.txt`、k3 在 `src/keys/` 下加文件，再提交 keyboard 的第二个变更：画像恰好 6 行 K 加“另有 2 个 K 未列出”，做过本 step 的 k1 排第一，k2、k3 按重合排其后并显示重合目录与同 task 变更，在途冲突列出 mouse 修复（只列 k2 k3）与 keyboard 变更（k1），上下文与 case 状态为“未知”，记 `profile` 事件；`show --workers` 返回同一排序，N 调用被拒。`git_byte_exact.sh` 论证 git 机制本身（含对照组）。`tui_nmk_menu.sh` 覆盖各排 K 的左右键、菜单外点击不触发菜单项、删除多余调度器；第八轮另覆盖：暂停中的画布上光标在需求行时键入“Remember marjie and macOS”再回车，不新建调度器、不改指派、不确认恢复，并提示文字被忽略；上方开着仓库 N 的终端、下方回复面板因 N 登记答复而收起时显示提示，之后键入的文字和回车不进上方终端也不写台账，Esc 后提示消失、输入回到上方终端（桩 provider 像真实 CLI 一样进入字符模式并记录收到的字节）。`nmk_storage_failure.sh` 的恢复确认改为点击「[Confirm recovery]」，并验证键入 `r` 不会确认恢复。`nmk_storage_failure.sh` 覆盖写盘失败暂停、自动接续与停放、投递失败熔断和 `halt`。
