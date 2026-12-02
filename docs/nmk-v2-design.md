# NMK v2 设计稿

状态：设计稿，待用户拍板第 6 节的灰色区域。现行协议见 [nmk-workflow.md](nmk-workflow.md)，本文只写 v2 改动。问题编号 I-xx 指狗粮记录 `~/.cache/gsdv-work/nmk-drive/issues.md`，“诊断”指 `~/.cache/gsdv-work/nmk-diag/report.md`。

## 0. 速览

| 方向 | 现在 | v2 |
|---|---|---|
| 1 关键规则 | 写在 skill 里，靠 LLM 自觉；八轮狗粮反复违反 | gsdv 收口：文档写入、勾选、证据、跨 step 修复都只有一条 gsdv 命令通路，命令校验；N 的决定类命令只在用户回合里、带用户原话；做不到的事后审计 |
| 2 验收 | K 自报证据清单，N 常亲自复验 | step 文档写 case，K 在项目里实现 suite，gsdv 用项目 Makefile 标准入口跑，结果是唯一门槛与证据 |
| 3 合并 | 快照提交链 + 补丁 + 集成 worktree + 两树写工作树；为它加了 strip_foreign、eol 修复、基线迁移 | 每个变更一条分支，gsdv 合并队列推进主干分支；验收前只在分支和试用树里 |
| 4 派工 | M 只凭台账文字派工，gsdv 只给 smoke/research 做确定性派工 | development 仍由 M 派；gsdv 在 submit 时附 K 画像（做过的 step、改过的模块、在途冲突、上下文余量），M 决定 |
| 5 N 会话 | 单个 N 处理整个项目，上下文耗尽（I-35） | 不加机制；n.md 引导 N 发现“用错 N”或“step 该拆”时向用户提出 |

依赖顺序：3 → 1 → 2 → 4。方向 1 的文档提交与勾选、方向 2 的门槛都建立在“主干是真实 git 提交”之上。

---

## 1. 关键规则由 gsdv 强制执行

### 1.1 现状问题

| 规则 | 违反 | 证据 |
|---|---|---|
| 文档只写结论 | step 正文混满变更号、轮次、K、PID | I-41：Migration 项目 cNN 出现 music 337、foundation 209、telegram 187 次，kNN 165 次，PID 54 处；I-42：第八轮新规则下勾选时仍留“验收记录：acceptance/…”和来历句 |
| 勾选只代表全部验收通过 | 叶子勾选 4/15，变更验收 67/68；部分覆盖不拆（I-17） | 诊断 §5、I-17 |
| development 只属 step 的 N | 项目 N 用 `--node` 替 step 提交（第七轮前）；任何 N 都能直接改任何 step 的 `[x]` | 第七轮记录；勾选是对 Markdown 的普通编辑 |
| K 按租约协议用桌面 | `NOWAIT=1`、不 hold、同时持两个租约（I-33）；不申请就跑 GUI（I-34，含 N 自己复验） | I-33、I-34 |
| 跨 step 缺陷由那个 step 修 | M 把 lpsjl1 的租约修复以 c86 名义派给 k1（I-40） | I-40 |
| 证据不进仓库、N/M 不写共享目录 | 574 个证据文件进了 `acceptance/`（I-32）；N 写 `round-2/` 复验记录、M 写 `target/bundles/`（第五轮观察） | I-32、第五轮“观察” |
| N 的命令源自用户意图 | n.md 只写“文档写好后再提交”，N 可以在 digest 触发的轮次里自行 submit、accept、answer，没有任何约束 | 现行 n.md「提交」「验收」两节 |

一个已经证明有效的反例：第七轮把“development 只由 step 的 N 提交”做成 `submit` 的校验后，项目 N 的代交被拒，它自己改走正确路径。规则写进命令就不再依赖记忆。

### 1.2 原则

1. **收口**：受保护的状态只有一条写入通路，就是 gsdv 命令，命令里校验。agent 拿不到别的写法。
2. **审计回退**：做不到收口的（agent 与 gsdv 同一用户，能直接写文件），在轮次结束时比对，违规改动由 gsdv 撤回并告知发起者。
3. **去掉违规的动机**：让正确路径比错误路径省事，例如 K 跑 E2E 用一条 `gsdv nmk run`，比自己排租约简单。
4. skill 只解释为什么，不再承载规则本身。

### 1.3 逐条设计

**R1 需求文档只经 `spec` 命令写入。**
- N 把新正文写到自己的 `$TMPDIR`，执行 `"$GSDV_BIN" nmk spec edit NODE --file F`（CLI 读文件，随请求发送正文）。新增并列 step 用 `spec add-step TASK --title T --file F`，gsdv 生成 6 位 ID。
- 作用域：step 的 N 只能改自己的 step 正文，`add-step` 只能加到自己所在的 task；task N 改 task 引言并可 `add-step`；project / repo N 改各自的 `root.md`。越界一律拒绝。
- lint（拒绝并指出行号）：
  - 词元命中台账里存在的 ID（`c84`、`d19`、`q37`、`k8`、`m2`）。只匹配台账实际存在的 ID，`k8s` 这类词不受影响；
  - 标题行的复选框和 ID 被改动（复选框只归 R2）；
  - 验证段（见 2.2）里出现代码块、项目 catalog 声明的 `suite_paths` 路径、`nmk-*` target 名；
  - step 没有验证段或没有 case 时，`submit development` 被拒（不在 `spec edit` 时拒，允许先写草稿）。
- 写入：gsdv 把正文作为一次主干提交（`spec(marjie): <首行摘要>`）经合并队列推进（见 3.2、3.6），共享目录随之更新。文档的修订过程因此在 git 历史里，正文只剩结论。
- 审计：N 每次 busy→idle，gsdv 对 `gsdv-spec/` 做 `git status`。这一轮里出现、且不是 `spec` 命令写的改动：只有这个 N 忙 → 撤回到主干版本，给 N 一条“用 spec edit”并附它的 diff；同一窗口内用户也可能编辑（外部编辑器）→ 不撤回，在 N 标签上显示待确认横幅（保留 / 还原）。gsdv 内置编辑器的写入算用户写入。见灰色区域 G2。

**R2 勾选归 gsdv。**
- `## [ ]id` 的复选框只由 gsdv 改。勾选条件：该 step 的 development 变更已验收并落地，且落地门槛运行（2.5）里该 step 的全部 case 通过。勾选作为落地的第二个提交写入（`spec(marjie): 验收通过`）。
- 取消勾选：`spec edit` 让 case 集合或某个 case 的描述变了，gsdv 在同一次提交里改回 `[ ]`。回归失败是否也自动取消见 G5。
- smoke、research 从不勾选。非 step 的 N 没有 development 变更可验收，也就无法让任何 step 勾选。
- N 不再写“勾选”这个动作，`n.md` 里相关段落删除。

**R3 development 只属 step 的 N**：已在 `submit` 强制（第七轮），保持不变。v2 另把“变更 ↔ step ↔ 分支”做成一一对应：变更记 `step`，分支 `nmk/c84` 只能由该变更的 K 交付。

**R4 租约。**
- 验收运行由 gsdv 执行（方向 2），gsdv 作为正确的租约客户端：按 catalog 声明的 claims，KIND 字典序逐个阻塞 `lease-acquire`，每个立刻由 gsdv 持有的子进程 `lease-hold`，运行结束杀 hold。证据只来自这些运行，K 不按协议用桌面也污染不了验收证据。
- K 开发期自测用 `gsdv nmk run [CASE…]`：gsdv 在运行槽里替它跑、替它拿租约，结果作为 digest 回来（见 2.5）。比自己排租约省事，这是“去动机”。
- K 仍要临时手动操作桌面时用 `gsdv nmk lease KIND -- CMD`：gsdv 完成 acquire→hold→执行→release，注入 `GSDV_LEASE`。是否提供见 G24。
- 剩余：K 直接操作桌面而不经上述任何入口，gsdv 无法察觉。项目可让桌面驱动（如 deskd 客户端）要求有效 `GSDV_LEASE` 才工作，这是项目侧的强制，不在 gsdv。

