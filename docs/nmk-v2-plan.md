# NMK v2 实施计划

依据 `docs/nmk-v2.md`（定稿，含 §9 测试政策、§10 回归清单）。路径与行号以 nmkv2 分支 `0c3e25b6` 时为准。

## 0 · 关键事实
- 账本：v1 挂在 `StoredWorkspace.nmk`（`crates/gsdv-core/src/data.rs:840`）和 `StoreFile.closed_nmk`（`data.rs:805`）；`StoredWorkspace` 无 `deny_unknown_fields`。
- 身份：CLI 从环境取 `GSDV_HOOK_ENDPOINT`/`GSDV_WORKSPACE_DIR`/`GSDV_AGENT_ID`/`GSDV_NMK_TOKEN`（`nmk_socket.rs:1138-1152`）；注入在 `terminal_launch.rs:244-269` 和 `workspace/nmk/nodes.rs:1151-1159`；校验 `nodes.rs:994-1014`。
- Codex 覆盖：`terminal_host.rs:212-238`（hooks=false、agents.enabled=false、sleep_tool=false、`! nmk connect`）。Claude：hooks + `crossSessionInbound: accept`（`terminal_host.rs:240-281`）；hook 把 PreToolUse 记忙、Stop/SessionEnd 记闲（`agent_status_hook.rs:105-106`）。
- Codex 源码：`shell_environment_policy.ignore_default_excludes` 默认 true（TOKEN 类变量继承）；`agents.max_concurrent_threads_per_session=N` 内部 +1 → 「M + 20 个 K」写 **20**。

## 1 · 账本（新、空起步、不迁移）
- 位置：`~/.gsdv/nmk/<ws-hash>/ledger.json`（`nmk_worktree::workspace_dir`，跟随 `GSDV_STORE_PATH`）；owner 标 dirty，独立 writer 合并写，临时文件 + rename；写失败沿用 `workspace_store_paused`。`closed_nmk` 删除。store 只留 `nmk_settings`（WorkspaceMode、NmkWorkspaceModels），`NmkDefaults` 保留。
- 新模块 `crates/gsdv-core/src/nmk_ledger/`：
```
Ledger { ns, agents, bindings(N,M), doc_owner(SpecNode→M), changes, declarations(M→K→changes),
         worktrees(change), questions, mail, lanes, land_queue, branches, doc_changes, environment_pause, serials }
Ns { id, label, main, focus: Option<QId> }   // "main"（Main）总在
Agent { id, ns, role: Main|N|M, label, provider, sessions, session_providers, config, stopped_by_main }
Change { id, ns, m, source, kind, text, amendments, plan_specs, reviews, deliveries/merges/results 以 K 标签为键,
         verify, verify_failures, blocks, branch "nmk/<ns>/<id>", base, cancelled, state_since, landed_at, tick_pending }
Worktree { change, repo, path <nmk dir>/worktrees/<change>, cwd, seeded }
Question { id, ns, asker: Gsdv|Main|N|M|K{m,label}, kind: Ask|Proposal(NewN|NewM|Bind|Unbind)|ConfirmStopM|Review|Gate,
           change, text, options, recommend, detail, at, state }
Mail { seq, m, change, kind, text, at, read_m, read_k }
```
- 删除 v1：`NmkWorker`、`NmkYield*`、`NmkActive`、`NmkQueued`、`NmkLogEntry`、`AskUserTarget`、`NmkHandoff`、`NmkManagerQuestion`、`NmkResumeNote`/`RESUME_MARK`、意图常量与函数（`nmk_model.rs:1189-1231`），`NmkState` 的 managers/intents/workers/… 等字段。替换：`NmkChange`→`Change`，`NmkWorktree`→按变更，`NmkDecision*`→`Question`，`NmkRole`→Main/N/M/K（ID `c-`、`n\d+`、`m\d+`）。原样搬：Review、Delivery、MergeStatus、LaneKey、Lane、Integration、SpecSnapshot、EnvironmentPause；保留 `NmkRequirement` 投影。

