# N:M:K 协议参考（v2）

本文写给开发者：NMK v2 现在怎么运作，每条对应当前代码。设计与取舍见 [nmk-v2.md](nmk-v2.md)（定稿，§11 是实施中补定的规则）；多仓库（仓库发现、引用、目标分支、车道）见 [nmk-multirepo-design.md](nmk-multirepo-design.md)；各角色的规则原文在 `assets/nmk-rules/`（`gsdv nmk rules`、`gsdv nmk help c|n|m|k` 打印的就是它们）。代码位置相对 `crates/gsdv-core/src/`。

## 进入 NMK

- 第一次打开 N:M:K 视图时 gsdv 检查 git（需要 2.40 以上，`nmk_git.rs`）；没过就弹窗写明原因，留在 Agents 视图（`workspace/nmk_entry.rs`）。过了就从各仓库的规格分支加载需求树。
- 打开工作区时，台账里有在途变更或 M 该读的信，NMK 引擎自己启动，不用先打开 N:M:K 视图，视图也不切换。M 该做的活（没被主对话停的 M 有在途变更或未读信）等工作区的闸门（见「测试环境」）过了再恢复那个 M；被停的 M 不启动，它的在途变更照样验证、合入（那是 gsdv 的事）。N 和主对话不启动。没有这样的活、从没用过 NMK 的工作区什么都不启动（`nodes.rs` 的 `restore_nmk_mode`，`Ledger::ms_with_work`）。
- NMK 运行时（台账、车道、agent 进程）由 `WorkspaceRuntime` 持有，与视图无关：切回 Agents 视图不停任何东西。
- 普通 agent 的 `gsdv spec add-step` / `gsdv spec submit` 要求这个工作区的 NMK 已在运行，否则被拒，让用户先打开一次 N:M:K 视图（`workspace/nmk/cmd/plain.rs`）。

## 角色、进程与身份

| 角色 | ID | 进程 | 职责 |
|---|---|---|---|
| 主对话（`c`） | `c-<ns>`，如 `c-main` | 独立进程，每个 NS 一个 | NS 的整体调度；用户同意后建 N、M、NS，把文档交给 M；处理说不上是哪份文档的待确认；可以改文档 |
| N | `n1`、`n2`… | 独立进程，一个 NS 可以有多个 | 和用户谈一块文档；改文档，用户同意后把它交给 M；smoke / research 自己做；和用户谈定它那块文档的待确认，自己不提 |
| M | `m1`、`m2`… | 独立进程 | 开变更、派 K、读代码验收；唯一有信箱的角色 |
| K | `k` 加数字，由 M 起名，如 `k13` | M 的 subagent，跑在 M 的进程里 | 开发与验证；gsdv 只记 M 的声明 |

- **NS**（`nmk_ledger/ns.rs`）：ID 只用小写字母、数字和 `-`（要进分支名）。新台账从 `main`（名字 Main）开始，之后它和别的没有区别；至少留一个。`Ns::order` 是创建的先后（旧台账读入时补上：main 在前，其余按 ID），tab 按它排，工作区级的事（闸门、没人认领的文档的「指定 M」）归现有的里最早的（`Ledger::oldest_ns`）。新 NS 由界面右键菜单的「新建 NS」（Web 上「+ NS」）或任何主对话 `ns new 名字` 建，建时带上它的主对话；ID 被占时加序号。
- **名字**（`nmk_ledger/name.rs`，唯一的写入者）：`ns rename 本NS 名字`、`m rename M 名字`、`n rename N 名字` 和界面右键的「重命名」走同一个 `nmk_rename`（`workspace/nmk/ns.rs`）。去掉首尾空白，非空，最多 40 个字，NS 之间不重名（不分大小写）。只改显示：ID、分支、会话、文件、进程都不动。主对话的名字就是它 NS 的（`Ledger::label_of`），不另存；一份文档的 N 跟着文档的标题，不能单独改。`--ns` 和 `ns …` 接受 ID 或名字，ID 优先。
- **移除 NS**（`nmk_ledger/removed_ns.rs`）：界面右键（问一次）和 `ns remove NS`（别的 NS 的主对话）。挡住的原因由 `Ledger::keeps_ns` 一处算：最后一个；没停手的在途变更；正在验证、合入或待勾选；别的 NS 的变更在等它的；没答的待确认；它的文档里开始了没做完的 step。移除把这个 NS、它的 agent、停手的变更和它们的 worktree 移进 `removed_ns` 一条记录，所以各处的列表、计数、提醒、查找不用知道有「移除」这回事；`doc_owner`、已结的变更和待确认、信、绑定留在原处，指着不在的 M 的归属不算数。只因为它最早而在它那里的待确认（测试机租约和反复验证、没人认领的「指定 M」）转给下一个最早的。`ns new` 同名或同 ID 时整条放回。事件 `ns`。
- **一份文档属于哪个 NS**（`Ledger::ns_of`，`nmk_ledger/routing.rs`，唯一的规则：N 标签、文档标签、概览、`docs --ns`、`todo`、「指定 M」那一项都用它）：归它的 M 所在的 NS（归属向下继承，见「文档变更交给归属的 M」）；还没有 M 的，归最后写它的主对话或 N 的 NS，没有就看上一级文档的；都没有就是没人认领：只有一个 NS 时算它的（移除了的 NS 留下的除外），有几个时 `ns_of` 是 None，N 标签只在框勾上时列出，`docs` 要 `--all`，不进 `todo` 和计数。认领只有一处（`Ledger::claim`）：agent 写它、`activate` 它，用户在某个 NS 打开它的 N 或把它放回列表。只有没有 M 的文档才记它（`DocSeen::ns`），一有 M 就删掉，同一件事不存两份。step 是它 task 文档的一部分，不单独记。
- **谁做联合验收**（`Ledger::joint`，step → 要等的 step，只由 `nmk_ledger/joint.rs` 写）：`joint STEP --wait STEP… | --off`，主对话和任何 N 都能写，不分 NS；M、K 只看（`change`、`docs`、`todo`）。拒绝：不是 step、已经合入、等自己或连前置一起成一圈。step 从文档里删了，gsdv 把它从登记里去掉并告诉还在等的那个的 M。
  - 还差谁（`Ledger::joint_left`）每次对着文档和台账现算：没勾选、还有在途变更、还欠勾选的都算没完，所以返工会重新挡住。没完时 `result` 和不带 ID 的 `depend` 记下 K 在等（`Change::joint_wait`，只由 `workspace/nmk/joint.rs` 写），变更显示「等 …」；都完了发一封 [等待结束]。已经交付的变更在合入前也看一次，没完就按前置挡住合入。
  - `result` 收下时记下和谁一起验的（`NmkVerified::joint`：要等的每个 step → 它最后合入的变更，直接勾选、没有变更的是空）。轮到它合入、列出的都完了时再比一次（`Ledger::joint_moved`）：有 step 又合入了别的变更，或是交付以后才加进来的，就退回这一轮（`nmk_return_joint`，走现有的退回：新 plan、[退回] 信），K 重新装、重跑联合验收的 case。返工后取消、去掉一个 step、名单外的合入都不算变；旧 gsdv 记的交付没有这一项，照旧合入。
  - 联合验收的 case 是标题以「联合验收」开头的：登记了而一条都没有，和没有验收 case 一样不能开工（`Idle::NoJointCase`）；`--note` 被拒。
  - 同一个 agent 一次激活、或两分钟内陆续激活几个 step，都没登记时，回复提醒一句。
- **一份文档激活没有**（`Ledger::active`，`nmk_ledger/active.rs`，唯一的规则）：`doc_active` 只存用户说过的（节点 → 开始 / 先不做），一个节点取自己或最近上级的那句，都没有就是未激活；对一级说了，下面原来说过的作废。只由主对话、N 的 `activate` / `deactivate NODE` 和界面右键的「开始做」「先不做」写（`workspace/nmk/activate.rs`），普通 agent 的 `spec submit` 也算开始。未激活的：文档变更不发信，`start`、`declare`、`ask`、`result` 被拒，不进 `todo` 的待办、不标「没有 M」，不合入；`docs` 照样列出并标「未激活」。已有的变更由 `follow_active` 在每次台账变化后核对：文档未激活就停手（状态「未激活」，它没答的待确认收回，M 在跑时给一封 [停手] 信），激活了就接着做；旧台账没有这个字段，升级后走的是同一条路。**能不能开工**另有一条规则（`Ledger::idle`，激活、`start`、发 step 的信、文档变更的信、「指定 M」、`todo`、界面都问它）：激活了，而且 step 有验收 case（`NmkRequirement::lacks_case`，加载时用读 case 的那个解析器算；写坏的验证段不算缺，照旧在读 case 的地方报错）。`activate`、`spec submit` 的范围里没做完的 step 全都缺 case 时被拒（`Ledger::without_case`）；一部分缺时回复里列出来，它们不发信、标「缺验收 case」，写上第一条 case 的那次文档变更照常交给 M。已有在途变更的 step 不受影响，勾选了的不算。
- **从列表移除**（`Ledger::unlist`，`nmk_ledger/unlisted.rs`，唯一的写入者）：`unlisted` 是 NS → 被移除的节点（或没有文档的 N 的 ID），连同下面的都不列。只算移除它的那个 NS：它后来归了别的 NS，就在那边照常列出。界面的菜单和 `unlist` / `relist NODE|N…`（主对话对自己的 NS，N 对自己的文档和它下面）走同一个 `nmk_set_listed`（`workspace/nmk/listing.rs`），顺便停掉它的 N（正在回话的调用者除外）。被拒的情况：没停手的在途变更、没答的待确认、激活了没勾选的 step。激活、指派、agent 写它的文档、开变更时 `Ledger::list_again` 让它回来。各处按 `Row::in_ns` 过滤；M 自己的 `todo` 不受影响。事件 `listed`。
- **N、M 与绑定**：主对话 `m new 名字`、`n new 名字`、`m rename M 名字`、`bind N M`、`unbind N M`，用户在对话里同意后执行，立即生效，不进待确认。N 只能绑自己，也能 `assign NODE --new 名字` 给自己的文档新建 M。
- **一份文档的 N**（`Agent::node`，`workspace/nmk/node_n.rs`）：仓库、project、task、step 各有自己的 N，最多一个；用户在 N 标签里点那一行的 `>_` 时当场创建，不提议、不进待确认，之后打开的还是它（会话续用）。建在文档所属的 NS，文档还不属于任何 NS 时建在点它的那个 NS；名字是文档标题，文档改名时跟着改；绑着文档的 M（从归属算，不另存绑定）。角色文件写明是哪份文档（级别、ID、标题、文件路径）和它上面要先读的文档（`nmk_model::above`，从上到下）。它的第一个会话自己先跑一轮：读规则、读文档，用一句话说现在到哪，等用户（`nmk_nudge::NODE_TEXT`）；恢复会话时没有这一轮。step 的正文在 task 文件里，两边的 N 都能写，`spec edit` 找不到原文时重读再改。
- **启动**（`workspace/nmk/nodes.rs`）：先结束这个 agent 上一代留下的进程（崩溃或 gsdv 重启留下的，按 `GSDV_NMK_PROC` 找）；CLI、模型、effort 和 provider 来自「角色设置」（见下）；记下的会话在同一个 CLI、同一个供应商上就 resume，否则开新会话并交接（见「换供应商」；`nodes/choice.rs`）。启动时只给一行（Codex 的 developer instructions，接在用户自己的后面；Claude 的附加 system prompt，所以每次恢复、对话压缩之后都在）：它是谁，和「Read this first: `<nmk 目录>/prompts/<agent>.md`」（`nodes/role_prompt.rs`）。其余都在这个角色文件里：N 负责哪份文档、它上面要先读哪些，M 的 K 怎么写命令，「每次启动后先跑一次 `gsdv nmk rules`」。角色文件只由 `nodes/role_file.rs` 写：每次启动时，和 agent 在跑、内容变了时（文档改名、移动、上面的文档变了）；内容一样不写。它跟着 agent 留着，不清理（台账不删 agent）；`prompts/` 里别的文件是 v1 留下的，不动。规则由命令给，所以恢复的会话读到的也是当前规则。所有 agent 的 cwd 都是工作区根，`TMPDIR` 是 `<nmk 目录>/tmp/<agent>`（K 和它的 M 共用）。
- **角色设置**（`nmk_agent_config.rs`，存储格式和旧格式的转换在 `nmk_stored.rs`；唯一写入口 `workspace/nmk/settings.rs`）：每个 NS 一份，所有工作区共用的「全局默认」一份。一份里分两种角色：主对话和 N 共用一个（对用户来说都是陪他聊的 agent），M 一个；各有 CLI，以及 Codex、Claude 各自的模型、effort、供应商（Claude 的是配置名）。取值顺序：这个 NS → 全局默认 → 内置（模型、effort）或工作区（CLI、供应商）。K 没有设置，它跑在 M 里；单个 agent 也没有。界面右键菜单的「角色设置」打开：TUI 是每个 NS 一个子菜单加表单，GUI 是每个 NS 一个 tab；Codex 和 Claude 各占一块。「全局默认」多一个按钮（TUI「批量提交」，GUI「批量保存」，`NmkModelSettings::follow_global`）：保存全局，并清掉本工作区每个 NS 自己设的，不管改没改过，之后都跟全局走；TUI 的表单一次一个角色，只清这个角色。
  - 保存时，gsdv 把所有工作区正在跑的 NMK agent 逐个比一遍：它现在用的 CLI、模型、effort、供应商，和它下次启动会用的。有不一样的就先问一句：谁会重启、其中谁换成新会话。确认就保存并把它们一起重启，不看角色、不看忙闲；取消就什么都不存。都一样就直接保存。没在跑的下次启动时用新设置。
  - 确认后某个 agent 眼下不能启动（如 M 的仓库读不到 git 身份），它的旧进程照跑，弹一条原因，下次启动才用新设置。工作区自己的 CLI、供应商（NMK 没设时继承它）改了不触发重启：下次保存角色设置或下次启动时生效。
