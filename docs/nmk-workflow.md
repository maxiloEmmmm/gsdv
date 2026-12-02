# N:M:K 文档优先工作流

在工作区中用 `F8` 或工作区右键菜单切换到 N:M:K。展开需求树，点对应的 N 打开它的原生 Agent 终端。需求以 workspace 中的 `gsdv-spec` 文档为准。

## Workflow 树和调度标签

GUI 与 TUI 都沿用 Workflow 的文档层级。TUI 按 Repo、Project、Task、Step 分列，点一行查看下一层，按 Enter 或点选中行末尾的 ↵ 打开 Agent。选择 M 标签可以查看它的 K，点击标签内的终端入口打开 M 会话。需求行在归属其他 M 时显示标记。

K 的每行数量随右侧区域宽度调整。打开 Agent 后，右侧显示原生终端，按 F7 返回浏览。N、M、K 各自显示运行状态，节点右键沿用 Agent 操作。

TUI 有待确认的决定或待验收的交付时，Workflow 和当前 Agent 或 M/K 显示在上半屏。下半屏左侧每个来源 N 一条标签，标出待回复总数。点击标签打开该 N 的原生终端。顶部先按编号显示待答问题，问题答完后显示待验收的变更和轮次。追问或先跑 smoke 时保留当前问题。N 登记回复或验收结论后，下方立即显示该 N 的下一项。F7 可收起终端，标签仍可重开。所有 N 的待回复处理完后，工作区恢复全高。

「NMK 设置」可以为 N、M、K 分别选择默认 Agent，以及各角色的 Codex 和 Claude 模型。角色 Agent 默认继承工作区。Codex 默认给 N、M 用 `gpt-6.2-astra`，给 K 用 `gpt-6.2-sol`。Claude 默认用 `opus-5.5`。所有节点固定 `high`，Codex 固定开启 Fast。

Codex Provider 在单个节点的右键菜单中设置。留空时依次继承：NMK 设置里保存的值、工作区 Agent 的 Provider（工作区 Agent 也是 Codex 时）、gsdv 启动配置。Claude 节点没有单独的 Provider，跟随工作区 Agent 的 Claude Provider 配置（工作区 Agent 也是 Claude 时）。切换 Provider 只重启该节点，切回时可继续该节点在原 Provider 的会话。保存角色设置后，M 重新检查当前派工并恢复未完成的 K。

台账为每个会话记下它建立时的 Provider（`session_providers`，空串表示 CLI 默认）。续接已有会话一律用这个 Provider，新会话才按上面的继承链取值；两者不一致时写台账事件 `session_provider` 并弹出提示。没有记录的旧 Codex 会话，启动前从它的 rollout（`session_meta.model_provider`）读出 Provider 并补记。当前打开的 N 会重新挂载，其他 N 仍按需启动。

## 角色分工

用户是架构师，只在 N 中讨论文档、决定架构。多条需求线并行：

- **N**：和用户讨论一个节点的目标、行为和验收，先写文档再提交；展示交付，登记通过或退回；回答待决问题。出现第二个可独立开发的子范围、或 smoke 只覆盖部分验收时，N 提议拆子 step。step 正文是行为规格，验收证据写到 `acceptance/<task>.<step>.md`。互不依赖的叶子一次全部提交（父 N 用 `--node LEAF`）。
- **M**：拆分 development 工作包、裁决跨 K 接口、回答 K 的执行问题、决定哪些问题送回 N。
- **K**：在自己的 worktree 里开发和测试，带证据清单交付；需求细节可直接问来源 N（`ask-n`），其他问 M。

机械调度由 gsdv 确定性完成，见下表。角色细则在 [gsdv-wf-view](../assets/skills/gsdv-wf-view/SKILL.md)（`n.md`、`m.md`、`k.md` 按角色注入），文档规范在 [gsdv-wf](../assets/skills/gsdv-wf/SKILL.md)。

