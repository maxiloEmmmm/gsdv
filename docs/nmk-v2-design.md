# NMK v2 设计

状态：方案已定（第 1 节），待按第 7 节分批实施。现行协议见 [nmk-workflow.md](nmk-workflow.md)，本文只写 v2 的改动。问题编号 I-xx 指狗粮记录 `~/.cache/gsdv-work/nmk-drive/issues.md`，“诊断”指 `~/.cache/gsdv-work/nmk-diag/report.md`。

## 0. 速览

| 方向 | 现在 | v2 |
|---|---|---|
| 关键规则（第 2 节） | 写在 skill 里，靠 LLM 自觉；八轮狗粮反复违反 | 文档写入、勾选、证据、跨 step 修复各只有一条 gsdv 命令通路，命令里校验；N 的验收、修订、回答先成为待确认项，用户在对话里输入 `done` 才发出 |
| 验收（第 3 节） | K 自报证据清单，N 常亲自复验 | step 文档写 case，K 在项目里实现 suite，gsdv 在本机按 my_ci 约定运行 `make qa-run`，结果是唯一门槛与证据 |
| 合并（第 4 节） | 快照提交链 + 补丁 + 两树写工作树，外加 strip_foreign、eol 修复、基线迁移 | 每个变更一条分支，验收后压成一个提交进主干；旧机制整体删除 |
| 派工（第 5 节） | M 只凭台账文字派工 | development 仍由 M 派；gsdv 附 K 画像，M 必须写明派给谁 |
| N 会话（第 6 节） | 单个 N 处理整个项目，上下文耗尽（I-35） | 不加机制；n.md 引导 N 发现“用错 N”或“step 该拆”时向用户提出 |

---

## 1. 已定结论

| 编号 | 问题 | 结论 | 来源 |
|---|---|---|---|
| A | 合并模型与兼容 | git 原生合并，不兜底。没有 git、没有正常提交、没有 suite 入口的项目不支持 NMK；快照、补丁等旧机制整体删除。迁移时 gsdv 引导用户（或协调者代做）对共享目录做一次全量提交，提交前核对 `.gitignore`：`target/`、证据目录不进仓库 | 用户 |
| B | suite 入口 | 沿用 my_ci 约定：`qa-catalog` / `qa-run`，stdout 单个 JSON，退出码与 `QA_*` 环境变量取兼容子集。不部署 my_ci 服务，gsdv 在本机运行 `make qa-run`。同一个 Makefile 同时能给 gsdv 和 my_ci 用 | 用户 |
| C | N 的命令与用户意图 | submit development / smoke / research 在用户明确要求后由 N 直接执行。accept、return（含意见）、amend、answer 由 N 执行时只进入“待确认”，可多次起草、覆盖、放弃；用户在对话里输入 `done` 时，gsdv 把当时全部待确认项正式发出 | 用户 |
| D1 | 合并形态 | 每个变更压成一个提交合入主干 | 协调者 |
| D2 | 提交身份 | 用用户的 git 身份（K 的提交、gsdv 的合并与文档提交） | 协调者 |
| D3 | 主干 | NMK 启动时共享目录所在的分支；共享目录切换分支时 NMK 暂停 | 协调者 |
| D4 | 门槛在哪跑 | “主干 + 本变更”的独立运行目录；集成目录只给用户试用 | 协调者 |
| D5 | 合并前重跑 | 主干在门槛运行之后变过就重跑本 step 的 case | 协调者 |
| D6 | 失败升级 | 同一变更连续失败 3 次唤醒 M | 协调者 |
| D7 | 证据保留 | 变更合入主干后保留 7 天 | 协调者 |
| D8 | 一个变更几个 K | 一个 | 协调者 |
| D9 | 派工是否显式 | development 派工必须写 `--to K` 或 `--new` | 协调者 |
| D10 | M↔K 自由消息 | 保留 `tell` | 协调者 |
| D11 | spec 命令粒度 | 按片段改（old / new），不整段替换 | 协调者 |
| D12 | 外部编辑器改文档 | 一律尊重；只撤回 N 绕过 spec 命令的直接写入 | 协调者 |
| D13 | spec 命令与 done | spec 命令不需要 `done` | 协调者 |
| D14 | 谁提交 K 的工作 | K 自己在分支上提交，gsdv 在 `result` 时校验 | 协调者 |
| D15 | gsdv 的 git 隔离 | 保留现有配置隔离（不读全局 / 系统配置、`-c` 覆盖、属性从空树读） | 协调者 |
| D16 | 跨 step 缺陷 | 只由 M `report`；只有 K 声明依赖时才阻塞它的变更 | 协调者 |
| E1 | lint 词表 | 只拦台账里实际存在的 ID；“来历句”这类语义问题留给 skill | 设计取定 |
| E2 | 勾选条件 | 全自动：变更合入主干且本 step 全部 case 在门槛中通过 | 设计取定 |
| E3 | 自动取消勾选 | 只在该 step 的 case 集合或 case 描述变化时 | 设计取定 |
| E4 | case 身份 | gsdv 在 spec 命令里分配 `{#id}` | 设计取定 |
| E5 | benchmark 判定 | 项目给通过与否；gsdv 核对项目声明的目标文字与文档一致 | 设计取定 |
| E6 | 环境故障重试 | `invalid` 自动重跑一次，仍 `invalid` 通知 K 和 M；`failed` 不自动重跑 | 设计取定 |
| E7 | smoke | 保持 gsdv 直接派给 K，从不勾选；不新增 `verify` | 设计取定 |
| E8 | K 用桌面 | suite 一律经 `gsdv nmk run`（gsdv 代持租约）；K 临时手动操作桌面仍用项目 Makefile 的 `lease-*`，不新增包装命令 | 设计取定 |
| E9 | 共享目录日常有未提交改动 | 只提示；合入时与之重叠则等用户处理，不退回 K | 设计取定 |
| E10 | 开放变更迁移 | 交付过的补丁转成分支，应用不上的退回 K | 设计取定 |
| E11 | 画像规模 | 每次最多 6 行，按 K 最近 10 个变更统计，Codex 与 Claude 节点都读上下文用量 | 设计取定 |

“设计取定”是协调者未单列的项，按本设计的推荐取定，实施前可再调整。

---

## 2. 关键规则由 gsdv 强制执行

### 2.1 现状问题

| 规则 | 违反 | 证据 |
|---|---|---|
| 文档只写结论 | step 正文混满变更号、轮次、K、PID | I-41：Migration 项目里 cNN 在 music 出现 337 次、foundation 209 次、telegram 187 次，kNN 165 次，PID 54 处；I-42：第八轮新规则下勾选时仍留着“验收记录：acceptance/…”和来历句 |
| 勾选只代表全部验收通过 | 叶子 step 勾选 4/15，变更验收 67/68；部分覆盖不拆（I-17） | 诊断 §5、I-17 |
| development 只属 step 的 N | 任何 N 都能直接改任何 step 的 `[x]` | 勾选是对 Markdown 的普通编辑 |
| K 按租约协议用桌面 | `NOWAIT=1`、不 hold、同时持两个租约（I-33）；不申请就跑 GUI（I-34，含 N 复验） | I-33、I-34 |
| 跨 step 缺陷由那个 step 修 | M 把 lpsjl1 的租约修复以 c86 名义派给 k1 | I-40 |
| 证据不进仓库，N、M 不写共享目录 | 574 个证据文件进了 `acceptance/`（I-32）；N 写 `round-2/` 复验记录，M 写 `target/bundles/` | I-32、第五轮观察 |
| N 的决定来自用户 | n.md 只写“文档写好后再提交”，N 可以在 digest 触发的轮次里自行 submit、accept、answer | 现行 n.md「提交」「验收」两节 |

已经证明有效的先例：第七轮把“development 只由 step 的 N 提交”写成 `submit` 的校验后，项目 N 代交被拒，随即改走正确路径。规则写进命令，就不再依赖 agent 的记忆。

### 2.2 原则

1. **收口**：受保护的状态只有一条写入通路，即 gsdv 命令，校验写在命令里。
2. **审计撤回**：收不了口的（agent 与 gsdv 是同一用户，能直接写文件），在轮次结束时比对，撤回能归因到 agent 的违规改动并告知它。
3. **去掉违规的动机**：让正确路径比错误路径省事。例如 K 跑 E2E 用一条 `gsdv nmk run`，比自己排租约简单。
4. skill 只解释原因，不再承载规则本身。

### 2.3 R1 需求文档只经 `spec` 命令写入

- **命令**：
  - `spec edit NODE --old-file A --new-file B`：把节点正文里唯一出现的片段 A 换成 B（CLI 读两个文件，随请求发送）。A 必须在该节点正文里恰好出现一次，否则拒绝并说明出现了几次。一次一个片段，多处改动分多次。
  - `spec add-step TASK --title T --file F`：在 task 末尾新增并列 step，gsdv 生成 6 位 ID。
  - 两条命令都不需要 `done`（D13）。
- **作用域**：step 的 N 只改自己的 step 正文，`add-step` 只能加到自己所在的 task；task 的 N 改 task 引言，可 `add-step`；project、repo 的 N 改各自的 `root.md`。越界拒绝。
- **lint**（拒绝并指出行号）：
  - 新片段里出现台账中存在的 ID 词元（`c84`、`d19`、`q37`、`k8`、`m2`）。只认台账实际存在的 ID，`k8s` 这类词不受影响（E1）。只查新片段，旧正文里的遗留由 N 逐段改净。
  - 改动触及 step 标题行的复选框或 ID（复选框归 R2）。
  - 新片段落在验证段（3.2）里，并且含代码块、仓库里已跟踪的文件路径，或 `qa-*` target 名。
  - `submit development` 时该 step 没有验证段或没有 case，拒绝提交（`spec edit` 不拒，允许分几次写完）。