- **换供应商**（`nmk_ledger/conversation.rs`）：能不能接着原会话只由 `Recorded::resumes_on` 决定：换了 CLI 或 Codex 供应商就不能（Codex 拒绝把线程拿到别的供应商上恢复）；换 Claude 的配置名照旧 `--resume`（没有实测过）。不能接着时：
  - 新会话登记的那一刻，台账把旧会话（CLI、会话 ID）记为这个 agent 的上一段对话，把每个 K 的线程也记下来。K 的线程从它自己的命令里来：Codex 带 `CODEX_THREAD_ID`，Claude 只知道它在 M 的哪个会话里。再换一次时，中间没说过话的 K 保留更早的那段。
  - `gsdv nmk history [--before N]` 打印调用者上一段对话的末尾（`--as kNN` 是那个 K 的）：两种 CLI 都转成同一种纯文本，消息、命令和截短的输出，从旧到新，一页约 24 KB，开头写明怎么往前翻。文件从末尾按块读，在后台跑（`nmk_transcript/`）。K 的 Codex 线程开头是 M 对话的副本，不算它的；Claude 的 K 按它跑过的 `nmk --as kNN` 命令在 `<会话>/subagents/` 里认文件。
  - M 的 [恢复] 信换成另一种写法（只有一封）：说明换了什么、列出还有在途变更的 K、让每个 K 先看 `history` 再 `inbox`。主对话和 N 的第一条输入是先读规则、再看 `history`，用一句话说接上了什么，然后等用户。没答完的待确认再打开它时重新带入。
  - 「新会话」是手动忘掉，不交接，`history` 也清空。
- **注入的环境**：`GSDV_NMK_PROC=<工作区>/<agent>/<代>`（只用来停进程，见「生命周期」），以及所有 gsdv 终端都有的 `GSDV_HOOK_ENDPOINT`、`GSDV_WORKSPACE_DIR`、`GSDV_AGENT_ID`、`GSDV_BIN`。
- **Codex 启动参数**（`workspace/terminal_host.rs`）：
  - M：`agents.enabled=true`、`agents.max_concurrent_threads_per_session=20`、`agents.max_depth=1`；
  - N 和主对话：`agents.enabled=false`，免得绕过 M 自己派 subagent；
  - 所有角色：`--no-daemon`、一次性的目录信任覆盖，以及本次启动的 SessionStart hook。
- **Claude 启动参数**：`--settings` 里挂 SessionStart 的 `agent-status-hook --nmk`，并设 `crossSessionInbound: "accept"`，让 gsdv 的通知能进 inbox socket。并发用 Claude 的默认值。
- **认人**（`workspace/nmk/cmd/mod.rs`）：
  - 每条 `gsdv nmk …` 经工作区的 hook socket 送到运行中的 gsdv。socket 任务取对端 pid，在 drain 之外读出它的各级父进程（`hook::peer_ancestry`、`process_ancestry.rs`）；drain 只在内存里比对，最近的一个由 gsdv 启动的 agent 进程就是调用者（`nodes/caller.rs`）。pid 和启动时间都要相同。
  - agent 的终端还在打开、进程号还没报到 drain 时，认不出的命令先留着，等 `TerminalSpawned` 再认。
  - 上级里没有 NMK 进程的（普通 agent；父进程已退出的 `setsid`、`nohup`、tmux 里的进程）被拒，回复说明原因和该怎么做。
  - hook 同样按进程归属：gsdv 启动时挂的 hook 带 `--nmk`；全局 hook 在 NMK 进程里发来的 `agent.session` / `agent.files` 被丢掉（`from_nmk_agent`；已脱离父进程的再看它继承的 `GSDV_AGENT_ID`）。
  - `--as kNN` 只在 M 的进程里有效，名字必须是 `k` 加数字。
  - Codex 的命令还带 `CODEX_THREAD_ID`。第一次见到的线程登记为这个进程的会话；之后从别的线程（K 的子线程）来、又没带 `--as` 的命令被拒。
- **会话登记**：Claude 的 SessionStart hook 在启动时报会话 ID 和 inbox socket（`CLAUDE_CODE_MESSAGING_SOCKET`）；Codex 在第一轮报。Claude 的 hook 没报时，它的第一条 `gsdv nmk` 命令带的 `CLAUDE_CODE_SESSION_ID`、`CLAUDE_CODE_MESSAGING_SOCKET` 登记；已登记的会话不会被别的（如嵌套的 `claude`）覆盖。
- **回复**：成功打印紧凑文本（`--json` 改成 JSON），被拒时退出码非零并写明原因。调用别的角色的命令时回复「`X` is not a command of …」。

## 台账

- 位置：`<store 目录>/nmk/<工作区路径的 xxh3>/ledger.json`。store 目录是 `GSDV_STORE_PATH` 的父目录，默认 `~/.gsdv`。新台账只有 NS `main` 和 `c-main`，v1 的 store 键既不读也不迁移。
- 字段（`nmk_ledger/mod.rs`，每个字段只由注释里写明的模块写）：
  - 组织：`ns`、`removed_ns`（移除了的 NS，连同它的 agent、停手的变更和 worktree）、`agents`（主对话、N、M，含会话、收到过的待确认和 `stopped_by_main`）、`bindings`（N–M）、`doc_owner`（节点 → M）、`dispatched`（节点 → 最近派它的 agent）、`joint`（负责联合验收的 step → 要等的 step）、`unlisted`（NS → 从它的列表移除的）。
  - 工作：`changes`、`declarations`（M → K → 变更）、`worktrees`、`questions`、`mail`。
  - 合入：`lanes`、`land_queue`、`branches`（目标分支）。
  - 文档：`doc_changes`（文档变更流）、`doc_seen`（每个节点上次读到的内容哈希）、`doc_repos`（见过的仓库和它的规格分支）。
  - 其他：`environment_pause`、`serials`（ID 计数，删掉的记录不会把 ID 让出去）。
- 运行时持有唯一一份台账，只在 drain 里改；由 store writer 合并写盘（`nmk_ledger/file.rs`、`store.rs`）。写盘失败时 NMK 暂停：只有读命令能用，旧文件保留，下一次写成功后自动恢复。
- **做完的移出台账**（`nmk_ledger/done.rs`）：台账每次整个重写，只留在做的和每件做完的一小条（谁、哪个 step、什么时候合入或取消、快照；问题的正文、选项、结果）。变更已合入或取消、不再欠勾选后，它的交付和各轮验收；问题答复、撤回后，它的说明和答复，在台账旁边的 `done/cN.json`、`done/dN.json`，一件一个文件，内容是移出前的整条记录，gsdv 不删。
  - 顺序：store writer 先写好这些文件（原子写），再写台账；结果回到 drain，内容没再变的才从台账去掉、标 `in_done`，正在合入的留到下次。文件写不进去就留在台账里，下次写台账时再试。旧台账读入时欠一次写，启动后自己移出去。
  - 还在等一个问题的变更，放行的信要引用答复：放行之前答复留在台账。
  - `change C`、`question D`、`questions --all` 要用到时在后台读回来，回复和移出前一样；文件没了就照样回复其余部分并写明是哪个文件。
- K 不是台账里的 agent。gsdv 只记 M 的声明 `declare kNN C…`，用它路由信件、找 worktree；K 有几个、什么时候开关，都由 M 决定。

## 信件

- 只有 M 有信箱，信的内容只存在台账里（`nmk_ledger/mail.rs`）。N 和主对话没有信箱：gsdv 不往它们的对话里写，只有两个例外：换供应商开新会话时的第一条输入，和用户打开它时归它谈的待确认（见「待确认」）。
- 每封信属于一个 M；挂在某个变更上的信，归被声明在这个变更上的 K 读。
- 类别：[文档变更]、[约定更新]、[接手]、[请求]、[答复]、[撤回]、[冲突]、[恢复]、[验证失败]、[等待结束]、[退回]、[已合入]、[已取消]、[改了 case]、[看代码]、[合入受阻]、[目标分支改写]。
- M 的 `inbox`（`workspace/nmk/cmd/m.rs`）：
  - 全文给出它自己的新信：没挂变更的，以及挂在没有 K 声明的变更上的；
  - 挂在已声明变更上的新信，每个（K, 变更）只给一行「叫醒 kNN：C 未读 N 条 [类别]」；只剩 [已合入] 的写成「C（kNN）已合入，不用叫醒 kNN」；有 [文档变更] 的附上换快照的 `declare`；[约定更新] 不换快照，不附；
  - 末尾列出它和它的 K 问过、用户还没答的问题。
  - 读过即已读。
- 读过的信移出台账（`workspace/nmk/mail_archive.rs`、`Ledger::take_read_mail`）：每次 `inbox` 之后，M 自己读过的信，以及已合入、已取消的变更上读过的信（声明的 K 读过；没有 K 声明时 M 读过）写进日志（事件 `mail`，全文不截断）并从台账删掉。没读的信和在途变更的信一直留着。`log C`、`log --agent M` 查得到，直到日志轮转掉。
- K 的 `--as kNN inbox`：它名下所有变更上未读的信（全文）、它的变更和 worktree、它还没得到答复的问题。一封信只被一个 K 读一次；变更转给另一个 K 时，没读的信跟着走。

## 未读行与兜底通知

- **主通道**：给 M 和 K 的每条回复末尾都有一行「未读 N 条（`gsdv nmk inbox`）」，K 的是 `gsdv nmk --as kNN inbox`（在 `cmd/mod.rs` 唯一的回复出口加上；`--json` 里是 `unread`）。N 和主对话的回复没有这一行。
- **兜底通知**（`nmk_nudge.rs`、`workspace/nmk/nodes/nudge.rs`）只发给 M，不看它忙不忙：两种 CLI 都自己排队。每个 tick 检查一次（唯一的定时路径），M 的进程在跑（暂停时都不在跑）、会话地址已知时：
  - 有信写下 30 秒（`GSDV_NMK_MAIL_NUDGE_SECS`）还没读：发「看看 inbox：运行 `"${GSDV_BIN:-gsdv}" nmk inbox`」。变更上的 [验证失败]、gsdv 写的 [退回]、[冲突] 和 K 问题的 [答复] 不等这 30 秒，下一个 tick 就发：K 停着，只有 M 能叫醒它（`Ledger::tell_m` 按信的类别定）。M 自己 `return` 写的 [退回] 对它算已读，`return` 的回复里写明叫醒哪个 K。M 跑 `inbox` 之前只发一次。
  - M 的进程（它自己和它的 K）30 分钟（`GSDV_NMK_QUIET_NUDGE_SECS`）没跑过 `gsdv nmk` 命令，还有事没做完：有该它做的 step 或变更时发 `nmk_nudge::TODO_TEXT`（跑 `todo`；变更上有用户还没答的问题就算在等用户，K 忘了 `depend` 也不催），只剩未读时发「看看 inbox」。送到后重新计时；之前那句被 Esc 掉了也由它补上。
  - 没做完是指有未读，有归它、没勾选、没有在途变更、前置已完成的 step，或有轮到 M 推进的在途变更（`nmk_read::needs_m`：不在等，也不在验证、合入；等 M 读代码的算它的）。gsdv 不记、不判断单个 K。
- Codex 用 `codex queue --thread <会话> --message=…`，Claude 写进它的 inbox socket；15 秒内没送到算失败。失败等于没发，30 秒后的检查按同样的规则再试。
- journal `nudge`：`text` 是 `todo` / `inbox`，`quiet` 表示是不是因为安静太久。
- 忙闲只用于界面显示、停放 N、防止休眠和「疑似空转」标记。来源只有一个：CLI 自己在终端里发的 OSC 7501（`program_status.rs`，普通 agent 也走它），没有 hook，不读标题：
  - 状态：忙（`working`）、等用户（`blocked`，权限、提问、登录；它下面任何一项在等也算）、上一轮出错（`error`）、空闲（`idle`、`done`）。CLI 不发时只有「在跑」。进程一退出，状态就没了。
  - 一轮从忙开始，到空闲或出错结束；中途等用户仍算这一轮。
  - Codex 一启动就发，不用问；一轮结束（`done`）时它的子 agent 可以还在跑。
  - Claude 先问终端支不支持（`OSC 7501 ; ?`），gsdv 回答后才发；后台的子 agent 没跑完，它一直报 `working`，所以 M 等 K 时显示忙，K 结束后接着做的那一段也还是同一轮。