## 投递与唤醒

- 每个 agent 有一个 gsdv 侧信箱。事件先进信箱，agent 空闲且会话已注册时，gsdv 把全部待投事件合成**一条** `[NMK digest for ID · N events]`，一轮一条。300ms 内到达的事件合并；投递后 2s 内视为忙。
- M 的 digest 附 `Ledger delta`（自上一条 digest 以来变化的变更行）和 K 之间的抄送。
- 投递前丢弃过期事件：所属变更已验收或 plan 已变。
- 同一 agent 的同一条消息（内容哈希）最多投递一次，已投递哈希持久化在台账（每 agent 最近 256 条）。同一消息重复超过 2 次、同一批投递失败超过 2 次、或 agent 在没有新输入时连续开始超过 3 轮（provider 复读），都会触发熔断：标记 `unhealthy`、停进程、通知 M。只有用户在节点菜单 Start/Restart 能解除。
- 命令立即返回，不等 provider 确认（`queued: true`）。台账是唯一事实。
- `show` 每轮最多 3 次。轮次以 provider 的忙闲信号和每次 digest 投递为界。

N 按需启动，离线时到达的交付和待决问题不进信箱。N 启动（或恢复会话）后，第一个空闲点收到一条 digest，列出当时所有待验交付和待答问题。每项的文本与在线投递时相同，按同一内容哈希去重：已投过的不再投，重启 N 也不会重复。

| 谁 | 会唤醒 | 不会唤醒 |
|---|---|---|
| M | N 提交 development、amend、多 K 结果到齐、`await` 的结果、K 的 `ask`、退回时该轮有多个 K、前置变更验收、熔断、合并失败 | smoke/research 提交、单 K 证据结果、单 K 退回、K 之间 `tell`、`progress`、验收通过 |
| K | 派工、`tell`、答复、资源授权和租约提醒、合并冲突 | 其他 K 的工作 |
| N | 交付、待决问题、问题撤回（离线时不投，见下） | — |

## 确定性调度

| 事件 | gsdv 的处理 |
|---|---|
| N 提交 smoke / research | 派给最近在同一叶子交付过且空闲的 K；否则空闲 K（运行中优先于停放）；否则新建 K |
| M `dispatch` 不带 `--to` | 同上规则；停放的 K 自动恢复并按 `--label` 改名 |
| 单 K 结果带完整证据清单（至少一项 `- [x]`，没有 `- [ ]`） | 合并成功后直接生成验收轮次送来源 N |
| 多 K | 当前 plan 的结果全部到齐后唤醒 M 汇总 |
| 用户退回，该轮只有一个 K | 同一个 K 新 plan，用户原话原样转交 |
| K 空闲超过 `GSDV_NMK_PARK_AFTER_SECS`（默认 1200） | 停放：结束它启动的全部进程，删除 worktree、构建缓存和 `TMPDIR` |
| 派工 `--needs desktop` | 排入桌面队列；授权前用 `caffeinate -u -t 1` 唤醒显示器；锁屏且唤醒失败时冻结，解锁后授权；每段租约 600s（`GSDV_NMK_DESKTOP_LEASE_SECS`），有人等待时提醒，再过 120s 宽限移到队尾 |
| 重启、每次恢复工作区、保存角色设置 | provider 队列中的 gsdv 信封全部删除（保留用户输入）；M 收到一条恢复摘要（只列未验收的变更，下一条 digest 的台账增量从摘要算起），并写明 gsdv 接续哪些 K、哪些不接续及原因（被熔断、被用户停止、等前置变更）；接续的 K 先拿到私有 worktree（受上限约束），再启动并各收到一条恢复摘要。M 每次重启都会按同一判定接续 K，所以摘要与实际一致 |

M 保留：拆 K 工作包、跨 K 接口裁决、回答 `ask`、判断哪些问题送 N、多 K 汇总。

## 每个 K 一个 worktree