- **写入**：每次 spec 命令就是一次主干提交（用户身份，消息 `spec(marjie): <新片段首行>`），经合并车道用 `advance`（4.2）推进主干，共享目录随之更新。文档怎么改过的记在 git 历史里，正文只留结论。
- **审计**（D12）：每个 N busy→idle 时，gsdv 对 `gsdv-spec/` 做 `git status`。本轮新出现、又不是 spec 命令写的改动，只在能归因到这个 N 时撤回：本轮这个 N 的 transcript 里有一次写这个路径的工具调用（Codex 的 `apply_patch` 或命令文本里出现该路径；Claude 的 `Edit` / `Write` 的 `file_path`，或 Bash 命令文本里出现该路径）。归因成立就把文件还原到主干版本，给 N 一条“文档只经 spec 命令写入”并附被撤回的 diff；归因不成立一律视为用户的编辑，不动。gsdv 内置编辑器的写入总是用户的。

### 2.4 R2 勾选归 gsdv

- `## [ ]id` 的复选框只由 gsdv 改（E2）。勾选条件：该 step 的 development 变更已验收、已合入主干，且最后一次门槛运行里本 step 的全部 case 通过。勾选作为合入后的第二个提交（`spec(marjie): 验收通过`）。
- 取消勾选（E3）：某次 spec 命令改变了该 step 的 case 集合或某个 case 的描述，gsdv 在同一个提交里改回 `[ ]`，并在回复里说明。
- smoke、research 从不勾选。非 step 的 N 没有 development 变更可验收，也就无法让任何 step 被勾选。
- n.md 里所有关于“改 `[ ]` / `[x]`”的段落删除。

### 2.5 R3 development 只属 step 的 N

`submit` 已强制（第七轮）。v2 另把“变更 ↔ step ↔ 分支 ↔ K”做成一一对应：变更记 `step`；分支 `nmk/c84` 只由该变更唯一的 K 交付（D8）。

### 2.6 R4 租约

- 门槛运行由 gsdv 执行（第 3 节），gsdv 是正确的租约客户端：catalog 里 `exclusive` 的 `resource_claims`，按资源名字典序逐个阻塞 `make lease-acquire KIND=<resource>`，每拿到一个立即由 gsdv 自己的子进程 `lease-hold`，运行结束后结束 hold 进程。证据只来自这些运行，K 不按协议用桌面也污染不了验收证据。
- K 开发期跑 suite 用 `gsdv nmk run`（E8）：gsdv 在运行目录执行 Suite 并持有租约。K 在同一次命令会话读取进度、取消自测或取得最终判定。
- K 临时手动操作桌面仍按 [lease-protocol.md](lease-protocol.md) 用 Makefile 的 `lease-*`。这一段 gsdv 无法察觉是否合规；项目可以让桌面驱动要求有效租约才工作，这属于项目侧的强制。

### 2.7 R5 跨 step 修复不进当前变更

- 收口：一个 development 变更只有一个 K（D8），M 不能再给 c86 加派 k1，I-40 的那条路径不存在了。
- 缺陷只由 M `report` 给那个 step 的 N（D16），N 和用户决定是否提交修复变更。
- 依赖由 K 声明：K 确认自己的工作离不开某个修复时，执行 `depend FIX --change C --plan P`，gsdv 为 K 的这份工作生成一条阻塞项（4.10），它的 `result` 在解除前被拒（说明原因）。gsdv 不判断 FIX 是否已合入：用户确认修复已在主干后点 [继续]，K 收到通知继续。K 不声明就不阻塞。
- 剩余：M 在 `tell` 或 `answer` 里口头让 K 顺手修（D10 保留了 `tell`），gsdv 不理解自然语言，挡不住。m.md 说明原因：顺手修的内容会以 c86 的名义合入，lpsjl1 的 N 和它的 case 都不知道。

### 2.8 R6 证据不进仓库，agent 不写共享目录

- `result` 的前置校验（4.5）：K 的 worktree 已全部提交；分支只含自己的提交；新增文件里不能有被 `.gitignore` 忽略却被强制加入的文件。迁移时已核对 `.gitignore` 覆盖 `target/` 和证据目录（A），所以证据目录无法正常提交，强行提交会在这里被拒。
- 证据有固定去处（3.6），K 没有理由再往仓库里放。
- 每个 agent busy→idle 时，共享目录里 `gsdv-spec/` 以外的新改动不撤回（可能是用户的），在该 agent 的下一条 digest 和 M 标签上点名。

### 2.9 R7 N 的决定来自用户：待确认与 `done`

**分类（C）**

| 命令 | 方式 |
|---|---|
| `submit development|smoke|research` | 用户明确要求后，N 直接执行；gsdv 只校验这一轮是用户开启的（见下） |
| `accept`、`return`（带意见）、`amend`、`answer` | N 执行后只成为该 N 的待确认项；用户输入 `done` 时 gsdv 才正式发出 |
| `notify`、`spec edit`、`spec add-step` | N 自主执行 |

**待确认项**

- 每个 N 有自己的待确认列表，存在台账（`drafts`），重启不丢。一项的身份是它的目标：
  - 交付结论：变更 + 轮次。`accept` 和 `return` 互相覆盖，同一轮只留最后一次。
  - 修订：变更。后一次覆盖前一次。
  - 回答：问题 ID。后一次覆盖前一次。
- 起草时就按正式命令的规则校验（轮次是否待验、plan 是否当前、问题是否待答），不合法的直接拒绝，不进列表。
- N 用 `discard TARGET` 放弃一项；用户也可以在 UI 上点 ✕。
- 目标失效时（交付被撤回、问题被撤回、变更被 amend 出新 plan），该项自动移除，N 收到一条说明。
- 命令回复写明：`{"pending":true,"draft":"accept c84 round 1","next":"已记为待确认。请用户检查后在对话里输入 done；在此之前不要当作已发出。"}`

**UI**

- 回复面板（TUI 下半屏、GUI 的 N 终端上方）在该 N 有待确认项时显示一条“待发出”区，按起草顺序列出，每项一行，可展开全文，行尾 ✕：
  - `通过 c84 第 1 轮`
  - `退回 c84 第 1 轮：重试后仍显示离线横幅……`
  - `修订 c86：删除失败改为弹窗提示……`
  - `回答 d19：写入范围检查只在隔离运行中启用……`
- 区末尾提示：`在对话里输入 done 发出以上 3 项`。节点标签上的待回复计数包括待确认项。

**识别 `done`**

用户在 N 终端里的键入和粘贴，都经 gsdv 的输入运行时转成 `AppEvent` 的终端输入字节，再由 `nmk_write_input` / `nmk_paste` 写进 N 的 PTY。gsdv 自己的投递走 `nmk_native_delivery`，是另一条路径；N 进程的输出也只会进入终端仿真，不会成为输入。所以“这是用户键入的”可以从路径本身判定，N 伪造不了。

1. 输入路由为每个 N 维护一个行缓冲：可打印字符追加；Backspace 删一个字符；Ctrl-U 清空；Enter 结束一行；方向键、Home/End 等转义序列和多行粘贴把这一行标为“不可靠”。
2. 用户按 Enter 时，若该 N 有待确认项，记一个候选：时刻、行缓冲内容、是否可靠、发生前那一刻的待确认项快照（只包括这些项）。
3. 确认：provider 记录里该 N 在候选时刻之后的第一条用户消息（Codex rollout 的用户消息事件；Claude 的 `UserPromptSubmit` hook 携带的原文），去掉首尾空白后恰好等于 `done`（不区分大小写）。行缓冲可靠且为 `done` 时，也要等这条记录确认，两者一致才发出；行缓冲不可靠时只看这条记录。读 transcript 在后台任务里做，结果投 `AppEvent`。10 秒内等不到确认就放弃这个候选，什么也不发。
4. 发出：按快照顺序逐项执行正式命令（重新校验，过期的跳过并说明），从列表移除，记台账事件 `done`（时刻、各项结果）。N 收到一条 `[NMK done] 已发出：accept c84 第 1 轮；answer d19。跳过：amend c86（plan 已变）。`
5. `done` 这一行照常送到 N，N 看到它，也看到上面那条说明。没有待确认项时 `done` 只是普通输入。

两个条件缺一不可：只有 transcript 里的 `done` 不够，N 可以改写自己的 rollout 文件；只有输入路由的 Enter 不够，键入的可能是别的话。

**一一对应**：一次 `done` 只发出这个 N、按下 Enter 之前已经存在的待确认项；其他 N 的不受影响；`done` 之后才起草的项要等下一次 `done`。

**submit 的轮次校验**：`submit` 时，该 N 最近一次用户路由的 Enter 必须晚于最近一次 digest 投递开始。否则拒绝：“这一轮是 gsdv 投递开启的；请先向用户说明，等用户要求再提交”。这样封住了“收到 digest 就自己提交”。

**机械化不了的部分**：用户说的是否真是这个意思。用户输入 `done` 前能在面板上逐项看到将要发出的全部内容，这一点由 UI 保证，剩下的交给 n.md（第 6 节）。

### 2.10 机械强制不了的

K 为普通细节请求确认（I-09）、halt 判断（I-28）、M 口头让 K 顺手修（2.7）。这几项都没有可以校验的外部状态，保留 skill 说明。