**R5 跨 step 修复不进当前变更。**
- 收口：一个 development 变更只有一个 K（G20），M 不能再给 c86 加派 k1，I-40 的那条路径消失。
- 新命令 `defect STEP TEXT`（K，可选，见 G25）或 M 的 `report`：gsdv 把缺陷作为待决项投给那个 step 的 N，并自动 `block` 当前变更里依赖它的部分；修复变更落地后解除。
- 剩余：M 在 `answer` 或 `tell` 里口头让 K 顺手修，gsdv 不理解自然语言，挡不住。缓解：M→K 自由 `tell` 是否保留见 G26；落地门槛的回归运行（G9）至少保证这种顺手修改不破坏别的 step 的 case。

**R6 证据不进仓库、N/M 不写共享目录。**
- `result` 前置校验（3.4）：K 的分支必须已提交、只含自己的提交；新增文件命中 catalog 声明的 `evidence_globs`（如 `acceptance/**`）时拒绝。
- 证据有了固定去处（2.6），K 没有理由再往仓库里放。
- N、M、K 的 busy→idle 审计同 R1，范围扩到整个共享目录（K 在自己的 worktree 工作，但能按绝对路径写共享目录）：gsdv-spec 以外的新改动不撤回（可能是用户的），在该 agent 的下一条 digest 和 M 标签上点名。

**R7 N 的命令源自用户。**
- 范围：`submit`（三种）、`amend`、`accept`、`return`、`answer` 只能在**用户回合**里执行；N 可以建议，不能替用户按下。`notify` 是唯一由 N 自主发出的命令。`spec edit` 是否纳入见 G29。
- 能机械化的部分：
  - **回合来源**。gsdv 自己投递 digest，也自己转发用户在 N 终端里的输入，所以知道每一轮由谁开启。判据取 provider 记录里该 N 最近一条用户消息（Codex rollout 的用户消息事件；Claude 的 `UserPromptSubmit` hook 已带原文）：它以 `[NMK digest` 开头、或早于最近一次 digest 投递，就不是用户回合，命令被拒（“先向用户展示并等他的决定”）。这条直接封住“收到交付 digest 就自己 accept”。
  - **引用原话**。上述命令必须带 `--quote '用户原话片段'`（至少 4 个字），gsdv 校验它是那条用户消息的子串；引用和命令一起记入台账事件 `cmd`，并在回复面板上显示“依据：<引用>”。N 编造意图就得引用一句与之无关的话，用户在面板上一眼可见。
  - 读 transcript 是异步 IO，放在 socket 服务任务里做，结果（消息哈希、时间、是否 digest）附在请求上进入 drain，drain 只做比较，符合 `AppEvent` handler 不做阻塞 IO 的约束。
- 做不到的部分：引用的那句话是不是真的表达了这个意图（用户说“看看 c84”不等于“通过 c84”），gsdv 不理解语义。这一层留给 n.md：建议要说出来让用户确认，用户没给出结论就不执行。
- 更强的替代：`accept`、`return` 不由 N 执行，改为用户在回复面板点按钮，N 只负责展示和记录意见原文（G28）。

**做不到机械强制的**：K 为普通细节请求确认（I-09）、K 绕开 `CARGO_TARGET_DIR`（I-11）、halt 判断（I-28）。这些都没有可校验的外部状态，保留 skill 说明；运行槽自带热缓存（2.5）可以去掉 I-11 的动机。

### 1.4 伪代码

```code
-> src/gui/nmk_socket.rs
parse(["spec","edit","marjie","--file","/…/tmp/n-marjie/body.md"])
  新增 Command::SpecEdit { node: "marjie", body: <CLI 读出的文件内容> }
  新增 Command::SpecAddStep { task: "tg01", title: "真实会话批量下载", body }
  新增 Command::Run { change_id: "c84", cases: ["marjie/k3f9"], plan: 0 }      // 方向 2
  新增 Command::Defect { change_id: "c86", step: "lpsjl1", text, plan: 1 }    // G25
  Result 删除 evidence 字段

-> src/gui/app_nmk_dispatch.rs
handle_nmk_request(req{agent_id: "n-root-qzgk-tg01-marjie", command: SpecEdit{node: "marjie", body}})
  // 浓缩：token、暂停态校验
  Command::SpecEdit -> self.nmk_spec_edit(index, "n-root-qzgk-tg01-marjie", "marjie", body)

-> src/gui/app_nmk_spec.rs（新增）
func nmk_spec_edit(index, actor="n-root-qzgk-tg01-marjie", node="marjie", body)
  target = nmk_spec::resolve(&requirements, actor, "marjie")        // 不是 actor 自己的节点 -> Err("只能写自己的节点")
  ids = state.ledger_ids()                                           // {"c84","d19","q37","k8","m2",…}
  rules = nmk_suite::lint_rules(&self.catalog_cache[trunk_head])     // suite_paths、evidence_globs
  doc = nmk_spec::lint(body, &ids, &rules, target.kind)?             // 命中 ID / 改复选框 / 验证段含实现 -> Err(行号列表)
  (doc, cases) = nmk_spec::assign_case_ids(doc, nmk_spec::cases_of(trunk_text, "marjie"))  // 新 case 补 {#xxxx}
  untick = target.checked && cases.changed
  self.nmk_lane_push(index, LaneJob::Spec{ path: target.document, node: "marjie", body: doc, untick, by: actor })
  reply {queued: true, cases_added: cases.added, cases_removed: cases.removed, unticked: untick}

-> src/gui/app_nmk_audit.rs（新增）
func nmk_audit_idle(index, agent="n-root-qzgk-tg01-marjie", window=(t_busy, t_idle))
  dirty = nmk_trunk::status(shared_dir)                              // git status --porcelain=v2 -z
  new = dirty - self.audit_before[agent] - spec_writes_in(window)
  spec_paths, other = new 按 gsdv-spec/ 前缀分开
  if 窗口内只有 agent 忙 且 用户未在内置编辑器写入:
    nmk_trunk::restore_paths(shared_dir, spec_paths)                 // 回到主干版本
    nmk_notify(agent, "未经 spec 命令的文档改动已撤回：<diff>；用 spec edit")
  else:
    view.audit_banner.push((agent, spec_paths))                      // 用户选保留 / 还原
  if other 非空: nmk_notify(agent + 其 M, "共享目录出现改动 <paths>，agent 不写共享目录")
  journal audit
```

```code
-> src/gui/nmk_socket.rs
serve(...) 收到 Request{agent_id: "n-root-qzgk-tg01-marjie", command: Accept{change_id: "c84", round: 1, quote: "c84 可以，通过"}}
  // 浓缩：读帧、解析
  新增：if NmkRole::of(agent_id) == N && command.needs_user():      // submit/amend/accept/return/answer
          turn = nmk_usage::last_user_message(kind, session).await   // 与画像共用 transcript 读取；Claude 用 hook 缓存的原文
          request.user_turn = Some(UserTurn{ text_hash, at: turn.at, from_digest: turn.text.starts_with("[NMK digest"),
                                             quoted: turn.text.contains("c84 可以，通过") })
  // 浓缩：转入 drain

-> src/gui/app_nmk_dispatch.rs
handle_nmk_request(req)
  // 浓缩：token、暂停态
  新增：if command.needs_user():
          t = req.user_turn.ok_or("读不到你的会话记录")?
          t.from_digest || t.at < view.last_digest_at["n-root-qzgk-tg01-marjie"] -> Err("这一轮不是用户开启的：向用户展示并等他的决定")
          !t.quoted -> Err("--quote 必须是用户最近一条消息里的原话")
  // 浓缩：原有分派；journal cmd 记 quote
```