## 2 · 通信
- 信箱：M 读 `inbox`（给 M 的全文；挂在变更上的信按 K 汇总成「叫醒 k13：c34 未读 2」；无声明变更的信给 M 全文）。K 读 `--as k13 inbox`（名下所有变更全文）。读即已读。N、主对话无信箱。
- 「未读 N 条」：在回复统一出口（`dispatch.rs:76-155`）给 M、K 追加；输出改紧凑文本，`--json` 给测试。
- 兜底通知 `crates/gsdv-core/src/nmk_nudge.rs`：只对 M；进程活、空闲、未读>0、无在途；触发点：写新信、M 由忙转闲、M 执行 `inbox` 后；固定文本；Codex `codex queue`、Claude inbox socket（函数从 `nmk_native_delivery.rs:283-337` 搬）；在途标记只在 M 执行 `inbox` 或进程重启时清；不重发不报卡住。
- **Claude hook 必须过滤子 agent 事件**（带 `agent_id`/`agent_type`），否则后台 K 的 PreToolUse 会把 M 永久标忙（需实测 L3）。
- 删除的 v1 投递：`nmk_digest.rs`、`nmk_mailbox.rs`、`workspace/nmk/mailbox.rs`（`nmk_set_busy` 只留记忙闲+空转熔断+触发兜底）、三层去重、投递熔断、`NativeDelivery`/回执、`workspace/nmk/turn_end.rs`、`codex_turns.rs` 判结局部分、`clear_codex_queue`、`agent_files.rs`、`! nmk connect`（会话 ID 改由 SessionStart hook 登记，兜底：每个请求顺带 `CODEX_THREAD_ID`）。

## 3 · 身份
- 沿用 v1：（已改：按父进程链认人，见 nmk-v2.md §3）`GSDV_NMK_PROC` 让停 M 连带清 K 的进程。
- K 在 M 进程里：Codex 子线程、Claude 子 agent 都按代码推断继承环境 → **需实测 L2、L3**。
- Request 新增：`as_k`（`--as k13`，`^k\d+$`，caller 必须是 M）、`cwd`（软约束，提醒不拒绝）、`codex_thread`（与 M 登记线程不符且无 `--as` → 拒绝）。lease 默认持有人 `<ws>/<M>/<K>`。

## 4 · 生命周期
- N、主对话：终端不在任何视图且空闲超 `GSDV_NMK_PARK_AFTER_SECS` → 停，保留会话；打开或点待确认 → resume。复用 `guard.rs`。
- M：只由主对话 `m stop`；有在途 → `ConfirmStopM` 待确认，确认即强制（连后代进程）；`stopped_by_main` 的 M 不自动拉起。gsdv 重启只恢复未被停、且有在途或未读的 M。M 恢复：先写一封 `Resume` 信（列出要拉起的 K 与变更），以兜底文本作首条 prompt 启动。
- Codex：M `agents.enabled=true`、`max_concurrent_threads_per_session=20`、`max_depth=1`；N/主对话 `agents.enabled=false`。删 `sleep_tool` 覆盖；打开 hooks（SessionStart 登记会话），L1 测耗时。

## 5 · `gsdv nmk` 子命令
- 通用只读：`help [ROLE]`/`rules`、`whoami`、`status [--ns|--all]`、`changes [...]`、`change C`、`docs [...]`、`questions [...]`/`question D`、`log [...]`、`overview [...]`。
- 主对话：`propose n|m|bind|unbind …`、`answer D TEXT`（只答本 NS 的 focus；提议 `--yes/--no`）、`withdraw`、`assign NODE M`、`accept/return`、`m stop|start M`、`cancel C`。
- N：spec 一套（edit/add-step/add-task/add-project/init/drop）、`fact`、`branch`、`submit development|smoke|research NODE TEXT [--m M]`（按绑定路由，无绑定拒绝）、`amend`、`cancel`、`accept/return`（自己的 smoke/research）。
- M：`inbox`、`declare K C…`（幂等确保 worktree，返回路径）/`declare K --none`/`declarations`、`ask`、`withdraw`、`accept/return`、`review`、`block … --wait`/`--hold`（去 `--user`）、`continue`、`halt`。
- K（`--as kNN`）：`inbox`、`worktree C`（幂等）、`result`、`depend`、`ask`（提问者 `m1:k13`）、`halt`。
- 删除：`connect`、`show`、`dispatch`、`await`、`tell`、`escalate`、`report`、`ask-user`、`depend --decision`。