### 2.11 伪代码

```code
-> src/gui/nmk_socket.rs
parse(["spec","edit","marjie","--old-file","/…/tmp/a.md","--new-file","/…/tmp/b.md"])
  新增 Command::SpecEdit { node: "marjie", old: <a.md 内容>, new: <b.md 内容> }
  新增 Command::SpecAddStep { task: "tg01", title: "真实会话批量下载", body }
  新增 Command::Discard { target: "c84" }                         // N 放弃待确认项；回答用问题 ID，如 "d19"
  新增 Command::Run { change_id: "c84", plan: 0 }                 // K 自测，见 3.8
  新增 Command::Depend { fix: "c90", change_id: "c86", plan: 1 }  // K 声明依赖
  Result 删除 evidence 字段

-> src/gui/app_nmk_dispatch.rs
handle_nmk_request(req{agent_id: "n-root-qzgk-tg01-marjie", command})
  // 浓缩：token、暂停态校验
  新增：match command
    SpecEdit{..}  -> self.nmk_spec_edit(index, actor, "marjie", old, new)
    Accept{change_id:"c84", round:1} | Return{..} | Amend{..} | Answer{id:"d19",..} if NmkRole::of(actor)==N
                  -> self.nmk_draft(index, actor, Draft::from(command))      // 不再直接执行
    Submit{..}    -> if !self.nmk_user_turn(index, actor) { Err("这一轮是 gsdv 投递开启的…") }
  // 浓缩：其余分派不变

-> src/gui/app_nmk_spec.rs（新增）
func nmk_spec_edit(index, actor="n-root-qzgk-tg01-marjie", node="marjie", old, new)
  target = nmk_spec::resolve(&requirements, actor, "marjie")        // 不是 actor 的节点 -> Err("只能写自己的节点")
  text = nmk_spec::body_of(trunk_text(target.document), "marjie")
  count(text, old) != 1 -> Err("片段出现 {n} 次，需要恰好一次")
  nmk_spec::lint_fragment(new, &state.ledger_ids(), &tracked_paths, section_of(text, old))?   // 命中 ID / 验证段含实现 -> 行号
  nmk_spec::touches_heading(text, old)? -> Err("复选框和 ID 由 gsdv 维护")
  (next, cases) = nmk_spec::assign_case_ids(replace(text, old, new), nmk_spec::cases_of(text))   // 新 case 补 {#xxxx}
  untick = target.checked && cases.changed
  self.nmk_lane_push(index, LaneJob::Spec{ path: target.document, node: "marjie", body: next, untick, by: actor })
  reply {queued: true, cases_added: cases.added, cases_removed: cases.removed, unticked: untick}

-> src/gui/app_nmk_draft.rs（新增）
func nmk_draft(index, actor="n-root-qzgk-tg01-marjie", draft=Draft::Accept{change:"c84", round:1})
  state.validate_as_command(actor, &draft)?                         // 与正式命令相同的校验
  state.drafts[actor].upsert(draft.target(), draft)                  // ("c84",1) 已有 return 草稿则被覆盖
  self.mark_nmk_topology_dirty(index)                                // 回复面板刷新
  reply {pending: true, draft: "accept c84 round 1", next: "…输入 done…"}

func nmk_write_input(path, id="n-root-qzgk-tg01-marjie", bytes=b"done\r")   // 现有函数，用户路由
  // 浓缩：现有写入 PTY
  新增：line = view.line_buffers[id].feed(bytes)                     // 可打印、Backspace、Ctrl-U、转义 -> 不可靠
        if line.entered && !state.drafts[id].is_empty():
          view.done_candidates[id] = Candidate{ at: now, text: line.text, reliable: line.reliable,
                                                snapshot: state.drafts[id].ids() }
          spawn async: msg = nmk_usage::next_user_message(kind, session, after=now, timeout=10s)
                       send AppEvent::NmkDoneCheck(path, id, msg)
        view.last_user_enter[id] = now                               // submit 的轮次校验用

func nmk_done_check(path, id, msg=Some("done"))
  c = view.done_candidates.remove(id)?
  ok = msg.trim().eq_ignore_ascii_case("done") && (!c.reliable || c.text.trim() == "done")
  if !ok: return
  for d in c.snapshot（起草顺序）: result = self.nmk_execute_draft(index, id, d)   // 调现有 resolve_nmk_review / nmk_amend / answer_nmk_decision
  state.drafts[id].remove(c.snapshot); journal done{items, results}
  self.nmk_notify(index, id, None, MailEntry::new(None, "[NMK done] 已发出：…；跳过：…"))

-> src/gui/app_nmk_audit.rs（新增）
func nmk_audit_idle(index, agent="n-root-qzgk-tg01-marjie", window=(t_busy, t_idle))
  dirty = nmk_trunk::status(shared_dir)                              // git status --porcelain=v2 -z
  new = dirty - self.audit_before[agent] - spec_writes_in(window)
  spec_paths, other = new 按 gsdv-spec/ 前缀分开
  spawn async: calls = nmk_usage::tool_calls(kind, session, window)  // apply_patch / Edit / Write / 命令文本
               send AppEvent::NmkAudit(path, agent, spec_paths, other, calls)
  on NmkAudit:
    mine = spec_paths 中出现在 calls 里的路径
    nmk_trunk::restore_paths(shared_dir, mine)                       // 还原到主干版本
    nmk_notify(agent, "未经 spec 命令的文档改动已撤回：<diff>")
    if other 非空: nmk_notify(agent 与其 M, "共享目录出现改动 <paths>；agent 不写共享目录")
    journal audit
```

勾选与取消勾选的提交在合并车道里，见 4.7 的 `LaneJob::Land`、`LaneJob::Spec`。

### 2.12 删除 / 新增

| 类别 | 内容 |
|---|---|
| 新增模块 | `nmk_spec.rs`（task 文件解析、片段替换、lint、case ID、复选框改写）、`app_nmk_spec.rs`（spec 命令）、`app_nmk_draft.rs`（待确认项、行缓冲、`done` 确认）、`app_nmk_audit.rs`（idle 审计）、`nmk_usage.rs`（读 transcript：用户消息、工具调用、上下文用量，第 5 节共用） |
| 新增命令 | N：`spec edit`、`spec add-step`、`discard`；K：`run`、`depend` |
| 改命令 | N 的 `accept`、`return`、`amend`、`answer` 改为起草待确认项；`submit` 加轮次校验 |
| 删除 | `result --evidence`；n.md 的“改 `[ ]` / `[x]`”“验收后勾选”“落地失败时取消勾选”；k.md 的证据存放说明（改为指向 3.6） |
| 台账 | `NmkChange.step`；`drafts`（每个 N 的待确认项）；`dependencies` 增加 K 声明的修复依赖 |
| 事件 | `spec`、`spec_untick`、`audit`、`draft`、`discard`、`done` |
| UI | 回复面板的“待发出”区与 ✕；节点计数包含待确认项 |

### 2.13 风险与取舍

- N 改文档要先写两个临时文件再执行命令，多一步工具调用；换来的是每次写入都经过 lint 和作用域检查。
- 审计只撤回能归因到 N 的写入。N 用不含路径字面量的脚本写文件就不会被归因，改动保留；下一次对这段的 spec 命令仍会经过 lint。
- `done` 依赖 provider 的 transcript 格式。格式变了就读不到确认，待确认项一直不发出：面板上能看到它们，不会静默丢失。
- 同一用户的进程总能绕过（改 `.git`、改台账、用系统自动化在 gsdv 窗口里模拟键入）。目标是让违规留不下来、也不省事，不是对抗恶意。

### 2.14 迁移

1. 上线 spec 命令时，审计先只报告不撤回，跑一轮狗粮确认归因没有误报，再打开撤回。
2. 现有 step 正文里的过程记录（I-41）不自动清理。N 在改到那一段时会被 lint 报出，逐段改净。
3. 已勾选的 step 保持 `[x]`，直到它的 case 集合第一次变化。
4. 待确认机制上线时，台账里没有草稿，无需迁移；旧 N 会话第一次执行 `accept` 时，回复里的 `pending` 和 `next` 说明新用法。

---

## 3. 验收以 suite 为准

### 3.1 现状问题

- 证据是 K 自报的 `--evidence` 清单，全是 `- [x]` 就直接送验（`nmk_scheduler::evidence_complete`）。打了勾不等于跑过。
- N 为了让用户放心而亲自复验，越来越慢，上下文降到 16%（I-35）；复验时不持租约（I-34）。
- 证据进了仓库：574 个 `acceptance/` 文件随合入写进共享目录，后来又因行尾引发假冲突（I-32）。
- “部分覆盖”只能由 N 从证据文字里读出来（I-17），没有机器可读的覆盖关系。

### 3.2 step 文档的验证段

```markdown
### 需要验证如下
#### 删除被引用的分类 case {#k3f9}
从分类列表删除一个仍被计划引用的分类：弹出“先移除引用”提示，分类保留；…
#### 断网后重试 case {#p2x1}
…
#### benchmark 首屏加载 case 需要达到 p95 ≤ 300ms {#b7q0}
在 1 万条记录的夹具上冷启动 20 次，统计首屏可交互时间…
```