勾选与取消勾选的写入在合并队列里，见 3.5 的 `LaneJob::Land`、`LaneJob::Spec`。

### 1.5 删除 / 新增

| 类别 | 内容 |
|---|---|
| 新增模块 | `nmk_spec.rs`（task 文件解析、lint、case ID、复选框改写）、`app_nmk_spec.rs`（spec 命令）、`app_nmk_audit.rs`（idle 审计） |
| 新增命令 | N：`spec edit NODE --file F`、`spec add-step TASK --title T --file F`；K：`run`、`defect`（G25）、`lease`（G24） |
| 删除 | `result --evidence`；n.md 的“改 `[ ]`/`[x]`”“验收后勾选”“落地失败时取消勾选”；k.md 的证据存放说明（改为指向 2.6） |
| 改命令 | N 的 `submit`、`amend`、`accept`、`return`、`answer` 增加必填 `--quote`，并要求用户回合（R7） |
| 台账 | `NmkChange.step`（变更绑定的 step ID）；`spec_writes`（每次 spec 提交：节点、提交、发起者）；`cmd` 事件记 `quote` |
| 事件 | `spec`、`spec_untick`、`audit` |

### 1.6 风险与取舍

- N 失去直接编辑文件的自由，写一段正文要“写临时文件再提交”，多一步工具调用。换来的是 lint 每次都生效。
- lint 只认台账 ID，“来历句”（I-42 第二类）这种语义问题挡不住，仍靠 skill。
- 审计撤回有误伤用户外部编辑的可能，所以只在“窗口内只有该 N 忙”时自动撤回，其余交给用户（G2）。
- 同一用户的进程总能绕过：改 `.git`、改 gsdv 台账文件。v2 的目标是让违规“不留下来”和“不省事”，不是对抗恶意。

### 1.7 迁移

1. 先上 `spec` 命令与 lint，审计只报告不撤回，跑一轮狗粮看误报。
2. 现有 step 正文里的过程记录（I-41）不由 gsdv 自动清理：首次对某个 step `spec edit` 时 lint 会逐行报出，N 按 lint 改净。
3. 已勾选的 step 保持 `[x]`；gsdv 接管复选框后，旧勾选视为成立，直到它的 case 集合第一次变化。
4. 审计撤回在误报为零后打开。

---

## 2. 验收以 suite 为准

### 2.1 现状问题

- 证据是 K 自报的 `--evidence` 清单，`- [x]` 全打勾就直接送验（`nmk_scheduler::evidence_complete`）。打勾不等于跑过。
- N 为了让用户放心亲自复验，越来越慢，上下文降到 16%（I-35）；复验时不持租约（I-34）。
- 证据进仓库：574 个 `acceptance/` 文件随合入写进共享目录，后来又因行尾引发假冲突（I-32）。
- “部分覆盖”只能由 N 从证据文字里读出来（I-17），没有机器可读的覆盖关系。

### 2.2 step 文档的验证段

step 正文末尾（或任意位置，唯一一处）：

```markdown
### 需要验证如下
#### 删除被引用的分类 case {#k3f9}
从分类列表删除一个仍被计划引用的分类：弹出“先移除引用”提示，分类保留；…
#### 断网后重试 case {#p2x1}
…
#### benchmark 首屏加载 case 需要达到 p95 ≤ 300ms {#b7q0}
在 1 万条记录的夹具上冷启动 20 次，统计首屏可交互时间…
```

- 每个 `####` 是一个 case，标题以 `case` 结尾；`benchmark` 开头的 case 带“需要达到 <目标>”。
- `{#xxxx}` 是 gsdv 在 `spec edit` 时补上的 4 位 case ID，N 不用写；case 全名 `<step>/<case>`，如 `marjie/k3f9`。pulldown-cmark 开 heading attributes 后预览里不显示（G7）。
- 描述写行为和可观察结果，**不写 suite 的实现**：不出现代码块、测试文件路径、Make target（R1 的 lint）。

### 2.3 Makefile 契约

参照 my_ci 的 QA 标准（项目提供稳定入口，平台调度、执行、存证据，平台不理解业务）。项目根 Makefile 提供两个 target（命名见 G6）：

| 入口 | gsdv 注入 | 项目必须做到 |
|---|---|---|
| `nmk-catalog` | `NMK_OUTPUT_DIR` | stdout 只输出一个 catalog JSON，日志走 stderr；不运行 case |
| `nmk-run` | `NMK_RUN_ID`、`NMK_CASES`（空格分隔的 case 全名）、`NMK_OUTPUT_DIR`、`NMK_LEASES`（`KIND=lease_id`，gsdv 已持有）、`NMK_ERROR_FILE`、`CARGO_TARGET_DIR`（运行槽缓存） | 阻塞跑完所选 case，写 `$NMK_OUTPUT_DIR/result.json`，附件放 `$NMK_OUTPUT_DIR/files/` |

规则沿用 my_ci：`.PHONY` 含两个入口；协议输入缺失退出 2；`@` 防回显污染 stdout；不吞 runner 退出码；需要独占资源的 case 只用 `NMK_LEASES` 里的租约，不自己申请。

catalog：

```json
{
  "schema_version": 1,
  "project": "me-nsh",
  "suite_paths": ["tests/e2e/**", "tests/suite/**"],
  "evidence_globs": ["acceptance/**"],
  "cases": [
    {"key": "marjie/k3f9", "claims": ["desktop"], "timeout_s": 600},
    {"key": "marjie/b7q0", "kind": "benchmark", "target": "p95 ≤ 300ms", "claims": []}
  ]
}
```

result：

```json
{
  "schema_version": 1,
  "cases": [
    {"key": "marjie/k3f9", "status": "passed", "duration_ms": 41230, "files": ["files/k3f9/after.png"]},
    {"key": "marjie/p2x1", "status": "failed", "message": "重试后仍显示离线横幅", "duration_ms": 9120},
    {"key": "marjie/b7q0", "status": "passed", "value": "p95 281ms", "target": "p95 ≤ 300ms"}
  ]
}
```

退出码：0 全部通过；1 有失败；2 协议错误；其它非 0 且有 `NMK_ERROR_FILE`（`{"stage":"environment","code":"…","message":"…"}`）按环境故障处理。

### 2.4 case 与 step 的对应

运行时 gsdv 把三份清单对齐：文档的 case（候选提交里的 gsdv-spec）、catalog 的 case（候选提交上跑 `nmk-catalog`）、result 的 case。

| 情况 | 判定 |
|---|---|
| 文档有、catalog 没有 | `missing`：K 还没实现，不算通过 |
| catalog 有、文档没有 | 警告，不参与判定（文档是需求的唯一来源） |
| catalog 有、result 没有 | `failed: no result` |
| benchmark 的 catalog `target` 与文档“需要达到”后的文字不一致 | `failed: target mismatch`，防止实现悄悄放宽目标（G12） |

### 2.5 何时、在哪里跑

| 用途 | 触发 | 跑什么 | 结果给谁 |
|---|---|---|---|
| 自测 probe | K `run [CASE…] --plan P` | K 分支当前提交上的指定 case（缺省为本 step 全部） | 只给该 K |
| 交付门槛 gate | K `result` | 候选 = 主干 + 本变更分支（`merge-tree` 算出的提交），本 step 全部 case | 通过 → 送 N；否则回 K |
| 落地门槛 land | 用户验收后，主干在 gate 之后变过 | 新的合并提交，本 step 全部 case + 回归集（G9） | 通过 → 推进主干并勾选；否则回 K |