- M 每次启动，第一条输入是「先跑 `rules`，再读 `inbox` 并把信里要做的做完」（`nmk_nudge::FIRST_TEXT`），同时算作一条在途通知；之后的轮次不用重读规则。

## 文档变更交给归属的 M

文档在各仓库的规格分支上。主对话和 N 用 `gsdv nmk spec …` 改，普通 agent 在用户同意后可以 `gsdv spec add-step`。改了就是派活，没有单独的「提交」。

**写入**（`workspace/nmk/spec.rs`、`spec_commit.rs`）

- 在后台把编辑合到规格分支头上，检查作用域、ID 和引用，以用户身份提交，不碰任何工作树。分支用 `nmk_trunk::advance` 推进（gsdv 被杀也不留 `<branch>.lock`），之后同步 gsdv 自管的规格检出。
- 每条都要 `--why`（一行，最多 120 字）。`## 测试环境` / `## 约定` 只能用 `fact` 写；新加的 `目标分支：` 行被拒（目标分支用 `branch` 设）。
- 回复要等装上的加载已经有这次提交才发出（`spec_reply.rs`、`load_check.rs`），所以调用者的下一条命令找得到它刚写的节点。回复写明每个改动的节点去了哪：「文档变更 NODE → mX」（有在途变更时加「挂在 cN 上」），或「已进待确认 dN」。

**`docs/` 里的材料**（`workspace/nmk/spec_docs.rs`、`nmk_docs_index.rs`）

- 主对话和 N 直接写在用户的仓库目录里，写完 `spec docs NODE --why T`：把这个仓库或 project（给 task、step 时是它的 project）的 `docs/` 里没提交的新增、修改、删除做成规格分支上的一个提交，和 `spec edit` 同一条队列、同一种推进，不推送。只看这一个文件夹，用户别的改动和暂存不动；被 `.gitignore` 忽略的不提交。没有要提交的就回一句。
- 检出就在规格分支上时，提交后这些文件不再是未提交的。检出在别的分支上时文件和那条分支都不动；规格分支上同一个文件后来也改过，就把两边合起来，同一处改得不一样时拒绝，写明是哪个文件。
- 推进分支时，检出里没提交的 `docs/` 文件和新提交内容一样，不算挡路（K 交付的正是它）；不一样照常挡住，什么都不写。

**用户在界面上编辑**（`workspace/nmk/doc_save.rs`、`nmk_doc_text.rs`）：TUI、GUI 的 NMK 视图里，树上任何一级打开的文档都能编辑，四级走同一条保存路径。

- 保存把这个节点自己的正文（仓库、project 是整个文件，task 是第一个 step 之前，step 是标题下面的正文）换到规格分支头上，以用户身份提交（`spec(user): edit …`），别的节点一个字节不动；之后按直接提交发现和路由（编辑者记为 `git`）。
- step 的验证 case 和 `spec edit` 同一套处理（`nmk_spec::put_step_body`）：新 case 由 gsdv 编号；改了 case 的已勾选 step 取消勾选，重新进 `todo`；只改别的正文，勾选不动。手写后直接提交、没有 ID 的 case 见下面「case ID」。agent 的文字检查（账本 ID、仓库路径、引用）不用在用户的文字上。
- 编辑开始后这个节点的正文变了，拒绝保存（gsdv 这期间补上的 case ID 不算，保存时按标题留住）；草稿留着。GUI 把新版本摆在草稿旁边，「标为已合并」之后才能保存；TUI 只提示，放弃草稿后看到新版本。别的节点变了不影响。
- 正文里出现 step 标题行、git 拒绝（如工作树里有未提交的同一文件）时报原因，什么都不写，草稿留着。
- 有未保存草稿时打开别的内容先问：取消 / 丢弃 / 保存。GUI 切到别的工作区再回来，草稿还在；退出 GUI（关窗口、Cmd+Q）时列出未保存的文档，先问同样三选一，保存全部成功才退出。

**发现变更**（`workspace/nmk/doc_route.rs`、`nmk_ledger/doc_seen.rs`）

- NMK 引擎在运行的工作区，gsdv 每 30 秒在后台读一次各仓库规格分支的本地头（`workspace/nmk/probe.rs`，只读引用，不 fetch），头变了才加载一次文档；没变就什么都不做。所以在别处直接提交、pull 之后，不用回到 gsdv 窗口也会派活。gsdv 自己的提交、窗口重新获得焦点仍然立即加载。
- 每次加载，把从规格分支读到的每个节点的内容哈希（不算 case ID，它是 gsdv 自己写的；旧版 gsdv 记下的带 ID 的哈希也认）和 `doc_seen` 比较，得出改了、新增、删掉的节点。不管是谁改的（spec 命令还是直接提交），重启前后都一样。
- 基线按仓库建：一个仓库第一次读到时只记录，不算改动，后来加进工作区的仓库也一样。规格分支上还没有规格的仓库也记为见过，之后写进去的节点（如 `spec init`）都算新增。换了规格分支（`branch 仓库 分支`）按第一次读到算：两条分支的差异不是谁改的，不取消、不通知任何变更；只有 gsdv 刚替 agent 写进去的节点照常算改动。
- 改动记在持有回复的那次 spec 写入的调用者头上；没有这样的写入，就是直接提交，编辑者记为 `git`。

**路由**（`nmk_ledger/routing.rs`），按顺序：

1. 节点有在途变更：信挂在那个变更上，给它的 M，由它的 K 读。
2. 否则交给节点的 M：节点自己的 `assign`，没有就取最近的、被 assign 过的上级（step 上的指定优先于 task 上的）。
3. 节点没有归属，编辑者是只绑定了一个 M 的 N：给那个 M；改的是 step 时，这个 step 从此归它。
4. 以上都不成立：没有 M。下面没有没完成的 step 时什么都不用做；有的话按谁写的来问（`doc_route.rs` 的 `nmk_without_m`，`nmk_ledger/which_m.rs`）：
   - 主对话或 N 用 `spec` 写的：用户就在它面前。回复写明「… 有 N 个 step 还没有 M。现在就问用户：…」和用户同意后要跑的 `assign`，不进待确认。用户没答就先放着：界面、`docs`、`todo` 标着「没有 M」，不催。
   - 没人在聊的改动（直接提交、编辑器里保存、普通 agent 的 `spec add-step`）：在文档所属的 NS 提一项「指定 M」的待确认。一件事只提一项，提在改过的文档里最上面的那个（step 算它的 task）；已经有一项罩着它时不再提。

「指定 M」那一项的内容全是现算的（`Ledger::route_changes`，每次加载和台账变化后对一次，`nmk_follow_docs`）：有几个 step、哪些 M 可选、推荐谁（这个 NS 唯一的 M，或旁边的文档归的那个 M；没有 M 时问要不要新建）。理由没了它自己消失：step 都有了 M、做完了、删了，或上面又提了一项（「并入 dN」）。旧台账里按层各提一条的，第一次加载时按同一规则并掉。

节点有 M 只有一种方式（`Ledger::assign`）：记下归属，删掉「哪个 NS 写的」，罩在里面的「指定 M」一起答掉。主对话的 `assign NODE M | --new 名字`、N 的同名命令（只能交本 NS 里还没有 M 的节点）、答那一项、普通 agent 的 `submit` 都走它；前三种还给这个 M 发一封 [接手] 信，列出节点下归它、没勾选、没有别的 M 在做的 step，一个都没有就不发（`cmd/hand.rs`）。M 没在跑时由这封信拉起。

改动从不丢弃。删掉的节点先取消它和它下面的在途变更（同 `spec drop`），再照上面的规则通知。

**文档变更流**（`nmk_doc_change.rs`）：主对话或 N 的每个规格提交一行（谁、哪个节点、`--why`），界面「文档变更」里新的在前（最多 30 条），没打开过的用正常字色并在标题计数「未读 N」。TUI、GUI 点一行：

- 这一行记为已读（台账 `read`），中间区切到它的修订（`Center::Revision`，journal `center` 的 `revision`），`Close` / F7 关掉；
- 修订只读：被改节点的新文档照常排版，插入的字绿色，删掉的字红色加删除线，打开时落在第一处改动。上面是 `--why`，再一行节点、时间、「你说了 N 字 → ±M 字，新增 step K」（N 是这个 agent 上次规格提交以来用户打给它的字数，`workspace/nmk/said.rs`）；
- git 读取和比较在后台（`workspace/nmk/revision.rs`），结果经 `RuntimeEvent::Revision` 回来；TUI 与 GUI 显示同一份 Markdown（`nmk_doc_diff.rs`）。git 读不到这个提交时显示原因，再点一次重读。
- Web 页没有文档变更列表。

**其他文档命令**（主对话和 N 都能用，`workspace/nmk/cmd/doc.rs`）

- `fact "键：原话" --scope NODE`：写进那一级的 `## 测试环境` / `## 约定`，同键替换。下面每个在途变更收到一封 [约定更新]（快照和 plan 不变，不用再 `declare`）；更窄一级已经写了同一个键的变更除外。
- `fact --drop 键 [--drop 键]… --scope NODE --why T`：不再算数的从那一级删掉（同一个键的几行都删，段空了连标题一起删），下面每个在途变更收到一封 [约定更新]。没有这个键时被拒，回复列出写着的键。
- `amend C --invalidates CASE… TEXT`：用户的话让这些 case 的预期变了。变更进入新 plan（已派给 K 的随即记下新 plan 的文档快照），之前交付的作废（等 M 裁决的一轮、在跑的测试都停掉），变更上发一封 [改了 case]。没有 `--invalidates` 被拒；已验收、正在合入的变更被拒，改文档后由 M 开新变更。
- `branch`：查看或设置仓库、step 的目标分支（见多仓库文档）。
- 没勾选的 step 都要做，变更取消了也一样：`todo`（`nmk_read/todo.rs`）对着已加载的文档和台账现算，列出没开工、等前置（和合入用同一套判断）、没有 K 的变更、在做的变更、没有 M 的 step。落地后只欠勾选的不算。没有 M 的 step 列在它的文档所属的 NS。不做的 step 要 `spec drop` 或改写，`cancel` 的回复也这样提示。
- `cancel C 原因`：放弃本 NS 的一个变更。分支和提交保留，step 不勾选，它的待确认、等 M 裁决的一轮、在跑的测试一起撤掉，变更上发一封 [已取消]，排在它后面的变更接着走。车道正在合它时被拒：合进去就是 [已合入]，没合进去再取消。
- `spec drop NODE`：删掉节点，它的在途变更随之取消。

## 变更

- 变更（`nmk_ledger/change.rs`）是一个 M 对一个 step 的开发，之后不换 M。分支是 `nmk/<ns>/<change>`。
- M 用 `start STEP` 开。一个 step 同时只有一个在途变更，再 `start` 只报出已有的那个。
- smoke、research 不是变更：N 或主对话在自己的对话里做，临时代码放 `$TMPDIR`，结论写进文档。K 在自己的模块里要先试的自己试，牵涉架构的 `ask`。
- 普通 agent 的 `gsdv spec submit STEP TEXT [--m M]` 不开变更，只给一个 M 发一封 [请求] 信。M 的选择：`--m`，否则 step 的 M，否则工作区唯一的 M；有多个 M 而 step 没有归属时被拒，让 agent 在对话里问用户。没有归属的 step 从此归这个 M。要不要 `start`，由 M 决定。
- 状态（`nmk_read/state.rs`，界面文字见 `nmk_progress.rs`）：等派工、开发中、验证中、验收中、合入中、等 X、受阻、失败、已合入、已取消。
- **文档快照**（`workspace/nmk/plan_spec.rs`）：M `declare` 一个变更时，gsdv 记下这个 step 的规格分支头（每条 case 都有 ID 的那个提交），作为当前 plan 的快照（别的仓库里引用它的上层协同项记已加载的提交）。`change C` 在它下面按同一个提交列出 step 上面的文档：仓库根文件、project 的 root.md，K 从上到下读；路径从已加载的文档得出，不另存。快照用 `refs/nmk/snap/<change>/<plan>/<repo-key>` 让它一直可达，直到变更合入（`nmk_snapshot_ref.rs`）。K 按快照做（`change C` 里的「快照 plan N：文档 @ 提交」）；之后文档再改，照样作为 [文档变更] 挂在变更上，由 M 决定 K 要不要跟；要跟就按原样再 `declare` 一次，快照换成当时的分支头。
- **case ID**（`workspace/nmk/case_ids.rs`、`nmk_spec::number_cases`）：`result`、`amend`、证据都用它指 case，由 gsdv 写进文档。`start`、`declare`、`amend`、随答复换快照的 `answer` 在开变更、记快照之前，`result` 在读 case 时，给这个 step 没有 ID 的 case 补上，以用户身份提交到规格分支（`spec(<step>): case ID`）；已有的 ID、正文、勾选一个字节不动，不算文档变更，不进文档变更流，不发信。验证段写坏了（ID 重复、两个验证段、标记残缺、标题不以 ` case` 结尾）就拒绝，写明文档、行号和该怎么写；没提交的改动挡住写入时写明是哪个检出的哪个文件。这个仓库这次不是从规格分支读的（没有快照）时 `start`、`declare` 不补，由 `result` 补。
- **等待**（`nmk_block.rs`、`workspace/nmk/hold.rs`）：
  - K 的 `depend ID…` 或 M 的 `block C 原因 --wait ID…` 挡住 K 的 `result`。`depend` 不带 ID 时，等联合验收列出的 step，没有就等 step 前置里还没完成的部分的在途变更。
  - `block C --hold land --wait ID…` 只挡合入。
  - 会等成一圈的（经别的变更的等待，或 step 的前置）被拒，回复写出这一圈（`nmk_ledger/wait.rs`）。已验收的变更不再接受 `depend` 和挡工作的 `block`。
  - 等的变更合入或取消、等的问题结掉之后，gsdv 自动放行，在变更上发一封 [等待结束]。
  - gsdv 自己挡住的动作（worktree 失败、合入被挡）由 M `continue C` 重做一次。