工作区是 git 仓库时（`GSDV_NMK_WORKTREES=0` 可关闭），派工前 gsdv 用临时 index 为共享目录的当前工作树（含未提交和未跟踪、不含忽略文件）生成快照提交，不动用户的 HEAD 和 index。快照之间串成链，引用保存在 `refs/gsdv-nmk/snapshot`。

- K 的 worktree 位于 `<store 目录>/nmk/<工作区哈希>/worktrees/kN`（默认 `~/.gsdv/nmk/…`），分离 HEAD，不建分支。K 的进程在其中启动，`CARGO_TARGET_DIR` 指向同级 `build/kN`，各 K 互不争锁；`TMPDIR` 指向同级 `tmp/kN`。
- 新建缓存时，macOS 上用 `cp -cRp`（APFS clone，保留 mtime，避免全量重编）把共享目录（或仓库根）`target/` 里的 cargo 产物逐个种子化：`debug/`、`release/`、直接含 `.fingerprint` 的自定义 profile 目录、`<triple>/`（名字是 rustc 三元组形态，首段是架构名如 `x86_64`、`aarch64`、`wasm32`，且其下有含 `.fingerprint` 或 `deps` 的 profile 目录），以及 `CACHEDIR.TAG`、`.rustc_info.json`。`doc/`、K 放进 `target/` 的现场和证据目录、K 自建的嵌套 `CARGO_TARGET_DIR`（如 `c47-k12-cargo/`，结构像三元组目录但名字不是）都不克隆。某个条目克隆失败时拆成子条目重试，挂载点（跨设备）和读不了的目录只丢它自己。完成后 K 才启动。跳过的路径写进日志和台账事件，并作为抄送出现在 M 的下一条 digest、作为一条消息给该 K。非 macOS 用空目录。
- K `result` 时 gsdv 提交 worktree，按结果到达顺序逐个合入：`git apply --check` 通过才写入共享目录。合入（或没有改动）后，该 K 的基线前移到这次提交，下一次 `result` 只带新改动；同一个 K 先后交两个变更不会因为自己上次合入的文件冲突。升级前就存在的 worktree 基线可能还停在派工快照：合并前若基线之后有 gsdv 为该 K 提交的 `<变更> plan <P> by <K>`，且台账记着该变更对这个 K 已合入（或无改动），基线先前移到其中最新的一个（只看基线的后代，冲突合并后的旧提交不算）。冲突时把最新快照合并进该 K 的 worktree，清掉结果并把冲突退回该 K；留有冲突标记的结果不会合入。
- 给已有 worktree 的 K 派新工作时，若它手里还有别的未完成派工，worktree 不重置（重置会丢掉未提交的工作）。
- 同时存在的 worktree 上限 `GSDV_NMK_MAX_WORKTREES`（默认 6），准备中的也计入，一批派工不能越过。超限时回收一个空闲 K 的 worktree：没有未完成派工、没在合并、没在忙，结果不在裁决中（待验收，或该 plan 的 K 都已交付、正等 M 处理；还在等同 plan 其他 K 的结果不算，否则排队的 K 永远等不到），运行中的还要空闲满 `GSDV_NMK_EVICT_IDLE_SECS`（默认 120）。先选没在运行的，再选空闲最久的。回收时停掉该 K 及它启动的进程，删除 worktree、构建缓存和 `TMPDIR`。用户退回给同一个 K 时，它的 worktree 原地重置到最新共享状态，不排队、不重启。没有可回收的就排队：该 K 不启动（也不会在共享目录启动），状态显示排队位置；有 K 空出来时按派工顺序依次分配。K 停放时同样删除其 worktree、构建缓存和 `TMPDIR`。

## 环境护栏