- 每个 step 最多一个验证段。每个 `####` 是一个 case，标题以 `case` 结尾；以 `benchmark` 开头的 case 带“需要达到 <目标>”。
- `{#xxxx}` 是 gsdv 在 spec 命令里补上的 4 位 case ID（E4），N 不用写。case 全名 `<step>/<case>`，如 `marjie/k3f9`。预览渲染时打开 pulldown-cmark 的 heading attributes，不显示这个标记。
- 描述写行为和可观察结果，**不写 suite 的实现**：不出现代码块、仓库里的文件路径、`qa-*` target（R1 的 lint）。

### 3.3 Makefile 契约：my_ci 约定的兼容子集

项目根 Makefile 提供 my_ci 的 `qa-catalog` 和 `qa-run`（B）。gsdv 不部署 my_ci 服务，在本机运行 make。

| 入口 | gsdv 注入 | 项目必须做到 |
|---|---|---|
| `qa-catalog` | `QA_OUTPUT_DIR`、`QA_PROFILE=0` | stdout 只输出一个 `model.Catalog` JSON，日志走 stderr；不运行 Suite。可在 `$QA_OUTPUT_DIR/bundle/` 固定配置和控制器 |
| `qa-prepare`（Catalog 声明 `campaign_prepare: true` 时） | `QA_CAMPAIGN_ID`（= 本次运行 ID） | 每次运行前调用一次 |
| `qa-run` | `QA_RUN_ID`、`QA_SUITE`、`QA_SUITE_MODE`、`QA_RUNTIME_PROFILE`、`QA_OUTPUT_DIR`、`QA_HISTORY_DIR`、`QA_PROFILE=0`、`QA_BUNDLE_DIR`（有 bundle 时）、`BUILD_ERROR_FILE` | 阻塞跑完一个 Suite，把 Archive 发布到 `$QA_OUTPUT_DIR/archive/<suite>/<run-id>/`（`manifest.json`、`result.json`、`report.json`） |

- **不注入的**：`QA_ENDPOINT`、`DEPLOY_IP`、`ARCH`、`QA_CLI_*`、`QA_SKIP_RUNTIME_BUILD`。具体执行命令由项目 Makefile 决定。
- **不调用的**：`dev-deploy`（本机运行，需要的构建由 `qa-run` 自己完成）。
- **只运行** `mode` 为 `controlled` 的 Suite；`target-local` 和声明了 `ssh_targets` 的 Suite 在 gsdv 里不可用，对应 case 判为 `missing` 并说明原因。
- **规则沿用 my_ci**：`.PHONY` 包含入口；协议输入缺失时退出 2；`@` 防止回显污染 stdout；不吞 runner 的退出码；有 bundle 时只读 `QA_BUNDLE_DIR`（gsdv 在 catalog 之后把 bundle 目录设为只读）。
- **`QA_HISTORY_DIR`**：`<store 目录>/nmk/<ws>/qa-history/<suite>/<run-id>/`，存同项目之前运行的 Archive，供 benchmark 选基线，结构与 my_ci 相同。

**case 与 Suite 的对应**（用 Catalog 已有字段，不扩展 schema）：

- Suite 的 `tags` 含 `nmk:<step_id>`，表示它验证这个 step。一个 step 可以有一个 `business` Suite 和一个 `benchmark` Suite。
- Feature 名就是 case 全名 `marjie/k3f9`。Suite 里不对应任何 case 的 Feature 照常运行，结果只展示。
- 示例 Catalog 片段：

```json
{"schema_version": 1, "project": "me-nsh", "suites": [
  {"name": "nmk-marjie", "kind": "business", "mode": "controlled", "tags": ["nmk:marjie"],
   "resource_claims": [{"resource": "desktop", "mode": "exclusive"}],
   "warmup_rounds": 0, "measured_rounds": 1, "features": ["marjie/k3f9", "marjie/p2x1"]},
  {"name": "nmk-marjie-bench", "kind": "benchmark", "mode": "controlled", "tags": ["nmk:marjie"],
   "warmup_rounds": 2, "measured_rounds": 20, "features": ["marjie/b7q0"]}]}
```

**判定**（读 `result.json`，即 QA 的 `model.Result`）：

| 情况 | case 判定 |
|---|---|
| 文档有、Catalog 里没有对应 Feature | `missing`：还没实现 |
| Catalog 有、文档没有 | 只警告，不参与判定（需求以文档为准） |
| 所有 measured round 里该 Feature 的 `status` 都是 `passed` | `passed` |
| 任一 round 为 `failed` 或 `suspect` | `failed`，附失败 assertion 的 `name` 和 `message` |
| Run 的 `status` 为 `invalid` 或 `canceled`、退出码 2、超时、有 `BUILD_ERROR_FILE` | `invalid`（不算 K 的错） |
| benchmark case：`performance_assertions` 里没有名为 `nmk-target` 的项，或它的 `message` 不包含文档“需要达到”后的原文 | `failed: target mismatch`，防止实现悄悄放宽目标（E5） |
| benchmark case：`nmk-target` 的 `passed` 为真 | `passed`；`metrics` 原样展示 |

契约全文和可同时被 gsdv、my_ci 使用的样例 Makefile，在第 2 批实施时写进 `docs/nmk-suite-contract.md`。

### 3.4 何时跑

| 用途 | 触发 | 跑什么 | 结果给谁 |
|---|---|---|---|
| 自测 probe | K `run --plan P` | K 分支当前头上本 step 的全部 Suite | 只给该 K |
| 交付门槛 gate | K `result` | 候选提交 = 主干 + 本变更（`merge-tree` 算出），本 step 的全部 Suite | 通过 → 送 N；否则回 K |
| 合入门槛 land | 用户 `done` 发出 accept 后，主干在 gate 之后变过（D5） | 新的合并提交，本 step 的全部 Suite | 通过 → 推进主干并勾选；否则回 K |

### 3.5 在哪跑

- **运行目录**（D4）：`<store 目录>/nmk/<ws>/runs/rN`，detached worktree，按提交切换（只改内容变了的文件）。构建由项目的 Makefile 负责。NMK 设置中的「Suite 并发数（全局）」控制同一进程所有工作区的运行目录上限，保存立即生效。留空时取 `GSDV_NMK_RUN_DIRS`，未指定有效正整数时取 3。集成目录装着所有待验变更，一个变更失败会被算到别的变更头上，所以门槛不在集成目录跑，集成目录只给用户试用。
- **调度**：suite 队列 FIFO；队首的 exclusive claims 与正在运行的冲突时，后面不冲突的可以先跑。
- **超时**：一次运行的总时限 `GSDV_NMK_RUN_TIMEOUT_SECS`；到时结束进程树（`GSDV_NMK_PROC` 标记），判 `invalid`。

### 3.6 证据存放

`<store 目录>/nmk/<ws>/evidence/<change>/<run>/`（仓库外，计入磁盘护栏）：

```text
meta.json        用途、候选提交、主干头、分支头、Suite、case、claims、租约、起止时间、退出码、判定
catalog.json     本次 qa-catalog 的 stdout
archive/         qa-run 发布的 Archive（manifest.json、result.json、report.json 与附件）
stdout.log / stderr.log
```

- 变更合入主干或撤回之前一律不删；合入后保留 7 天（D7），撤回后同样保留 7 天。
- 门槛通过的运行另把 Archive 拷进 `qa-history/`，供之后的 benchmark 选基线。
- 送给 N 的交付写明运行目录、每个 case 的判定、benchmark 的值和目标、失败的首条信息。N 向用户展示这些，不再自己复验。
- `show CHANGE` 列出该变更的全部运行。

### 3.7 失败回到 K

- gate 或 land 为 `failed` / `missing`：变更回到该 K 的活动工作（不开新 plan，`gate_round` 加 1），K 收到一条 digest：失败的 case、首条信息、证据目录。不唤醒 M。同一变更连续失败 3 次唤醒 M（D6），附三次的摘要。
- `invalid`：自动重跑一次；仍然 `invalid` 时生成一条阻塞项（4.10），K 和 M 各收到一条说明。环境修好后用户点 [继续]（或在 N 里 `done`），gsdv 重跑一次。`run` 只做 K 的自测，不再用来恢复。
- 门槛先进台账：`result` 校验通过后先写 `change.suite`（gate、K、plan、分支头、result 原文），再回复 `gate: queued` 并在后台跑；重启时 `Running` 的运行重新排队整次重跑。同一 result 重发按重复处理；门槛在途时 K 换文本重交被拒，提示等 digest。迟到的结果按尝试编号丢弃（期间被改派、修订、退回）。
- 连续失败计数门槛与合入共用，只在合入主干或撤回待验交付时清零；第三次唤醒 M。
- 合并冲突（候选算不出来）：gsdv 在 K 的 worktree 里 `git merge` 主干，留下冲突标记，K 解决、提交后再 `result`。

### 3.8 伪代码