## 每个变更一个 worktree

- 位置是 `<nmk 目录>/worktrees/<change>`，属于变更所在的仓库。分支 `nmk/<ns>/<change>` 从车道的目标分支切出（`workspace/nmk/worktree.rs`）。
- 共享检出里被 git 忽略的构建状态以写时复制克隆进新树（`nmk_seed.rs`）；文件系统不能克隆时跳过，从不逐字节复制。
- M `declare kNN C…` 时为每个变更建好或返回 worktree，回复列出路径和分支；K 的 `--as kNN worktree [--change C]` 是同一个操作：
  - 已有就原样返回；
  - 目录被删了就从分支重建；
  - 目录里是别的仓库留下的旧树，就先把它没提交的改动 wip 提交，再重建。
- 已合入、已取消的变更没有 worktree，再要就被拒。
- 每次请求，每个变更只试一次（journal `worktree_prepare`）。失败时挡住这个变更并写明原因，gsdv 不自己重试；原因消除后再请求一次即可。
- 一个 K 名下有多个变更时，在这几个 worktree 之间切换；每个变更独立合入。变更一结束（合入、`cancel`、`spec drop`、step 被直接提交删掉），worktree 就删除，删前把没提交的改动 wip 提交在分支上，分支保留（合入的随后归档成 tag，tag 里就有这个 wip 提交；wip 提交失败时 worktree 和分支都留着）（`worktree.rs` 的 `nmk_drop_closed_trees`、`nmk_worktree.rs`）。

## 验证与合入

**交付**（`workspace/nmk/result.rs`、`nmk_verify.rs`）

K 用 `result TEXT --case ID 证明 … [--change C]` 交付，step 的每条 case 正好一个证明；step 没写 case 时不带 `--case`：

- `--run 测试 [--machine 机器]`：能反复跑的测试，由 gsdv 自己跑（见下面「跑测试」）；不带 `--machine` 就在本机跑。
- `--ui "说明" [--evidence 文件]…`：UI 用例。K 按项目实际情况自己验证，gsdv 对方式没有要求，也从不跑它。证据复制进 `<nmk 目录>/evidence/<change>/…`（每条 case 最多 50 MiB）。
- `--note "说明"`：只靠读代码就能确认的 case。三种 case 不能用它：联合验收的；这个变更之前在某台测试机上验过的；正文点名了对这个 step 生效的 `## 测试环境` 里某台测试机的（`nmk_note_guard.rs`）。

gsdv 分不出一条 case 是不是 UI：不是 UI 的用了 `--ui`，由 M 读的时候退回。

**先查再记下**：它交给队列的测试都结束了（还在排、在跑就拒收：等结果，或 `gsdv verify return` 撤掉）、它名下的测试机都还了（借的，和它自己用租约命令占的，gsdv 当场还；还不掉才拒收）、已提交、只有这个变更的提交、没有强制加入的忽略文件、能合入目标分支、没改需求文档（`gsdv-spec/` 里 `docs/` 文件夹以外的都是；`docs/` 里的文件是 K 的交付物，和代码一样验收、合入，`workflow_docs::spec_file` 一处判断）。不合格就拒收并写明原因，台账不动。

**跑测试**（`nmk_verify/run.rs`、`workspace/nmk/verify.rs`；测试本身怎么跑见「测试环境」的「反复验证」）

- K 在要交付的这份代码上跑过的不再跑（`nmk_verify/ran.rs`）：K 交给队列的、agent 里用 `gsdv verify run` 跑的（代码都提交了、跑完没变），按代码的 tree 把结果记在 `<nmk 目录>/evidence/ran/<tree>/`；`result` 时测试名和机器都对上、结果是 pass 或 suspect 就直接用。同一份代码上这个测试也有过 fail 的不用，gsdv 自己跑。没提交就跑的不记，命令最后会说明。同一份代码、同一台机器上都过了的，再 `verify run` 也不重跑，直接给出那次的结果（`--again` 才重跑）。
- gsdv 自己跑的有两种：交付时还没有结果的；M 在 `accept` / `continue` 后面用 `--run` 点的（见「合入」）。都在候选（目标分支加上这个分支的 squash）的独立 detached worktree 里跑，worktree 在 `<nmk 目录>/runs/<repo-key>/r…`，跑完即删（`nmk_runs.rs`）。
- 一个变更里写同一个 `--machine` 的全部 `--run` 是队列里的一项（见「测试机排队」；写 `any` 时按 needs 分，要的机器不一样的各是一项）：占用机器，部署一次，每个测试跑一次，还掉机器。几台机器同时排，本机的当场跑。占什么是这些测试要的资源合起来，有一个没写就占整台。排队时不挡同一条车道后面的变更。
- 正在做什么（如「lab1 · 1/3 · 重启后还在：重启」，或在等谁的机器）显示在变更上。
- 一个测试没过不影响别的，所有结果一次给全。每条 case 记下结果、原因、停在哪一步、用时和量到的数字，`change C` 和给 M 的信里都有。日志和报告在 `<nmk 目录>/evidence/<change>/r…/<机器，本机是 local>/`，用 `gsdv verify show` 看。
- 每条都是 pass 或 suspect（能用，可能变慢了），交付才记下；有 fail 或 broken（什么都没测到：部署没成、没有这台机器、没有这个测试、超时）就不记，作为 [验证失败] 挂在变更上，没过的全部列出。同一个变更连续三次有 fail，M 再收到一封汇总的 [验证失败]；只有 broken 的那次不计数，因为它没说明代码怎样。
- 运行开始前先写进台账，gsdv 重启后接着办：本机的重跑；测试机上的不受 gsdv 重启影响，接回原来那次。
- 每次运行有自己的编号，台账和 `LineState::verifies_live` 各记一份；结果的编号对不上就丢掉。变更被取消、改 case、又交付、工作区关掉时，在跑的测试连同它起的进程一起停：先 SIGTERM，给 30 秒清理，还在的再杀；机器照样还掉。gsdv 退出或被杀留下的，由下次引擎启动清理（`nmk_runs.rs`）：先结束没有主人的测试进程，再重跑；没有主人的检出连同 git 的 worktree 登记在后台删掉。每次运行从建检出之前到删完，一直持有检出旁边 `r….lock` 的文件锁，进程一死内核就放锁：锁被占着的（另一个 gsdv 在跑，或关掉的工作区还在收尾）都不动，锁空着或没有锁文件的才算没有主人。
- gsdv 自己跑不起来（不是测试没过）时，20 秒后重试；第三次还不行就暂停 NMK；这次运行留在台账里，用户「确认恢复」后接着跑，K 不用再交。

变更合入或取消满 7 天后，它的 `evidence/<change>` 整个删掉，证据和日志都在内；`evidence/ran/<tree>` 在这份代码最后一次跑过 7 天后删掉（`nmk_evidence.rs`，引擎启动后和之后每小时在后台查一次）；在途变更的、台账里没有的、是符号链接的都不动。

**验收**（`workspace/nmk/review.rs`）

一个变更只有一份交付（`Change::delivery`：提交、plan、K 的话、证明、合并状态），换 K 时留在变更上。验收前再 `result`：旧的一份作废，等裁决的一轮记为作废（`Superseded`），给 M 的新信写明新的一轮和提交，对旧一轮 `accept` / `return` 被拒。

交付记下后并入车道的试用树（`nmk_integration.rs`，给用户试用，验证从不在这里跑），再开一轮验收。验收的总是 M：测试是 K 自己写的，都过了也不算验收。

- M 收到 [看代码]：要读的提交，每条 case 怎么验的、结果怎样，要留意的（改动全在测试、文档路径，`nmk_test_paths.rs`；step 没有 case）。它读代码和测试：代码做到了没有，每个测试是不是真的在测那条 case，suspect 的看数字，`--ui` 的看说明和证据。然后 `accept C ROUND` 或 `return C ROUND 原因`。
- 用户从不被要求验收。
- 退回：[退回] 挂在变更上给 K，变更进入下一轮。

**合入**（`workspace/nmk/lane.rs`、`nmk_trunk.rs`）

- 每一轮记着它是为哪个提交开的，合入的就是这个提交。台账里没有对应的交付时，合入被挡住并写明原因，从不当成已合入去勾选。
- 验收通过的变更进 `land_queue`。每条车道（仓库, 目标分支）一次只跑一个作业，车道之间并行；车道内的作业顺序：合入，然后补勾选，最后重建试用树。
- 前置（`（前置：…）`）没完成：挡住这次合入，不挡后面的变更；每次文档重新加载后再试。
- 测试通过之后目标分支又进了别的代码（`gsdv-spec/` 里的不算），要不要再跑由 M 定，gsdv 不自己重跑：
  - 开一轮验收时就已经进了的，[看代码] 里写明动了哪些文件、哪几个提交；验收之后、合入之前又进了的，合入停下，M 收到 [合入受阻]。M 说过的那份候选记在交付上（`NmkVerified::shown` → `tree`），目标分支再动才再问。
  - `accept C ROUND` / `continue C` 直接合入；后面加 `--run 测试 [--machine 机器]`（可以几个，别的变更的测试也行）就等轮到它合入时，先在最新的候选上跑这些。都 pass 就合入；有 fail 这一轮变成退回；只有 suspect 或 broken（包括没有这个测试）再问 M。
  - 只有 `--ui`、`--note` 的交付没有测试可言，不问。
- 合进去的方式：squash 成一个提交，用 `update-ref` CAS 推进目标分支，并在每个检出了这个分支的工作树里做两树 `read-tree -m -u`。某个检出里的未提交改动挡住要写的路径时什么都不写，合入被挡住（写明检出和路径），M 收到 [合入受阻]，原因消除后 `continue` 重试；又被挡住就再发一封。
- 合不进去（冲突）：[冲突] 挂在变更上，K 合入目标分支、解决冲突后再交付。
- 落地后：
  - step 在规格分支上勾选：目标分支就是规格分支时在同一个提交里，否则另补一个提交；补不进去（文档有未提交的改动、分支被锁）就一直欠着，每 30 秒和每次合入、`continue`、文档加载时再试；
  - worktree 删除，之后分支归档成 tag `nmk/archive/<change>`，保留 7 天（`nmk_branch.rs`）；
  - 变更上发一封 [已合入]。
- 没有提交的变更只勾选 step。

**交付的每个状态遇到每件事**（代码：`nmk_ledger/round.rs`、`amend.rs`、`cancel.rs`，`workspace/nmk/lane.rs`、`verify.rs`）

| 状态 | `result` | `accept` / `return` | `amend` | `cancel`、删 step |
|---|---|---|---|---|
| 无 / 退回 / 冲突 | 记下 | 拒 | 新 plan | 取消 |
| 测试在跑 | 停掉旧的，跑新的；同一份回「已经记下」 | 拒 | 停掉，新 plan | 停掉，取消 |
| 等试用树 | 取代 | 拒 | 作废，新 plan | 作废，取消 |
| 等 M | 旧轮作废，开新轮 | 裁决那个提交 | 旧轮作废，新 plan | 旧轮作废，取消 |
| 已验收、排队（含合入前跑测试、等 M 说要不要跑） | 拒 | 拒 | 拒 | 取消，停掉在跑的，后面的接着合 |
| 正在合 | 拒 | 拒 | 拒 | `cancel` 拒；删 step 照取消，但合进去了就算已合入 |
| 已合入 / 已取消 | 拒 | 拒 | 拒 | 拒 |