- **运行槽**：`<store 目录>/nmk/<ws>/slots/sN`，detached worktree，按提交切换（只改变了的文件），`target/` 首次用现有预热逻辑克隆，之后保留。槽数上限 `GSDV_NMK_SLOTS`。用户要求“在集成目录用当前源码运行”；集成目录装着所有待验变更，一个变更失败会被算到别的变更头上，所以门槛跑在“主干 + 本变更”的槽里，集成目录只留给用户试用（G8）。
- **调度**：suite 队列 FIFO；队首的 claims 与运行中的冲突时，后面不冲突的可以先跑。claims 由 gsdv 按 R4 申请并持有。
- **超时**：每个 case 用 catalog 的 `timeout_s`，整次运行取总和加余量；超时结束进程树（`GSDV_NMK_PROC` 标记），判 `invalid`。

### 2.6 证据存放

`<store 目录>/nmk/<ws>/evidence/<change>/<run>/`（仓库外，计入磁盘护栏）：

```text
meta.json      用途、候选提交、主干头、分支头、case、claims、租约、起止时间、退出码、判定
catalog.json   本次 nmk-catalog 输出
result.json    项目输出
stdout.log / stderr.log
files/         项目附件
```

- 变更验收落地或撤回之前一律不删。之后的保留期见 G10。
- 送给 N 的交付写明 gate 运行目录、每个 case 的状态、benchmark 的值和目标、失败的首条信息。N 向用户展示这些，不再自己复验。
- `show CHANGE` 列出该变更的全部运行。

### 2.7 失败回到 K

- gate 或 land `failed` / `missing`：变更回到该 K 的活动工作（不开新 plan，记 `gate_round`），K 收到一条 digest：失败 case、首条信息、日志和附件路径。不唤醒 M。连续失败达到阈值后唤醒 M（G11）。
- `invalid`（协议错误、环境故障、超时、租约拿不到）：不算 K 的错。K 和 M 各收到一条说明；gsdv 是否自动重跑见 G11。
- 合并冲突（候选算不出来）：与现在的冲突退回一样，gsdv 在 K 的 worktree 合入主干留下冲突标记，K 解决后再 `result`。

### 2.8 伪代码

```code
-> src/gui/app_nmk_dispatch.rs
nmk_result(index, actor="k3", change_id="c84", text="批量下载完成，断点续传走 …", plan=0)
  // 浓缩：阻塞检查、重复 result 检查
  删除 evidence 参数与 route_result 的清单判定
  head = nmk_branch::check_result(repo, branch="nmk/c84", trunk="master",
                                  others=["nmk/c85","nmk/c86"], deny=["acceptance/**"]).await?   // 见 3.6
  state.result("k3", "c84", text, Some(0))
  self.nmk_suite_enqueue(index, SuiteJob{ change: "c84", worker: "k3", purpose: Gate, head })
  reply {gate: "queued", next: "gsdv 运行 marjie 的 case，结果作为 digest 到来；结束本轮"}

-> src/gui/app_nmk_suite.rs（新增）
func nmk_suite_enqueue(index, job=SuiteJob{change:"c84", worker:"k3", purpose:Gate, head:"9f1e2a"})
  cases = nmk_spec::cases_of(trunk_text("gsdv-spec/…/tg01.task-telegram.md"), "marjie")   // [k3f9, p2x1, b7q0]
  self.suite_queue.push_back((job, cases)); journal suite_queued
  self.nmk_suite_next(index)

func nmk_suite_next(index)
  (job, cases) = 队首中 claims 与运行中不冲突的第一项；没有则返回
  slot = self.nmk_slot_take(index)?                                   // 无空槽则等
  spawn async:
    candidate = match job.purpose {
      Gate  -> nmk_trunk::merge_tree(repo, "master", "nmk/c84")?     // 冲突 -> SuiteDone(Conflict{files})
      Land  -> job.head                                               // 3.6 已算好的合并提交
      Probe -> job.head }
    nmk_slots::checkout(slot, candidate)
    out = evidence_dir("c84", "r3")
    catalog = nmk_suite::catalog(slot, out)                           // make -s --no-print-directory nmk-catalog NMK_OUTPUT_DIR=$out
    doc = nmk_spec::cases_at(repo, candidate, "marjie")               // 候选提交里的文档 case
    leases = nmk_suite::acquire(repo_root, claims_of(catalog, cases)) // lease-acquire 逐个阻塞 + gsdv 子进程 lease-hold
    run = nmk_suite::run(slot, cases, out, &leases, timeout)          // make -s nmk-run NMK_CASES="marjie/k3f9 …" …
    nmk_suite::release(leases)                                        // 杀 hold 进程
    verdict = nmk_suite::judge(&doc, &catalog, &run)                  // passed / failed / missing / invalid，见 2.4
    send AppEvent::NmkSuiteDone(path, job, verdict)

func nmk_suite_done(path, job{change:"c84", worker:"k3", purpose}, verdict)
  journal suite_run; self.nmk_slot_give_back(slot)
  match (purpose, verdict):
    (Gate, Passed)   -> round = state.ready_for_review("gsdv", "c84", nmk_digest::suite_summary(&verdict))
                        nmk_publish_review(index, "c84", round, "gsdv", summary)   // 现有函数
                        self.nmk_run_merge(index)                                    // 试用树加入 c84
    (Land, Passed)   -> self.nmk_land_continue(index, "c84", verdict)               // 见 3.6
    (Probe, _)       -> nmk_notify("k3", nmk_digest::suite_summary(&verdict))
    (_, Failed|Missing|Conflict) -> state.gate_round += 1
                        nmk_notify("k3", "c84 suite r3: 失败 marjie/p2x1 重试后仍显示离线横幅；日志 …/evidence/c84/r3")
                        if state.gate_round >= GATE_WAKE_M: nmk_notify("m1", 摘要)   // G11
    (_, Invalid)     -> nmk_notify("k3" 与 "m1", 环境说明)；按 G11 重排
  self.nmk_suite_next(index)
```

### 2.9 删除 / 新增

| 类别 | 内容 |
|---|---|
| 新增模块 | `nmk_suite.rs`（Makefile 调用、catalog/result 解析、判定）、`nmk_slots.rs`（运行槽）、`app_nmk_suite.rs`（队列、claims、路由）、`nmk_evidence.rs`（目录布局与保留） |
| 新增命令 | K `run [CASE…] --plan P`；N `verify`（可选，G13） |
| 删除 | `--evidence`、`evidence_complete`、`NmkChange.evidence`、`ResultRoute::AutoReview` 的清单判定（单 K 送验改由 gate 通过触发）；k.md 的“证据放 `$TMPDIR`、读数写进 result” |
| 文档 | 实现时新增 `docs/nmk-suite-contract.md`（契约全文与样例 Makefile） |
| 事件 | `suite_queued`、`suite_run`（用途、候选、判定、耗时） |

### 2.10 风险与取舍

- **项目接入成本**：每个项目要写两个 target 并维护 catalog。没有契约的项目怎么办见 G27。
- **suite 不可信**：K 既写实现又写 suite，可能写出“永远通过”的 case。缓解：case 描述在文档里、由用户定；N 展示交付时给出 case 实现文件的 diff 摘要供用户抽查；benchmark 目标文字强制一致。彻底解决需要 suite 由另一个 K 实现，代价是双倍派工，暂不做。
- **慢**：GUI case 串行在 desktop 租约上，门槛排队会比现在的“K 自报就送验”慢。这是换可信度的代价；`run` 自测让 K 在 result 前就知道结果，减少 gate 失败往返。
- **flaky**：同一 case 时过时不过，会让 K 白改。见 G11。

### 2.11 迁移