```code
-> src/gui/app_nmk_dispatch.rs
nmk_result(index, actor="k3", change_id="c84", text="批量下载完成，断点续传走 …", plan=0)
  // 浓缩：阻塞检查、重复 result 检查
  删除：evidence 参数与 route_result 的清单判定
  新增：state.waiting_fix("c84", "k3")? -> Err("你声明依赖 c90，等它合入主干")
  head = nmk_branch::check_result(repo, worktree="…/worktrees/k3", branch="nmk/c84", trunk="master",
                                  others=["nmk/c85","nmk/c86"]).await?   // 见 4.7
  state.result("k3", "c84", text, Some(0))
  self.nmk_suite_enqueue(index, SuiteJob{ change: "c84", worker: "k3", purpose: Gate, head })
  reply {gate: "queued", next: "gsdv 运行 marjie 的 Suite，结果作为 digest 到来；结束本轮"}

-> src/gui/app_nmk_suite.rs（新增）
func nmk_suite_enqueue(index, job=SuiteJob{change:"c84", worker:"k3", purpose:Gate, head:"9f1e2a"})
  self.suite_queue.push_back(job); journal suite_queued
  self.nmk_suite_next(index)

func nmk_suite_next(index)
  job = 队首起第一个 claims 与运行中不冲突的项；没有则返回
  dir = self.nmk_run_dir_take(index)?                                 // 无空目录则等
  spawn async:
    candidate = match job.purpose {
      Gate  -> nmk_trunk::merge_tree(repo, "master", "nmk/c84")?     // 冲突 -> SuiteDone(Conflict{files})
      Land  -> job.head                                               // 4.7 已算好的合并提交
      Probe -> job.head }
    nmk_runs::checkout(dir, candidate)
    out = evidence_dir("c84", "r3")
    catalog = nmk_qa::catalog(dir, out)                               // make -s --no-print-directory qa-catalog QA_OUTPUT_DIR=$out QA_PROFILE=0
    doc = nmk_spec::cases_at(repo, candidate, "marjie")               // 候选提交里文档的 case
    suites = nmk_qa::suites_for(&catalog, "marjie")                   // tags 含 nmk:marjie 且 mode=controlled
    for s in suites:                                                  // nmk-marjie, nmk-marjie-bench
      leases = nmk_qa::acquire(repo_root, exclusive_claims(s))        // lease-acquire 逐个阻塞 + gsdv 子进程 lease-hold
      runs += nmk_qa::run(dir, s, out, run_id="c84-r3-nmk-marjie")    // make -s qa-run QA_SUITE=nmk-marjie QA_RUN_ID=… QA_OUTPUT_DIR=$out …
      nmk_qa::release(leases)                                         // 结束 hold 进程
    verdict = nmk_qa::judge(&doc, &catalog, &runs)                    // passed / failed / missing / invalid，见 3.3
    send AppEvent::NmkSuiteDone(path, job, verdict)

func nmk_suite_done(path, job{change:"c84", worker:"k3", purpose}, verdict)
  journal suite_run; self.nmk_run_dir_give_back(dir)
  match (purpose, verdict):
    (Gate, Passed)   -> round = state.ready_for_review("gsdv", "c84", nmk_digest::suite_summary(&verdict))
                        nmk_publish_review(index, "c84", round, "gsdv", summary)   // 现有函数
                        self.nmk_run_merge(index)                                    // 试用树加入 c84
    (Land, Passed)   -> self.nmk_land_continue(index, "c84", verdict)               // 见 4.7
    (Probe, _)       -> nmk_notify("k3", nmk_digest::suite_summary(&verdict))
    (_, Failed|Missing|Conflict) ->
                        change.gate_round += 1
                        nmk_notify("k3", "c84 r3: 失败 marjie/p2x1 重试后仍显示离线横幅；证据 …/evidence/c84/r3")
                        if change.gate_round >= 3: nmk_notify("m1", 三次摘要)
    (_, Invalid)     -> if !job.retried { 重新入队 job{retried: true} }
                        else { nmk_notify("k3" 与 "m1", 环境说明) }
  self.nmk_suite_next(index)
```

### 3.9 删除 / 新增

| 类别 | 内容 |
|---|---|
| 新增模块 | `nmk_qa.rs`（make 调用、Catalog / Result 解析、判定、租约代持）、`nmk_runs.rs`（运行目录）、`app_nmk_suite.rs`（队列、claims、路由）、`nmk_evidence.rs`（目录布局、7 天清理、qa-history） |
| 新增命令 | K `run --plan P` |
| 删除 | `--evidence`、`evidence_complete`、`NmkChange.evidence`、`ResultRoute::AutoReview` 的清单判定（单 K 送验改由 gate 通过触发）；k.md 的“证据放 `$TMPDIR`、读数写进 result” |
| 文档 | 第 2 批新增 `docs/nmk-suite-contract.md` |
| 事件 | `suite_queued`、`suite_run`（用途、候选、Suite、判定、耗时） |

### 3.10 风险与取舍

- **接入成本**：项目要提供 `qa-catalog`、`qa-run`，用 tag 和 Feature 名对应 step 与 case。没有入口的项目不支持（A）。
- **suite 可能不可信**：K 既写实现又写 suite，可能写出永远通过的 case。缓解：case 描述在文档里，由用户定；交付展示 suite 实现文件的 diff 摘要，供用户抽查；benchmark 目标文字强制一致。彻底解决要让另一个 K 写 suite，代价是双倍派工，暂不做。
- **慢**：GUI case 在 desktop 租约上串行，门槛排队比现在“K 自报就送验”慢。这是换可信度的代价；`run` 让 K 在 `result` 前就知道结果，减少门槛失败的往返。
- **flaky**：`failed` 不自动重跑（E6），flaky 会让 K 多一轮。连续 3 次失败时 M 被唤醒，可以判断是不是 flaky。
- **my_ci 兼容**：gsdv 只用兼容子集，项目 Makefile 若依赖 `DEPLOY_IP`、远端 runner，那部分 Suite 在 gsdv 里不可用。

### 3.11 迁移

1. 第 2 批发布契约文档和样例 Makefile；me-nsh 已有 `native_shell.sh` 等 E2E 脚本，包成 QA Suite。
2. 现有 step 补验证段：由各 step 的 N 用 spec 命令补 case，gsdv 分配 ID。
3. 开放中、按旧证据清单交付的变更：当前这一轮照旧送验，下一轮起走门槛。

---

## 4. git 原生合并

### 4.1 现状问题

现行模型假设“共享目录的未提交工作树才是事实”，所以每次都要给工作树拍快照、用补丁搬运字节。为了补这个假设，八轮里先后加了：

| 机制 | 起因 | 规模 |
|---|---|---|
| 快照提交链、临时 index、补丁 `apply --cached`、两树 `read-tree -m -u` 写工作树 | 不动用户的 HEAD 和 index，搬运未提交内容 | `nmk_worktree.rs` 681 行、`nmk_integration.rs` 376 行 |
| 基线前移、升级前基线迁移 | 第二次 result 假冲突（I-15、I-26） | `merged_base` |
| 只合入快照、等待态、`strip_foreign`、备份引用 | 别人的待验内容混进补丁（I-36） | `nmk_own_work.rs` 402 行 |
| CRLF 升级修复 | 全局 `autocrlf` 写坏行尾（I-29、I-32） | `nmk_repair.rs` 179 行、`app_nmk_repair.rs` 290 行 |
| work 引用 | 一个 K 多个变更时保存半成品（I-13） | `refs/gsdv-nmk/work/…` |

同时 me-nsh 在整个狗粮期间只有 2 个提交，其余代码全部未提交（诊断 §1）：用户自己没有任何回退点，NMK 却在替用户维护一套私有版本系统。

### 4.2 模型

前提：项目正常提交（A）。**主干**是 NMK 启动时共享目录所在的分支，记进台账（D3）。

| 对象 | v2 |
|---|---|
| 变更 c84 | 分支 `nmk/c84`，派工时从主干头切出 |
| K 的 worktree | `git worktree add` 检出 `nmk/c84`；K 用用户的 git 身份在里面正常提交（D2、D14）；一个 K 同时一个活动变更不变，切换变更就是换分支 |
| 半成品 | 留在分支上：切换前 gsdv 把未提交的改动提交为 `wip (gsdv)`，替代 work 引用 |
| 交付 | `result` 时的分支头；改动 = `merge-base..head`，由 git 计算 |
| 门槛候选 | `git merge-tree --write-tree master nmk/c84` 的结果，跑在运行目录里（3.5） |
| 试用树（原集成 worktree） | 主干 + 所有门槛已过、待用户裁决的分支，按顺序用 `merge-tree` 算出树，一次 `checkout -f`；与先进入的冲突的显示为等待 |
| 合入 | 合并队列：把 `nmk/c84` 压成一个提交（D1，`c84 marjie: <step 标题>`，用户身份）放到主干头上，必要时跑合入门槛，然后推进主干、更新共享目录 |
| 退回 / amend | 分支保留，同一个 K、新 plan；新 plan 开始时 gsdv 在 K 的 worktree 里 `git merge master` |
| 撤回、合入 | 删除分支，先打 tag `nmk/archive/c84`，保留 7 天后删 |

推进主干的唯一原语 `nmk_trunk::advance(old, new)`：在共享目录里用它自己的 index 做两树 `read-tree -m -u old new`（等价于 `git merge --ff-only` 对工作树的更新），再 `update-ref refs/heads/master new old`。

- 与用户未提交改动重叠的路径会被 git 拒绝覆盖；不重叠的改动和暂存区保留。
- `update-ref` 带旧值，用户恰好在此时提交时会失败，gsdv 在新的主干头上重算。
- 文档提交（R1）、勾选提交（R2）、变更合入都走这一个原语。
- 共享目录当前分支不是台账里的主干时，NMK 不暂停：K、试用树只用分支引用，不受影响。只有写共享目录的动作（合入、勾选、spec 修改）需要它在主干上，各自在写之前检查：合入生成一条阻塞项（「共享目录在 X 上，不在主干」），spec 修改直接报错。升级迁移需要写共享目录，此时才暂停并提示切回后在 M 确认恢复。
- 共享目录不定时探测（不轮询）：启动、N 的一轮结束、用户点 [继续] 时在后台看一次分支、主干头和未提交路径。主干头变了就让集成在新头上重建；未提交路径只用于 E9 的提示。