- `declare` 换 K 或 `--none`：任何状态都不动交付；已结束的变更拒。
- `depend`、挡工作的 `block`：验收前可以，`result` 被拒到等完，已交付的照常走；验收时结束；验收后拒。`block --hold land` 验收前后都可以，挡到等完。结束的变更不留任何等待。
- `continue`：重试 gsdv 挡住的合入或 worktree；没有这样的，就当场结束 `block`、`depend` 设的等待（等的东西不需要了）。
- 暂停：不起新的编译、测试和车道作业；在跑的跑完、结果照记，机器照常还；恢复后从台账接着走。
- 目标分支被改写或前进：等试用树的、等 M 的重新并入，合不进去的变成冲突或退回；排队的在合入时重新 squash，带进了别的代码就先问 M 要不要再跑测试（同一个 M 一次只问一个变更），冲突就退回。
- 换目标分支或规格分支：已切出的变更不变；欠着的勾选等新分支的文档里有这个 step 再补。
- gsdv 重启：测试从头重跑，车道从台账接着走；合到一半的重来一遍，已经进去的只补勾选。
- 试用树重建期间变更又交付、改 case、取消或验收了：那次重建的结果对它不算数。

**暂停**（`environment_pause`）：M 或 K 的 `halt 原因`，用户在右键菜单里点「暂停工作区」（先问一句，`reported_by` 是 `user`），或 gsdv 自己反复失败（测试跑不起来、检出回滚失败），会暂停整个工作区。暂停只有一个意思，全停：每个 M 的进程马上结束，它的 K 跟着结束，用户也点不起来；不合入、不开测。主对话和 N 照常，用户要和它们说话。用户在界面点「确认恢复」后，有活的 M 接着原来的会话起来（信箱里写着要重新拉起哪些 K），验证和合入接着走（`workspace/nmk/pause.rs`）。

## 待确认

- 提问者（`nmk_ledger/question.rs`）：
  - gsdv：「指定 M」（没人在聊的改动留下的没有 M 的 step）；测试机租约或反复验证没定时的工作区前提（写明还没定的是哪件，只在最早建的 NS，最多一项，见「测试环境」）；
  - M、K：`ask "问题" [--option A]… [--recommend A] [--detail-file F] [--change C]`（说明文件最多 32 KiB）。
  - 主对话和 N 从不提：用户就在它们面前，在对话里问，同意了命令立即生效。旧台账里主对话提的（提议、确认停 M）读入时丢掉。
- 每一项属于一个 NS：M、K 的问题在 M 的 NS；「指定 M」在文档所属的 NS。界面左下的待确认是全局列表，按 NS 分组。
- **归谁谈**（`Ledger::answerer`）：谁派的活，问题回到谁；后来别的 N 又派了，那之后的问题回到它。谁派的记在台账的 `dispatched`（节点 → 整个范围的一次、只算它自己的一次，各是 `by` 和 `at`），只由 `Ledger::dispatch`（`nmk_ledger/dispatch.rs`）写：N 或主对话的 `activate`、`assign` 算整个范围，它们写已经在做的文档算那一份自己（写 task 的说明不接走下面的 step）；用户在菜单里点、直接提交、gsdv 自己写的、`answer` 都不算。一个节点取自己的和上面整个范围的里最晚的一次。问题提出时记下当时派活的（`Question::dispatcher`），没答之前不变；旧台账里没记的用现在的。没有这个 agent 时（用户在菜单里点的「开始做」、旧台账、它或它的文档已经没了），依次是：正在谈这一项的，从 task 往上最近的、已经有的 N，这个 step 自己的 N，新建 task 的 N（挂在 project、仓库上的就是那份文档的 N）。说不上是哪份文档的，或文档已经不在规格里又没有 N 认识它的，归它那个 NS 的主对话。能提交答案的是它、这份文档或上面文档的 N，和那个 NS 的主对话。
- **打开就带入**（`workspace/nmk/pending.rs`）：用户点一项，打开的是负责它的 agent（文档还没有 N 就当场建）；直接打开那个 N 或主对话也一样。打开时，归它的、它这个会话还没收到过的各项写进一个文件（`say/<agent>-<第一项>-<最后一项>.md`：每项的全文、提交它的命令，后面是 `assets/nmk-rules/questions.md`），对话里只有一行「Read this first: …」：为它启动的进程，这一行就是启动命令带的第一条输入（和它自己的第一条输入合成一行，写着两个文件）；已经在跑或正在启动的，由 gsdv 键入（见下）。收到过哪些记在台账的 `Agent::told`，换新会话就清空；一项同一时刻只记在一个 agent 上（`note_told`），转给另一个时原来那个就不再有，文件里写明它刚才在哪谈。gsdv 自己拉起 agent 时不带（代点除外，见下）。
- **往对话里键入**（`workspace/nmk/nodes/dialogue.rs`，待确认那一行、快捷回复、Web 上发的消息都走这里；M 的「看看 inbox」不键入，走 `codex queue` / inbox socket）：用户自己按的键，CLI 一开始读键就送过去，它启动时弹的对话框也能答。gsdv 提交的一行等 CLI 真的到了输入框再写：终端开了括号粘贴，并且它自己报过状态（OSC 7501：Claude 读到终端的回答才报；Codex 第一帧就报，所以还要看到输入框）。恢复长会话的 CLI 会早几秒就开始读键，那时文字和回车一起到，回车会被当成文字。先写文字，屏幕上出现了再按回车；3 秒内没有开始一轮就再按一次（用户在输入框里打过字就不按），还没有就弹提示。从不报状态的 CLI 等 10 秒。待确认的项在那一轮开始后才算收到（`told`）；启动失败的不算，下次打开再给。
- **放久了 gsdv 代点**（`workspace/nmk/click_due.rs`，每个 tick 看一次）：一项提出满 5 分钟（`GSDV_NMK_PENDING_CLICK_SECS`），归它谈的 agent（N 或主对话）还没收到、也不在路上，gsdv 就替用户点它一下，和用户点一样启动、带入，只是中间区和键盘焦点不动。那个 agent 没在跑：直接点。在跑：不在一轮里（CLI 正开着问题也算在一轮里），而且最后一次使用（用户在它的终端里按键，一轮开始或结束，启动）已过去 10 分钟（`GSDV_NMK_PENDING_UNUSED_SECS`）才点。每个 agent 点一次，它的各项一起带入；几个 agent 同时到点，各点各的。没点成的（被拒、启动失败）过 5 分钟再点，被拒的提示只弹第一次。闸门的检查有结果之前不点。用户停掉的 N、主对话，有到点的项时也会这样启动。流水里这种点击的 `origin` 是 `auto`。
- **问什么**（各角色的规则，gsdv 不检查）：架构由 task 的 N 在拆 step、开工前整份拿给用户，同意后写进 task 说明的 `## 架构`；M、K 的 `ask` 只用于架构或契约得改、范围外、别的仓库、随产品带上的引擎或程序、要维护的 fork、外部服务、不能反悔、只有用户有的机器和权限、文档互相矛盾，一次一件事。业务行为和边界写成 case，模块里面怎么做、用什么库由 K 定，共用的库由 N 定并写进约定。
- **问和收**：agent 先筛一遍：文档里有的、用户说过的直接 `answer`；剩下的按 gsdv-ask-me 在自己的问题 panel 里一轮一轮问；一项没有下一轮了就当场 `answer`，不等用户说 done；用户说先放着的不提交。
- **答**：这个 NS 的主对话，或者那份文档（及上面各级文档）的 N 能答，别的被拒。
  - 普通问题：结论定下或改变了文档写的内容时，先改文档；然后 `answer D "结论"`，答复作为 [答复] 信进提问者的信箱（K 的挂在它的变更上）。提问之后这个变更的文档改过，gsdv 随答复把快照换成最新，信里写明以文档为准；M 的叫醒那一行不再要它 `declare`。
  - 「指定 M」：`answer D --yes [名字]` 交给推荐的 M，NS 没有 M 或写了名字时新建一个（默认名取文档标题的前 12 个字）；`answer D <M 的 ID>`；`answer D --no 原因` 先不指定，下次有新改动再问。
  - 工作区前提：不能 `answer`、不能撤回，两件都定好后 gsdv 自动移除。
  - 答过或撤回的离开列表，记录留在台账。
- **撤回**：提问者自己，或这个 NS 的主对话（主对话撤回时，提问者收到 [撤回]）。取消变更时，它的问题一起撤回。
- 重启后，M 的 `inbox` 照样列出它和它的 K 还没答的问题，K 的列出它自己的。

## 生命周期

- **主对话** 只由用户启动（放久了的待确认由 gsdv 代点，也算），之后一直运行，不因空闲停掉。点 NS（`NmkAction::OpenNs`）和 gsdv 重启后恢复中间区（`nmk_restore_center`，N 也一样；M 照旧恢复）只显示不启动（`nmk_look_at`），中间写着 `NmkView::stopped_line` 那一行；Enter、点那一行、右键「启动」、点归它的待确认、Web 上发消息才启动并 resume。新建 NS 时启动它的主对话。
- **换 NS**（`nodes/center.rs`）：每个 NS 中间最近显示过的 agent 记在工作区的 `NmkPlace::opened`，主对话、N、M 各至多一个，最近的在前，只由 `nmk_show` 写。切到另一个 NS（`nmk_back_to_ns`）取第一个，切回 N、M 标签（`nmk_come_back`）取那一种的，都走 `NmkAction::ReturnTo`：在跑的、或被 gsdv 因空闲停掉的 N 照打开处理（`nmk_comes_back_running`），其他只显示；没有、已经不在、移出列表的用 `OpenNs` 显示主对话。点已经选中的 NS 总是 `OpenNs`。Web 页的选择在浏览器里，不经过这里。
- **N** 用时才跑：N 标签里点行尾的 `>_` 打开。不在中间显示、空闲超过 20 分钟（`GSDV_NMK_PARK_AFTER_SECS`）就停掉进程；会话保留，下次打开时 resume（`nodes/lifecycle.rs`）。
- **M** 由台账决定，每次台账变化后对一次（`nmk_reconcile`）：
  - 没被停、没有进程、有在途变更或未读信：启动（gsdv 重启后、新 M 收到第一封信时）。
  - 进程自己退出（崩溃、被信号杀）：gsdv 不重启，留给用户 `m start`。
  - 启动前查 git 身份（`workspace/nmk/identity.rs`、`nmk_identity.rs`）：它要提交的仓库（在途变更所在的、名下文档所在的）都要能读到 `user.name` 和 `user.email`。缺了就不启动，`m start` 也被拒，M 那一行写明原因和要运行的命令；每次 tick 在后台再查缺的仓库，设好就自己启动，不用重启。M 在跑时才缺的，`declare` / `worktree` 不给 worktree，写明同样的原因。
  - 每次启动时：清掉「被停」的标记；它声明过的 K 还有在途变更的话，信箱里先放一封 [恢复]（每行一个 `kNN → 变更`）；第一条输入让它先读规则、再读 inbox。M 按 [恢复] 信用原名重新派出这些 K。
- **`m stop M`**（主对话）：
  - 没有在途变更：立即停，记 `stopped_by_main`，之后来信也不会拉起它；
  - 有在途变更：被拒并写明是哪几个，主对话在对话里问过用户后 `m stop M --force` 强行停。K 没提交的改动留在各自的 worktree，在途变更留着没人做，K 持有的测试机租约不会自动释放。
  - `m start M` 接着它保存的会话启动。
- **用户对单个 agent**（`workspace/nmk/agent_op.rs`、`nmk_view_menu.rs`；TUI 和 GUI，Web 页没有）：在它那一行（NS 的 tab 是主对话）或打开的终端上右键；TUI 还可以点行尾的 `⋯`、终端标题的「操作」，或在列表里按 `m`。
  - 重启：停掉进程，等它和它的后代都没了，再用记下的会话启动；没在跑的就是启动。
  - 新会话：先确认；忘掉这个 agent 记下的会话、上一段对话和 K 的线程，再启动。
  - 停止：主对话和 N 等用户再启动；M 记 `stopped_by_main`，不会自动拉起。
  - 在跑的 M 有在途变更时，三种都先确认（它的 K 一起停）；M 重启或开新会话后照样收到 [恢复] 信。