## 6 · UI（TUI → GUI → web）
- core 视图模型 `nmk_view.rs`（替换 `nmk_canvas.rs`、`nmk_replies.rs` 的待确认部分；文档变更挪 `nmk_doc_change.rs`）：NsRow、三 tab（N / M / 概览）、全局待确认按 NS 分组、`NmkViewAction`。
- 概览文档树复用 `nmk_tree.rs`，加「只未完成」「只本 NS」过滤，默认折叠。
- 待确认流程 `workspace/nmk/pending.rs`：设 focus → 确保主对话运行（resume）→ 经 `nodes/input.rs` 粘贴条目+提示并回车（等 raw 模式）→ 打开详情 panel；连点只认最后一项。
- TUI 重写 `gsdv-tui/src/workspace/tui/nmk.rs`、`nmk_replies.rs`、`nmk_graph.rs`、`nmk_graph/{layout,workspace}.rs`，复用 `nmk_graph/tree*`；GUI `nmk_canvas*`、`app_nmk*`；web `NmkPage.jsx`、`NmkPanels.jsx`、`remote_nmk.rs`。UI 不显示 K。

## 7 · Skills
- `assets/skills/gsdv-wf-view/{SKILL,n,m,k}.md` 逐行重写 + 新增主对话 `c.md`（`NmkRole::rules` 补上）。m.md 逐字写入 §3.1 三条；k.md 写明 `--as`、worktree 目录、不提交 NMK 产物。`gsdv-nmk-handoff` 随 Q1 同步。

## 8 · 清理
- core 删：`nmk_native_delivery.rs`（搬走两函数后）、`agent_files.rs`、`nmk_digest.rs`、`nmk_mailbox.rs`、`nmk_fresh.rs`、`nmk_scheduler.rs`、`nmk_priority.rs`、`nmk_legacy_drafts.rs`、`nmk_legacy_suite.rs`、`nmk_last_command.rs`、`nmk_audit.rs`、`nmk_replies.rs`；`workspace/nmk/` 下 mailbox、turn_end、schedule、queue、worker_order、worktree_yield、worktree_check、fresh、route、owner、prepare、upgrade、user_note、audit、`nodes/workspace_n.rs`、`dispatch/{ask_user,report,steps,worker_target,wait}.rs`。
- 改：`codex_turns.rs`、`nmk_block.rs`（删 Route）、`nmk_stall.rs`（只 M 和合入线，不进待确认）、`nmk_overview*`、`nmk_branch.rs`（`nmk/<ns>/<change>`）、`nmk_worktree.rs`+`workspace/nmk/worktree.rs`（按变更，保留 seed）、`nodes.rs`、`dispatch.rs`→`workspace/nmk/cmd/{common,main,n,m,k}.rs`、`nmk_socket.rs`、`lease_cli.rs`、`data.rs`。
- 保留：verify、note_guard、auto_accept、result、lane、trunk、integration、git、seed、plan_spec、snapshot_ref、spec 写入一套、remote、trunk_move、probe、git_check、lease、workspace_env、guard、procs、journal、文档变更一套、turn_loop、coord、upper、nmk_tree、nmk_progress、agent_config、defaults。
- E2E：删 handoff_awaiting、immediate、multi_manager、n_prestart、protocol、schedule、upgrade、wait_items、worktree_yield、tui_nmk_reply_titles、tui_nmk_workspace、`claude_trust.sh`；重写 block_wait、breaker、cancel、env_verify、fidelity、reported_cases、verify_guards、storage_failure、overview、multirepo、tui_nmk*、web_nmk_page；改后保留 multi_repo_spec、spec_sections、workspace_lease、tui_store_unreadable、tui_agent_provider_switch；原样保留 codex_trust、git_*、cow_clone、macos_fseventsd。kittest：删 nmk_autonomy、nmk_stall；重写 nmk_question_detail→nmk_pending、nmk_tree→nmk_overview_tree、nmk_workspace→nmk_ns；改后保留 nmk_doc_track、nmk_entry、store_unreadable。fixture：`nmk_provider.rb` 删 queue list/delete、`/tmp/gsdv` 读取、connect、轮次结局 rollout、hang/connect-turn；新增 `--as` 触发、`.nudges` 记录、Claude 子 agent hook 事件。
- 文档：删 `docs/nmk-v2-design.md`（旧）；重写 `docs/nmk-workflow.md`；`docs/nmk-multirepo-design.md` 删意图和 K 进程段；同步 `tests/e2e/INDEX.md`、AGENTS.md。