### 4.3 共享目录有未提交改动

v2 里 K 只看得到提交：用户没提交的东西对 K、门槛、试用树都不存在。

- **迁移时一次全量提交**（A）：gsdv 列出共享目录全部未提交和未跟踪文件，先核对 `.gitignore`，`target/`、证据目录（如 `acceptance/`）以及其他构建产物没有被忽略的，提示用户补进 `.gitignore`；然后由用户确认，以用户身份提交一次（或由协调者代做）。提交前 NMK 不派 development。
- **日常**（E9）：N 提交 development、M 派工时，共享目录有未提交改动就在回复和 N 标签上列出文件数和前几个路径，说明“K 基于主干头工作，看不到这些改动”。
- **合入时重叠**：用户未提交的改动与要合入的路径重叠时，不退回 K，生成一条阻塞项（4.10）：原因列出路径。用户提交或还原后点 [继续]（或在 N 里输入 `done`），gsdv 重做一次合入。用户提交后主干变了，合并若冲突，按冲突规则回 K。只有本 step 文档自己被改着时不挡：代码照常合入，勾选延后到下一次合入、[继续] 或启动时补（台账 `tick_pending`），同样不轮询。

### 4.4 语义对照

| 现在 | v2 |
|---|---|
| 共享目录 = 用户验收过的内容（工作树，不提交） | 主干 = 用户验收过的内容（提交）；共享目录检出主干 |
| 快照 S（含未提交的工作树） | 主干头（只含提交） |
| 补丁 base..head，base 由 gsdv 维护 | `merge-base(master, nmk/c84)..nmk/c84`，git 计算 |
| 结果进集成 worktree 供试用 | 门槛通过后进试用树 |
| 验收 → 两树写进工作树，不提交 | 验收 → 压成一个提交进主干，共享目录快进 |
| 退回 → 从集成目录移除 | 退回 → 从试用树移除，分支保留 |
| 别人的待验内容进了 K 的树（I-36）→ `strip_foreign` 重建 | K 的分支只合入主干；`result` 时校验分支不含其他在途分支独有的提交，含则拒绝 |
| 字节精确 git + 一次性 CRLF 修复 | 配置隔离保留（D15）；一次性修复删除，迁移时 K 的 worktree 全部重建 |

### 4.5 状态机（每个变更）

```text
派工 ─▶ 分支 nmk/c84（从主干头）─▶ 活动（K 提交）─ run ─▶ probe 结果回 K
活动 ─result─▶ 校验（已提交、无外来提交、无强制加入的忽略文件、依赖已合入）─ 不过 ─▶ 活动（命令被拒）
              └ 过 ─▶ gate 排队 ─▶ 候选冲突 ─▶ 活动（合入主干留标记）
                                 └ 跑 suite ─ failed/missing ─▶ 活动（gate_round+1，第 3 次唤醒 M）
                                            └ invalid ─▶ 重跑一次 ─ 仍 invalid ─▶ 阻塞项（用户 [继续] 重跑一次）
                                            └ passed ─▶ 待验（进试用树）
待验 ─done 发出 return / amend─▶ 活动（新 plan，合入主干）
待验 ─done 发出 accept─▶ 合并队列 ─▶ 压成提交 ─ 冲突 ─▶ 活动（退回 K）
                            └ 候选树与通过的门槛树差异不只在其他 step 文档里 ─▶ land suite ─ 失败 ─▶ 活动（退回 K）
                            └ 压成提交 + 勾选提交，一次 CAS 推进主干 ─ 与未提交改动重叠 ─▶ 阻塞项（用户 [继续] 重做一次）
                                       └ 成功 ─▶ 已合入（勾选、删分支）
```

合并队列严格按验收顺序：队首在跑合入 Suite 时后面的等它；被阻塞项挡住的变更跳过，不挡后面的。

### 4.6 删除 / 保留 / 新增

| 处理 | 内容 |
|---|---|
| 删除 | `nmk_own_work.rs`（strip_foreign、tainted、备份引用）；`nmk_repair.rs`、`app_nmk_repair.rs` 的 CRLF 修复（启动状态行 `startup_progress` 移到 `nmk_startup.rs`）；`nmk_worktree.rs` 的 `snapshot`、`snapshot_indexed`、`work_ref` / `save_work` / `work_head` / `drop_work`、`write_patch`、`merged_base`、`rebase`；`nmk_integration::land`；`LaneJob::Result` 与 `merge_queue`；`GSDV_NMK_WORKTREES=0` 与“没有私有 worktree 的 K 在共享目录工作”的分支；台账 `NmkDelivery.base`、`NmkMergeStatus::Merged` 的旧语义、`trees_byte_exact`；引用 `refs/gsdv-nmk/snapshot`、`refs/gsdv-nmk/work/*`、`refs/gsdv-nmk/backup/*`；事件 `strip_foreign`、`eol_repair` |
| 保留 | 每 K 一个 worktree、上限与回收、`TMPDIR`、K 单活动变更队列、试用树（改用 `merge-tree` 重建）、`nmk_git.rs` 的配置隔离（D15）、两树写工作树（作为 `advance` 的实现） |
| 新增 | `nmk_trunk.rs`（`merge_tree`、`squash_commit`、`commit_paths`、`advance`、`status`、`restore_paths`）、`nmk_branch.rs`（`switch`、`check_result`、分支与归档 tag 清理）、`app_nmk_migrate.rs`（一次性迁移）；台账 `trunk`（分支名与上次推进的头）、`land_queue`、`NmkDelivery{branch, head}`；事件 `trunk_advance`、`block` / `unblock` / `continue`、`suite`、`migrated`（原 `land_blocked`、`trunk_switched` 的暂停已删除） |
| 要求 | git ≥ 2.40（`merge-tree --write-tree` 需要 2.38，配置隔离的 `GIT_ATTR_SOURCE` 需要 2.40） |

### 4.7 伪代码

```code
-> src/gui/app_nmk_dispatch.rs
nmk_assign(index, manager="m1", change_id="c84", worker="k3", instructions, plan=Some(0))
  // 浓缩：阻塞检查、台账 dispatch、K 队列
  if now: self.nmk_branch_prepare(index, "k3", "c84")   // 替换 nmk_spawn_worktree 里的快照检出
  // 浓缩：announce

-> src/gui/app_nmk_worktree.rs
func nmk_branch_prepare(index, worker="k3", change="c84")
  // 浓缩：worktree 上限与回收（保持现有规则）
  spawn async: nmk_branch::switch(repo, tree="…/worktrees/k3", branch="nmk/c84", from="master")
    // 无 worktree：git worktree add -b nmk/c84 …/worktrees/k3 master
    // 装着 nmk/c79：有未提交改动 -> commit "wip (gsdv)"；git switch nmk/c84 或 switch -c nmk/c84 master
    // 新 plan：git merge master（冲突留标记，沿用现有 markers 通知）
  删除：snapshot()、TreeStart{from, onto}、base 记录、work_ref

-> src/gui/nmk_branch.rs（新增）
func check_result(repo, worktree="…/worktrees/k3", branch="nmk/c84", trunk="master", others=["nmk/c85","nmk/c86"])
  status(worktree) 非空 -> Err("先提交：<文件>")                                  // D14
  own = rev-list master..nmk/c84
  for b in others: own ∩ rev-list master..b 非空 -> Err("分支含 c85 的提交 <sha>；只合入 master")
  added = diff --name-only --diff-filter=A master...nmk/c84
  added 中 check-ignore --no-index 命中的 -> Err("被忽略的文件不进仓库：<路径>")
  Ok(head)

-> src/gui/app_nmk_draft.rs
nmk_execute_draft(index, "n-root-qzgk-tg01-marjie", Draft::Accept{change:"c84", round:1})
  -> resolve_nmk_review(index, origin="n-root-qzgk-tg01-marjie", change_id="c84", round=1, feedback=None)
       // 浓缩：台账记 accepted
       替换 nmk_start_landing：state.land_queue.push_back("c84"); self.nmk_run_merge(index)

-> src/gui/app_nmk_integration.rs（改名 app_nmk_lane.rs）
nmk_run_merge(index)
  // 浓缩：暂停、重入、退避检查
  新增：nmk_trunk::current_branch(shared_dir) != state.trunk.name -> self.pause_nmk_environment(…"共享目录已切到 X") ; return
  job 优先级：Land(land_queue 队首) > Spec(spec 队列) > Sync(试用树过期)     // 删除 LaneJob::Result：结果改走 suite 队列
  LaneJob::Land("c84") ->
    squashed = nmk_trunk::squash_commit(repo, trunk="master", branch="nmk/c84",
                                        message="c84 marjie: 真实会话批量下载")?   // merge-tree + commit-tree（单父），不碰工作树
      冲突 -> Landed::Conflict(files)：退回 k3（沿用 nmk_after_return）
    if tree(squashed) != tree(gate 候选): suite 入队 SuiteJob{change:"c84", purpose: Land, head: squashed}；结束本作业
    else: self.nmk_land_continue(index, "c84", gate_verdict)
  LaneJob::Spec{path, node:"marjie", body, untick} ->
    new = nmk_trunk::commit_paths(repo, parent=state.trunk.head, [(path, body′)], "spec(marjie): 断网后重试改为…")
    nmk_trunk::advance(shared_dir, "master", old=state.trunk.head, new)
  LaneJob::Sync -> nmk_integration::sync(repo, dir, trunk="master", branches=待验分支按顺序)   // 内部改用 merge-tree

func nmk_land_continue(index, change="c84", verdict)
  tip = if verdict.all_cases_of("marjie") == Passed:
          nmk_trunk::commit_paths(repo, parent=squashed, [(task 文件, "## [ ]marjie" -> "## [x]marjie")], "spec(marjie): 验收通过")
        else squashed
  match nmk_trunk::advance(shared_dir, "master", old=state.trunk.head, new=tip):
    Ok             -> 删分支 nmk/c84，打 tag nmk/archive/c84；台账 landed；notify_nmk_prerequisite_accepted(index, "c84")
                      self.nmk_release_dependents(index, "c84")            // 声明依赖 c84 的 K 收到通知（R5）
    Overlap(paths) -> 状态“等用户”；nmk_notify(source_n, "提交或还原 <paths> 后自动重试")
    Moved          -> land_queue 留在队首，下次在新主干头上重算

-> src/gui/nmk_trunk.rs（新增）
func advance(shared_dir="~/…/me-nsh", trunk="master", old="1b42a4e", new="7c0d9e1")
  git read-tree -m -u 1b42a4e 7c0d9e1              // 共享目录自己的 index；与本地改动重叠 -> Overlap(paths)
  git update-ref refs/heads/master 7c0d9e1 1b42a4e  // 旧值不符 -> Moved

-> src/gui/app_nmk_migrate.rs（新增，只运行一次）
func nmk_migrate(index)
  dirty = nmk_trunk::status(shared_dir); unignored = dirty 中像构建产物或证据的目录（target/、acceptance/ …）
  向用户展示 dirty 摘要与 unignored；用户补 .gitignore 并确认后 git commit（用户身份）
  for c in 未验收且已交付的变更: nmk_branch::from_patch(repo, "master", base=c.delivery.base, head=c.delivery.head, "nmk/c84")
    应用不上 -> nmk_after_return(index, c, …, "迁移到分支时与主干冲突")
  for k in 有进行中工作的 K: 从 refs/gsdv-nmk/work/<c>/<k> 生成同名分支
  删除全部 K worktree 与集成目录，按新规则重建；删除 refs/gsdv-nmk/*；台账记 git_native
```