1. 先发布契约文档和 `nmk-catalog`/`nmk-run` 样例；me-nsh 已有 `native_shell.sh` 等 E2E 脚本，包一层即可。
2. gsdv 侧先上 `run`（probe）和 gate；项目未提供契约时按 G27 处理。
3. 现有 step 补验证段：由各 step 的 N 用 `spec edit` 补 case，gsdv 分配 ID。
4. 开放中、仍按旧证据清单交付的变更：当轮照旧送验，下一轮起走 gate。

---

## 3. git 原生合并

### 3.1 现状问题

现行模型的根本假设是“共享目录的未提交工作树才是事实”，于是每次都要给工作树拍快照、用补丁搬字节。为补这个假设，八轮里先后加了：

| 机制 | 起因 | 规模 |
|---|---|---|
| 快照提交链、临时 index、补丁 `apply --cached`、两树 `read-tree -m -u` 写工作树 | 不动用户 HEAD/index 搬运未提交内容 | `nmk_worktree.rs` 681 行、`nmk_integration.rs` 376 行 |
| 基线前移、升级前基线迁移 | 第二次 result 假冲突（I-15、I-26） | `merged_base` |
| 只合入快照、等待态、`strip_foreign`、备份引用 | 别人的待验内容混进补丁（I-36） | `nmk_own_work.rs` 402 行 |
| 字节精确 git、CRLF 升级修复 | 全局 `autocrlf` 让检出和落地写坏行尾（I-29、I-32、I-38） | `nmk_git.rs` 254 行、`nmk_repair.rs` 179 行、`app_nmk_repair.rs` 290 行 |
| work 引用 | 一个 K 多个变更时保存半成品（I-13） | `refs/gsdv-nmk/work/…` |

同时 me-nsh 在整个狗粮期间只有 2 个提交，其余代码全部未提交（诊断 §1）：用户自己没有任何回退点，NMK 却在替用户维护一套私有版本系统。

### 3.2 模型

前提：项目正常提交。共享目录检出一个分支，称为**主干**（如 `master`，G18）。

| 对象 | v2 |
|---|---|
| 变更 c84 | 分支 `nmk/c84`，派工时从主干头切出 |
| K 的 worktree | `git worktree add` 检出 `nmk/c84`；K 在里面正常提交（G17）；一个 K 同时一个活动变更不变，切换就是换分支 |
| 半成品保存 | 分支本身（换分支前 gsdv 代提交 `wip (gsdv)`），替代 work 引用 |
| 交付 | `result` 时的分支头；补丁 = `merge-base..head`，由 git 计算，不再自己记基线 |
| 门槛候选 | `git merge-tree --write-tree master nmk/c84` 得到的提交，跑在运行槽里（2.5） |
| 试用树（原集成 worktree） | 主干 + 所有门槛已过、待裁决的分支依次合并，用 `merge-tree` 算树，再一次 `checkout -f`；与先进者冲突的显示为等待 |
| 验收落地 | 合并队列：把 `nmk/c84` 合进主干（形态见 G14），必要时跑落地门槛，然后推进主干、更新共享目录 |
| 退回 / amend | 分支保留，同一 K 新 plan；新 plan 开始时 gsdv 在 K 的 worktree `git merge master` |
| 撤回 | 删除分支（先打 tag `nmk/archive/c84` 留底，保留期同证据） |

推进主干的唯一原语 `nmk_trunk::advance(old, new)`：在共享目录用它自己的 index 做两树 `read-tree -m -u old new`（等价于 `git merge --ff-only` 的工作树更新），再 `update-ref refs/heads/master new old`。

- 与用户未提交改动重叠的路径会被 git 拒绝覆盖，不重叠的保留，用户暂存区保留。
- `update-ref` 带旧值，用户刚好提交了新东西时失败，gsdv 在新主干上重算。
- 文档提交（R1）和勾选提交（R2）走同一个原语。

### 3.3 共享目录有未提交改动

v2 里 K 只看得到提交，用户没提交的东西对 K、门槛、试用树都不存在。

- **提示**：N 提交 development、gsdv 派工时，共享目录有未提交改动则在回复和 N 标签上列出文件数和前几个路径，说明“K 基于主干头工作，看不到这些改动”。是否进一步要求干净见 G16。
- **落地被挡**：用户未提交的改动与要落地的路径重叠时，落地不退回 K，而是停在“等用户处理”：N 收到一条说明（列出路径，请用户提交或还原），用户处理后 gsdv 重试。用户提交后主干变了，合并若冲突，再按冲突规则回 K。
- **首次启用**：工作区第一次启用 v2 且有大量未提交改动（me-nsh 的情况）时，NMK 视图顶部给出引导：先提交（打开 gsdv 的提交对话框），再开始派工。gsdv 不替用户提交。

### 3.4 语义对照

| 现在 | v2 |
|---|---|
| 共享目录 = 用户验收过的内容（工作树，不提交） | 主干 = 用户验收过的内容（提交）；共享目录检出主干 |
| 快照 S（工作树含未提交） | 主干头（只含提交） |
| 补丁 base..head，base 由 gsdv 维护 | `merge-base(master, nmk/c84)..nmk/c84`，git 计算 |
| 结果进集成 worktree 供试用 | 门槛通过后进试用树 |
| 验收 → 两树写进工作树，不提交 | 验收 → 合并提交进主干，共享目录快进 |
| 退回 → 从集成移除 | 退回 → 从试用树移除，分支保留 |
| 别人的待验内容进了 K 的树（I-36）→ `strip_foreign` 重建 | K 的分支只合入主干；`result` 时校验分支不含其他在途分支独有的提交，含则拒绝 |
| 用户全局 `autocrlf` → 字节精确 profile + 升级修复 | gsdv 的 git 命令仍不读全局/系统配置；遵守仓库自己的 `.gitattributes`（G19） |

### 3.5 状态机（每个变更）

```text
派工 ─▶ 分支 nmk/c84（从主干头）─▶ 活动（K 提交）─ run ─▶ probe 结果回 K
活动 ─result─▶ 校验（干净、无外来提交、无证据路径）─ 不过 ─▶ 活动（命令被拒）
              └ 过 ─▶ gate 排队 ─▶ 候选冲突 ─▶ 活动（合入主干留标记）
                                 └ 跑 suite ─ 失败/缺失 ─▶ 活动（gate_round+1）
                                            └ 通过 ─▶ 待验（进试用树）
待验 ─return/amend─▶ 活动（新 plan，合入主干）
待验 ─accept─▶ 落地排队 ─▶ 合并进主干 ─ 冲突 ─▶ 活动（退回 K）
                          └ 主干自 gate 后变过 ─▶ land suite ─ 失败 ─▶ 活动（退回 K）
                          └ 推进主干 ─ 与未提交改动重叠 ─▶ 等用户（重试）
                                     └ 成功 ─▶ 已落地（勾选、删分支、通知依赖方）
```

合并队列按验收顺序逐个落地；一个落地在等 land suite 时，后面的排队（G9 决定是否推测执行）。

### 3.6 伪代码