- 后台每 `GSDV_NMK_TICK_MS`（默认 5000）检查一次各 NMK 工作区所在卷和 NMK 目录（worktree、构建缓存、各 K 的 `TMPDIR`）所在卷的剩余空间，取较低者，低于 `GSDV_NMK_MIN_FREE_MB`（默认 8192）时自动 `environment_pause`。快照写盘、provider 投递、worktree 和合并的写失败只要是磁盘满，也同样暂停。暂停会停掉该工作区所有 agent 及它们启动的全部进程，恢复由用户在 M 标签确认。
- agent 自己 `halt` 时，其他 agent 立即停，发起者留到本轮结束（provider 报告轮次结束，最长 60s），命令结果因此能进它的记录，随后再停它及它的进程。台账记下暂停时间和被停的 agent；用户恢复后，每个被停的 M、K 恰好收到一次说明：下次启动时写进恢复摘要（仍在运行的直接收到一条消息），内容是“工作区曾于 T 被 X 以原因 Y 暂停，已由用户恢复，不要为此再 halt”。
- 结束进程分两步：先 SIGTERM，1.5s 后只对第一步选中的进程（同一 PID 和标记）及它们期间派生的子进程 SIGKILL。这 1.5s 内因恢复而启动的新一代 agent 不受影响。
- 用户也可以随时暂停：任一节点的右键菜单（GUI 和 TUI，TUI 画布空白处的菜单也有）里有「暂停工作区」，暂停后同一位置变为「恢复工作区」，等同于在 M 标签确认恢复。
- 没有变更也没有 K 的多余调度器（如误建的 M2）在 TUI 的 M 节点菜单里有「Delete scheduler」；它的需求指派回到 m1。M1 不能删。TUI 菜单只响应菜单框内的左键：点在菜单外（包括菜单右侧同一行）只关闭菜单。
- 每个 agent 进程的环境里有 `GSDV_NMK_PROC=<工作区哈希>/<节点>/<代>`，子进程经 fork/exec、`nohup`、`setsid`、双重 fork 都会继承。停放、熔断、暂停和回收 worktree 时，gsdv 扫描本用户的进程表（macOS 用 libproc + `KERN_PROCARGS2`，Linux 用 `/proc`），结束带该标记的进程及其仍存活的后代（覆盖清空了环境的子进程）：先 SIGTERM，1.5s 后对仍在的再 SIGKILL。进程组和会话都会被 `setsid` 改掉，环境标记不会，所以选它。
- 任一 NMK agent 忙时 gsdv 持有一个 `caffeinate -d -i -s -w <gsdv pid>`，全部空闲时释放。

## 日志与台账事件

- gsdv（GUI、TUI）的日志写到 store 同级的 `gsdv.log`（默认 `~/.gsdv/gsdv.log`），超过 8 MiB 轮转为 `gsdv.log.1`。gsdv 自己的记录默认 `info` 级，依赖库只记 `warn` 以上；`GSDV_LOG=debug|info|warn|error|off` 调整。
- 每个 NMK 工作区的时间线写到 `<store 目录>/nmk/<工作区哈希>/events.jsonl`，一行一个事件，`at` 为毫秒时间戳，同样按大小轮转。事件包括：`mail`（事件进信箱）、`digest`（合成并交给 provider）、`delivered` / `delivery_failed`、`busy` / `idle`、`start` / `stop`、`cmd`（每条 agent 命令及结果，读命令除外）、`worktree_prepare` / `worktree_ready`（含种子化跳过的路径）/ `worktree_queued` / `worktree_removed` / `worktree_failed`、`merge`、`park`、`breaker`、`reaped`、`pause`（`draining` 为留到本轮结束的发起者）/ `resume`（`notify` 为要收到暂停说明的 agent）、`session_provider`（续接会话的 Provider 与配置不一致）、`manager_deleted`。投递延迟 = `mail` 到 `delivered`，派工延迟 = `cmd submit/dispatch` 到 K 的 `start` / `digest`，K 忙闲 = `busy` 到 `idle`。
- 写入都在后台任务里做，UI drain 只往通道里放一行。

