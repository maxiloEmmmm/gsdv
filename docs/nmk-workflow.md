# N:M:K 文档优先工作流

在工作区中用 `F8` 或工作区右键菜单切换到 N:M:K。展开需求树，点对应的 N 打开它的原生 Agent 终端。需求以 workspace 中的 `gsdv-spec` 文档为准。

## Workflow 树和调度标签

GUI 与 TUI 都沿用 Workflow 的文档层级。TUI 按 Repo、Project、Task、Step 分列，点一行查看下一层，按 Enter 或点选中行末尾的 ↵ 打开 Agent。选择 M 标签可以查看它的 K，点击标签内的终端入口打开 M 会话。需求行在归属其他 M 时显示标记。

K 的每行数量随右侧区域宽度调整。打开 Agent 后，右侧显示原生终端，按 F7 返回浏览。N、M、K 各自显示运行状态，节点右键沿用 Agent 操作。

TUI 有待确认的决定或待验收的交付时，Workflow 和当前 Agent 或 M/K 显示在上半屏。下半屏左侧每个来源 N 一条标签，标出待回复总数。点击标签打开该 N 的原生终端。顶部先按编号显示待答问题，问题答完后显示待验收的变更和轮次。追问或先跑 smoke 时保留当前问题。N 登记回复或验收结论后，下方立即显示该 N 的下一项。F7 可收起终端，标签仍可重开。所有 N 的待回复处理完后，工作区恢复全高。

「NMK 设置」可以为 N、M、K 分别选择默认 Agent，以及各角色的 Codex 和 Claude 模型。角色 Agent 默认继承工作区。Codex 默认给 N、M 用 `gpt-6.2-astra`，给 K 用 `gpt-6.2-sol`。Claude 默认用 `opus-5.5`。所有节点固定 `high`，Codex 固定开启 Fast。

Codex Provider 在单个节点的右键菜单中设置。留空时继承旧工作区已保存的值或 gsdv 启动配置。切换 Provider 只重启该节点，切回时可继续该节点在原 Provider 的会话。保存角色设置后，M 重新检查当前派工并恢复未完成的 K。当前打开的 N 会重新挂载，其他 N 仍按需启动。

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

| 谁 | 会唤醒 | 不会唤醒 |
|---|---|---|
| M | N 提交 development、amend、多 K 结果到齐、`await` 的结果、K 的 `ask`、退回时该轮有多个 K、前置变更验收、熔断、合并失败 | smoke/research 提交、单 K 证据结果、单 K 退回、K 之间 `tell`、`progress`、验收通过 |
| K | 派工、`tell`、答复、资源授权和租约提醒、合并冲突 | 其他 K 的工作 |
| N | 交付、待决问题、问题撤回 | — |

## 确定性调度

| 事件 | gsdv 的处理 |
|---|---|
| N 提交 smoke / research | 派给最近在同一叶子交付过且空闲的 K；否则空闲 K（运行中优先于停放）；否则新建 K |
| M `dispatch` 不带 `--to` | 同上规则；停放的 K 自动恢复并按 `--label` 改名 |
| 单 K 结果带完整证据清单（至少一项 `- [x]`，没有 `- [ ]`） | 合并成功后直接生成验收轮次送来源 N |
| 多 K | 当前 plan 的结果全部到齐后唤醒 M 汇总 |
| 用户退回，该轮只有一个 K | 同一个 K 新 plan，用户原话原样转交 |
| K 空闲超过 `GSDV_NMK_PARK_AFTER_SECS`（默认 1200） | 停放，删除 worktree 和构建缓存 |
| 派工 `--needs desktop` | 排入桌面队列；授权前用 `caffeinate -u -t 1` 唤醒显示器；锁屏且唤醒失败时冻结，解锁后授权；每段租约 600s（`GSDV_NMK_DESKTOP_LEASE_SECS`），有人等待时提醒，再过 120s 宽限移到队尾 |
| 重启 | provider 队列中的 gsdv 信封全部删除（保留用户输入）；M 收到一条恢复摘要；有未完成派工的 K 自动启动并各收到一条恢复摘要 |

M 保留：拆 K 工作包、跨 K 接口裁决、回答 `ask`、判断哪些问题送 N、多 K 汇总。

## 每个 K 一个 worktree

工作区是 git 仓库时（`GSDV_NMK_WORKTREES=0` 可关闭），派工前 gsdv 用临时 index 为共享目录的当前工作树（含未提交和未跟踪、不含忽略文件）生成快照提交，不动用户的 HEAD 和 index。快照之间串成链，引用保存在 `refs/gsdv-nmk/snapshot`。

- K 的 worktree 位于 `<store 目录>/nmk/<工作区哈希>/worktrees/kN`（默认 `~/.gsdv/nmk/…`），分离 HEAD，不建分支。K 的进程在其中启动，`CARGO_TARGET_DIR` 指向同级 `build/kN`，各 K 互不争锁。新建缓存时，macOS 上先用 `cp -cRp` 把共享目录（或仓库根）`target/` 下已有的 `debug/`、`release/` 以 APFS clone 种子化（保留 mtime，避免全量重编），完成后 K 才启动；失败或非 macOS 时用空目录。
- K `result` 时 gsdv 提交 worktree，按结果到达顺序逐个合入：`git apply --check` 通过才写入共享目录。冲突时把最新快照合并进该 K 的 worktree，清掉结果并把冲突退回该 K；留有冲突标记的结果不会合入。
- 同时存在的 worktree 上限 `GSDV_NMK_MAX_WORKTREES`（默认 6）。超限时回收空闲 K 的 worktree，都在忙时该 K 用共享目录。K 停放时删除其 worktree 和构建缓存。

## 环境护栏

- 后台每 `GSDV_NMK_TICK_MS`（默认 5000）检查一次各 NMK 工作区所在卷的剩余空间，低于 `GSDV_NMK_MIN_FREE_MB`（默认 8192）时自动 `environment_pause`。快照写盘、provider 投递、worktree 和合并的写失败只要是磁盘满，也同样暂停。暂停会停掉该工作区所有 agent，恢复由用户在 M 标签确认。
- 任一 NMK agent 忙时 gsdv 持有一个 `caffeinate -d -i -s -w <gsdv pid>`，全部空闲时释放。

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

## 共享执行环境不可用时

整个工作区的 NMK 执行暂停：所有 agent 停止，新命令被拒。M 标签显示工作区级「待确认」和上报者。环境恢复后由用户在 M 确认，M 收到恢复摘要后接续未完成的派工。工作区快照写盘失败时 `show` 返回 `storage_paused: true`，gsdv 每两秒重试保存；写入成功后清除该错误，但执行仍需用户确认。

## 验证

`tests/e2e/third_party/nmk_protocol.sh`（TUI + 私有 tmux + 桩 provider，不开窗口）覆盖恢复摘要、批量 digest、`show` 上限、`await`、确定性送验和退回、smoke 路由、K↔K 抄送、worktree 合并与冲突退回、去重和两类熔断、磁盘护栏。`nmk_storage_failure.sh` 覆盖写盘失败暂停、自动接续与停放、投递失败熔断和 `halt`。