```code
-> src/gui/app_nmk_dispatch.rs
nmk_assign(index, manager="m1", change_id="c84", worker="k3", instructions, plan=Some(0))
  // 浓缩：阻塞检查、台账 dispatch、队列
  if now: self.nmk_branch_prepare(index, "k3", "c84")   // 替换 nmk_spawn_worktree 的快照检出
  // 浓缩：announce

-> src/gui/app_nmk_worktree.rs
func nmk_branch_prepare(index, worker="k3", change="c84")
  // 浓缩：槽位上限、回收（保持现有规则）
  spawn async: nmk_branch::switch(repo, tree="…/worktrees/k3", branch="nmk/c84", from="master")
    // 无 worktree: git worktree add -b nmk/c84 …/worktrees/k3 master
    // 有且装着 nmk/c79: 未提交 -> commit "wip (gsdv)"；git switch nmk/c84（已存在）或 switch -c nmk/c84 master
    // 新 plan: git merge master（冲突留标记，同现有 markers 通知）
  删除：snapshot()、TreeStart{from,onto}、base 记录、work_ref

-> src/gui/nmk_branch.rs（新增）
func check_result(repo, branch="nmk/c84", trunk="master", others=["nmk/c85","nmk/c86"], deny=["acceptance/**"])
  status(…/worktrees/k3) 非空 -> Err("先提交：<文件>")                 // G17 选 gsdv 代提交则改为 commit
  own = rev-list master..nmk/c84
  for b in others: foreign = own ∩ rev-list master..b；非空 -> Err("分支含 c85 的提交 <sha>，只合入 master")
  added = diff --name-only --diff-filter=A master...nmk/c84 匹配 deny -> Err("证据不进仓库：<路径>")
  Ok(head)

-> src/gui/app_nmk_dispatch.rs
resolve_nmk_review(index, origin="n-root-qzgk-tg01-marjie", change_id="c84", round=1, feedback=None)
  // 浓缩：台账记 accepted
  替换 nmk_start_landing: state.land_queue.push_back("c84"); self.nmk_run_merge(index)

-> src/gui/app_nmk_integration.rs（改名 app_nmk_lane.rs）
nmk_run_merge(index)
  // 浓缩：暂停、重入、重试退避检查
  job 优先级：Land(land_queue 队首) > Spec(spec 队列) > Sync(试用树过期)       // 删除 LaneJob::Result：结果改走 suite 队列
  LaneJob::Land("c84") ->
    merged = nmk_trunk::merge_commit(repo, trunk="master", branch="nmk/c84",
                                     message="c84 marjie 真实会话批量下载 (k3)")?   // merge-tree + commit-tree，不碰任何工作树
      冲突 -> Landed::Conflict(files)：退回 k3（沿用 nmk_after_return）
    if tree(merged) != tree(gate 候选): suite 入队 SuiteJob{change:"c84", purpose: Land, head: merged}；结束本作业
    else: self.nmk_land_continue(index, "c84", gate_verdict)
  LaneJob::Spec{path, node:"marjie", body, untick} ->
    new = nmk_trunk::commit_paths(repo, "master", [(path, body′)], "spec(marjie): 改写断网规则")   // body′ 按 untick 改复选框
    nmk_trunk::advance(shared_dir, "master", old=HEAD, new)
  LaneJob::Sync -> nmk_integration::sync(repo, dir, trunk="master", branches=待验分支按顺序)   // 内部改用 merge-tree

func nmk_land_continue(index, change="c84", verdict)
  tip = if verdict.all_cases_of("marjie") 通过:
          nmk_trunk::commit_paths(repo, parent=merged, [(task 文件, "## [ ]marjie" -> "## [x]marjie")], "spec(marjie): 验收通过")
        else merged
  match nmk_trunk::advance(shared_dir, "master", old=state.trunk_head, new=tip):
    Ok -> 删除分支 nmk/c84（打 tag nmk/archive/c84）；台账 landed；notify_nmk_prerequisite_accepted(index, "c84")
    Overlap(paths) -> 状态“等用户”；nmk_notify(source_n, "提交或还原 <paths> 后自动重试")
    Moved -> land_queue 留在队首，下次重算 merged

-> src/gui/nmk_trunk.rs（新增）
func advance(shared_dir="~/…/me-nsh", trunk="master", old="1b42a4e", new="7c0d9e1")
  git read-tree -m -u 1b42a4e 7c0d9e1        // 共享目录自己的 index；重叠的本地改动 -> Overlap(paths)
  git update-ref refs/heads/master 7c0d9e1 1b42a4e   // 旧值不符 -> Moved
```

### 3.7 删除 / 保留 / 新增

| 处理 | 内容 |
|---|---|
| 删除 | `nmk_own_work.rs`（strip_foreign、tainted、备份引用）；`nmk_repair.rs`、`app_nmk_repair.rs` 的 eol 修复（启动状态行 `startup_progress` 移到 `nmk_startup.rs`）；`nmk_worktree.rs` 的 `snapshot`、`snapshot_indexed`、`work_ref`/`save_work`/`work_head`/`drop_work`、`write_patch`、`merged_base`、`rebase`；`nmk_integration::land`；`LaneJob::Result` 与 `merge_queue`；台账 `NmkDelivery.base`、`NmkMergeStatus::Merged` 旧语义、`trees_byte_exact`、`refs/gsdv-nmk/snapshot`、`refs/gsdv-nmk/work/*`、`refs/gsdv-nmk/backup/*`；事件 `strip_foreign`、`eol_repair` |
| 保留 | 每 K 一个 worktree、上限与回收、构建缓存预热、`TMPDIR`、K 单活动变更队列、试用树（改用 `merge-tree` 重建）、`nmk_git.rs` 的环境隔离（去掉 `GIT_ATTR_SOURCE`，见 G19）、两树写工作树（作为 `advance` 的实现） |
| 新增 | `nmk_trunk.rs`（`merge_tree`、`merge_commit`、`commit_paths`、`advance`、`status`、`restore_paths`）、`nmk_branch.rs`（`switch`、`check_result`、分支清理）；台账 `trunk`（分支名与上次推进的头）、`land_queue`、`NmkDelivery{branch, head}`；事件 `trunk_advance`、`land_blocked` |
| 要求 | git ≥ 2.38（`merge-tree --write-tree`），比现在的 2.40 要求还低 |

### 3.8 风险与取舍

- **项目必须提交**：不提交的用户用不了 NMK 的 development。这是前提，不做兼容（非 git / 不提交的工作区只保留 smoke、research，见 G27）。
- **gsdv 在用户分支上提交**：合并提交、文档提交都会出现在用户的 `master` 上，身份和形态需要用户定（G14、G15）。用户在 NMK 运行时切换共享目录的分支，落地暂停并提示。
- **两树快进 vs `git merge`**：用 plumbing 是为了不受用户 hooks、`merge.*` 配置影响；代价是不跑用户的 `post-merge` hook。
- **分支数量**：每个开放变更一条，落地即删，规模可控。

### 3.9 迁移

1. 前置：用户提交共享目录（3.3 的引导）。
2. 停止派工，等合并车道清空（落地中的做完）。
3. 每个未验收、已交付的变更：在主干上从 `base..head` 生成分支 `nmk/cX`（`commit-tree` 一个提交，消息 `cX migrated`）；应用不上的退回 K。未交付的进行中工作：从 work 引用生成同名分支。
4. K 的 worktree 全部改为检出对应分支（无改动的直接 `git switch`）。
5. 删除 `refs/gsdv-nmk/*`，台账打 `git_native` 标记；旧字段读取时忽略。G23 给出另外两种迁移方式。

---

## 4. development 由 M 派工，gsdv 提供全局信息

### 4.1 现状问题

- M 派工时只有台账文字。它不知道哪个 K 改过相关模块、谁手里的在途工作会和新工作冲突，于是要么按空闲随手派，要么在派工文本里用自然语言排先后（I-10 模拟器、I-37 真实会话：“k9/c84 → k5/c85 → 你/c86 串行”）。
- 现有 `pick_worker` 只看“同一节点上次交付的 K”，对 development 不适用：相关性在模块和文件，不在节点。
- 派工延迟：N submit → M dispatch p50 136s（诊断 §3）；第七轮 c84 约 4 分钟，其中 M 用 `show` 查情况占了大头。

用户已定：N 只看单一 step，M 看全局，派工决定权在 M；gsdv 负责把全局事实算好给 M。smoke、research 维持 gsdv 直接派工。

### 4.2 职责边界