## Provider hook

- NMK 的 Codex 会话以 `-c features.hooks=false` 启动：它的忙闲来自终端标题，会话由 `nmk connect` 绑定，全局 gsdv hook 在这里本来就立即返回。不关掉的话，每次模型请求前后 Codex 都要起一次 `$SHELL -c` 加 gsdv 进程，高负载下就是 `hook timed out after 5s` 的来源。代价是这些会话也不跑用户自己装的 Codex hook。
- Claude 节点的 `--nmk` hook（会话绑定、轮次忙闲）是单向信号：gsdv 收到入队后立即应答，不等 UI drain 处理。

## 命令（新旧对照）

所有角色：`show [CHANGE]`。写命令关于变更时一律带 `--plan P`。

| 旧命令 | 新命令 | 说明 |
|---|---|---|
| `list` | `show [CHANGE]` | 只返回调用者自己的切片；每轮 ≤3 次 |
| `send TARGET TEXT` | `tell K TEXT [--change C]` | 只允许 M→自己的 K、K→同一 M 的 K；抄送台账不唤醒 M。K→M、N↔M 自由消息取消 |
| `submit KIND TEXT` | `submit KIND TEXT [--node LEAF]` | 父 N 可为后代叶子提交；smoke/research 自动派工 |
| `create-k`、`rename-k`、`park-k` | `dispatch … [--to K] [--label] [--provider]` | 新建、改名、恢复随派工完成；停放自动 |
| `dispatch CHANGE WORKER [TEXT] [--plan]` | `dispatch CHANGE TEXT --plan P [--to K] [--needs desktop]` | plan 必填 |
| `resume-work` | — | 重启时 gsdv 自动接续 |
| `ready-for-review` | `review CHANGE SUMMARY --plan P` | 单 K 证据结果自动送验 |
| M 的 `ask` | `escalate CHANGE QUESTION` | K 的 `ask` 仍是问 M，plan 必填 |
| `wait-for-change` | `block CHANGE BLOCKER [--worker K]` | |
| `reserve-resource`、`release-resource RES GRANT` | `dispatch --needs RES`、`release RES [--holder K]` | 队列自动；不再需要 grant ID |
| `report-environment-failure` | `halt REASON` | |
| — | `await CHANGE` | M 登记后结束本轮，结果到达时唤醒 |
| `result … [--plan]` | `result … --plan P [--evidence CHECKLIST]` | |

Unix socket 协议不变：一次连接一条请求，4 字节大端长度 + `nmk:` + JSON，`command` 的 `op` 为上表命令名（连字符换成下划线，如 `ask_n`），服务端回一行 `{"Ok":…}` 或 `{"Err":"…"}`。

## 改了什么、为什么

依据 me-nsh 实例诊断（11-29 至 12-01）：

| 诊断 | 数字 | 改动 |
|---|---|---|
| 磁盘写满后队首消息被反复投递，无熔断 | 约 7.4h 有效 K=0；k1 同一消息 1557 次，M 1593 次；`report-environment-failure` 0 次 | 磁盘阈值自动暂停；按哈希去重；重复/复读/投递失败熔断 |
| M 是串行中继，一轮一条消息且轮内轮询 | 2197 个 M 轮每轮 1 条、合并 0 次；K→M 排队 p50 14min；轮内轮询最长 3.1h | 信箱合并成一条 digest 并附台账增量；`await`；`show` 每轮 ≤3 |
| K 间协作靠 M 转发，k1 集中合入共享目录 | K→M send 574（其中“请转 kX” 72）；K 22% 时间在协调 | K↔K `tell` 抄送不唤醒 M；取消 K→M 自由消息；`progress` 静默；每 K worktree + 确定性合并队列 |
| 全局“伪代码须确认”规则被逐条上送用户 | 17 条 M 问题中 8 条是调用链审定；`ask-n` 0 次 | 确认映射写进 gsdv-wf-view：架构/分层→用户，算法/性能→M，其余 K 自决；给出 `ask-n` 正反例 |
| N 不拆 step，smoke 只覆盖部分验收，串行提交 | 叶子勾选 4/15 而变更验收 67/68；证据占 step 文档 29–77% | N 拆分条件、规格与 `acceptance/` 分离、`--node` 并行提交 |
| 锁屏、宿主休眠 | K 等桌面约 15.5h；宿主休眠 16:52–19:17 | 忙时持有 `caffeinate -d -i`；派工自动排桌面队列；授权前唤醒显示器；10 分钟租约 |
| 重启后积压逐条重放 | m1-recovery 64 条，每条 80–100s，排空 1.5–2.8h | 删除 provider 中的旧信封，每个 agent 一条恢复摘要，K 自动接续 |
| 机械决策占用 M | smoke/research 派工、送验、退回重派由 M 逐条处理 | 见“确定性调度” |