## 9 · 验证
- 新 E2E（假 provider）：`nmk_ledger.sh`、`nmk_roles.sh`、`nmk_proposals.sh`、`nmk_pending_flow.sh`、`nmk_mail_nudge.sh`、`nmk_worktree.sh`、`nmk_lifecycle.sh`、`nmk_verify.sh`、`nmk_spec.sh`、`nmk_gate.sh`、`nmk_restart.sh`、`nmk_antispin.sh`、`tui_nmk.sh` 等、kittest（nmk_ns、nmk_pending、nmk_overview_tree、nmk_entry、nmk_doc_track）、`web_nmk_page.sh`。
- 实测：L1 Codex 作 N/主对话（frank）；L2 Codex 作 M（`--as` 归属、并发 20、queue 通知、标题 run-state）；L3 Claude 作 M（只用那一个会话：子 agent 继承环境、socket 通知、子 agent 事件不误标忙、恢复拉起 K、20 个并发）。
- Claude 单会话 harness：`tests/e2e/live/claude_session.sh` + `tests/e2e/fixtures/claude_guard.sh`；状态放 `~/.cache/gsdv-work/nmk-live/`（session id、固定工作区 `ws/`、持久 store 与账本、`live.lock`）；guard shim 只放行 `--resume <该 id>`，拒绝 `--session-id`/`--continue`/`-c`/`--fork-session`/`-p`；每轮断言项目目录下只有那一个 `.jsonl`。
- §10 回归清单逐条对应见原计划报告（1→pending_flow+L1；2→mail_nudge；3→verify restart-mid-gate；4→worktree foreign/blocked；5→spec drop/直接删；6→self_exe 单测+Linux E2E；7→restart；8→不适用；9→规则+verify 的 diff 用例（部分适用）；10→gate；11→spec kill-mid-commit；12→L1/L2；13→tui_nmk；14→规则；15→harness）。

## 10 · 阶段
| 阶段 | 内容 | 依赖 |
|---|---|---|
| P1 | 账本模块 + 单测（不接线） | — |
| P1′ | 假 provider v2；Claude 单会话 harness + shim | — |
| P2 | 删 v1 模块、运行时改用 Ledger、新 Command 枚举骨架、未读后缀、store 调整、删旧测试 | P1 |
| P3a/b/c | 只读命令 / 主对话与 N 命令 / M 与 K 命令（各只碰自己的 `cmd/*`、`nmk_cli/*`） | P2 |
| P4 | 生命周期与兜底通知 | P2（可与 P3 并行） |
| P5 | 视图模型 + 待确认流程 + TUI | P2 |
| P6 / P7 | GUI / web | P5 core |
| P8 | skills | P2 枚举；P3 后终稿 |
| P9 | 文档与索引 | P3–P7 |
| P10 | 实测 L1–L3 | P3、P4 |

## 11 · 待拍板（见与用户的讨论）
Q1 普通 agent 的 `spec submit` 交给哪个 M；Q2 smoke/research/冲突的结果走哪；Q3「空闲未交付」；Q4 读命令次数上限；Q5 谁新建 NS；Q6 `意图：` 行；Q7 `nmk_audit`；Q8 并发换算；Q9 `claude_trust.sh`。