| 谁 | 做什么 |
|---|---|
| gsdv | smoke / research 确定性派工；算 K 画像；变更 ↔ 分支 ↔ worktree；suite 门槛；合并队列；单 K 退回原样转交 |
| M | 为每个 development 变更选 K（或新建）；回答 K 的 `ask`；冲突后谁返工（默认回到后落地变更的 K，M 可改派）；跨 step 缺陷 `report`；K 之间接口裁决；`escalate` |
| N | 写文档、提交、展示交付、记录用户决定；从不指派 K |
| K | 开发、写 suite、`run` 自测、`result` |

一个 development 变更是否只派一个 K 见 G20；以下按“一个”写。

### 4.3 K 画像

M 收到 `submit development` 时，digest 里附这张表；`show --workers CHANGE` 可随时再取（计入每轮 3 次上限）。

| 字段 | 内容 | 来源 |
|---|---|---|
| K | ID、标签、Agent/模型、状态（运行 / 停放 / 熔断 / 用户停止） | 台账 |
| 手上的活 | 活动变更、队列、正在 gate 还是待验 | 台账、suite 队列 |
| 同 step / 同 task | 交付过本 step 的变更和结论；同 task 其他 step | 台账 |
| 相关度 | 本 step 的相关文件（同 step 与同 task 历史变更改过的文件 ∪ step 正文里提到的路径）与该 K 最近 10 个变更改过的文件的重合，按目录前两级聚合显示，例如 `src/telegram/ 14 · tests/e2e/third_party/ 3` | git：各变更分支或合并提交的 diff |
| 在途冲突 | 其他在途变更中改过相关文件的：变更、K、重合路径 | git：在途分支 `master...nmk/cX` 的文件 |
| worktree | 是否存在、落后主干几个提交、构建缓存是否已预热 | 台账、git |
| 上下文余量 | 最近一轮输入 token / 上下文窗口，例如 `61% 已用（290k/475k）` | provider 记录：Codex rollout 的 `token_count`（`last_token_usage.input_tokens`、`model_context_window`），Claude transcript 的 `usage` |
| case 状态 | 本 step 各 case 在主干 catalog 里是否已实现 | 主干 catalog 缓存 |

- 只列该 M 的 K，按（交付过本 step、相关度、空闲）排序，最多 6 行，其余合成一行计数。另附 gsdv 按 smoke 规则会选的 K，标明“仅供参考”。
- 画像在 drain 外的后台任务里算（git diff、读 transcript 尾部），算好再投 `AppEvent`，handler 只拼文本。

### 4.4 命令面

- `dispatch CHANGE TEXT --plan P (--to K | --new) [--label NAME] [--provider …]`：development 必须显式选择（G21）；不再隐式 `pick_worker`。
- `show --workers CHANGE`：返回画像。
- 其余 M 命令不变：`review`、`escalate`、`answer`、`withdraw`、`report`、`await`、`block`、`tell`（G26）、`halt`。

### 4.5 m.md 引导要点

- 先看“在途冲突”：会和在途变更改同一处的工作，优先派给持有那个变更的 K，排进它的队列，冲突在同一个 K 手里按顺序解决，不到合并时才撞上。
- 再看“同 step / 相关度”：做过本 step 或相关模块的 K 上下文最贴近。
- 上下文余量很低的 K，即使相关也考虑新建，派工文本里写清它需要知道的背景。
- 没有合适的接续者时才用空闲 K 或新建。
- 派工文本写范围、接口和取舍，不复述 step 正文（K 会读文档）。

### 4.6 伪代码

```code
-> src/gui/app_nmk_dispatch.rs
nmk_submit(index, actor="n-root-qzgk-tg01-marjie", kind=Development, text="实现真实会话批量下载，见本 step")
  // 浓缩：校验 step N、建变更 c84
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
    touched = files_of(k 最近 10 个变更)                  // 已落地读合并提交，在途读 master...nmk/cX
    row = {k, state, active, queue, same_step, overlap: group2(touched ∩ related),
           worktree: behind(k.tree, "master"), context: usage[k]}
  conflicts = for c in open: (c, worker, files_of(c) ∩ related) 非空
  return Profiles{ rows 排序, conflicts, cases: catalog_status("marjie"), hint: nmk_scheduler::pick_worker(…) }

-> src/gui/nmk_usage.rs（新增）
func read(kind=Codex, session="01a2279c-…")              // 每次 busy→idle 后台读，结果投 AppEvent::NmkUsage
  file = session_stream::locate_session_file(Codex, session)   // 现有私有函数，改为 pub(crate)
  tail 中最后一条 token_count -> (input_tokens=290000, window=475000)

-> src/gui/app_nmk_dispatch.rs
handle Dispatch{change_id:"c84", to: None, new: false, …}
  新增：development 且未给 --to/--new -> Err("development 需要 --to K 或 --new；见 digest 里的 K 画像")
  // 浓缩：nmk_resolve_worker、nmk_assign 不变
```

### 4.7 删除 / 新增

| 类别 | 内容 |
|---|---|
| 新增模块 | `nmk_profile.rs`、`app_nmk_profile.rs`、`nmk_usage.rs` |
| 命令 | `dispatch` 增加 `--new`，development 必须 `--to`/`--new`；`show --workers CHANGE` |
| 删除 | m.md 中“gsdv 已确定性完成的事”表里与 development 送验相关的行（改为 suite 门槛）；`dispatch` 对 development 的隐式 `pick_worker` |
| 事件 | `profile`（变更、耗时、行数） |

### 4.8 风险与取舍

- 画像多一次后台 git 计算，submit 到 M 被唤醒晚几百毫秒到几秒；换来 M 少用 `show` 自己查。
- “相关度”按文件重合算，对新模块（没有历史）没有信号，此时退化为空闲与上下文余量。
- 上下文余量依赖 provider 的私有文件格式，格式变了就显示“未知”，不影响派工。

### 4.9 迁移

画像和 `--new` 先上，`--to/--new` 必填在 m.md 更新后同时生效；旧 M 会话第一次隐式派工被拒时，错误信息说明新用法。

---

## 5. N 的 skill 引导：会话长度与用户意图

不加轮换、重开或阈值机制。一个 N 的对话变长只有两种原因：用户在用错 N（在项目 N 里处理各个 step 的事，I-35 的 Migration N），或这个 step 还能拆。n.md 增加一段描述：

> 你代表的是一个节点。对话在同一个 step 上反复往返、范围越谈越大，通常说明这个 step 里有不止一个可以独立验收的部分：向用户指出，并提议在同一 task 下拆成并列 step，各自由自己的 N 继续。对话转到不属于你这个节点的事情上时，告诉用户对应的是哪个节点，请他去那个 N 谈。你是 repo、project 或 task 的 N 而用户要做 step 级的事（提交开发、验收交付、回答某个 step 的问题）时，直接引导用户打开那个 step 的 N。

M、K 同样不加会话机制。

R7 的语义部分同样放在 n.md，作为描述：

> 你替用户记录决定，不替用户做决定。提交、修订、验收、退回、回答问题，都应该是用户在这次对话里说出的结论；你可以给出建议和理由，然后等用户说“可以”。gsdv 会要求你引用用户的原话，这句话应该真的表达了这个决定。改完文档后通知下层 N 是你自己的职责，不需要等用户。

---

## 6. 灰色区域（需要用户拍板）