- **停进程**（`nmk_procs.rs`）：结束 PTY 子进程，再按 `GSDV_NMK_PROC` 扫进程表，找出它的全部后代（`nohup`、`setsid`、双重 fork 的也在内；它们失去父进程后只剩这个继承来的标记可认）：先 SIGTERM，最多等 3 秒，对还在的 SIGKILL。M 停了，K 跟着停。
- **只标记、不提醒**（`nmk_read/m_row.rs`、`nmk_read/marks.rs`；`status`、`changes`、`overview` 和界面的 M 行都显示，「没连上」也标在 N 和主对话上）：
  - 停摆：M 有在途变更，进程不在跑；
  - 有在途变更没人做：M 在跑、空闲、没有未读，却有没有 K 声明的在途变更；
  - 疑似空转：M 连续几轮既没新输入也没新的写命令（`nmk_turn_loop.rs`、`nodes/spin.rs`）。进程不停，一有进展就清掉。
  - 没连上：进程在跑，启动 60 秒（`GSDV_NMK_CONNECT_TIMEOUT_SECS`）后还没有登记会话，多半停在目录信任、登录之类的对话框；登记后清掉（`nodes/connect.rs`，journal `not_ready`）。只判断不靠用户就会登记的：所有 M（gsdv 给了第一条输入），以及 Claude 的 N 和主对话（启动时就报会话）。Codex 的 N 和主对话第一轮才登记，和「在等用户说第一句话」分不开，不标。
  - 没有 git 身份：见上面「启动前查 git 身份」。
  - 目标分支落后远端：在途变更的目标分支比它的远端跟踪分支（上游，没有就是 `origin` 的同名分支）少提交，提示用户先 pull，列出受影响的变更（`workspace/nmk/remote.rs`、`nmk_remote.rs`）。每条有在途变更的车道 10 分钟在后台 `git fetch` 一次（`GSDV_NMK_FETCH_SECS`），已经落后的每 30 秒只比较本地引用，用户 pull 后很快清掉。fetch 失败（离线、没权限）不提示，按已有引用判断；gsdv 不 pull、不 push、不动本地分支。
- **读命令限流**（`workspace/nmk/read_limit.rs`）：每个调用者每分钟 20 次，K 按名字各自计；`rules`、`whoami` 不计。超了被拒，回复写明大约几秒后能再读。
- **网址读**（`GET /nmk/<命令>`，`workspace/remote_nmk_get.rs` 把网址变成命令，`workspace/nmk/cmd/look.rs` 回答）：每个读命令都能用浏览器或脚本取，内容就是 `gsdv nmk --json` 的，参数同名，如 `/nmk/changes?m=m1&state=all`、`/nmk/change/c34`；`/nmk` 列出全部。多出一个没有对应命令的 `/nmk/doc`（`cmd/common/doc_text.rs`）：文档正文，`/nmk/doc/仓库%23p1/t1` 一份（哪级都行）、`?below=1` 连同下面的、`?file=` 它 `docs/` 里的一个文件，不带编号是这个 NS 的全部；每级只给自己那部分，task 里不重复 step。`?ws=` 是工作区目录名（不写是正在显示的），`?ns=` 不写是界面正显示的 NS；`inbox`、`declarations`、`history`、`rules`、`whoami` 用 `?agent=`（K 再加 `?as=k13`）说看谁的。看不等于命令：不记流水、不限流、`inbox` 不标已读、催 M 的计时不变。会改东西的命令没有网址（404）。内容里不出现 gsdv 的名字（`unnamed`：命令写成 `nmk …`，句子里是「系统」，名字和路径里是 nmk，所以路径不能照着去找文件）。**始终不用登录**，谁连得上端口谁就能看。网页的其他接口（`/api/…`，含 WebSocket 和图片）在设置里填了「网页密码」才要登录，默认空着、不用登录（`workspace/remote_login.rs`：HTTP Basic，用户名随便，或网页自己设的 cookie；改了马上生效，旧连接断开；同一个 IP 3 秒内发来超过 3 个不同的错密码，锁 10 分钟，`remote_lockout.rs`，只在内存里）；网页本身是没有数据的空壳，用来显示登录框。
- 任一 NMK agent 忙时，gsdv 持有一个 `caffeinate` 防止休眠（`nmk_guard.rs`）。

**界面**（`nmk_view.rs`，TUI、GUI、Web 共用）：左边顶上每个 NS 一个横 tab（名字和主对话状态，下面是待确认数、在途变更数和标记；最多两行 tab，再多滚动，选中的始终可见，`nmk_view_ns.rs`），下面是选中的 NS 的三个标签：N（这个 NS 的仓库、project、task，每行是那份文档的 N，标题紧跟折叠箭头，状态只看行尾 `>_` 前面图标的颜色和形状：没有图标是还没有，绿 `●` 空闲、琥珀 `◐` 在一轮里、灰 `○` 没在运行；task 下面列它没做完的 step 和在途状态，也各有自己的 N；点一行的文字只在右边显示这份文档自己的正文（task 是第一个 step 之前那段），不启动 agent，点行尾的 `>_` 只打开它的 N，没有就当场建；TUI 和 GUI 用键盘时 Enter 等于点文字，`o` 等于点 `>_`；Web 没有文档视图，点行打开 N；仓库和 project 的 `docs/` 目录也列在下面；仓库、project 默认展开，task、`docs/` 默认收起，点行首的箭头折叠；收起的行写着下面几个 step 要做、正在做的到哪、最要紧的 N 的图标（`Below`）；折叠和勾选记在工作区里，N 和文档标签分开，只记和默认不同的（`NmkFolds`，`nmk_folds.rs`；Web 记在浏览器里）；中间打开的 agent 那一行高亮，在收起的行里时标那一行，属于别的 NS 时标那个 NS 的 tab（`Shown`、`center_ns`）；中间的标题写级别和文档、不写 NS（`nmk_view_title.rs`）；做完的 project、task、step 默认不列，勾上第一行的「显示已完成（N）」才带 ✓ 列在各自的位置，照样能点；从列表移除的行也只在勾上时列在最后，标「已移除」（有这种行时框写作「显示已完成和已移除（N）」）；不属于文档的 N 列在最后，`nmk_view_n.rs`）、M（进程、K 数、在途变更和标记）、文档（未完成的文档树，点节点在面板里打开文档，中间的 agent 不动，「编辑」才到中间；仓库和 project 下面各有一行 `docs/`，里面是那一级 `docs/` 目录的 Markdown 文件，点一下同样在面板里打开；下面有没人负责的 step 时标「没有 M」）；左下是待确认和文档变更；界面不显示 K（K 只在 M 的终端里，由 CLI 自己的子 agent 界面查看）。待确认和在途变更都带「N 分钟前」（变更是进入当前状态以来，`ago.rs`）。概览、角色设置、新建 NS、暂停 / 确认恢复在右键菜单里：视图任何地方右键都是同一份（`NmkView::menu`，`nmk_view_menu.rs`，TUI 和 GUI 共用），点在 agent 上时它自己的操作在最前；TUI 的菜单最后是「快捷操作」，GUI 打开的终端上前面有快捷回复、最后有「关闭」。终端里的程序开了鼠标上报时，右键仍归 gsdv，其余照给程序。TUI 用键盘走遍全部行：NS 那一行 ←→、Home / End 换 NS（等于点它，键盘留在左边），↓ 进入行，行上 ↑↓、PageUp / PageDown、Home / End 移动，←→ 折叠或在竖 tab 和行之间走，`m` 打开菜单（`nmk_paging.rs`）；TUI 和 GUI 里点 agent 终端中的路径或网址会打开它。

**只有一个 project 的仓库**（`nmk_tree::merge_lone_projects`，只作用于 `nmk_view` 的文档树，三个前端都从它画；`docs`、`overview` 命令仍列全部层级）：project 那一行标 `merged`、不显示，它的 task 挂到仓库下，路径去掉 project；它有自己的 N 时 N 标签留着它的行。两份文档在中间互有按钮（`NmkView::twin_document`）。仓库的 N 的角色文件写明唯一的 project 是哪个、用户把两者当成一份（`role_prompt.rs`）。

**概览页**（`nmk_overview/`，三个前端共用一个模型；绘制在 `nmk_overview.rs`（TUI）、`app_nmk_overview.rs`（GUI）、`NmkOverview.jsx`（Web，`/api/nmk/overview`、`/api/nmk/overview/ws`））：

- 每个在途变更现在处在哪一段由 `nmk_read/phase.rs` 的 `stage` 判定：在 `change_state` 之上，再看有没有它的待确认（`you`）、它的 M 能不能干活、合入有没有被挡住、工作区是不是暂停（`stuck`）；验收算 `verify`，等派工、等别的变更或前置算 `wait`。gsdv 正在验证、合入的变更即使还有待确认，也照实算验证、合入。
- 进入另一段时写一行 journal `phase`（`workspace/nmk/phase.rs`，每个事件之后看一次，台账、M 的状态和标记都没变就不看）。M 的标记也是一行，`of` 写 `m1/behind`、`m1/identity`、`m1/unconnected`。
- 过去只从 journal 读一次（第一次打开概览时，在后台，含轮转的 `.1`），之后跟着 gsdv 自己写的事件走（`nmk_history.rs`）。journal 里没有的变更只画台账有时间的部分：已合入的画合入那一刻，在途的从进入当前状态起画。`open` 行之前的最后一行就是上次 gsdv 停下的时间，中间不画。
- 模型只在输入变了时重建；页面只为「现在」这条线自己重画：画面要变了才画，最多每秒一次，没有在做的活、页面没显示时不画。

## 测试环境

两件事按工作区定，记在工作区 `AGENTS.md` 的 `## gsdv` 段，各一行：「测试机租约：…」是测试机怎么用，「反复验证：…」是 K 交的测试怎么跑（`workspace_env.rs` 是 gsdv 写工作区根目录的唯一一处）。

- **闸门**：两件都定了才过。每次规格加载后、`gsdv lease setup` 和 `gsdv verify setup` 后在后台检查；这次检查有结果之前，点开 NS、N、M 或待确认先留着（每个界面只留最后一次点击），有结果后照做或拒绝，Web 页的请求也等到那时才答（`workspace/nmk/start_wait.rs`，M 等 git 身份的检查同样）。闸门没过时，最早建的 NS 的主对话每结束一轮也查一次（它可能刚写好 `Makefile` 的目标）。
  - 已有那一行：这件定了（租约选了 gsdv 的那一套时，顺带保持 `.gsdv/lease.mk` 是最新的）。
  - 工作区 `Makefile` 自己有 `lease-acquire`、`lease-release`、`lease-take`、`lease-list` 四个目标：记「测试机租约：工作区 Makefile（自带）」；有 `verify-list`、`verify-run`、`verify-show` 三个目标：记「反复验证：工作区 Makefile（自带）」。
  - 有一件没定：闸门不开。只有最早建的 NS 的主对话能跑，其他 NS 的主对话、N 和 M 都不启动；它的待确认里出现一项，写明还没定的是哪件（只有一项，定了一件就改写，重启后还在，都定了 gsdv 自动移除），点它打开它的主对话。主对话和用户讨论后，租约运行 `gsdv lease setup gsdv`（写 `.gsdv/lease.mk`，在 `Makefile` 末尾 include 它）或 `gsdv lease setup local`（只在本机测试），反复验证运行 `gsdv verify setup gsdv`（gsdv 自带的跑法，什么都不用装）；或者和用户把各自的目标写进 `Makefile`。
- **gsdv 的租约**（`lease.rs`、`lease_cli.rs`）：
  - 机器登记在 `<工作区>/.gsdv/machines.json`；租约是「机器 + 资源」，资源模式为 shared / exclusive，`*` 表示整台机器。
  - 租约存在 `.gsdv/leases.json`，永不过期。租约只管谁占着什么，排队在 gsdv 里（「测试机排队」）。
  - `gsdv lease list|acquire|take|release` 经 hook socket 交给运行中的 gsdv。K 用 `gsdv lease --as kNN …`，持有人是 `<工作区目录名>/<M>/<kNN>`。
- **`lease-list` 的输出**（工作区自己的 `Makefile` 也按它写；「机器」标签读它，`nmk_machines.rs`）：标准输出只有一个 JSON，机器按要显示的顺序排：

  ```json
  {"machines": [
    {"machine": "lab1", "address": "10.0.0.5", "usage": "Linux", "tags": ["x86", "ui"],
     "leases": [{"info": {"holder": "ws/m1/k4", "purpose": "验证上传"}, "since": "2027-01-01T08:00:00+08:00",
                 "claims": {"svc-a": "exclusive", "svc-b": "shared"}}]}]}
  ```

  - 必须有：`machines`，每台的 `machine`，每个租约的 `info.holder` 和 `claims`（资源名 → `exclusive` / `shared`，`*` 是整台）。没有租约时 `leases` 是空数组。其余没有就不显示。
  - `tags`：这台机器是什么、能做什么，词由项目定，`--machine` 写的条件和它比（见「测试机排队」）。
  - 也认这几种写法：机器名 `name`，说明 `description`，`"disabled": true` 表示停用；持有人直接写在租约的 `holder`；租约用 `resources` 代替 `claims`，每个资源各带时间：`{"svc-a": {"mode": "exclusive", "since": "…"}}`。
  - 要在 1 秒左右返回、只读、不改任何东西；失败时退出码非零，原因写在标准错误的第一行。
- **「机器」标签**（`workspace/nmk/machines.rs`）：只在有人看着它时读，从上一次开始算每秒一次，上一次没返回不发下一次，10 秒没返回就结束它；离开标签（Web 上还有切走浏览器页）就不再读。记的是 gsdv 的租约就直接读 gsdv 的，不起进程。