## 12 · 遗留项（实施中记录，收尾前必须处理）
- ✅ 目标分支被改写时提醒在途 K「先 merge」：加载发现规格分支（即目标分支）上一次看到的头已不在分支上（`workflow_load::SpecRewrite`，重启后第一次加载拿规格检出的记录比），`workspace/nmk/rewrite.rs` 记 journal `trunk_rewritten`，给这条 lane 上每个在途变更挂一封 [目标分支改写] 信：还在 K 手里的「先 `git merge 目标分支` 再交付」，已交付（验证、验收、合入中）的「照常进行、不撤回」。K 读全文，M 看到叫醒汇总。E2E：nmk_verify.sh R。
- `halt` 只记 `environment_pause`，没有解除入口：界面要有「确认恢复」（P5）。
- ✅ 文档快照含上层协同节点：`plan_spec.rs` 记快照时顺着 References 往上走（v1 `upper.rs` 的走法），每个协同节点按它自己仓库加载时的提交记入 `references`，每个仓库一个保活 ref；`change C` 列出「节点：文档 @ 提交」。E2E：nmk_spec.sh 7。
- ✅ 疑似空转（subagent 结束唤醒 M）：
  - Claude：能区分。子 agent 结束时 Claude 在 M 的会话里发 SubagentStop（带 agent_id / agent_type），随后用结果唤醒 M。gsdv 给 M 的启动配置加了 SubagentStop hook，收到就算 M 的一次输入（`nmk_turn_loop::TurnLoop::input`），被它唤醒的那一轮不算空转。E2E：nmk_antispin.sh 4（对照：同样的轮次没有 SubagentStop 照样标记）。
  - Codex：**已知限制，标记可能误报**。终端标题只有 run-state（Working / Ready），看不出这一轮为什么开始；rollout 里有（子线程结果作为 inter-agent 消息进了这一轮的输入），但 v2 不读 rollout。Codex 0.179 源码：子线程结束的结果消息 `trigger_turn=false`，只有 M 有未结束的 durable sleep（sleep 工具）或开了 `wake_on_agent_messages`（默认关）时才唤醒空闲的 M，这一轮 gsdv 看不到输入。Codex 0.179 也有带 agent_id 的 SubagentStop hook，但 gsdv 给 Codex 只装了 SessionStart；要用它得先实测（L2）子线程是否沿用这次启动的 hook 配置。误报只在 M 那一行标「疑似空转」，不停进程，M 下一轮有新命令就清掉。
- ✅ 文档变更 feed 的「用户原话字数」：`workspace/nmk/said.rs` 从 gsdv 自己的输入入口记用户对每个 N / 主对话提交的字（不含空白），这个 agent 下一次 spec 提交的 feed 行取走（之后归零）。E2E：nmk_spec.sh 7。
- ✅ E2E 缺口：普通 agent `spec submit` 在 M 不确定时被拒、回复叫它在对话里问用户、带 `--m` 后交出（nmk_proposals.sh 4）；`spec init` / `add-project` / `add-task` 与 `--coord` 脚手架（nmk_spec.sh 7）。

## 13 · v1 功能核对后的决定
- 补：按角色设置（CLI、模型、effort、供应商）；单个 agent 重启、新会话、停止；gsdv 重启后自动恢复在途工作；启动前检查 git 身份；验证证据 7 天后清理。
- 补：手动暂停工作区；目标分支落后远端的标记；启动后迟迟没连上的标记；待确认和变更显示「几分钟前」；TUI 点路径打开文件和翻页键。
- 不要，连同残留字段和参数删除：「全部新会话」、单个 agent 单独设模型、概览的 Live Panel 版（`overview --panel`）、TUI 快捷回复条。
- 不恢复：普通 agent 交活前由 gsdv 核对用户说过 ok；磁盘不足暂停。
- 实测之后做：GUI 文档可编辑；忙闲显示改用 OSC 7501，并删掉判断忙闲的 hook 和 Codex 标题设置（SessionStart 保留）。