第二轮依据 me-nsh 狗粮（12-02，见狗粮记录 I-03…I-19）：

| 诊断 | 数字 | 改动 |
|---|---|---|
| 同一 K 第二次 `result` 必定假冲突 | 冲突退回 2 次，真实冲突 0 | 合入后基线前移到合入的提交 |
| worktree 上限不生效 | 上限 3，实际 7 | 准备中的计入上限；超限排队，空出后按序启动 |
| 构建缓存种子全空，K 改回共享 `target/` | 7 个 `build/kN` 均 0B；挂载点让整个种子失败 | 逐条目克隆含 `<triple>/`，跳过挂载点；跳过的对 K 和 M 可见 |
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
| 预热克隆了 113 个现场目录，71s | 只克隆 cargo 产物 |
| 升级前的 worktree 第二次 `result` 仍假冲突 | 合并前按台账迁移基线 |
| 交结果后立即被回收，M 再派时排队重建 | 裁决中不回收；最短空闲时间；优先空闲最久的；退回同一 K 原地重置 |

## 共享执行环境不可用时

整个工作区的 NMK 执行暂停：所有 agent 停止，新命令被拒。M 标签显示工作区级「待确认」和上报者。环境恢复后由用户在 M 确认，M 收到恢复摘要后接续未完成的派工。工作区快照写盘失败时 `show` 返回 `storage_paused: true`，gsdv 每两秒重试保存；写入成功后清除该错误，但执行仍需用户确认。

## 验证

`tests/e2e/third_party/nmk_protocol.sh`（TUI + 私有 tmux + 桩 provider，不开窗口）覆盖恢复摘要（只列未验收、尾句一次、重启在途派工进私有 worktree）、Provider 继承与关闭 Codex hook、批量 digest、`show` 上限、`await`、构建缓存种子化（triple 目录、跳过读不了的目录并通知 K 和 M）、确定性送验和退回、smoke 路由、K↔K 抄送、worktree 合并与冲突退回、去重和两类熔断（含结束脱离的后台进程）、批量派工超过 worktree 上限时排队并按序启动、同一 K 连续两次 `result` 都干净合入、回收 worktree 时删除 `TMPDIR`、节点菜单暂停 / 恢复工作区、磁盘护栏、事件时间线和 `gsdv.log`。第三轮另覆盖：`halt` 结果回到发起者后它才停、两次恢复都接续有派工的 K 且 M 摘要点名、暂停说明只给被停的 agent 一次、离线 N 打开后一次收到交付和问题且不重复、会话 Provider 记录与 rollout 补记、种子化跳过现场目录和嵌套 target、升级前 worktree 的基线迁移、待验收的 K 不被回收且退回原地复用。`tui_nmk_menu.sh` 覆盖各排 K 的左右键、菜单外点击不触发菜单项、删除多余调度器。`nmk_storage_failure.sh` 覆盖写盘失败暂停、自动接续与停放、投递失败熔断和 `halt`。