### 4.8 风险与取舍

- **项目必须提交**：不提交的用户用不了 NMK（A），不做兼容。
- **gsdv 在用户分支上提交**：合入提交、文档提交、勾选提交都出现在用户的主干上，以用户身份（D2）；提交消息带变更号和 step ID，过程记录就在 git 历史里，正文里不需要它们。
- **压成一个提交**（D1）：主干线性，一个变更一个提交；K 的逐步提交只在归档 tag 里留 7 天。
- **两树快进 vs `git merge`**：用 plumbing 是为了不受用户 hooks 和 `merge.*` 配置影响；代价是不会触发用户的 `post-merge` hook。
- **分支数量**：每个开放变更一条，合入即删，规模可控。

### 4.9 迁移

见上面的 `nmk_migrate`。顺序：停派工 → 等合并车道清空 → 核对 `.gitignore` 并全量提交 → 开放变更转分支（E10）→ 重建 worktree 和试用树 → 删除旧引用、打 `git_native` 标记。旧台账字段读取时忽略。

### 4.10 阻塞项

gsdv 不理解阻塞原因，只提供一种通用阻塞项，记在变更上（`change.blocks`）：

| 字段 | 含义 |
|---|---|
| `action` | 被挡的动作：`land`（合入）、`suite`（台账里的门槛或合入 Suite）、`work{agent}`（某个 K 或 M 在该变更上的工作） |
| `reason` | 原因文本，原样展示 |
| `id` | 点击和 `done` 用的标识；更新原因时不变 |

- **来源**：合入被未提交改动或别的分支挡住（`land`）；Suite 自动重试一次后仍无有效证据（`suite`）；M 的 `block CHANGE REASON [--worker K]` 和 K 的 `depend`（`work`）。以后的新情况也只是生成一条阻塞项。gsdv 不为任何原因写检测或自动解除，不轮询。
- **解除只有一种方式**：用户在阻塞项上点 [继续]，或在该变更的 N 里输入 `done`（与待发出项一起确认）。gsdv 把被挡的动作重做一次：`land` 让车道再试这个变更，`suite` 重跑这次运行；仍被挡就保留并更新原因，成功就消失。`work` 无从重试，[继续] 直接解除并通知该 K / M。
- **呈现**：阻塞项进来源 N 的待确认区（与待验收、待答问题同一列表，排在待答问题之后，带 [继续] 和计数）；N 终端上方列出该 N 的全部阻塞项；画布上被挡的 step 和它所在的 task 显示「阻塞 cNN」；左侧工作区栏在名字后显示阻塞数量。GUI 与 TUI 一致。
- **台账与事件**：`block`（生成或更新原因）、`unblock`（动作成功）、`continue`（用户继续）。旧台账的 `dependencies`（M 的 `block CHANGE BLOCKER`）在启动时转成阻塞项一次；`blocked_paths`、`land_waiting_for_qa`、`gate_trunk` 读取时忽略（在途的已验收变更会多跑一次合入 Suite）。

---

## 5. development 由 M 派工，gsdv 提供全局信息

### 5.1 现状问题

- M 派工时手里只有台账文字。它不知道哪个 K 改过相关模块、谁手里的在途工作会和新工作冲突，于是要么按空闲随手派，要么在派工文本里用自然语言排先后（I-10 模拟器、I-37 真实会话：“k9/c84 → k5/c85 → 你/c86 串行”）。
- 现有 `pick_worker` 只看“同一节点上次交付的 K”。development 的相关性在模块和文件，不在节点。
- 派工延迟：N submit → M dispatch p50 136s（诊断 §3）；第七轮 c84 约 4 分钟，大部分是 M 用 `show` 查情况。

### 5.2 职责边界

| 谁 | 做什么 |
|---|---|
| gsdv | smoke / research 确定性派工；算 K 画像；变更 ↔ 分支 ↔ worktree；suite 门槛；合并队列；单 K 退回原样转交 |
| M | 为每个 development 变更选一个 K 或新建（D8、D9）；回答 K 的 `ask`；冲突后谁返工（默认回到后合入变更的 K，M 可改派）；跨 step 缺陷 `report`（D16）；K 之间的接口裁决与 `tell`（D10）；`escalate` |
| N | 写文档、提交、展示交付、起草用户的决定；从不指派 K |
| K | 开发、写 suite、`run` 自测、提交、`result`、需要时 `depend` |

### 5.3 K 画像

M 收到 `submit development` 时 digest 里附这张表；`show --workers CHANGE` 可随时再取（计入每轮 3 次的上限）。

| 字段 | 内容 | 来源 |
|---|---|---|
| K | ID、标签、Agent / 模型、状态（运行 / 停放 / 熔断 / 用户停止） | 台账 |
| 手上的活 | 活动变更、队列、正在门槛还是待验 | 台账、suite 队列 |
| 同 step / 同 task | 交付过本 step 的变更及结论；同 task 的其他 step | 台账 |
| 相关度 | 本 step 的相关文件（同 step、同 task 历史变更改过的文件，加上 step 正文提到的路径）与该 K 最近 10 个变更改过的文件的重合，按目录前两级聚合，例如 `src/telegram/ 14 · tests/e2e/third_party/ 3` | git：合入提交与在途分支的 diff |
| 在途冲突 | 其他在途变更中改过相关文件的：变更、K、重合路径 | git：`master...nmk/cX` |
| worktree | 是否存在、落后主干几个提交 | 台账、git |
| 上下文余量 | 最近一轮输入 token / 上下文窗口，如 `61% 已用（290k/475k）` | Codex rollout 的 `token_count`（`last_token_usage.input_tokens`、`model_context_window`）；Claude transcript 的 `usage` |
| case 状态 | 本 step 各 case 在主干 Catalog 里是否已有 Feature | 主干 Catalog 缓存 |

- 只列该 M 的 K，按（交付过本 step、相关度、空闲）排序，最多 6 行，其余合成一行计数（E11）。另附 gsdv 按 smoke 规则会选的 K，标“仅供参考”。
- 画像在后台任务里算（git diff、读 transcript 尾部），算好投 `AppEvent`，handler 只拼文本。

### 5.4 命令面

- `dispatch CHANGE TEXT --plan P (--to K | --new) [--label NAME] [--provider …]`：development 必须二选一（D9），不再隐式 `pick_worker`。同一变更已有 K 时，`--to` 别的 K 表示改派（原 K 的分支和 worktree 交给新 K），不是加派。
- `show --workers CHANGE`：返回画像。
- 其余 M 命令不变：`review`、`escalate`、`answer`、`withdraw`、`report`、`await`、`block`、`tell`、`halt`。

### 5.5 m.md 引导要点

- 先看“在途冲突”：会和在途变更改同一处的工作，优先派给持有那个变更的 K，排进它的队列，让冲突在同一个 K 手里按顺序解决，而不是到合并时才撞上。
- 再看“同 step / 相关度”：做过本 step 或相关模块的 K，上下文最贴近。
- 上下文余量很低的 K，即使相关也可以考虑新建，派工文本写清它需要的背景。
- 没有合适的接续者时，才用空闲 K 或新建。
- 派工文本写范围、接口和取舍，不复述 step 正文（K 会读文档）。
- `tell` 只用于接口约定和交接，不给 K 加别的 step 的活：那会以当前变更的名义合入（2.7）。

### 5.6 伪代码