| # | 问题 | 选项 | 影响 |
|---|---|---|---|
| G1 | `spec edit` 的粒度 | A 整段替换节点正文；B 提交补丁（diff） | A 简单、lint 看全文，但长正文每次全量传；B 省 token，但 N 生成补丁易错 |
| G2 | 用户用外部编辑器改 gsdv-spec | A 按忙闲窗口归因，只自动撤回“只有 N 在忙”的改动；B 一律不撤回，只提示；C 要求用户也只用 gsdv 编辑器 | A 有小概率误伤；B 规则失去强制力；C 改变用户习惯 |
| G3 | lint 词表 | A 只认台账 ID；B 再加“第 N 轮 / round / PID / acceptance/ 链接”模式 | B 拦得多但误报多，需要逐次豁免（豁免记入台账） |
| G4 | 勾选条件 | A 落地且 step 全部 case 通过（gsdv 自动）；B 再加 N 的 `accept --complete` 显式确认 | A 完全机械；B 多一步，但给用户“case 全过仍不算完成”的否决权 |
| G5 | 自动取消勾选 | A 只在 case 集合或描述变化时；B 另加主干回归运行中失败时；C 另加 `report` 被 N 确认时 | B、C 让 `[x]` 始终反映现状，但会因 flaky 抖动 |
| G6 | Makefile 契约命名与 schema | A gsdv 自有 `nmk-catalog`/`nmk-run`；B 复用 my_ci 的 `qa-catalog`/`qa-run` 与其 catalog schema，加 gsdv 字段 | A 简单、本地无上传依赖；B 一个项目同时接两个平台，但 my_ci 的 `qa-run` 依赖 `my-ci-qa` 和上传端点 |
| G7 | case 身份 | A gsdv 分配 `{#id}`；B 用标题文本；C 按顺序编号 | A 稳定但正文多一个标记；B 改标题即断链；C 插入 case 即错位 |
| G8 | 门槛跑在哪 | A 每个候选一个运行槽（主干 + 本变更），集成目录只试用；B 照用户原话跑集成目录（主干 + 全部待验） | A 失败归属清楚，多占槽数 × (worktree + target)；B 省磁盘，但一个变更失败牵连其他 |
| G9 | 落地前重跑与回归范围 | 重跑：A 主干变过就重跑 / B 只在合并树与 gate 候选不同时 / C 不重跑；范围：只本 step / 已勾选 step 全部 / 全 catalog；是否推测执行后续落地 | 越全越可信越慢；GUI case 受 desktop 串行限制 |
| G10 | 证据保留 | A 落地后保留最近 N 次运行；B 按天数；C 保留到该 step 下次变更 | 磁盘与可追溯性的取舍 |
| G11 | 失败与环境故障 | gate 连续失败几次唤醒 M；`invalid` 是否自动重跑、几次；flaky case 是否先自动重跑一次再判失败 | 自动重跑掩盖真实 flaky；不重跑则 K 白改 |
| G12 | benchmark 判定 | A 项目在 result 给 `passed`，gsdv 只核对目标文字一致；B gsdv 解析数值自己比较 | A 通用；B 要定义目标文字的语法 |
| G13 | smoke 的含义 | A 维持：gsdv 直派 K 手工验证，不勾选；B 新增 N 的 `verify`：gsdv 直接跑节点下已有 case，不经 K；C 两者都有 | B 让“验证现状”不再需要 K |
| G14 | 合并形态 | A `--no-ff` 合并提交，保留 K 的提交；B squash 为一个提交；C rebase 后快进 | A 历史完整但杂；B 主干线性、一个变更一个提交，K 的提交只在 tag 里；C 改写 K 的提交 |
| G15 | 提交身份 | K 的提交、合并提交、文档提交各用：用户身份 / `gsdv-nmk` 身份 / 作者 = 用户、提交者 = gsdv；消息里是否带变更号和 K | 影响 `git blame` 与用户历史的可读性 |
| G16 | 共享目录不干净 | A 只提示；B `submit development` 前要求干净；C 只要求 gsdv-spec 与本 step 相关路径干净 | B 最安全但打断用户；A 依赖落地时的重叠检查兜底 |
| G17 | 谁提交 K 的工作 | A K 自己提交，`result` 时不干净就拒；B gsdv 在 `result` 时代提交 | A 历史有意义；B 少一次 K 的失败往返 |
| G18 | 主干 | A 启用 NMK 时共享目录的分支，固定；B 跟随共享目录当前分支 | B 用户切分支时 NMK 的落地目标随之变化，容易误落 |
| G19 | gsdv 的 git 隔离 | A 不读全局/系统配置，遵守仓库 `.gitattributes`（去掉 `GIT_ATTR_SOURCE`）；B 保留现在的全部字节精确设置 | A 与用户自己 clone 的结果一致；B 与 blob 字节一致，但仓库声明 `eol=crlf` 的文件在 K 树里与用户树不同 |
| G20 | 一个 development 变更几个 K | A 一个；B M 可派多个，各自子分支，gsdv 先合子分支 | A 合并模型最简单，也封住 I-40 的加派路径；B 保留大 step 的并行，但与“step 是最小单元”冲突 |
| G21 | 派工是否必须显式 | A development 必须 `--to`/`--new`；B 允许省略，gsdv 用画像第一行 | A 保证是 M 的决定；B 少写一个参数 |
| G22 | 画像规模 | 行数上限（建议 6）、“最近 10 个变更”的窗口、是否读 Claude 节点的上下文用量 | token 与信息量 |
| G23 | 迁移方式 | A 补丁转分支（3.9）；B 未验收的全部退回 K 在新分支重做；C 等全部验收完再切换 | A 不丢工作但有一次性代码；B 简单但返工；C 需要停工窗口 |
| G24 | K 用桌面的入口 | A 只有 `gsdv nmk run`；B 另提供 `gsdv nmk lease KIND -- CMD`；C 保留 K 直接用 Makefile `lease-*` | A 最可控但调试不便；C 就是现在（I-33） |
| G25 | 跨 step 缺陷谁发起 | A 只 M `report`；B K 也可 `defect`，抄送 M；是否自动 `block` 当前变更 | B 少一轮 M；自动 block 可能挡住不依赖修复的部分 |
| G26 | M→K 自由 `tell` | A 保留；B 只保留 `answer` 与派工 | B 封住口头加派（I-40 的剩余路径），但 M 无法主动提醒接口变化 |
| G27 | 没有 Makefile 契约、或非 git、或不提交的项目 | A 只允许 smoke/research；B development 退化为旧的 K 自报证据，交付标“未经 suite”；C 拒绝启用 NMK | A 逼项目接入；B 兼容但两套路径并存 |
| G28 | 验收结论谁按下 | A N 执行 `accept`/`return`，受 R7 校验；B 用户在回复面板点“通过 / 退回”，退回意见取用户在 N 对话里的原话，N 不再有这两条命令 | B 对验收是完全机械的；代价是用户要离开对话点一次按钮 |
| G29 | R7 覆盖哪些命令 | A 只限 submit、amend、accept、return、answer；B 再加 `spec edit`、`spec add-step` | B 防止 N 自行改文档，但用户说“按刚才的讨论写进去”后 N 分几轮写时，每轮都要引用 |

---

## 7. 实施顺序

1. **方向 3**：`nmk_trunk`、`nmk_branch`，分支化 worktree，合并队列，删快照链与修复代码；迁移（3.9）。E2E：`nmk_protocol.sh` 的集成相关段改写，新增 `tests/e2e/third_party/git_trunk_advance.sh` 论证两树快进对未提交改动、暂存区、并发提交（CAS）的行为。
2. **方向 1**：`spec` 命令、lint、复选框接管、审计（先只报告）。
3. **方向 2**：契约文档、`run` probe、gate、证据目录；me-nsh 补两个 target 做狗粮。
4. **方向 4**：画像、上下文用量、`--new`。
5. skill：gsdv-wf（验证段格式、复选框归 gsdv）、n.md（spec 命令、交付展示 suite 结果、第 5 节引导）、m.md（画像使用）、k.md（suite、`run`、提交、证据去处）同批更新；`nmk-workflow.md` 合并本稿结论。