**测试机排队**（`nmk_ledger/queue.rs`、`workspace/nmk/queue.rs` 和 `queue/`、`verify/scene.rs`、`verify/runner.rs`）：K 不抢机器。它一次说清要跑什么、要什么机器，gsdv 编译、排队、占机器、跑、还机器、来信。机器只为两件事占着：装、跑。别的都在占之前做完，占着时不编译、不列测试。K 的测试、交付时要跑的、合入前 M 点的，都在一条队里。

- **要什么由 K 说**（`nmk_ledger/fit.rs`）：`--machine` 一条是一台，第一条是被测的，别的是对端，测试从 `MACHINE`、`PEERS` 分别拿到。每条写那台要满足的条件，几个词都要用逗号隔开：机器的 `tags`、机器名或 `any`，词由项目定，gsdv 只比对。`--takes` 是占它前面那台的什么，只写一次就是每台都占这些，`all` 是整台；`--minutes` 是一个测试最长几分钟。脚本开头写了的（`needs`、`resources`、`minutes`）以脚本为准，`needs` 加到每台的条件上。都没写的不收，写明缺什么；写过一次，台账按（仓库，测试）记住（`said`），再交、交付、合入前跑都用它。
- **等的是满足条件的机器，不是某一台**：每次看机器时现算哪些能用，机器增减、改 tags 马上生效。都空着时先用 tags 少的，少见的机器留给非它不可的。凑不齐就当场拒收，写明缺什么、各台有什么。K 的测试写死机器名（`lab1`）要带 `--why 原因`，不带就拒收；原因显示在 `queue` 里。
- **一项**（编号 tN）是一次提交的几个测试加它们要的机器；几台的，少一台就一台都不占。占什么按台算，是这些测试的合起来。借机器也是一项。
- **先编译，再占机器**（`workspace/nmk/queue/build.rs`、`verify/build.rs`）：工作区 `Makefile` 有 `verify-prepare` 时，交上来的测试先编译，编好才去排机器，编译时不占；借机器时写了 `--test` 的也一样。给的是可能被测的那些机器，对端跑的时候才定，不进编译。工作区可以只给其中几台编（打一行 `machines`），这一项就只在这几台里挑（`built_for`）。同一份代码同时只编一次：在等的、可能分到的机器一样的一起编；别的和编的时候又交上来的，编完再编，放进同一个目录。不同的代码同时编，要限制同时编几个，由 `verify-prepare` 自己排。没编译过的不占机器，原因和日志当场来信。编译也在自己的进程里跑，gsdv 重启后接着跟；没有任何一项还要它时停掉，编好的东西删掉。目录是 `<nmk 目录>/builds/<tree>/`，编好的在 `files/`。没有这个目标的工作区由 `verify-run` 自己编，编译的时间就占着机器。
- **几个 M 轮着来**（`nmk_ledger/share.rs`）：机器空出来，先给现在占得最少的 M，一样多就给最久没拿到的；同一个 M 的先来先跑。只有一个 M 在等时，空着的都给它。主对话 `queue --first` 提的排在所有人前面。
- **后来的不挡前面的**：排在后面的，只有和前面在排的每一项要的都不冲突，才先跑。所以要整台机器的不会被零碎的一直插队。例外：要几台一起的在等另一台时，手上空着的那台让后面的先用，每台只让一次，总共不超过它要的台数，之后就给它留着（台账里记 `let_by`），所以机器不白空，它也轮得到。不在 gsdv 队里的人占着机器，就等它还。
- **一起跑**：一项轮到一台（或一对）机器时，在等的里面同一个变更、同一份代码、这个地方也行、不挡前面任何人的，跟它一起上去，只部署一次，测试一个接一个跑。别的空机器能用就用别的，不为了一起跑而等。打头的那项占机器，占的是大家要的合起来；跟着的在台账里记 `rides`。一项的测试都完了就当场来信、结束（打头的记 `over`，替别的占着机器，直到都完）；撤掉其中一项，别的接着跑。停队列、进程没了两次以内，只有没完的再跑。交付、合入前要跑的和带 `--keep` 的不一起跑。
- **租约的持有人**是 `<工作区目录名>/gsdv/<tN>`。用的是工作区选定的租约命令，自带的和 gsdv 的都一样。
- **测试在自己的进程里跑**（`gsdv verify runner`），不随 gsdv 结束：每项有一个目录 `<nmk 目录>/queue/<tN>/`，里面是要跑什么、跑到哪了、结果（一起跑时先完的一项是 `part-<tN>.json`）；进程活着就一直锁着里面的 `lock`。gsdv 重启后凭它接回去：还锁着的继续跟，写了结果的就收，既没锁又没结果的（断电、被杀）从头再跑一次，再出事就算没有测成。
- **不漏**：队列在台账里。一步落盘了才做下一步：K 收到编号时那一项已经在盘上；先建目录再占机器，目录在而台账没有的，下次看机器时把它占的还掉。结果和那封信一次写进台账，之后才删目录，所以信正好一封。
- **还机器**：结果先给，机器随后还；还不掉就一直重试，没还掉之前不给别人。租约服务没有回应就都等着，原因写在每一项上。看机器的间隔是 `GSDV_NMK_MACHINE_RETRY_SECS`（默认 15 秒），有变化时马上看。
- **借机器**：K 要改动机器才借；只是看、查、清理自己的测试留下的东西，直接上去做，不借。`borrow` 轮到了给 K，到点前 5 分钟来信。到点时没有东西在上面跑（K 的 `gsdv verify run` 在跑时锁着目录里的 `busy`），收回；有就不打断，告诉 M，「机器」里标红，跑完再收。可以延一次。在上面跑用 `run --on 编号`，只跑提交过的；工作区有 `verify-prepare` 的，只跑借之前编好的那份代码和测试，别的当场拒绝，不在占着的机器上编译。`run --keep N`：测试没过时，机器转成借给 K N 分钟，编好的留着。
- **改坏的代码**（`--broken`，`workspace/nmk/queue/broken.rs`）：K 为了证明测试抓得到而改坏的那个提交。它和前一个提交（正常的）都编好了才占机器；占到后先跑改坏的，再跑正常的，中间不还机器，所以改坏的版本不会留在机器上。是一项，两封信。在跑的时候撤掉，也照样把正常的装回去再还。不和别的一起跑。
- **撤掉**：`return`、变更取消、又交付了新的、同一个 K 把同样的测试在新代码上又交了一次（已经在跑的不动，改坏的那份不算），在排的直接去掉，只为它编译的也停掉，在跑的停掉（SIGTERM，30 秒清理），机器照样还。
- **停队列**：主对话 `queue --stop`，在跑的停掉、机器还掉、留在原来的位置，`queue --go` 后从头再跑；借出去的不动。整个工作区停下（磁盘满等）时只是不再占新的，在跑的跑完。

| 命令 | 谁 | 做什么 |
|---|---|---|
| `gsdv verify --as kNN run 测试… (--machine 条件 [--takes 资源])… [--minutes N] [--keep 分钟 \| --broken] [--again] [--why 原因]` | K，在变更的 worktree 里 | 交上去，马上得到编号；两台就写两条 `--machine`；没提交的改动被拒；同一份代码在这样的机器上都过了的不再跑 |
| `gsdv verify --as kNN borrow (--machine 条件 --takes 资源)… --minutes N [--test 测试]… [--change C] 做什么` | K | 借机器自己用 |
| `gsdv verify --as kNN run 测试… --on T [--again]` | K | 在借来的机器上当场跑 |
| `gsdv verify --as kNN extend T --minutes N`、`return T` | K | 延一次；还掉或撤掉 |
| `gsdv nmk queue` | 所有角色 | 谁在跑、谁在等、等什么 |
| `gsdv nmk queue --first T`、`--stop`、`--go` | 主对话 | 提到最前；停；接着跑 |

给 K 的信：[测试结束]（每个测试的结果和看日志的命令）、[测试机]（轮到了、快到点、收回）。K 那一轮结束了的，M 凭它叫醒 K。

**反复验证**（`verify/`）：K 交的测试由谁、怎么跑，按工作区定，记在 `## gsdv` 段的「反复验证：…」一行，只有两种。NMK 只认下面这个接口，不管用的是什么测试框架、产品怎么部署。

接口是工作区 `Makefile` 的三个目标，和一个可选的，一行打印一个 JSON 对象，别的行都算日志：

| 目标 | 参数 | 做什么 |
|---|---|---|
| `make -s verify-list` | `DIR` 要测的代码 | 有哪些测试，只给 `gsdv verify list` 查名字，gsdv 跑测试不用它。每个一行：`{"name": "重启后还在"}`。名字里不能有逗号；可以带 `resources`、`needs`、`minutes` 给人看 |
| `make -s verify-prepare`（可以没有） | `DIR`；`TESTS`；`MACHINES` 可能被测的全部机器，用逗号隔开；`PREPARED` 放编好的东西的目录；`OUT` 放日志的目录 | 只编译 `TESTS` 在这些机器上要的东西，放进 `PREPARED`，不碰任何机器。默认算每台都能用；只给其中几台编的，打一行 `{"machines": ["lab2"]}`。同一个 `PREPARED` 可能为别的测试、别的机器再调一次，不清掉里面已有的。编不过、编出来的用不了，都退出非零。可以打印 `stage`。最长 2 小时 |
| `make -s verify-run` | `DIR`；`TESTS` 用逗号隔开的名字；`MACHINE` 被测的那台机器，本机是空；`PEERS` 同时要用的别的机器，用逗号隔开，没有就是空；`TAKES` 占了被测机器上的什么，如 `svc-a:shared,svc-b:exclusive`，整台是 `*:exclusive`；`HOLDER` 这些机器现在的持有人；`OUT` 放日志和文件的目录；`PREPARED` 是 `verify-prepare` 编好的东西，没有这个目标或在本机跑时是空 | 部署一次，用 `PREPARED` 里的，缺了就报错、退出非零，不占着机器编译；每个测试跑一次，边跑边打印。不申请也不释放机器，gsdv 已经占好 |
| `make -s verify-show` | `RUN`，可选 `TEST`、`STEP` | 一次运行的细节，格式不限，只给 agent 看 |

`verify-run` 打印的行（`verify/line.rs`）：

```json
{"stage": "deploy"}
{"test": "重启后还在", "step": "重启"}
{"test": "重启后还在", "metric": "启动用时", "value": 1.2, "unit": "s", "better": "lower"}
{"test": "重启后还在", "result": "fail", "reason": "任务少了 3 个"}
{"end": true, "run": "r81"}
```

- `stage`：整次运行进到哪一段。`step`：一个测试的一步开始，上一步结束；名字固定，不带数字和时间，不嵌套；时间由 gsdv 按收到的时刻算。`metric`：量到的数字，`better` 是 `lower` 或 `higher`，可以不写。`end` 的 `run` 是 `verify-show` 的 `RUN`。
- `result`：`pass`；`fail`；`suspect`，能用，可能变慢了，由 M 定；`broken`，什么都没测到。同一个测试打印几次，取最差的；但几项一起跑时，它的第一个结果一出来就算完了，凭它来信，所以测完才打。
- 跑完就退出 0，有测试没过也一样；非零是没跑完。没给结果的测试，退出 0 时算 fail，非零时算 broken。`gsdv verify run` 中途被停（Ctrl-C、SIGTERM）：已经给了结果的照样记下，交付时能用，别的算 broken；所以测试一完就打印它的结果。启动它的进程要求子进程跟着退出时（Linux 的 `PR_SET_PDEATHSIG`，agent 程序这么起命令），只有那个进程真的退出才停；内核在起它的那条线程结束时就发的信号不算（`verify/parent.rs`）。一次最长是各测试的 `--minutes` 加起来再加 30 分钟，`verify-list` 最长 5 分钟。

两种跑法：

- **工作区自己的**（`verify/own.rs`）：`Makefile` 里 `verify-list`、`verify-run`、`verify-show` 都有，gsdv 记「反复验证：工作区 Makefile（自带）」。测试的名字原样交给它，它没有给结果的算没有测成。
- **gsdv 自带的**（`gsdv verify setup gsdv`；`verify/scripts.rs`、`verify/found.rs`）：什么都不用装。
  - 脚本在 `<仓库>/tests/e2e/` 下任何一层：有执行权限的文件或 `*.sh`（没有执行权限的用 `sh` 跑）。名字是去掉扩展名的路径，`tests/e2e/tasks.sh` 是 `tasks`。
  - `--run tasks/重启后还在` 是脚本打印的一个测试（它自己只写 `重启后还在`），`--run tasks` 是整个脚本：退出 0，而且它打印的结果没有比 pass 差的，才算过。对不上任何脚本的是命令，用 `sh -c` 跑，退出 0 算过，不用打步骤。一个脚本被要了几个测试也只跑一次。
  - 直接放在 `tests/e2e/` 的 `deploy.*` 不是测试：要跑脚本时先跑它一次。它失败了，所有脚本的测试都是 broken，原因里有输出的末尾；命令不受影响。
  - 按名字要的测试没打过步骤，或没给结果，算 fail，原因里写着该怎么打。
  - 脚本前 20 行的注释（`#` 或 `//`）写 `resources: svc-a:shared,svc-b`、`needs: x86,ui` 和 `minutes: 10`，不写的以 K 交的时候说的为准，也没说就是整台机器、30 分钟。`deploy.*` 的资源和 needs 算进每个脚本，它不写资源，也是整台。超时先 SIGTERM，给 30 秒清理，再杀，算 broken。
  - 环境：`MACHINE`（被测的那台，本机是空）、`PEERS`（同时要用的别的机器，用逗号隔开，没有就是空）、`HOLDER`、`WORKSPACE`（工作区根目录）、`OUT`、各自的 `TMPDIR`（用完就删），当前目录是代码根；`GSDV_*`、`NMK_*`、`CODEX_*` 这些认身份的变量都去掉。输出写进 `OUT`，结果写进 `OUT/report.json`。