```code
-> src/gui/app_nmk_dispatch.rs
nmk_submit(index, actor="n-root-qzgk-tg01-marjie", kind=Development, text="实现真实会话批量下载，见本 step")
  // 浓缩：轮次校验（2.9）、step N 校验、验证段校验（2.3）、建变更 c84
  新增：self.nmk_profile_request(index, manager="m1", change="c84", step="marjie")
  删除：立即 nmk_notify(m1, "submit …")              // 改为画像算好后一并投递

-> src/gui/app_nmk_profile.rs（新增）
func nmk_profile_request(index, manager="m1", change="c84", step="marjie")
  input = nmk_profile::Input::from_ledger(state, "m1", "c84", "marjie")   // 只拷贝需要的台账字段
  usage = self.nmk_usage.clone()                                         // 各 K 最近一次读到的上下文用量
  spawn async:
    profiles = nmk_profile::build(repo, trunk="master", input, usage).await
    send AppEvent::NmkProfiles(path, "c84", profiles)

func nmk_profiles_ready(path, change="c84", profiles)
  text = format!("submit c84 development plan 0 from n-root-qzgk-tg01-marjie; step=marjie\n{}\n{}",
                 change.text, nmk_profile::render(&profiles, rows=6))
  self.nmk_notify(index, "m1", None, MailEntry::new(Some(("c84", 0)), text))

-> src/gui/nmk_profile.rs（新增）
func build(repo, trunk="master", input{step:"marjie", task:"tg01", workers:[k3,k5,k6,k9], open:[c85,c86]}, usage)
  related = files_of(input.history("marjie") ∪ input.history_task("tg01")) ∪ paths_in(step_body)
  for k in workers:
    touched = files_of(k 最近 10 个变更)                  // 已合入读压缩提交，在途读 master...nmk/cX
    row = {k, state, active, queue, same_step, overlap: group2(touched ∩ related),
           worktree: behind(k.tree, "master"), context: usage[k]}
  conflicts = for c in open: (c, worker, files_of(c) ∩ related) 非空
  return Profiles{ rows 排序, conflicts, cases: catalog_status("marjie"), hint: nmk_scheduler::pick_worker(…) }

-> src/gui/nmk_usage.rs（新增，与 2.9、2.3 共用）
func context(kind=Codex, session="01a2279c-…")         // 每次 busy→idle 后台读，结果投 AppEvent::NmkUsage
  file = session_stream::locate_session_file(Codex, session)   // 现有私有函数，改为 pub(crate)
  tail 中最后一条 token_count -> (input_tokens=290000, window=475000)

-> src/gui/app_nmk_dispatch.rs
handle Dispatch{change_id:"c84", to: None, new: false, …}
  新增：development 且未给 --to / --new -> Err("development 需要 --to K 或 --new；见 digest 里的 K 画像")
  新增：development 且已有 K、--to 另一个 K -> 改派：原 K 的活动派工撤销，分支 nmk/c84 交给新 K
  // 浓缩：nmk_resolve_worker、nmk_assign 不变
```

### 5.7 删除 / 新增

| 类别 | 内容 |
|---|---|
| 新增模块 | `nmk_profile.rs`、`app_nmk_profile.rs`（`nmk_usage.rs` 在第 3 批已建） |
| 命令 | `dispatch` 增加 `--new`，development 必须 `--to` / `--new`，`--to` 另一个 K 为改派；`show --workers CHANGE` |
| 删除 | m.md “gsdv 已确定性完成的事”表里与 development 送验相关的行（改为 suite 门槛）；development 的隐式 `pick_worker`；一个变更多 K 的汇总路径（`ResultRoute::WakeManager` 的多 K 部分） |
| 事件 | `profile`（变更、耗时、行数） |

### 5.8 风险与取舍

- 画像多一次后台 git 计算，submit 到 M 被唤醒会晚几百毫秒到几秒；换来 M 少用 `show` 自己查。
- 相关度按文件重合计算，新模块没有历史就没有信号，此时退化为空闲与上下文余量。
- 上下文余量依赖 provider 的文件格式，格式变了就显示“未知”，不影响派工。
- 一个变更一个 K（D8）后，大 step 不能再由 M 拆给多个 K 并行。这与“step 是最小需求单元”一致：需要并行就拆成并列 step。

### 5.9 迁移

画像、`--new` 和 m.md 同批上线；旧 M 会话第一次隐式派 development 被拒时，错误信息说明新用法。台账里多 K 的开放变更（迁移前遗留）按原样完成，不再产生新的。

---

## 6. N 的 skill 引导

不加会话轮换、重开或上下文阈值等机制，M、K 也不加。以下写进 n.md，作为描述而不是规定。

**会话长度**

> 你代表一个节点。对话在同一个 step 上反复往返、范围越谈越大，通常说明这个 step 里有不止一个可以独立验收的部分：向用户指出，并提议在同一 task 下拆成并列 step，各自由自己的 N 继续。对话转到不属于你这个节点的事情上时，告诉用户对应的是哪个节点，请他去那个 N 谈。你是 repo、project 或 task 的 N，而用户要做 step 级的事（提交开发、验收交付、回答某个 step 的问题）时，直接引导用户打开那个 step 的 N。

**决定来自用户**

> 你替用户记录决定，不替用户做决定。用户明确要求提交时，你直接提交。验收结论、退回意见、修订和回答往往要谈几轮：你执行这些命令时它们只是草稿，会显示在用户面前的“待发出”区里，可以反复改写或放弃；用户在对话里输入 `done` 后，gsdv 才把它们发出去。所以起草后告诉用户草稿写了什么，请他检查，不要把草稿当作已经生效。收到 `[NMK done]` 说明后，照它报告的结果继续，不要再执行同一条命令。改完文档后通知下层 N 是你自己的职责，不需要等用户。

---

## 7. 实施计划

| 批次 | 内容 | 依赖 | 验收 |
|---|---|---|---|
| 1 git 原生合并 + 迁移 | `nmk_trunk`、`nmk_branch`、`app_nmk_migrate`；worktree 改为分支；合并队列压缩合入与 `advance`；试用树改用 `merge-tree`；主干分支校验与切换暂停；删除 4.6 所列旧机制；`result` 暂时仍走旧的证据路由（第 2 批替换） | 无 | E2E：`nmk_protocol.sh` 中集成与合入相关段改写为分支模型（派工切分支、K 提交、result 校验三种拒绝、试用树、合入压成一个提交且用用户身份、退回保留分支、未提交改动重叠时等用户、切换分支暂停）；新增 `tests/e2e/third_party/git_trunk_advance.sh` 论证两树快进对未提交改动、暂存区、并发提交（CAS）的行为；狗粮 store 副本上跑迁移：全量提交前的 `.gitignore` 核对、开放变更转分支、`refs/gsdv-nmk/*` 清空 |
| 2 suite 门槛（my_ci 约定） | `nmk_qa`、`nmk_runs`、`app_nmk_suite`、`nmk_evidence`；K `run`；gate 与 land 门槛；租约代持；证据目录与 7 天清理；删除 `--evidence` 路由；`docs/nmk-suite-contract.md` 与样例 Makefile；k.md、n.md 的交付与证据段 | 1（候选提交、合并队列） | E2E：样例项目的 `qa-catalog` / `qa-run`（本机、`QA_ENDPOINT` 为空）覆盖 passed、failed、missing、invalid 重跑一次、benchmark 目标文字不一致、exclusive claim 经 `lease-*` 串行、连续 3 次失败唤醒 M、合入前主干变化时重跑；me-nsh 补两个入口后做一轮狗粮 |
| 3 强制规则 | `nmk_spec`、`app_nmk_spec`、`app_nmk_draft`、`app_nmk_audit`、`nmk_usage`；spec 命令（片段、作用域、lint、case ID）；自动勾选与取消；待确认项、回复面板“待发出”区、`done` 识别；submit 轮次校验；`depend`；gsdv-wf 与 n.md、m.md、k.md 对应段落 | 1（文档与勾选提交走 `advance`）；2（勾选依据门槛结果，case 与 Feature 对应） | E2E：spec 越界、命中台账 ID、改复选框、验证段含代码块被拒；片段不唯一被拒；新 case 得到 ID；case 变化自动取消勾选；合入且全部通过自动勾选；N 直接写文档被归因撤回，用户外部编辑保留；`accept` 只进待确认，覆盖与 `discard`、目标失效自动移除；用户在 TUI 键入 `done` 发出全部快照项，之后起草的不发；桩 provider 在自己的 transcript 里写 `done` 而没有用户键入时不发出；无待确认项时 `done` 不触发；digest 开启的轮次里 `submit` 被拒；回复面板实际渲染出“待发出”区与提示（TUI 截图比对） |
| 4 K 画像 + n.md 引导 | `nmk_profile`、`app_nmk_profile`；submit digest 附画像；`dispatch --new` 与必填、改派；`show --workers`；m.md 派工引导；n.md 第 6 节两段 | 1（分支与合入提交的文件集）；上下文余量复用 3 的 `nmk_usage`、case 状态复用 2 的 Catalog 缓存，前置批次未完成时对应列显示“未知” | E2E：submit 后 M 的 digest 含画像（同 step 的 K 排第一、在途冲突列出、上下文余量取自桩 rollout）；development 不带 `--to` / `--new` 被拒；`--to` 另一个 K 为改派且分支随之交接；skill 文本人工审阅 |

每批完成后更新 [nmk-workflow.md](nmk-workflow.md)，把本文对应章节合并为现行协议；四批全部完成后，本文只作为设计记录保留。