- **K 自己试**：`gsdv verify list|run|show`（`verify/cli.rs`）和 gsdv 跑的是同一套。本机的在它自己的进程里跑；带 `--machine` 的交给队列（`verify/client.rs`），`--on 编号` 在它借来的机器上当场跑。别的角色带 `--machine` 也在自己的进程里跑，不占机器，要先申请。
- 产品代码里不出现任何为测试写的东西（标记、开关、分支、日志、测试的字眼）：步骤只由测试打印，产品只从外面看；外面看不到的状态，顶多加一个运维本来就用得上的内部接口给测试调。这是 K 的规则，gsdv 不检查。

## 命令

`gsdv nmk [--as kNN] [--json] 命令 …`（`nmk_cli/`）。`help [c|n|m|k]` 在 CLI 本地回答；其余命令都送到运行中的 gsdv，按调用者的角色分发（`workspace/nmk/cmd/`）。

| 谁 | 命令 |
|---|---|
| 所有角色（只读；K 带 `--as`） | `rules`、`whoami`、`status [--ns NS \| --all]`、`todo [--ns NS \| --all]`、`changes [--ns NS] [--m M] [--n N] [--state open\|landed\|all]`、`change C`、`docs [NODE] [--ns NS] [--all]`、`queue`、`questions [--ns NS] [--mine] [--all]`、`question D`、`log [C \| --agent ID] [-n N]`、`overview`、`history [--before N]` |
| 主对话 | 用户同意后：`assign NODE M \| --new 名字`、`m new 名字`、`n new 名字`、`ns new 名字`、`ns rename 本NS 名字`、`m rename M 名字`、`n rename N 名字`、`ns remove NS`（别的 NS）、`bind N M`、`unbind N M`、`m stop M [--force]`、`m start M`；`queue --first T \| --stop \| --go`；`withdraw D 原因`；以及下面 N 的命令 |
| N（主对话同样能用） | `spec edit NODE --old-file F --new-file F --why T`、`spec add-step 仓库#pppp/tttt --title T --file F --why T`、`spec add-step 仓库 --coord NODE --title T --file F --why T`、`spec add-task 仓库#pppp --name N --file F --why T`、`spec add-project 仓库 --name N --file F --why T`、`spec init 仓库 --file F --why T`、`spec drop NODE --why T`、`spec docs NODE --why T`、`fact --drop KEY… --scope NODE --why T`、`fact TEXT --scope NODE`、`branch [仓库\|仓库#step [分支 [--from 基线] \| --unset]]`、`amend C --invalidates CASE… TEXT`、`cancel C 原因`；用户同意后 `assign NODE M \| --new 名字`（只给本 NS 里还没有 M 的节点）、`bind` / `unbind`（只绑自己）、`joint STEP --wait STEP… \| --off`（不分 NS） |
| M | `inbox`、`start STEP`、`declare kNN C… \| declare kNN --none`、`declarations`、`ask …`、`withdraw D 原因`、`accept C ROUND [--run 测试 [--machine 条件]…]…` / `return C ROUND 原因`、`block C 原因 --wait ID…`、`block C --hold land --wait ID…`、`continue C [--run 测试 [--machine 条件]…]…`、`halt 原因` |
| K（都带 `--as kNN`） | `inbox`、`worktree [C \| --change C]`、`result TEXT (--case ID (--run TEST [--machine M]… \| --ui TEXT [--evidence FILE]… \| --note TEXT))… [--change C]`、`depend [ID…] [--change C]`、`ask …`、`withdraw D 原因`、`halt 原因` |

- `spec` 命令读的片段文件（`--old-file`、`--new-file`、`--file`）在 agent 自己的 `$TMPDIR` 里的，命令成功后由 CLI 删掉（`drop_fragments`）：agent 不用 `rm`，带变量的 `rm` 会让它的 CLI 停下来问人。
- 一个 K 名下有多个变更时，`worktree`、`result`、`depend`、`ask` 都要带 `--change C`。
- M 没声明的 K，除了 `rules`、`whoami` 和读命令，一律被拒；碰别的 K 或别的 M 的变更也被拒，回复写明它在谁名下。
- 普通 agent（`gsdv-nmk-handoff` skill）：`gsdv spec graph [--format json|g6]`（只读，在 CLI 进程内计算）、`gsdv spec add-step 仓库#pppp/tttt --title T --file F`、`gsdv spec submit 仓库#step TEXT [--m M]`。写命令以 `GSDV_SPEC_TOKEN` 认人，它由 gsdv 进程的密钥按工作区和 agent 推出（`workspace/nmk/spec_agent.rs`）。
- 测试机：`gsdv lease list|acquire|take|release|setup`；测试：`gsdv verify list [--dir D]`、`gsdv verify run TEST… [--machine M] [--dir D] [--out O]`、`gsdv verify show DIR [TEST]`、`gsdv verify setup gsdv`（见「测试环境」）；K 交测试、借机器见「测试机排队」。

## 存储、日志与 git

- `<nmk 目录>` = `<store 目录>/nmk/<工作区路径的 xxh3>/`，里面有：`ledger.json`、`done/`（做完的变更和问题，一件一个文件）、`events.jsonl`、`worktrees/<change>`、`tmp/<agent>`、`spec/<repo-key>`（规格检出）、`say/<名字>.md`（gsdv 自动发进对话的内容，对话里只有一行 `Read this first: 路径`；7 天没写过的由 gsdv 自己删，`nmk_say.rs`）、`trial/<repo-key>/<分支键>`（试用树）、`runs/<repo-key>/r…`（跑测试的目录）、`queue/<tN>/`（队列里占着机器的一项）、`evidence/<change>/…`（UI 用例的证据，测试的日志和报告）。
- `events.jsonl`（`nmk_journal.rs`）：一行一个事件，`at` 是 Unix 毫秒，`time` 是带 UTC 偏移的本地时间（与 `gsdv.log` 一致），超出大小后轮转；`log` 命令从尾部倒着读。事件名：`busy`、`idle`、`start`、`stop`、`not_ready`、`session`、`cmd`、`worktree_prepare`、`worktree_ready`、`worktree_failed`、`verify`、`queue`（队列里的一项走到哪：queued、held、ended、returned，或 died、withdrawn、refused）、`merge`、`integration`、`land`、`trunk_advance`、`merge_failed`、`review`、`manager_review`、`verdict`、`block`、`unblock`、`continue`、`halt`、`resume`、`pending`、`center`、`nudge`、`spin`、`evidence_swept`、`mail`（移出台账的信，全文）、`ns`（NS 的新建、移除、回来，NS 和 agent 改名）、`open` / `close`（gsdv 开始、结束管理这个工作区）、`phase`（变更或 M 的标记进入概览的另一段：`of`、`phase`、`why`；结束时 `phase` 为 null）。
- **字节精确**（`nmk_git.rs`）：gsdv 的每条 git 命令都不读全局和系统配置（`GIT_CONFIG_GLOBAL=/dev/null`、`GIT_CONFIG_NOSYSTEM`），用 `-c` 覆盖仓库配置里会改字节或执行代码的键，属性从空树读（`GIT_ATTR_SOURCE`），去掉继承的 `GIT_*` 变量。保留用户的仓库文件系统事实，以及全局配置里的 `core.excludesFile`、`safe.directory`、`user.name` / `user.email`（gsdv 以用户身份提交）。K 在自己的 worktree 里跑的 git 仍用用户的配置。

## 哪个 E2E 覆盖什么

都在 `tests/e2e/third_party/`，跑真实 TUI 和离线的假 provider（`tests/e2e/fixtures/nmk_provider_v2.rb`），不启动真实的 Claude 或 Codex；用法和每条覆盖的细节见 `tests/e2e/INDEX.md`。

| 主题 | 脚本 |
|---|---|
| 台账位置、写盘失败暂停、`whoami`、`--as`、未读行 | `nmk_ledger.sh` |
| 做完的变更和问题移出台账、写不进去、文件没了、旧台账启动时移出 | `nmk_done.sh` |
| K 在 M 里的身份与拒绝、`gsdv lease --as` | `nmk_roles.sh` |
| 兜底通知（30 秒未读、要叫醒 K 的信马上发、30 分钟安静、忙时也发、失败重试、Claude socket 与会话登记、上报的状态） | `nmk_mail_nudge.sh` |
| 进程生命周期、[恢复] 信、停放、`m stop` / `m start`、Codex 参数、Agents 视图下自动恢复、git 身份、没连上，右键改名和移除 NS | `nmk_lifecycle.sh` |
| 停摆、有在途变更没人做、疑似空转、M 被杀后不重启 | `nmk_stall.sh`、`nmk_antispin.sh` |
| 一个 M 下 25 个变更、20 个 K 并行 | `nmk_capacity.sh` |
| 读命令与限流、目标分支落后远端 | `nmk_reads.sh` |
| 网址读和命令一致、不标已读、不记流水、没有写 | `nmk_get.sh` |
| 待确认点击流程 | `nmk_pending_flow.sh` |
| 待确认放久了 gsdv 代点：没在跑、在跑、在一轮里、用户在打字、被拒和启动失败 | `nmk_pending_auto.sh` |
| 直接命令（`m\|n\|ns new`、`rename`、`ns remove`、`bind`、`assign`、`m stop --force`）、文档路由、没人认领的文档、普通 agent 交 step | `nmk_commands.sh` |
| 一份文档的 N、从新仓库到开工不点待确认、「指定 M」那一项的来去、旧台账、只有一个 project 的仓库的显示 | `nmk_doc_n.sh` |
| spec 写入、`spec docs`、`fact`、`amend`、`spec drop`、直接提交删 step、锁残留 | `nmk_spec.sh`、`nmk_spec_sections.sh` |
| `cancel` 与随变更移动的信、合入途中删 step | `nmk_cancel.sh` |
| `block` / `continue`、合入被用户检出挡住、台账里没有交付的合入被拒 | `nmk_block_wait.sh` |
| 联合验收：谁负责、缺 case 不能开工、交付被挡、返工重新挡住、只有验收没有代码的 step | `nmk_joint.sh` |
| 每个变更一个 worktree | `nmk_worktree.sh` |
| 测试过了才记下、M 读代码验收、合入队列、合入前跑测试、`depend`、手动暂停挡住合入和测试、M 被停时照样合入、证据过期清理 | `nmk_verify.sh` |
| `--run` / `--ui` / `--note` 证明、NMK 自己的文件不进分支 | `nmk_reported_cases.sh` |
| 手写提交的 step 没有 case ID：`start` 到合入勾选、中途手写新 case、验证段写坏在 `start` 被拒 | `nmk_reported_cases.sh` |
| 重启后未答的问题；测试途中关掉工作区、`kill -9` gsdv 后的清理与重跑 | `nmk_restart.sh` |
| 多仓库：规格分支、目标分支、跨仓库不串 | `nmk_multirepo.sh` |
| 用户的 git 设置（`core.autocrlf`、sparse checkout） | `nmk_autocrlf.sh` |
| 工作区的闸门（测试机租约、反复验证）与 `gsdv lease` | `workspace_lease.sh` |
| `gsdv verify`：`tests/e2e/` 的脚本和工作区自己的 `verify-*` 目标怎么列、怎么跑、怎么判 | `verify_scripts.sh` |
| TUI 视图、Web 页面 | `tui_nmk.sh`、`web_nmk_page.sh` |
| 角色设置（保存前的询问、重启）、换供应商的交接与 `history`、单个 agent 重启 / 新会话 / 停止、手动暂停、翻页键、点路径 | `tui_nmk_agents.sh` |
| git 机制 | `git_byte_exact.sh`、`git_trunk_advance.sh`、`git_advance_unchecked.sh`、`git_spec_checkout.sh`、`cow_clone.sh`、`codex_trust.sh` |

GUI 侧的 kittest 在 `crates/gsdv-gui/tests/`：`nmk_entry`（git 检查）、`nmk_ns`（NS 的 tab、12 个 NS、右键菜单、「新建 NS」、确认恢复、点文档开它的 N）、`nmk_pending`（待确认点击）、`nmk_doc_tree`（文档树）、`nmk_overview`（概览页）、`nmk_doc_track`（文档变更流、点一行看修订）、`nmk_agents`（角色设置、单个 agent 的操作、手动暂停）。
