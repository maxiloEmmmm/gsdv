# NMK 多仓库设计

状态：已实施（第 7 节按第 8 节拍板，第 9 节各阶段均已落地，之后的修订见第 10–22 节）；现行协议以 [nmk-workflow.md](nmk-workflow.md) 为准。第 1 节的行号是设计时的代码位置。工作区以 `WorkspaceId` 标识（按 controller M2 完成后的形态写）。代码位置相对 `crates/gsdv-core/src/`。

贯穿示例：工作区 `/w/zettos`（不是 git 仓库）；仓库 `core/zettos-build`、`svc/zettos-task`；协同 task `zettos-task#a1b2/c3d4`（意图 `upload-retry`）引用 `zettos-build#c77e01` 与 `zettos-task#k3f9aa`；变更 c90（c77e01）、c91（k3f9aa，目标分支 `release/3.2`）；默认分支 `main`。

---

## 0. 需求核对（先指出的事实问题）

1. **task 没有 root.md**。task 是一个文件（引言 + 若干 `## [ ]id` step）。本设计把 task 的引用列表放在**文件尾**的 `## References`：解析器把这一行当作最后一个 step 的结束，`spec add-step` 插在它之前。project 仍放在 `root.md` 尾部。
2. **step ID 只在 task 内唯一**（`workflow.rs:1745`、`nmk_spec.rs:141`），`仓库名#stepid` 可能指向多个 step。处理：新 step ID 改为仓库内唯一；已有的重复 ID 不改（ID 不可变），引用它们时报「歧义」，要求写全路径 `仓库名#项目ID/taskID/stepid`。不猜。
3. **仓库目录常被切分支**，而现行 NMK 的文档、勾选、合入都要求「共享目录在主干上」。多仓库下这个前提不成立，规格从哪里读、写到哪里必须拍板（G1）。
4. **现有子仓库支持是半成品**：顶层没有 `gsdv-spec` 时 `load_workflow_tree` 直接失败，一个子仓库也加载不出来（`workflow.rs:1188-1220`）；子仓库的 spec 命令会提交进工作区根的仓库（`workspace/nmk/spec.rs:24`），也就是提交到错的仓库。

---

## 1. 现状差距：单仓库假设

| # | 假设 | 位置 | 多仓库下的问题 |
|---|---|---|---|
| 1 | 工作区根必须有 spec 根，否则整棵树失败；第一次写文档时在工作区根建 root | `workflow.rs:426-436`（`new_workflow_root`）、`workflow.rs:1188-1220`；`workspace/controller/workflow.rs:619-625` | 顶层不放 spec，子仓库全部丢失 |
| 2 | 只扫有 spec 的子仓库，且只扫一次 | `workflow.rs:1280-1340`；`workspace/controller/workflow.rs:561-565` | 看不到没有 spec 的仓库和新克隆的仓库；不处理重名 |
| 3 | 工作区根就是仓库根 | `nmk_git.rs:168-172`（`--git-dir=.git`）；`nmk_worktree.rs:7-13` | 非 git 顶层直接被判为「请 git init」 |
| 4 | 只有一个主干：启动时共享目录所在的分支（D3） | `nmk_model.rs:419-426`（`NmkTrunk`）、`nmk_model.rs:877-882`；`workspace/nmk/migrate.rs:223-320` | 目标分支按 step 声明；默认用远端 HEAD，不跟随目录当前分支 |
| 5 | 合入和勾选要求共享目录在主干上 | `workspace/nmk/lane.rs:274-278,374-377`；`nmk_trunk.rs:156`（`Advanced::Switched`） | 用户把目录当槽位切分支时，合入会一直被挡 |
| 6 | 只有一条合并车道 | `workspace/nmk/lane.rs:516-640`；`LaneJob` 不带仓库 | 不同仓库、不同分支互不相干，却串行执行 |
| 7 | 只有一棵试用树 | `nmk_model.rs:428-447`；`nmk_integration.rs:73,101` | 不同（仓库, 目标分支）的候选基不同 |
| 8 | K worktree 来自工作区仓库，从主干切出 | `workspace/nmk/worktree.rs:152-195`；`nmk_branch.rs:72`；`nmk_model.rs:405-417` | K 在哪个仓库工作由 step 决定 |
| 9 | 分支名固定为 `nmk/<change>` | `nmk_branch.rs:11,21` | 需要按意图 ID 生成跨仓库同名的分支 |
| 10 | Suite 运行目录和 case 文档都取自同一仓库的候选树 | `nmk_runs.rs:157-208`；`workspace/nmk/suite.rs:63-85` | 运行目录应按仓库分；发版线候选里的文档可能过时 |
| 11 | spec 命令和提交校验都在工作区仓库的主干上 | `workspace/nmk/spec.rs:22-120,156-170,196-210` | 应写进 step 所在仓库的规格分支 |
| 12 | 审计只看工作区仓库的 `gsdv-spec/` | `nmk_audit.rs:31-36,239-246` | 应审计各 N 自己的仓库 |
| 13 | 共享目录探测和未提交提示只有一份 | `workspace/nmk/migrate.rs:762-870`；`mailbox.rs:403-420`；`block.rs:121`；`dispatch.rs:562,787` | 应按变更所在的仓库 |
| 14 | 画像、结果校验、K 队列读取唯一的 trunk/repo | `workspace/nmk/profile.rs:219,281`；`nmk_profile_facts.rs:57-68`；`workspace/nmk/result.rs:107,197,283,385`；`workspace/nmk/queue.rs:121-134`；`dispatch.rs:173-182` | 应按变更所在的车道 |
| 15 | lane 里把 `gsdv-spec` 写死为相对工作区的路径 | `workspace/nmk/lane.rs:25,95-120` | 应相对 step 所在的仓库 |
| 16 | `report` 只能指向 step | `workspace/nmk/dispatch/report.rs:42-60` | 配套改动需要报给仓库或 task 的 N 去建 step |
| 17 | N 的 cwd 是工作区根；没有工作区级 N，顶层节点是仓库 N | `workspace/nmk/nodes.rs:816-832`；`nmk_model.rs:94-121` | 需要一个没有文档的工作区 N |
| 18 | 可以有多个 M（新建调度器、需求指派） | `nmk_model.rs:835-839`（`managers`、`assignments`）、`nmk_model.rs:1345,1363`；`workspace/nmk/nodes.rs:552` | 一个工作区只有一个 M |
| 19 | 迁移按单仓库全量提交 | `workspace/nmk/migrate.rs:220-320,498-600` | 只对旧台账的根仓库做一次 |

ID 方案保留：根仓库的 scope 为 `root`，嵌套仓库为路径哈希（`nmk_model.rs:94-110`）。仓库名可能重名，不能作为内部 ID；旧台账的 ID 因此不变。

---

## 2. 设计

### 2.1 仓库发现

- **规则**：从工作区根递归。目录里有 `.git`（目录或文件）就是仓库，记为 `Repo{ rel, name = basename, path }`，不再往下扫（工作区根本身是仓库时例外，以兼容现有子仓库）。`.git` 文件指向 `…/worktrees/…` 的是某个仓库的链接 worktree，不算仓库。跳过符号链接、隐藏目录和固定的产物目录名集合（`SKIP_DIRS` 常量）。深度和跳过集合见 G7。
- **非 git 顶层**：正常情况。顶层只有工作区 N（没有文档）和聚合视图。
- **仓库名**：取目录名，按名字建索引；重名的名字放进 `collisions`。重名仓库自己照常工作，但任何「按名引用」它们的地方都报冲突并列出路径，不猜。
- **性能**：在后台任务里扫描（`spawn_blocking`），结果投 `AppEvent::WorkspaceReposScanned`。触发时机：第一次打开、用户点「重新扫描」、引用解析遇到未知仓库名时（扫一次再判断）。不定时扫描，也不监视整棵目录树。台账事件 `repo_scan` 记数量、耗时和冲突。

### 2.2 文档语法

**声明行**（一行一个，写在代码块外；第一次出现的有效，重复出现是 lint 错误）：

| 行 | 位置 | 含义 |
|---|---|---|
| `意图：upload-retry` | task、project（通常是协同项）、step | 意图 ID：同一意图在各仓库的变更分支同名（2.9）。由 N 建协同文档时和用户一起起；只是一个短字符串，gsdv 不解释其含义 |

冒号全角、半角都认：`^(目标分支|意图)[:：]\s*(\S+)\s*$`。意图 ID 只允许 `[a-z0-9._-]`，以便直接放进分支名。

**引用（论文格式）**：正文里写 `[1]`；引用列表放在 step 正文尾的 `### References`、task 文件尾的 `## References`，或 project `root.md` 尾的 `## References`。

```markdown
意图：upload-retry

## References
[1] zettos-build#c77e01 — 构建产物写入 task 元数据
[2] zettos-task#k3f9aa — 任务端读取元数据（前置：[1]）
[3] zettos-build/docs/artifact.md
[4] https://example.com/rfc
```

- 条目格式：`[n] <目标>`，可选 ` — 说明`，可选行尾 `（前置：[a]，[b]）`（半角括号和逗号也认）。`n` 从 1 开始连续编号。
- 目标分类：含 `://` 的是 URL；`名#xxxxxx`（6 位）或 `名#pppp/tttt/ssssss` 是 step；`名#pppp` 是 project；`名#pppp/tttt` 是 task；`名/路径` 是文档或代码。`../`、`./` 和绝对路径一律拒绝。step、task、project 这三类目标统称**部分**。
- **前置**只能写在部分条目上，也只能指向同一列表里的部分条目，意思是「本条目的部分要等这些部分完成后才合入」。
- **self first**：step 的 References 只能列文档、代码和 URL；列了部分就是 lint 错误（「step 不引用其他部分，协同写在 task 或 project 里」）。
- 列有部分条目的 task / project 就是一个**协同项**。这只是它在这一层关系里的位置：它引用的是部分，它自己可能又是别人的部分。协同是相对的，不是角色，N 的类型也不变。

lint 在 `spec edit` 和 `add-step` 里执行，检查：语法、编号、正文里的 `[n]` 都有条目、前置指向部分、目标可以解析（遇到未知仓库先重扫一次；重名、歧义 step、不存在的节点都拒绝并说明原因）。写入之后目标才消失的（被删除、仓库改名），只在图和进度里显示为「未解析」，不回头拒绝。

### 2.3 关系图、递归完成与检查

- **图**：节点是所有仓库里的 project / task / step，ID 用引用写法（如 `zettos-task#a1b2/c3d4`）。边有三类：`contains`（层级）、`ref`（引用，带所在文档和编号）、`before`（前置，带所在文档）。每个节点带**引用入度**（只数 `ref` 边）。
- **完成（递归）**：step 完成 = 在规格分支上已勾选。task / project 完成 = 有工作，且全部子节点完成、全部直接部分完成。子协同项是否完成由它自己的引用决定，每一层只看直接部分。
- **遍历保护**：所有递归（完成、进度、等待集合）都带 `seen`，遇到已访问的节点就停止，这一支视为未完成。这只是为了防止死循环：gsdv 不识别、也不报告环。真有环时，表现就是两条普通阻塞项互相等待。
- **入度 > 1（竞争）**：这是设计错误，但 gsdv 不判断、不拦截，只在图里如实画出入度。N 看图发现后和用户商量：要么拆成各归一方的部分，要么上提到一个共同的协同项统一引用，两条线再去引用这个协同项。
- **`gsdv spec graph [--format json|g6]`**：只读，在 CLI 进程内直接计算（读磁盘和 git，不经过 app），所有 N、M、K 和普通 agent 都能用。JSON 给机器读；`g6` 输出的规格可以直接放进 Markdown 的 ```` ```g6 ```` 块或 Live Panel，入度 > 1 的节点和未解析条目会着色。
- skill（`gsdv-wf`、`n.md`）写明两项检查：成环和竞争。每次改完引用后看一次图。

### 2.4 目标分支、默认分支与车道

- **目标分支**：归 gsdv（台账 `NmkState::branches`，`gsdv nmk branch`），不写在文档里：取 gsdv 给 step 另设的；没设就用仓库默认分支（gsdv 给仓库的设置），再没有就取 `refs/remotes/origin/HEAD` 所指的分支（读本地，不联网）；拿不到时见 G2。**不跟随仓库目录当前所在的分支。**目标分支在本地不存在、但 `origin/<b>` 存在时，从它建本地分支；两者都没有就生成阻塞项。
- **规格分支**：每个仓库的 `gsdv-spec` 以该仓库的默认分支为准。spec 命令、勾选和 case 读取都在规格分支上进行（具体读写点见 G1）。目标分支不是规格分支时，代码合入目标分支，勾选另起一个提交进规格分支。
- **车道键** `LaneKey{ repo, branch }`（取舍见 G8，推荐这个粒度）：同一车道串行（一个 ref 一次 CAS），不同车道并行。`land_queue` 仍是一条按验收顺序排列的队列，每条车道取「队列里第一个属于自己的变更」，所以同一车道内的顺序不变。
- **变更记下切出时的车道**：`NmkChange.base: LaneKey` 是运行状态，记录分支是从哪里切出来的。文档改了目标分支，只在下一个 plan 生效：新 plan 开始时 gsdv 重新解析，在新目标上合入，冲突由 K 处理。
- **`advance` 连同检出一起推进**：分支引用用 `update-ref` CAS 移动；检出了该分支的每个工作树（仓库目录或该仓库的任一其他工作树，例如用户按开发分支建的 worktree）都在它自己里用两树 `read-tree -m -u old new` 更新（只写有差异的路径，用户别的改动和暂存不动），没人检出时只动引用。任一检出里的未提交改动挡住要写的路径时什么都不写，生成阻塞项，原因写明是哪个检出。gsdv 自己的 K worktree（新建的 `nmk/…` 分支）、试用树和 Suite 运行目录（分离 HEAD）从不检出目标分支或规格分支，不受影响。仓库目录在哪个分支上都不再挡合入，也不再暂停 NMK。
- **环境检查分两级**：启动时只查 git 版本和提交身份；每个仓库第一次被用到（派工、spec 写入）时再查「有提交、目标分支可用」。失败时变成该变更的阻塞项或该命令的错误，不影响别的仓库。

### 2.5 K worktree、试用树、Suite 运行目录

| 对象 | 位置 | 规则 |
|---|---|---|
| K worktree | `<store>/nmk/<ws>/worktrees/<k>` | 来自活动变更所在的仓库。换到另一个仓库的变更时，先做 wip 提交、删除旧 worktree、在新仓库 `worktree add`，K 以原会话在新 cwd 里重启（沿用现有的 cwd 变化逻辑）。是否允许 K 跨仓库见 G10 |
| 试用树 | `<store>/nmk/<ws>/trial/<repo-key>/<branch-key>` | 每条车道一棵：目标分支头 + 该车道里门槛已过、等待裁决的分支。生命周期见 G9 |
| Suite 运行目录 | `<store>/nmk/<ws>/runs/<repo-key>/rN` | 槽位池仍是全局的（并发设置不变），目录按仓库分开以复用构建缓存；`make` 在该仓库根执行 |
| 证据 | 不变 | 变更 ID 在工作区内唯一 |

`repo-key` = `<名字>-<相对路径哈希的前 8 位>`，仓库重名时也不冲突。Suite 契约不变，只是每个仓库根各自提供 `nmk-catalog` / `nmk-run`。case 从规格分支上的文档读取，不从候选树读取。K 的分支改动了 `gsdv-spec/` 时，`result` 拒绝交付（文档只能经 N 的 spec 命令修改），否则发版线上会长出分叉的文档。

### 2.6 前置 → 阻塞项

- **等待集合** `waits(step)`：从 step 出发，沿 `contains` 父边和 `ref` 入边向上走（带 `seen`），收集沿途每个节点在各文档里的 `before` 入边的起点。这样「父层把子协同项整体当作一个部分」自然成立：task T 是 [2] 且前置 [1] 时，T 下面的所有 step（它的子节点和它引用的部分）都要等 [1]。同一个 step 被多处引用时取并集，各文档里的前置各自生效。
- **生效点**：合入。车道轮到某个变更时先算 `waits`；有未完成的前置，就生成通用阻塞项 `Land`，原因写「前置未完成：zettos-build#c77e01（zettos-task#a1b2/c3d4 [1]）」，然后跳过它，不挡后面的变更。被引用的 step 不需要知情。
- 前置是否也挡派工见 G3；如何解除见 G4（默认语义：用户点 [继续] 时重做合入，届时再算一次）。

### 2.7 协同项的状态与进度视图

协同项没有单独的状态字段，状态全部由图和台账算出：

```text
未开始（直接部分都没有在途变更，也都没完成）
 └ 进行中（任一直接部分有在途变更或已完成）
     └ 受阻（任一直接部分的变更有阻塞项）      ← 与「进行中」并存，只是一个标记
 └ 完成（全部直接部分完成，且自身的子节点完成）  ← 文档改动可能让它回到「进行中」
```

进度视图的数据（纯函数，`show` 和 UI 共用）：

```text
PartRow {
  no: 2, target: "zettos-task#k3f9aa",
  resolved: Ok | Unresolved(原因),
  done: false, steps: (0, 1),                 // 子树里可达 step 的去重计数
  changes: [("c91", Phase::Review)],          // 子树内的在途变更及其阶段
  blocks: 1, before: [1], in_refs: 1,
}
```

- 每个 task / project 的 N 只看自己的直接部分：子协同项显示汇总后的数字，不展开孙层。
- `show` 对有部分的 N 增加 `parts` 字段。`notify` 的对象从「后代里在跑的 N」扩大为「后代 ∪ 直接部分里在跑的 N」：协同文档的契约变了，直接部分需要知道；要不要再往下传，由它们自己判断。
- `start-steps` 只启动本 task 自己的 step，不碰它引用的部分（self first）；`start-steps --parts` 另外转发给直接部分（第 15 节 O-44）。

### 2.8 gsdv-wf 树形态

```text
工作区 zettos（工作区 N，无文档；聚合视图）
├─ zettos-build（Repo N，gsdv-spec 在仓库里）
│   └─ project → task → step
├─ zettos-task
│   └─ project a1b2
│       └─ task c3d4  [协同 1/2 · 阻塞 1]
└─ …（没有 spec 的仓库是否显示见 G6）
```

- 聚合视图：每个仓库的 step 完成数、在途变更数、阻塞数；所有协同项的完成度；图里未解析条目的数量；仓库重名。TUI 在 Repo 列上方加一行工作区节点，不新增列。
- 对有部分的节点，`NmkRequirement.completed` 改用递归完成（2.3）。
- 单仓库工作区同样有这个工作区节点和工作区 N；不用它也不影响什么。

### 2.9 分支命名

- **意图 ID 的查找顺序**：step → 它的引用方链（只在入度恰好为 1 时往上走）→ task → task 的引用方链 → project → project 的引用方链。第一个 `意图：` 生效。
- **格式**：有意图时为 `nmk/<line>-<意图>`，其中 `<line>` 是目标分支的最后一段（`release/3.2` → `3.2`，`main` → `main`）；没有意图时为 `nmk/<change>`。同一意图在各仓库、同一条发版线上的分支同名，例如 `nmk/3.2-upload-retry`。用户的意图 ID 如果本身就是自己习惯的命名，gsdv 也只把它当普通字符串。是否允许自定义格式见 G13。
- 同一仓库里已有另一个在途变更占用这个名字时，追加 `-<stepid>`。名字已存在但不是 NMK 建的分支时，见 G5。`git check-ref-format` 不通过时，退回 `nmk/<change>` 并在派工回复里说明。
- 归档 tag 不变：`nmk/archive/<change>`。

### 2.10 配套改动

K 发现需要别的仓库里的一行配套改动时：K `ask` M → M `report CHANGE TARGET TEXT`。`TARGET` 新增 `仓库名` 和 `仓库名#id`（repo / project / task）两种写法，投给那个节点的 N，作为 `kind: report` 的待决项；那个 N 和用户确认后用 `spec add-step` 建一个小 step，由新 step 的 N 提交。K 需要等它时，照旧用 `depend` 或由 M `block`。

### 2.11 bug agent（普通 agent）入口

- **身份**：普通 Agent 终端启动时注入 `GSDV_SPEC_TOKEN`（由槽位持有，每次启动随机生成）。请求带 `GSDV_WORKSPACE_DIR`、`GSDV_AGENT_ID` 和这个 token。
- **命令**（`gsdv spec …`，与 N 的 `gsdv nmk spec …` 共用实现）：
  - `gsdv spec graph`（只读，不需要确认）
  - `gsdv spec add-step 仓库名#pppp/tttt --title T --file F`
  - `gsdv spec submit 仓库名#stepid TEXT`（development；变更的来源 N 是该 step 的 N，它不在线时按现有的离线补投机制收到交付）
- **「用户 ok」校验**（照搬 `done` 的两个条件）：
  1. 输入路由为普通 Agent 终端维护同样的行缓冲；agent 空闲时用户按 Enter，就记下一个候选（时刻、这一行、是否可靠）。
  2. 写命令到达时，取 provider 记录里候选时刻之后的第一条用户消息（Codex 读 rollout，即 `session_stream::next_codex_user_input`；Claude 由普通 hook 的 `UserPromptSubmit` 转来原文）。去掉首尾空白后等于 `ok`（不区分大小写），并且行缓冲可靠时它也等于 `ok`，才执行。
  3. 一次 ok 授权的范围见 G11。不走待确认区，也不需要 `done`。
- **与视图无关**（第 11 节）：`submit` 在 Agents 视图下同样可用；工作区的 NMK 引擎没启用时，这次 submit 先触发 git 检查，通过后再执行。用法只写在 `gsdv-nmk-handoff` skill 里，只在用户明确要求交给 NMK 时使用；gsdv-wf 不再描述普通 agent 的 spec 写命令。

### 2.12 工作区 N

- **是什么**：每个 gsdv 工作区（左侧栏打开的顶层目录，可能不是 git 仓库）有一个 N，ID 为 `n-ws`，角色是 N，**没有文档**。用户有了还没想好落在哪里的跨仓库想法时，就在这里聊。它帮用户决定拆到哪些仓库、协同文档放在哪个仓库，在那些仓库里把文档建好，再交给对应那一级的 N。顶层不留下任何文档。
- **启动注入**：cwd 为工作区根；角色提示里写明 scope `workspace`、没有自己的文档，附上仓库清单（名字、相对路径、有没有 spec、重名冲突），以及 `gsdv spec graph` 的用法；角色规则取 `n.md` 的「工作区 N」一节。
- **命令权限**：

| 命令 | 工作区 N | 说明 |
|---|---|---|
| `spec graph`、`show` | 可以 | 只读 |
| `spec init 仓库名 --file F` | 可以 | 给没有 spec 的仓库写首份 root.md |
| `spec add-project 仓库名 --name N --file F`、`spec add-task 仓库名#pppp --name N --file F`、`spec add-step 仓库名#pppp/tttt --title T --file F` | 可以，任一仓库 | 只能新建；lint 与其他 N 相同 |
| `spec edit` 已有节点 | 见 G14 | 默认语义：拒绝，提示「交给 <N>」 |
| `handoff 节点 TEXT` | 可以 | 见下 |
| `answer ID TEXT`：别的 N `request n-ws` 的提议 | 可以 | 别的 N 要一个还没有的 project / task 或跨仓库协调时请工作区 N 建（第 23 节）；工作区 N 与用户确认后新建、`handoff`，再 `answer`（待发出，用户 `done`），答复回到请求方 |
| `submit`（任何类型）、`accept` / `return` / `amend`、`notify`、`start-steps` | 不可以 | 它没有节点；development 只由 step 的 N 提交 |

- **交接**：`handoff 仓库名#id TEXT` 把一段交接说明（背景、拆分理由、下一步要和用户谈什么）存进台账 `handoffs[目标 N]`。目标 N 在跑时立即投递；不在线时，作为它启动后第一条 digest 的一项补投（按内容哈希只投一次），投递后删除。目标节点在树上显示「交接」标记，提醒用户去打开那个 N。交接说明是运行状态，不进文档；文档里只有建好的结论。

### 2.13 M 的范围

- **一条意图线一个 M**（2026-12-16 起，取代「一个工作区只有 `m1`」）：拆 M 是为了上下文隔离（一条线一份上下文、互不串味），不是吞吐。M 归属由 gsdv 从文档确定性算出、写进台账、靠权限守住，LLM 不能选、不能改：
  - 意图沿 2.9 的查找顺序得出，最后一级是仓库根文件的 `意图：`（整个仓库的兜底）。提交时查台账 `intents`（意图 → M），没有就新建下一个 M（`m2`、`m3`…，标签为意图名）；`NmkState::route_intent` 是 `intents` 与新增 `managers` 的唯一写者（旧账本补种除外）。变更的 `manager` 与 `intent` 只写一次，文档里改意图不移动已有变更；分支名优先用冻结的 `intent`。
  - 找不到意图时变更入账但不交给任何 M（`manager == ""` 当且仅当它带 `BlockedAction::Route{anchor, n}`）。锚点 = 从 step 沿父边到顶层 project，再沿唯一引用方链到头（不在图里的仓库 N 为仓库根）；同一锚点只有一条待确认项，挂在锚点的 N（「阻塞 shop-web#p003 没有意图：c8、c11 在等」），不能 [继续]，`done` 也不放行。规格加载能解析出意图时 gsdv 放行并把它作为 submit（当前 plan、等待期间的 amend）交给该意图的 M；锚点变了的随锚点迁移。
  - 路由与权限只认台账：变更相关的信只投给它的 M；别的 M 对它的命令一律拒绝（「c7 belongs to m2」）；K 属于创建它的 M（「k1 belongs to m1」）；M 看不到别的 M 的变更详情，只在 K 画像的在途冲突里看到「属 mN」的行。worktree 名额、租约、合入顺序仍归 gsdv，跨线重叠走现有集成等待，不靠 M 之间聊天。
  - 每个 M 都吃账号并发：没有未完成变更的 M 空闲超过 `park_after()` 就停下（会话保留），有新信时续上。
  - 旧账本：已有变更全部留在 m1，节点能解析时逐个种入 `intents.entry(i).or_insert(m1)`。
  - 环境暂停是工作区级的：任一 M 的标签都能确认恢复；`halt` 仍暂停整个工作区。
- 全局视角：K 画像的「相关度」和「在途冲突」按（仓库, 路径）计算；在途冲突列出**同一仓库**里所有在途变更，不论它们的目标分支，并标出车道（如 `c88 · release/3.2 · k5 · src/upload/`）。M 因此能看到多条线同时在改同一个仓库，派工时避开冲突（例如派给持有冲突变更的 K，让它排队）。
- `Ledger delta` 和恢复摘要里的变更行带上「仓库 · 目标分支」。

---

## 3. 伪代码

### 3.1 发现与加载

```code
-> crates/gsdv-core/src/workspace_repos.rs（新增）
func discover(root="/w/zettos") -> Repos
  walk(rel="", depth=0):
    depth > MAX_DEPTH -> return                                   // 默认值见 G7
    root/rel/.git 存在:
      .git 是文件且 gitdir 含 "/worktrees/" -> return              // 链接 worktree 不是独立仓库
      repos.push(Repo{ rel, name: basename(root/rel), path })
      rel != "" -> return                                          // 仓库内不再往下扫；根仓库例外
    for d in 子目录（非符号链接、非隐藏、不在 SKIP_DIRS）: walk(rel/d, depth+1)
  by_name = 按 name 分组；组大小 > 1 的放进 collisions
  return Repos{ list, by_name, collisions }

func by_name(repos, "zettos-build") -> Result<&Repo, RefError>
  0 个 -> UnknownRepo ; 1 个 -> Ok ; 多个 -> Ambiguous(["core/zettos-build","old/zettos-build"])

-> crates/gsdv-core/src/workflow.rs
func load_workflow_tree_with_sub_workflows(root="/w/zettos", scan=true, known=[])
  改：repos = scan ? workspace_repos::discover(root) : known     // 删除 discover_nested_git_repo_paths
  改：工作区根没有 spec 时不再报错，主树为虚拟根（id 为空、没有 root_path）
  for repo in repos:
    spec = spec_source::root(repo)                                // G1 决定的唯一读取点
    没有 root 文件 -> 按 G6 跳过，或产出空的 Repo 树
    // 浓缩：migrate_workflow_repo、load_workflow_tree_at_repo（现有）
    新增：tree.repo_name = repo.name
  // 浓缩：排序

-> crates/gsdv-core/src/workspace/controller/workflow.rs
spawn_workflow_tree_load_task(ws=WorkspaceId(3), path="/w/zettos", scan, known)
  // 浓缩：后台加载
  删除：workflow_root_missing_error 分支里用 new_workflow_root(工作区根) 生成的占位
  新增：graph = spec_graph::build(&tree, &repos)
  改：requirements = nmk_model::nmk_requirements(&tree, &graph)      // 新增工作区节点 n-ws；completed 用递归完成
  send AppEvent::WorkflowTreeLoaded{ ws, tree, repos, graph, requirements }
```

### 3.2 引用解析与图

```code
-> crates/gsdv-core/src/spec_refs.rs（新增）
func parse(text="意图：upload-retry\n…[1][2]…\n## References\n[1] zettos-build#c77e01 — 产物元数据\n[2] zettos-task#k3f9aa（前置：[1]）\n[3] zettos-build/docs/artifact.md", level=Task) -> Refs
  decls = 代码块外匹配 ^(目标分支|意图)[:：]\s*(\S+)\s*$ 的行，按键收集   // {意图: "upload-retry"}
  section = level==Step ? "### References" : "## References"（task 在文件尾）之后的行
  for line in section:
    ^\[(\d+)\]\s+(\S+)(\s+—\s+.*?)?(\s*[（(]前置[:：](\[\d+\]([，,]\s*\[\d+\])*)[）)])?$
      -> Entry{ no: 2, target: classify("zettos-task#k3f9aa") = Part(Step), before: [1] }
  cited = 正文里出现的 [n]
  return Refs{ decls, entries, cited }

func lint(refs, level=Step) -> Vec<LintError>
  编号重复或不连续；cited 里没有条目的 [n]；before 指向不存在的条目或非部分条目
  level==Step 且有 Part 条目 -> "step 不引用其他部分，协同写在 task 或 project 里"
  level!=Step 且 decls 含 目标分支 -> "目标分支只写在 step 里"
  decls.意图 不匹配 [a-z0-9._-]+ -> "意图 ID 只用小写字母、数字、. _ -"
  target 含 "../" "./" 或以 "/" 开头 -> "不用相对路径：写 仓库名/仓库内路径"

-> crates/gsdv-core/src/spec_graph.rs（新增）
func build(tree, repos) -> Graph
  for 每个仓库树里的 project/task/step: nodes["zettos-task#a1b2/c3d4"] = {kind, title, checked, repo, decls}
  edges += contains
  for (doc, refs) in 各 task/project 的 spec_refs::parse(...):
    for e in refs.entries where Part:
      match resolve(repos, tree, e.target):
        Ok(to) -> edges += Ref{doc, no: e.no, to}; in_refs[to] += 1
        Err(r) -> problems += Unresolved{doc, no: e.no, reason: r}     // UnknownRepo / Ambiguous / NoNode
      for b in e.before: edges += Before{doc, from: target_of(b), to: target_of(e)}

func resolve(repos, tree, "zettos-build#c77e01") -> Result<NodeId, RefError>
  repo = workspace_repos::by_name(repos, "zettos-build")?
  6 位 -> 在仓库内按 step ID 匹配：0 个 -> NoNode ; 多个 -> Ambiguous（提示写全路径）

func done(g, id="zettos-task#a1b2/c3d4", seen) -> bool
  !seen.insert(id) -> false                                       // 遍历保护，不是环判断
  step -> g.checked(id)
  task/project -> has_work(id) && children(id).all(done) && refs_out(id).all(done)

func progress(g, id, seen) -> (done, total)                       // 可达 step 去重计数
func waits(g, step="zettos-task#k3f9aa") -> Vec<(NodeId, DocNo)>
  ups = 从 step 沿 contains 父边和 Ref 入边向上的全部节点（含自身，seen 保护）
  return ups 上每条 Before 入边的 (from, (doc, no))                 // [(zettos-build#c77e01, (…/c3d4, 1))]
func intent(g, step="zettos-task#k3f9aa") -> Option<String>
  沿 [step, 唯一引用方链…, task, 唯一引用方链…, project, 唯一引用方链…]（seen 保护）取第一个 decls.意图
  // 入度 > 1 的节点不走引用方链，只走层级

-> crates/gsdv-core/src/cli.rs
gsdv spec graph --format json   (GSDV_WORKSPACE_DIR=/w/zettos)
  repos = workspace_repos::discover("/w/zettos")
  tree  = workflow::load_workflow_tree_with_sub_workflows("/w/zettos", scan=false, known=repos)
  g = spec_graph::build(&tree, &repos)
  print {nodes:[{id, kind, repo, title, done: spec_graph::done(&g, id, {}), in_refs}],
         edges:[{from, to, kind, doc, no}], problems, collisions}
  --format g6 -> 同一份数据转成 g6 规格；in_refs>1 的节点和 problems 着色
```

### 3.3 spec 写入

```code
-> crates/gsdv-core/src/workspace/nmk/spec.rs
func nmk_spec_job(ws=WorkspaceId(3), actor="n-<h>-a1b2-c3d4", target="c3d4", edit)
  // 浓缩：作用域校验（step/task/project/repo 的 N 不变）
  新增：actor == "n-ws" -> 只允许 Init / AddProject / AddTask / AddStep，目标为任意仓库；Replace 按 G14
  改：repo = repos.of(node.document)                             // 原：repo_root(工作区)
  改：branch = nmk_target::spec_branch(repo)?                    // 原：state.trunk
  新增：Job 带上 repos 和 graph 快照（lint 解析引用时用）

func commit(job{repo: svc/zettos-task, branch: "main", node, edit})
  // 浓缩：读规格分支上的文档
  改：(next, node, unticked) = nmk_spec::edit(&text, &node, &edit, &ids, &paths, &job.refs_ctx)?
  // 浓缩：commit_document
  改：nmk_trunk::advance(repo, "main", old, new)                 // 不再要求仓库目录在 main 上
  改：spec_source::sync(repo, new)                                // G1：同步规格读取点

-> crates/gsdv-core/src/nmk_spec.rs
func edit(doc, node, Edit::AddStep{title, body}, ledger, paths, refs_ctx)
  改：step ID 在 refs_ctx.repo_step_ids 里唯一（原：只在本文档内唯一）
  改：插入点 = 文件尾 "## References" 之前（没有就插在文件尾）
  新增：refs = spec_refs::parse(body, Step); spec_refs::lint(&refs, Step)?; 每个部分目标 spec_graph::resolve(...)?
  // 浓缩：分配 case ID
func edit(doc, node, Edit::AddProject | AddTask | Init, …)                // 新增：工作区 N 用，复用 workflow.rs 的 add_workflow_project/task 生成 ID 与路径
func edit(doc, node, Edit::Replace{old, new}, …)
  // 浓缩：片段替换、ID lint、复选框、case
  新增：对替换后的节点正文做 spec_refs::parse + lint + resolve；UnknownRepo -> Err(RescanThenRetry)
```

### 3.4 派工：目标分支、分支名、worktree

```code
-> crates/gsdv-core/src/nmk_target.rs（新增）
func target(repo=svc/zettos-task, decl=Some("release/3.2"), legacy=None) -> Result<String, String>
  decl -> Ok("release/3.2")
  legacy（迁移的根仓库，旧 trunk）-> Ok                          // 迁移兼容，见第 4 节
  git symbolic-ref -q refs/remotes/origin/HEAD = "refs/remotes/origin/main" -> Ok("main")
  -> Err("无法确定默认分支")                                       // G2
func spec_branch(repo) = target(repo, None, legacy(repo))
func ensure_local(repo, "release/3.2")
  refs/heads/release/3.2 存在 -> Ok ; refs/remotes/origin/release/3.2 存在 -> 建本地分支 ; 否则 Err

-> crates/gsdv-core/src/nmk_branch.rs
func name(intent=Some("upload-retry"), target="release/3.2", step="k3f9aa", change="c91", taken=[…]) -> String
  删除：branch_name(change, worker, taken)
  s = intent ? "nmk/" + last_segment("release/3.2") + "-" + "upload-retry" : "nmk/c91"   // "nmk/3.2-upload-retry"
  s ∈ taken（同仓库其他在途变更）-> s + "-k3f9aa"
  refs/heads/s 已存在且不是 NMK 的分支 -> G5
  check-ref-format 不通过 -> "nmk/c91"

-> crates/gsdv-core/src/workspace/nmk/worktree.rs
func nmk_spawn_worktree(ws=WorkspaceId(3), worker="k3")
  // 浓缩：上限与回收
  新增：c = "c91"; step = state.changes["c91"].step_node; repo = repos.of(step)
  新增：target = nmk_target::target(repo, decl(step, 目标分支), legacy(repo))
          Err -> change.blocks.hold(Work{"k3"}, 原因); return
        nmk_target::ensure_local(repo, target)?
  新增：branch = state.assign_branch("c91", "k3",
          nmk_branch::name(spec_graph::intent(&graph, step), target, "k3f9aa", "c91", taken(repo)))
  新增：worktrees["k3"].repo != repo -> nmk_worktree::remove(旧仓库, dir, "k3")   // wip 提交留在旧分支上
  改：nmk_branch::switch(repo, tree, Switch{branch, from: target, merge_trunk: plan 变了})
  新增：state.changes["c91"].base = LaneKey{repo: "svc/zettos-task", branch: "release/3.2"}
  // 浓缩：cwd 变了就以原会话重启 K（现有）
```

### 3.5 车道、前置与合入

```code
-> crates/gsdv-core/src/workspace/nmk/lane.rs
func nmk_run_merge(ws=WorkspaceId(3))
  // 浓缩：暂停、退避
  改：for key in 空闲车道:                                        // 原：整个工作区一次只跑一个作业
        job = Land(land_queue 里第一个 base==key 的变更) > Tick(该车道) > Sync(该车道试用树过期)
        新增（Land "c91"）：w = spec_graph::waits(&graph, "zettos-task#k3f9aa")
              w 里有 !done 的 -> change.blocks.hold(Land, "前置未完成：zettos-build#c77e01（zettos-task#a1b2/c3d4 [1]）")
                                 ; 跳过它，取下一个
        spawn land(repo=svc/zettos-task, key, input)

func land(repo, key{branch: "release/3.2"}, input)
  删除：current_branch(repo) != trunk -> Switched
  // 浓缩：squash_commit、冲突、NeedsSuite（spec_dir 改为该仓库的 gsdv-spec/）
  改：key.branch == spec_branch(repo) -> tip = tick_commit(squash)    // 同一次推进
      否则 -> tip = squash；成功后把 Tick(LaneKey{repo, spec_branch}) 入队   // 勾选进规格分支
  match nmk_trunk::advance(repo, "release/3.2", old, tip):
    // 浓缩：Done / Overlap / Moved 照旧

-> crates/gsdv-core/src/nmk_trunk.rs
func advance(repo="/w/zettos/svc/zettos-task", branch="release/3.2", old, new) -> Advanced
  holders = git worktree list --porcelain 里检出了 refs/heads/release/3.2 的工作树
  改：holders 为空 -> git update-ref refs/heads/release/3.2 new old -> Done | Moved
      否则 -> 每个 holder 里两树 read-tree -m -u + update-ref           -> Done | Overlap{holder} | Moved
      // 删除 Advanced::Switched；其他工作树与仓库目录同一条路径（原先的 Held 已删除）

-> crates/gsdv-core/src/workspace/nmk/block.rs
func nmk_continue(ws, change="c91", block=Land)
  // 浓缩：现有的「重做一次」
  改：探测的是 c91 所在的仓库（原：唯一的共享目录）
  G4=b 时新增：任一 step 完成（落地或勾选）时，对所有「前置未完成」的 Land 阻塞项各重做一次合入
```

### 3.6 Suite 与试用树

```code
-> crates/gsdv-core/src/nmk_runs.rs
func run_candidate(repo=svc/zettos-task, candidate, job{change: "c91", document, step: "k3f9aa"})
  改：checkout = runs/<repo-key>/rN（槽位仍从全局池取）
  改：document 文本 = git show <spec_branch>:<document>（原：候选树里的文件）
  // 浓缩：catalog、选 Suite、租约、判定

-> crates/gsdv-core/src/nmk_integration.rs
func sync(repo, dir, key{repo, branch: "release/3.2"}, current, entries, progress)
  改：path = dir/trial/<repo-key>/<branch-key>（原：dir/integration）
  改：base = refs/heads/release/3.2 的头；entries 只含 base==key 的交付
  // 浓缩：merge-tree 逐个合入、checkout -f

-> crates/gsdv-core/src/nmk_branch.rs
func check_result(tree, branch, trunk="release/3.2", others)
  // 浓缩：已提交、没有外来提交、没有强制加入的忽略文件
  新增：diff --name-only release/3.2...branch 含 gsdv-spec/ -> Refused("文档只能经 N 的 spec 命令修改")
```

### 3.7 协同进度、show、notify、report

```code
-> crates/gsdv-core/src/workspace/nmk/coord.rs（新增）
func nmk_parts(ws=WorkspaceId(3), n="n-<h>-a1b2-c3d4") -> Vec<PartRow>
  node = 节点(n)；refs = spec_refs::parse(正文(node), node.kind)
  for e in refs.entries where Part:
    id = spec_graph::resolve(...)
    rows.push(PartRow{ no, target, resolved,
       done: spec_graph::done(&g, id, {}), steps: spec_graph::progress(&g, id, {}),
       changes: 子树里各 step 的 N 的在途变更与阶段（台账）, blocks: 这些变更的阻塞项数,
       before: e.before, in_refs: g.in_refs(id) })

-> crates/gsdv-core/src/workspace/nmk/dispatch/show.rs
show(actor="n-<h>-a1b2-c3d4")
  // 浓缩：现有切片
  新增：rows = nmk_parts(ws, actor); rows 非空 -> reply["parts"] = rows

-> crates/gsdv-core/src/workspace/nmk/dispatch/notify.rs
notify(actor="n-<h>-a1b2-c3d4", text)
  改：targets = 在跑的后代 N ∪ 在跑的「直接部分的 N」（取 nmk_parts 里 resolved 的）

-> crates/gsdv-core/src/workspace/nmk/dispatch/report.rs
nmk_report(ws, actor="m1", change="c91", target="zettos-build", text)
  改：nmk_step_target -> nmk_node_target：接受 6 位 step ID、N 的 ID、"仓库名"、"仓库名#id"
      目标不是 step -> 照样建 kind: report 的待决项，投给那个节点的 N；正文附「与用户确认后在本节点下建 step」
  // 浓缩：去重、离线补投（不变）
```

### 3.8 bug agent

```code
-> crates/gsdv-core/src/terminal_launch.rs
agent_env(kind=Agent, workspace)
  新增：env GSDV_SPEC_TOKEN = 槽位 token（每次启动随机生成）

-> crates/gsdv-core/src/agent_status_hook.rs
run_with_input(payload{hook_event_name: "UserPromptSubmit", prompt: "ok"})   // 普通 agent（没有 NMK token）
  新增：转发 Command::AgentPrompt{agent: $GSDV_AGENT_ID, prompt}            // Claude 的用户原文

-> crates/gsdv-core/src/workspace/nmk/spec_agent.rs（新增）
func observe_input(ws=WorkspaceId(3), agent="a2", keys=[o,k,Enter], busy=false)
  line = inputs["a2"].feed(keys)                                 // 复用 workspace/nmk/draft.rs 的 Input 行缓冲
  Enter && !busy -> candidates["a2"] = Candidate{ at: now, text: "ok", reliable: true }
  kind==Codex -> spawn: p = session_stream::next_codex_user_input(session("a2"), at)
                        send RuntimeEvent::AgentPrompt(ws, "a2", Some(at), p)

func agent_prompt(ws, agent="a2", at, prompt="ok")               // Claude 来自 hook，Codex 来自 rollout
  c = candidates["a2"]; at 与 c.at 不符 -> return
  c.confirmed = prompt.trim().eq_ignore_ascii_case("ok") && (!c.reliable || c.text.trim().eq_ignore_ascii_case("ok"))

func spec_command(ws, agent="a2", token, cmd=AddStep{task: "zettos-task#a1b2/c3d4", title, body})
  token != slots["a2"].spec_token -> Err("unknown agent")
  c = candidates["a2"]；没有、!c.confirmed 或超出 G11 的窗口 -> Err("先请用户在本对话回复 ok")
  AddStep -> nmk_spec_job(ws, actor=None, target="zettos-task#a1b2/c3d4", Edit::AddStep{…})   // 同 3.3，作用域为任意 task
             -> reply {step: "k3f9aa", commit}
  Submit{step: "zettos-task#k3f9aa", text} ->
             check_submission(规格分支上的文档有 case)               // 现有，改为读规格分支
             change = state.submit(source_n = step_n("zettos-task#k3f9aa"), Development, text)
             self.nmk_profile_request(ws, "m1", change, step)        // 现有：画像算好后投给 M
             -> reply {change: "c91"}

-> crates/gsdv-core/src/cli.rs
gsdv spec add-step|submit …  -> nmk_socket::call(Request{workspace, agent_id, token: $GSDV_SPEC_TOKEN, command: Spec…})
```

### 3.9 工作区 N

```code
-> crates/gsdv-core/src/nmk_model.rs
func nmk_requirements(tree, graph)
  新增：out.push(NmkRequirement{ id: "n-ws", kind: Workspace, label: 工作区目录名, parent: None, document: "" })
  改：各仓库节点 parent = Some("n-ws")
  // 浓缩：project/task/step 投影（不变）；completed 用 spec_graph::done

-> crates/gsdv-core/src/workspace/nmk/nodes.rs
func nmk_launch(ws=WorkspaceId(3), id="n-ws", role=N)
  // 浓缩：env、token、provider
  新增：id == "n-ws" -> cwd = 工作区根；scope = "workspace"
        role_prompt 追加：仓库清单（名字、相对路径、有无 spec、重名）+ "你没有文档；只能新建，交给对应 N 用 handoff"
        role_rules = n.md 的「工作区 N」一节
  // 浓缩：backlog、启动

-> crates/gsdv-core/src/workspace/nmk/dispatch.rs
handle_nmk_request(req{agent_id: "n-ws", command})
  新增：Submit | Accept | Return | Amend | Notify | StartSteps 且 actor=="n-ws" -> Err("工作区 N 没有节点：在对应仓库建好文档后 handoff")
  新增：Handoff{target: "zettos-task#a1b2/c3d4", text} ->
          n = 节点的 N ID; state.handoffs[n].push(Handoff{from: "n-ws", text, at})
          n 在跑 -> self.nmk_notify(ws, n, None, MailEntry::new(None, "[交接 from 工作区 N] " + text))
          mark_nmk_topology_dirty(ws)                              // 树上显示「交接」标记

-> crates/gsdv-core/src/nmk_digest.rs
func requirement_backlog(state, n="n-<h>-a1b2-c3d4")
  // 浓缩：待验交付、待答问题
  新增：+ state.handoffs[n] 各一项（同一内容哈希只投一次；投递后由 delivered 回调删除）
```

### 3.10 单 M 与跨仓库画像

```code
-> crates/gsdv-core/src/nmk_model.rs
func manager_for(n="n-<h>-a1b2-c3d4") -> &str
  改：恒返回 FIRST_MANAGER（"m1"）                                // 删除 assignments 查询
删除：assign_manager、managers 的新增与删除

-> crates/gsdv-core/src/nmk_profile_facts.rs
func facts(input{change: "c91", repo: svc/zettos-task, lane: release/3.2, workers})
  改：文件集合以 (repo, path) 为键；对每个变更用它自己的 base 车道算 merge-base
  改：conflicts = 同一仓库里所有在途变更（不论目标分支）∩ 相关文件
        -> [("c88", "release/3.2", "k5", ["src/upload/"]), ("c86", "main", "k2", ["src/upload/retry.rs"])]
  // 浓缩：上下文用量、case 状态

-> crates/gsdv-core/src/nmk_profile.rs
func render(profiles)
  改：在途冲突行带「仓库 · 目标分支」；K 行带当前 worktree 所在仓库
```

---

## 4. 迁移：单仓库是特例

现有的单仓库工作区（如 reader）：工作区根就是仓库，`gsdv-spec` 在仓库里，不需要改任何文档或仓库。

1. 发现：根仓库 `rel=""`，名字为目录名；N 的 ID scope 仍为 `root`，台账的键不变。多出的工作区节点 `n-ws` 不影响已有节点。
2. 目标分支：旧台账有 `trunk` 时，它成为根仓库的 `legacy` 默认分支，优先于远端 HEAD（否则 origin/HEAD 与旧主干不同的仓库会悄悄换分支）。step 写了 `目标分支：` 的以文档为准。
3. 台账一次性转换（在启动时进行，标记 `multi_repo`）：`trunk` → `heads[LaneKey{"", trunk.branch}]` 与 `legacy_trunks[""]`；`integration` → `trials[同一键]`（`integration/` 目录删除，按新路径重建）；`NmkWorktree` 补 `repo=""`；在途变更的 `base` 补为同一键；其他 M 名下的开放变更、K、会话归 `m1`，删除多余的 M（记 `manager_deleted`）。旧字段读取时接受，写回时用新字段。
4. 分支名：在途变更保留已有的 `nmk/<change>`，只有新派工才按意图命名。
5. 行为变化（单仓库也适用）：仓库目录切到别的分支时不再挡合入，只更新分支引用；目录在主干上时与现在相同。
6. 非 git 顶层下如果有旧的 `gsdv-spec`（不属于任何仓库）：NMK 忽略它，树上显示一条提示「顶层规格不参与 NMK：请交给工作区 N 移入某个仓库」。

---

## 5. 删除 / 新增

| 类别 | 内容 |
|---|---|
| 删除 | `workflow::new_workflow_root`（工作区根占位）及 controller 的回退分支；`discover_nested_git_repo_paths(_in)`；`nmk_git::repo_root(workspace)` 的所有调用；`NmkTrunk` 与 `NmkState.trunk`、`integration`（转为按车道）；`TRUNK_ACTOR` 暂停、`Landed::Switched`、`Advanced::Switched`；`migrate.rs` preflight 中的「工作区根是仓库 / 分离 HEAD / 记 D3 主干」；只有一份的 `shared_dirty`；`lane.rs` 的 `SPEC_DIR` 与 `StepSpec.workspace`；`nmk_branch::branch_name`；`report` 的「只能指向 step」限制；多 M（`assignments`、`assign_manager`、新建 / 删除调度器的菜单）；文档中的 D3 |
| 新增模块 | `workspace_repos.rs`（发现、名字索引）、`spec_refs.rs`（声明行与 References 解析、lint）、`spec_graph.rs`（图、解析、递归完成、进度、等待集合、意图查找）、`nmk_target.rs`（目标 / 默认 / 规格分支）、`spec_source.rs`（G1 的读写点）、`workspace/nmk/coord.rs`（部分的进度）、`workspace/nmk/spec_agent.rs`（普通 agent 的 spec 命令与 ok 校验） |
| 改模块 | `workflow.rs`、`nmk_model.rs`、`nmk_spec.rs`、`nmk_trunk.rs`（advance）、`nmk_branch.rs`（name、check_result）、`nmk_runs.rs`、`nmk_integration.rs`、`nmk_worktree.rs`、`nmk_audit.rs`、`nmk_profile.rs`、`nmk_profile_facts.rs`、`nmk_digest.rs`、`agent_status_hook.rs`、`workspace/nmk/{lane,spec,worktree,suite,result,queue,profile,migrate,block,mailbox,nodes,dispatch}.rs`、`dispatch/{show,notify,report}.rs`、`terminal_launch.rs`、`cli.rs`、`nmk_socket.rs` |
| 命令 | `gsdv spec graph`、`gsdv spec add-step`、`gsdv spec submit`；工作区 N 的 `spec init / add-project / add-task / add-step`、`handoff`；`report` 的目标扩展；`notify` 的对象扩展；`show` 增加 `parts` |
| 台账 | `NmkChange.base: LaneKey`；`NmkState.heads`、`trials`、`legacy_trunks`、`handoffs`、`multi_repo`；`NmkWorktree.repo` |
| 事件 | `repo_scan`、`spec_ok`（普通 agent 的 ok 校验结果）、`handoff` |
| 文档 / skill | `gsdv-wf`：声明行（目标分支、意图）、References、self first、协同项、`spec graph` 的成环与竞争检查、普通 agent 在用户回复 ok 后 add-step / submit；`n.md`：协同项的 N 只管直接部分、改契约后 notify、看图，新增「工作区 N」一节（只新建、和用户定意图 ID、handoff）；`m.md`：一个 M 管全部仓库、看跨车道冲突、配套改动用 `report 仓库名`；`k.md`：文档以派工给出的规格路径为准、不改 `gsdv-spec/`、配套改动走 `ask`；`nmk-workflow.md`、`nmk-suite-contract.md`（每个仓库各自的 Makefile，case 读规格分支；该文档已随验证 v2 删除） |
| E2E | 按现有体系扩展 `nmk_protocol.sh`（另起一个独立 gsdv 段）：非 git 顶层下两个仓库、引用与前置阻塞、目录在别的分支时合入目标分支、同意图同名分支、仓库重名报冲突、普通 agent 没有 ok 被拒、工作区 N 新建与 handoff 补投、工作区 N submit 被拒；新增 `tests/e2e/third_party/git_advance_unchecked.sh`，论证未检出分支的 CAS，以及分支被其他工作树检出时在该工作树里的两树更新 |

---

## 6. 风险

- **文档和代码分处两条分支**：发版线上的 `gsdv-spec` 会过时，只有规格分支上的才算数。K 拿到的是规格路径，不是它自己 worktree 里的那份。
- **NMK 只写本地分支**：不 push；第八轮起只读 fetch，只用来提示落后（G12=b，第 21 节）。本地 `main` 落后远端时，K 仍从本地的头切出；用户 push 时可能要先合并。
- **扫描**：顶层很大时第一次扫描慢；深度和跳过集合（G7）是唯一的阀门。
- **仓库重名**：按名引用一律失败，只能靠改目录名解决。
- **跨仓库集成验证不在范围内**：每个 Suite 只跑一个仓库的候选；需要联调时，由某个仓库 step 自己的 Suite 去拉取别的仓库的目标分支。
- **前置靠人工 [继续]**（G4=a 时）：几十个仓库的长依赖链意味着很多次点击。
- **单 M 负载**（已由「一条意图线一个 M」缓解，见 2.13）：一条线仍可能跨几十个仓库，它的上下文消耗更快；没有意图的提交要等用户写好意图才开工。
- **K 跨仓库**：每次换仓库都要重启进程、重建 worktree，耗时几百毫秒到几秒。
- **试用树数量**：每条活跃车道一份完整检出。
- **已有的重复 step ID**：只能用全路径引用。

---

## 7. 灰色区域（需要拍板）

| # | 问题 | 选项与影响 |
|---|---|---|
| G1 | 仓库目录常切分支，规格（树、N 的读写、审计、编辑器）从哪里读、写到哪里 | **a** gsdv 自管的规格检出 `<store>/nmk/<ws>/spec/<repo-key>`：sparse 只检出 `gsdv-spec/`，分离 HEAD，始终在规格分支头；树、N 的文档路径、审计、编辑器都用它，编辑器保存即以用户身份提交到规格分支。稳定，不受目录分支影响；代价是用户在 IDE 里直接改仓库目录下的 `gsdv-spec`，只有提交到规格分支后 NMK 才看得见。**b** 仍用仓库目录：目录在规格分支上时读写它；不在时，树从规格分支的引用只读显示，spec 命令照常走 `commit_document` + `update-ref`，并告诉 N 文档以 `git show main:路径` 为准。改动小，但 N 用文件工具读到的可能是别的分支上的文档。**c** 维持现状：树跟随目录当前所在的分支。与用户把目录当槽位的用法冲突，不推荐 |
| G2 | 拿不到仓库默认分支（没有 remote，或 `origin/HEAD` 未设置） | **a** 生成阻塞，提示执行 `git remote set-head origin -a` 或在 step 写目标分支；**b** 回退为第一次用到该仓库时目录所在的分支，并记进台账（即现在的 D3，与「台账只存运行状态」相悖）；**c** 允许仓库的 `root.md` 写 `目标分支：` 作为仓库级默认（文档驱动，但多一层继承）。另：迁移的根仓库，旧 trunk 是否优先于远端 HEAD（第 4 节按「优先」写） |
| G3 | 前置挡什么 | **a** 只挡合入：后者可以并行开发、交付、验收，只是合入排在前者之后；**b** 也挡派工：前者完成前后者不开工（K 拿不到前者的代码时更符合实际，但更串行、更慢） |
| G4 | 前置阻塞如何解除 | **a** 通用阻塞项，只有用户点 [继续] 才重试（与现有规则一致，不自动）；**b** 某个部分完成（落地或勾选）这一事件发生时，gsdv 对所有「前置未完成」的阻塞项各重做一次合入（事件驱动，不轮询），用户仍可 [继续] |
| G5 | 生成的分支名已存在，但不是 NMK 建的（如用户手建的同名分支） | **a** 追加 `-<stepid>` 另建；**b** 接管：把该分支作为变更分支，K 在它上面继续；**c** 生成阻塞项，由用户处理 |
| G6 | 没有 `gsdv-spec` 的仓库是否出现在树里 | **a** 全部显示为空的 Repo 节点，可以直接打开它的 Repo N 写首份文档（几十个仓库时树会很长）；**b** 只显示有 spec 的仓库，没有 spec 的由工作区 N 用 `spec init` 建（或放在扫描结果列表里） |
| G7 | 扫描边界 | **a** 不限深度，只跳过隐藏目录、符号链接和 `SKIP_DIRS`（`node_modules`、`target`、`build`、`dist` 等）；**b** 另加深度上限（如 6）；**c** 由用户在工作区设置里列出扫描根 |
| G8 | 车道粒度 | **a** 每个（仓库, 目标分支）一条：同一个 ref 串行，其余并行，试用树按同一键；**b** 每个仓库一条：同一仓库的不同发版线也串行，状态少一维，但一条发版线上很慢的合入 Suite 会挡住同仓库的另一条线 |
| G9 | 每条车道的试用树的生命周期 | **a** 车道没有待验交付就删除（省磁盘，下次重建需要完整检出）；**b** 保留，计入 worktree 上限和磁盘护栏 |
| G10 | K 能否跨仓库 | **a** 不绑定：M 可以把任意仓库的变更派给任何 K，换仓库时 K 以原会话在新 cwd 重启；**b** K 绑定它第一个变更所在的仓库：画像只列同仓库的 K，跨仓库只能 `--new` |
| G11 | 普通 agent 一次 ok 的授权范围 | **a** 只在用户输入 ok 开启的这一轮内有效，轮次结束即失效（add-step 与 submit 要在同一轮里完成）；**b** ok 之后若干分钟内有效（可以跨轮，但能被 agent 复用的范围更大） |
| G12 | 是否联网同步目标分支 | **a** 从不联网：只用本地分支，由用户自己 pull / push；**b** 派工切分支前 `git fetch origin <target>`，从 `origin/<target>` 切出（合入仍写本地分支，push 仍归用户）；联网失败时退回本地，并在派工回复里说明 |
| G13 | 分支名格式 | **a** 固定为 `nmk/<line>-<意图>`（无意图时为 `nmk/<change>`）；**b** 另外允许在协同项上写 `分支格式：<前缀>/{line}-{intent}` 这样的模板，只提供 `{line}`、`{intent}`、`{step}`、`{change}` 四个占位符，用户可以得到自己习惯的前缀 |
| G14 | 工作区 N 能否修改已有节点 | **a** 只能新建，已有节点一律交给它的 N 修改；**b** 还可以修改它在本会话里新建、且还没有任何变更的节点（需要在台账里记「由 n-ws 新建」，交接或首次提交后失效） |

---

## 8. 已定（协调者按用户授权拍板，2026-12-10；用户可随时推翻）

依据：self first、协同相对且递归、单一所有权、gsdv 只出图不做语义判断、文档驱动、事件驱动不轮询、不引入 jira。

| # | 决定 | 理由 |
|---|---|---|
| G1 | **a** gsdv 自管的规格检出（sparse `gsdv-spec/`，始终在规格分支头）；树、N、审计、编辑器都用它 | 规格只有一个控制者；不受用户把仓库目录当槽位切分支影响 |
| G2 | **c + a**：仓库 `root.md` 可写 `目标分支：` 作为仓库级默认；没写取 `origin/HEAD`；都没有则生成阻塞项并提示。迁移的根仓库旧 trunk 优先（后改：目标分支归 gsdv 台账，`gsdv nmk branch` 设置；文档里剩下的 `目标分支：` 行加载时导入后由 gsdv 一个规格提交删掉） | 文档驱动；拿不到时不猜 |
| G3 | **a** 前置只挡合入 | 并行开发；确需先拿到代码时由 M 排序派工 |
| G4 | **b** 某个部分完成时事件驱动重做一次相关合入，用户仍可 [继续] | 事件驱动、不轮询，长依赖链不必逐个点 |
| G5 | **a** 追加 `-<stepid>` | 不接管、不打扰用户自建分支 |
| G6 | **b** 只显示有 spec 的仓库；其余在工作区 N 的仓库清单里 | 几十个仓库时树保持可读 |
| G7 | **a** 不限深度，跳过隐藏目录、符号链接与 `SKIP_DIRS` | 用户目录层级任意 |
| G8 | **a** 车道 = (仓库, 目标分支) | 同一 ref 串行，其余并行 |
| G9 | **a** 车道没有待验交付就删除试用树 | 磁盘优先 |
| G10 | **a** K 不绑定仓库 | 由 M 的全局视角决定 |
| G11 | **a** ok 只在用户开启的这一轮有效 | 授权范围最小 |
| G12 | **b**（第八轮改定，O-64）只读联网：在已有时机后台 `git fetch` 目标分支的远端（upstream，没有就 origin），只用来提示本地落后；从不 push、从不移动本地分支，K 仍从本地目标分支切出（见第 21 节） | push / pull 仍归用户，单一控制者；从远端分支切出会让 squash 把同事的改动算进 NMK 的提交，用户之后 pull 会冲突 |
| G13 | **a** 固定 `nmk/<line>-<意图>` | 不引入模板语言 |
| G14 | **b**（第二轮改定）工作区 N 还可以修改它新建、尚未交接、且它和它下面都还没有任何变更的节点；台账 `ws_created` 记「由 n-ws 新建」，`handoff` 或第一次提交后归属转给对应 N，之后拒绝 | 单一所有者不变：同一时刻只有一个控制者；协同 task 先建、step 后建时工作区 N 能回头补 References 与前置（O-13） |

## 9. 实施顺序

1. **P1 纯库**（不碰 controller）：`workspace_repos`、`spec_refs`、`spec_graph`、`nmk_target`、`gsdv spec graph`。
2. **P2 NMK 运行时**（在 controller M2 与事件驱动刷新之后）：车道按 (仓库, 目标分支)、advance 按检出情况、分支命名、worktree / 试用树 / Suite 按仓库、规格检出（G1）、迁移。
3. **P3 角色**：工作区 N 与 handoff、单 M、协同部分的进度 / show / notify / report、普通 agent 的 spec 命令与 ok 校验、skill。
4. **P4 体验**：在 `~/Downloads/code/_TEST/demo/orbit` 以用户方式推进，发现设计问题即修，循环到需求完成。

## 10. orbit 体验第一轮修订（2026-12-10）

| # | 问题 | 根因 | 修订 |
|---|---|---|---|
| O-10 | K 卡在 Codex「Trust this folder?」 | Codex 先查 `projects."<cwd>"`，再查链接 worktree 的主仓库根；子仓库从未被信任。gsdv 只带 `--dangerously-bypass-approvals-and-sandbox`，会话停在 `nmk connect` 之前，gsdv 无感知 | NMK 的 Codex 启动带一次性 `-c 'projects={"<cwd 规范路径>"={trust_level="trusted"},…}'`（`-c` 的键按 `.` 切分、不认引号，只能整表内联；cwd 键优先，不需要也不扩大到主仓库根）。启动后一次性连接检查（`GSDV_NMK_CONNECT_TIMEOUT_SECS`，默认 60 s）：未连接的节点记 `not_ready`、写状态与提示，K 有活动变更时生成 `BlockedAction::Ready` 阻塞项（[继续] 重启一次，会话连上自动消失），画像显示「未就绪」。Claude 规则相同但没有一次性参数，只靠检查提示 |
| O-03 / O-01 | 规格分支未知时 spec 写入死锁；默认分支缺失只在日志 | 写入前先求规格分支，规格分支又来自要写入的声明 | root.md 正文带 `目标分支：X` 的写入（Init 或 Repo 节点的 Replace）直接提交到 X 并建规格检出，之后 X 即规格分支；工作区 N 仅在仓库未定默认分支时可做这一种修改。仓库节点与工作区汇总显示「未定默认分支」与补法；加载提示改为 warn 且只在新出现时记一次 |
| O-11 / O-07 | 前置只挡合入 vs 要先拿到前者代码 | G3=a 不变 | 前置部分完成时给 M 一条 `[前置完成]`（journal `released`），列出因此解除前置、仍未派工或被 `block` 的部分；m.md 写明何时等前置再派；n.md 写明前置只挡合入 |
| O-02 | N 用到全局旧版 gsdv-wf | 注入只带 gsdv-wf-view | N 的启动注入附当前 gsdv-wf（去掉 front matter）；M / K 不写文档，不附 |
| O-08 | 连接轮次中输入的消息不算用户轮次 | 轮次进行中的 Enter 一律不记为用户输入 | 轮次中的 Enter 记为排队消息，下一轮开始（且其间没有投递 digest）时算用户开启 |
| O-05 | 仓库 N 的 git 命令打到外层仓库 | N 的 cwd 一律是工作区根 | 仓库 / project / task / step 的 N 在所在仓库根，工作区 N 仍在工作区根 |
| O-04 / O-06 | 交接话术与撤回 | 交接只有「新建」话术；只有送达一条删除路径 | 交接记 `created`（工作区 N 本次运行新建的节点），话术区分新建与已有；N 的 digest 尾句不再提 accept / return；`handoff --withdraw NODE` 撤回未送达的交接（单一控制者：发送方），目标节点被删除时清掉 |
| O-09 等 | 番茄钟吞输入；顶栏只有图标；trunk 字样 | — | 新 store 默认关闭番茄钟（已保存的设置不变）；TUI 顶栏显示 `[ ▤ ] 仓库名` 与「交接」「未定默认分支」标记；M 的摘要用「目标分支」 |

## 11. 普通 agent 与 NMK 解耦（2026-12-10，用户确认）

| # | 决定 | 落点 |
|---|---|---|
| D-1 | 普通 agent 平时不知道 NMK：add-step / submit 的说明从 gsdv-wf 移到单独的 `gsdv-nmk-handoff` skill，description 写明只在用户明确要求交给 NMK 时使用 | `assets/skills/gsdv-nmk-handoff/`，`install.rs` 的 `BUNDLED_SKILLS` |
| D-2 | Agents / N:M:K 只是视图（`NmkState.mode: WorkspaceMode`，存储仍用旧字段名 `enabled`）。NMK 引擎阶段 `EngineStage { Off, Checking, Ready }` 由运行时单独持有（`WorkspaceNodes.entry`），视图只读。引擎第一次被需要时做 git 检查：打开视图（`EngineWaiter::OpenView`）、普通 agent submit（`Request`，检查后重放）、恢复有在途工作的台账（`Restore`）。失败回到 `Off`，下次需要再查；视图弹窗、submit 回复 `NMK 无法启动：…` 与界面提示（`EngineUnavailable` toast）。规格检出、磁盘护栏、车道、`resume_nmk_workspace` 都看引擎阶段，不看视图 | `workspace/nmk_entry.rs`、`nmk/nodes.rs`（`nmk_engage`、`finish_nmk_entry`、`restore_nmk_mode`、`set_nmk_mode`）、`nmk/spec_agent.rs`（`spec_agent_engage`）、`migrate.rs`（`nmk_git_ready`） |
| D-3 | M 按需启动：`resume_nmk_workspace` 只拉起 `manager_has_open_work`（自己的变更未验收且不在等 N 验收，或有未答的 K 问题）或信箱有待投事件的 M；其余由 `nmk_notify` 在事件到达时拉起（git 检查中到达的，检查完成后由 resume 拉起）。N 由用户打开，K 随派工启动 | `nmk_scheduler::manager_has_open_work` / `ledger_in_flight` |


## 12. orbit 体验第二轮修订（2026-12-10）

| # | 问题 | 根因 | 修订 |
|---|---|---|---|
| O-21 / O-26 | provider 429 / 并发上限后消息丢失、K 静默停摆 | 「已投递」以 `codex queue` 成功为准；轮次以错误结束（rollout `task_complete.error`）时没有任何处理 | 交给 Codex 的一批消息留在信箱的「待确认」里，直到消费它的那一轮结束：rollout 无错误即确认；有错误则这批消息（加一句中断说明）回到信箱最前，按退避（30 s 起翻倍，最长 10 min）由一次性定时重投；M / K 的非 digest 轮次失败也补一句继续。节点状态显示原因与下次重试。轮次结束读 rollout 一次（`codex_turns`），读期间暂不投新批次 |
| O-15 | `gsdv spec graph` 读仓库目录 | CLI 直接加载工作树 | CLI 在 gsdv 自管目录建自己的规格检出（`spec-cli/<key>`，与 gsdv 进程的检出分开，文件锁串行），分支取 gsdv 检出的声明 > 目录声明 > origin/HEAD，再以分支自己 root.md 的声明为准；JSON 带 `sources` |
| O-12 / O-19 | gsdv 往仓库写 `gsdv-spec/.gitignore`；视图切换后需求树读目录、交接被当作「节点已删除」 | 惰性迁移与 spec init 写忽略规则；未启用引擎时读目录 | 不再写 `.gitignore`（sidecar 的排除由 gsdv 在自己检出的 `ls-files` 里带上）；需求树不论视图与引擎一律从规格检出加载；只有从规格分支加载的仓库才会判定交接目标已删除。dfc16a9 已让视图切换不停引擎（10:16:32 那次的触发条件），本轮去掉剩余的「引擎未启用读目录」路径 |
| O-14 | step 需要改上层文档时没有执行者 | 单一所有权下没有请求通道 | `nmk request NODE TEXT`：决定 `kind: request`，目标 N 的待确认项，答复回到请求方（离线补投） |
| O-16 / O-25 | 前置合入后 Suite 阻塞、`depend` 阻塞要用户点 | 自动重做只覆盖 Land；`depend` 不记目标；`[前置完成]` 只列未派工 | `depend` 在阻塞项上记 `waits_for`，该变更合入时自动重做一次；部分的前置完成时，其变更上的 Suite 阻塞也重做一次；`[前置完成]` 列出部分下每个未完成变更的状态 |
| O-13 | 工作区 N 一次成型 | G14=a | G14=b，见第 8 节 |
| O-18 / O-20 | 普通 agent 直接改规格、调到旧 `gsdv` | 隔离运行不装全局 skill；skill 写裸 `gsdv` | skill 命令统一 `"${GSDV_BIN:-gsdv}"`；gsdv-nmk-handoff 明确只经 spec 命令写；`gsdv spec --help` 由二进制给出同样规则，NEEDS_OK 指向它；普通 agent 直接写 `gsdv-spec/` 时弹出提示。结论：不在普通 agent 启动时注入 skill 正文（D-1：普通 agent 平时不知道 NMK，且每个会话都付上下文成本），改由当前二进制按需给出规则 |
| O-22 / O-24 | ok 在重连中失效；插话的提交被拒 | 普通 agent 的状态 hook 把失败的模型请求（PostModelRequest failed）当作空闲，清掉 ok；Codex 插话不产生新轮次 | 普通 agent 只认轮次边界；busy 时的 Enter 记为排队候选，下一轮开始时转正；判不出时读 provider 记录一次（`turn_check`） |
| O-27 | 有待确认项时 M / K 不可达 | TUI / GUI 的左下区二选一 | 待确认项只占所需行数（最多一半），其余照常显示 M 标签与 K 卡片 |
| O-28 | 提交信息取正文首行；done 后重复 accept；References 标题行 | — | 提交信息取节点标题；已验收轮次的 accept 回复「已验收」而不是报错；task 片段可在 old / new 同时带 `## References` 标题行 |
| O-17 | M 在保存设置前以 CLI 默认 provider 启动 | F8 立即启动 M | dfc16a9 起 M 按需启动，F8 不再拉起 M；N / M / K 的 provider 继承链（节点 > 角色 > NMK 共享 > 工作区）不变，代码不写死 provider 名 |

## 13. orbit 体验第三轮修订（2026-12-10）

原则不变：只用现有事件与台账，不加监视、轮询、握手。

| # | 问题 | 根因 | 修订 |
|---|---|---|---|
| O-29 | K 的轮次正常结束却什么都没做，变更静默停摆（k2 / c7 空闲 22 分钟） | 轮次结束只看 rollout 的 error | 轮次结束时（Codex 读 rollout 之后、Claude 的 Stop）若 K 持有未交付派工，且这一轮没有任何经 socket 的协议调用（`show` 与 provider 信号不算；连接轮、用户打字引出的轮不算），M 的 digest 加一行「kX 一轮结束但没交付 cN」，K 卡片（TUI 与 GUI）与全局视图显示「空闲 · 未交付」；下一轮开始时清除。gsdv 不催 K，由 M 决定是否 `tell` |
| O-34 | 配套改动报到仓库 N，仓库 N 不能在 task 下建 step | 规则：父节点管子节点列表 | 规则不变。M 先 `spec graph` 找 task，直接 report 给 task 的 N；找不到才报仓库。report / request 的目标接受相对路径（`infra/orbit-deploy`、`infra/orbit-deploy#x59z/zkbe`） |
| O-32 | report 一律用「缺陷 + 建 step + submit」话术 | 模板只有一种 | digest 写明这是 M 的报告不是用户授权，分「文档同步」（spec edit + notify + answer，不建 step）与「开发」两条路；task N 附「在本 task 下建 step」，仓库 / project N 附「request 合适 task 的 N，或请工作区 N 新建」 |
| step 标题 | 标题行不在 step 正文里，谁都改不了 | — | 标题归 step N：片段首行是完整标题行时可改标题文字，`## [ ]<id>` 原样保留 |
| O-36 | `仓库名#stepid` 指自己时报越权 | 范围检查只比 N 的 ID | 任何写法解析到同一节点即本节点；片段带标题行而匹配 0 次时给出正确写法 |
| O-35 | N 忙时输入的 `done` 被喂给模型 | `done` 要等 provider 的用户消息记录确认 | 键入路由能完整跟踪的一行恰好是 `done`、且有待发出项 / 阻塞项时，gsdv 截下直接执行（忙闲都一样），擦掉提示行，不回车；跟踪不了的行仍走 provider 记录确认 |
| M 的 block | 「等 c13」不随 c13 合入解除 | `block` 不记目标 | 原因里恰好写了一个未合入的变更号时记为 `waits_for`，与 `depend` 一样合入时自动放行 |
| O-31 | 恢复的旧会话不知道新规则 | 注入只在新会话 | 台账按节点记角色规则（SKILL.md + 角色细则 + gsdv-wf）的哈希；恢复会话时哈希不同（或从未记录）就先投一条「[NMK 规则已更新]」附现行规则 |
| 切 provider | 新会话不知道旧会话做到哪 | — | 仅 Codex：新会话启动时 N / M / K 和普通 agent 都在 developer_instructions（排在用户 config.toml 自己的值之后，拼法见 nmk-workflow.md）里收到旧 session id 与 rollout 路径，读记录接着干；普通 agent 的首条消息只有 `goon`。不另做重投。旧 thread 从哪来见第 14 节 O-40 |
| O-38 | 普通 agent 的 provider 改了仍续旧会话 | — | 普通 agent 在 tab / 终端右键「Set model provider…」改 provider：Codex 开新会话，按上面接续 |
| O-30 | Codex 启动即退出，节点无感知 | 连接检查只看在跑的进程 | 进程在连接前退出：节点标未就绪，状态为「agent 未就绪：启动失败：<最后一行输出>（退出状态…）」，journal `not_ready` 带输出；再次打开重新启动 |
| O-39 | 全局视图在 70 列窄栏难用 | 并排的块被挤出可视区 | 统计之下各块从上到下排；车道标签去掉各仓库共有的前缀（`api · main`、`api · release/1.0`），窄栏截断后仍分得开；阻塞清单不重复同一变更；显示「空闲 · 未交付」。E2E 夹具改为自建仓库，不再复制演示工作区 |
| — | 不做 | — | 「N 分钟无输出」（provider 自己的问题，gsdv 不猜） |

## 14. orbit 体验第四轮修订（2026-12-11）

原则不变：只用现有事件与台账，不加监视、轮询。

| # | 问题 | 根因 | 修订 |
|---|---|---|---|
| O-40 / O-43 | 第三轮（旧二进制）切过 provider 的节点开新会话时收不到旧 thread；投给旧会话、还没处理的待处理项（d8、c14）新会话不知道 | 「节点在别的 provider 下有旧 thread」由 `inactive_codex_sessions` 与 `continue_sessions` 两处记，新会话只认后者，而后者只在切换那一刻写 | 去掉 `continue_sessions`，`inactive_codex_sessions`（provider → 节点 → thread）是唯一记录。Codex 节点续接启动（不是用户选的「新会话」）而当前 provider 没有会话时，把别的 provider 下的旧 thread 告诉新会话（多个时取 rollout 最近改动的那个）；提示里写明记录中收到但没处理完的消息（[NMK] 待处理项）照样处理。新会话注册后当前 provider 有了会话，以后走 resume，不再提示。旧台账里的 `continue_sessions` 加载时忽略（它记的 thread 在 `inactive_codex_sessions` 里都有），下次保存时消失 |
| O-42 | 「空闲 · 未交付」误报（01:26:29 k1/c21、01:28:26 k4/c20、01:33:06 k4/c20） | 判定只看本轮有没有协议调用 | 加台账条件：K 当前变更有它的活动 hold（`depend`、M 的 `block`、Suite 阻塞），或它的 `result` 正在门槛（queued / running，当前 plan）时，不算未交付；门槛通过后结果已记、派工不再是活动派工。卡片与全局视图按同一条件实时判断（M 后来 `block` 了，标记即消失）。第三轮 c7 那种（无 hold、无 result）照报 |
| O-41 | done 后 N 终端被关，键入被暂停 | TUI 回复面板在该 N 没有待处理项时自动收起 | TUI：回复面板只在该 N 离开工作流时收起；待处理项清空后终端保留，只是回复列表里不再有它，键入照常进 N，用户看得到 N 对 `[NMK done]` 的回复；F7 收起。GUI 本就保留选中的 N 终端 |
| O-47（显示） | worktree 排队不可见 | 排队状态只写进终端状态文字（位置还会过期） | K 卡片（TUI、GUI）与全局视图显示「等 worktree：前面 N 个」，N 从排队队列实时算；全局视图的阻塞清单列出排队 K 的变更。配额策略（`nmk_worktree_victim`、计数口径）待定，未改 |
| O-45（话术） | 同一契约空白并行走 request、ask→escalate、ask；notify 后下游 N 自行改规格、起草 amend | M 看不到在途的 request；notify 话术没约束 | `show CHANGE` 带 `node_decisions`：该变更的 N 手上在途的决策（含它发出的 `request`）。m.md：escalate / 回复 ask 前先看它，同一件事已在途就引用。n.md：notify 不是用户授权，改自己的 step 或起草 amend 前先讲给用户、确认后再改 |
| O-39（复查） | 阻塞清单 3 项显示 5 行；需求图在窄栏只露 1/4 | 同一变更的多条关注各占一行；图块声明 760px 宽，面板横向延伸，块内又放不下，回落到最宽的排版再平移——两套视口管同一张图 | 阻塞清单一个变更一行（动作、原因去重后用「；」连接，开始时间取最早），「阻塞 / 未就绪」数字等于清单行数。图块不再声明宽度：按 G6 语义画布宽度就是容器（面板）宽度，规格带 `autoFit: "view"`；TUI 宿主不能缩放，`autoFit` 时取放得下的第一档，都放不下取最窄的一档再在图内平移；GUI 初始视图本就按宽度适应（有可读下限） |

## 15. 第四轮架构改动（2026-12-11，用户确认 G1–G12）

原则不变：只用现有事件、台账与一次性定时，不加监视、轮询。先清掉三处多控制者：

| 状态 | 原来的控制者 | 现在 |
|---|---|---|
| 「用户已授权提交开发」 | `LiveNode.development_requested` 被 `nmk_flush`（每批覆盖）、忙闲边、投递失败、`nmk_submit` 四处写，另有信箱里的 `request_development` 副本与 `cancel_development_request`。orbit 01:43:36 的开发指令被 01:43:41 的 notify 批次覆盖成 false | 台账 `submit_grants`，只有 `grant_submit` / `take_submit_grant` / `revoke_submit_grant` 三个方法写；旧标志与信箱副本删除 |
| `idle_since` | 忙闲边与停放 tick（每次把「非 free」的 K 删掉），held 的 K 永远选不上 | 只由节点生命周期写：启动时记、停止时删、忙闲边更新。停放与腾出只读后按条件过滤（G5=a：停放时钟从「上一轮结束」起算） |
| worktree 槽位先后 | `nmk_prepare_worktree` 与 `nmk_drain_worktree_queue` 各自挑 victim，新来的 K 能越过队首 | 配额满且队列非空时 `prepare` 只入队尾（再排一次队），取槽只走队列 |

| # | 问题 | 修订 |
|---|---|---|
| O-47 | 3 个 K `depend` 后空闲占满 cap=3，第 4 个 K 排队 11 分钟；c20 等 c24、c24 等槽、槽被等 c20 的 K 占着，成环 | `worker_held`（所有活动派工都被 hold）是「被 hold」的唯一判定，`resume_blocker` 也用它。`nmk_worktree_victim` 的候选：free 的 K（原条件）或 held 的 K；held 的另要信箱没有待投项、没有在途批次或轮次核对、空闲以来没交过 digest；空闲条件不变（没在跑直接可选，在跑须空闲 ≥ `EVICT_IDLE` 120 s，G2=a）；排序 free 在前、没在跑在前、空闲最久在前。按需让出（G1=a）：只在有 K 要槽且配额满时。让出只复用 `nmk_remove_worktree`（停进程、删台账树、后台 `wip (gsdv)` 提交到 change 分支再删树），不停放、不清信箱，journal `worktree_yield`。`wip` 失败时不删目录、返回错误并记 `worktree_failed`（G4=b，台账已释放槽位，可能临时超额 1 个，下次 switch 就地复用这个目录）。让出期间的 tell / 邮件留在信箱（G3=a），tell 回复带 `deferred`。放行（合入自动 continue、用户 Continue / done）的消息说明「树已收回、wip 在分支上、重建后合入目标分支」，`nmk_resume_workers` → `prepare` 入队或腾槽，从分支重建。排队时又被 hold 的 K 出队。K 卡片与全局视图显示「已让出 worktree · 等 cN」（`waits_for` 有值时写它，否则写 hold 原因首行） |
| O-46 | start-steps 后紧跟一批 notify，step N 的提交被拒「这一轮不是由用户开启」 | `nmk_request_step(step, by)` 记 `submit_grants[step] = {by, at}`（task N 的 start-steps 由 task N 授予，树上右键由 `user` 授予），journal `submit_grant`；没在跑就启动（启动 backlog 第一条是授权），在跑就投一条按授权去重的消息。启动失败授权保留。step N 之后任意一轮 `submit development` 都放行（不读 rollout），提交成功即消费（`submit_grant_used`，用户亲手打字的那一轮、普通 agent 替它提交也消费：一次授权对应一个开发变更）。作废：用户显式 Stop 该 step N（G7=a），step 被勾选或从 spec 分支上删除（投影安装时，`submit_grant_revoked`）。内部停止（重启、切 provider、让出 worktree）不作废；不设期限（G8=a）。树上 step 行显示「已授权 · 待提交」（G9=a）。N 的 digest 尾句在授权未用时提示提交。spec_ok 与提交授权不合并：主体、范围、寿命都不同。授权的结果（提交为 cX，或提交前作废）回到授予它的 task N 一次（`[已提交]` / `[未提交]`，台账 `grant_results`，见 nmk-workflow「结果回到发起的人」）；`user` 授予的不回报 |
| O-44 | 协同 task 说「全部开始」只启动本 task 的 step，各部分要用户切仓库逐个右键 | `start-steps --parts`（G10=a 显式选项）：本 task 的 step 照旧；直接部分里未完成且已解析的：step 部分本身、task 部分的未完成直接 step（G11=b），各记授权（by = task N）并启动或投递，由各自的 step N 自己提交。回复多一个 `parts: {queued, active, failed, skipped}`：无法解析进 failed，project 部分与未投影的进 skipped，已提交或已有授权进 active，启动失败进 failed（授权保留）。右键菜单不变（G12=a） |

- `start-steps` 默认仍只启动本 task 自己的 step（2.7）；`--parts` 是协同 task 的显式选项。
- 偏差：伪代码里 `nmk_start_task_steps` 固定由 task N 授予；树上右键「开始调度」改为由 `user` 授予（journal 与 N 收到的消息写真实来源）。
- 偏差：伪代码里 held 的候选条件是「没有 unconfirmed / checking」；实现为「没有在途批次或轮次核对，且空闲以来没交过 digest（`delivered_at` ≤ `idle_since`）」。同一意图，两种 provider 都适用；`unconfirmed` 在投递确认晚于轮次结束时会一直留着，K 就永远让不出去。
- 伪代码没写到的一处：一批放行（用户 `done` 一次继续多个阻塞项、一个变更合入时自动放行多个 `depend`）原来每放行一个就 `nmk_resume_workers` 一次，先放行的 K 会把同批还没放行（仍是 held）的 K 的树腾走，后者再去腾下一个，连环让出。改为整批 unhold 之后统一 resume 一次（`nmk_continue_all`、`nmk_auto_continue`），同批放行的 K 不互相腾树。

## 16. orbit 体验第五轮修订（2026-12-11）

原则不变：只用现有事件与台账，不加监视、轮询。

| # | 问题 | 根因 | 修订 |
|---|---|---|---|
| O-48 | 第四轮起草、从没发出的 `amend c20` / `amend c21` 挂到第五轮的交付上（17:34 c28245、17:46 2a5436）；验收时 N 不提，拿改过的规格评判旧计划的交付，done 会把草稿一起发出 | 草稿只记 plan，同一 plan 上来了新交付它不知道；交付说明不提同一变更上的草稿 | amend 草稿另记起草时的交付数（`deliveries`）；plan 变了或之后有新交付即「已过时」。草稿是用户内容，不自动删（plan 变化也不再删；变更已验收才删），done 照常发出（作用于当时的 plan）。交付说明点名同一变更上的过时 amend（起草于 plan N、摘要、`discard` 与 done 的后果、按交付的 plan 对照规格），待发出区（TUI / GUI）与 N 的 `show`（`drafts`）标「已过时（起草于 plan N）」。交付说明的去重哈希不含这段提示。n.md：验收前先处理同一变更上的待发出草稿；用交付对应计划时的规格对照 |
| O-49 | k2 新会话（17:22:44）被提示读第三轮旧会话（c3 早已合入），当前派工是 c23 | O-40 的接续提示对 N/M/K 一视同仁 | K 只在最新旧记录的最后派工（gsdv 的 `assignment cN plan` 或恢复摘要里那一行）就是当前派工时收到提示；读不到记录、没有当前派工或是别的变更都不提。N、M、普通 agent 不变 |
| O-50 | Set model provider 弹框自由输入却提示「↑↓: Choose」；焦点在 N 终端时 Ctrl+Q 被终端吃掉 | 表单提示固定一句；NMK 终端在全局键之前拿走所有键 | TUI 的 Codex provider 改为子菜单：None、内置 openai、`~/.codex/config.toml` 的 model_providers（与 GUI 一致），另有 Other... 自由输入；表单底部只列这张表单能用的键。Ctrl+Q 在 NMK 终端之前由 TUI 处理（Agents 页与工作区终端本就如此）；嵌入的 CLI 都在 raw 模式，Ctrl+Q（XON）没有流控含义。GUI 没有 Ctrl+Q 退出（退出走系统的 Cmd+Q），不改 |
| — | 跨节点文档同步确认两次、配套变更分支名 `nmk/c23` | — | 符合设计的取舍，不改 |

## 17. orbit 体验第六轮修订（2026-12-11）

原则不变：只用现有事件与台账，不加监视、轮询。O-53（K 等别人在途的决策）、O-54（K 按 plan 快照还是最新文档）经用户拍板后见第 18 节。

| # | 问题 | 根因 | 修订 |
|---|---|---|---|
| O-51 | 第五轮 18:24:20 用户 Stop 作废了 ogbyv0 的提交授权；第六轮 21:40:02 该 N 恢复会话后仍按旧的「任意一轮有效」直接 submit，被拒文案「这一轮不是由用户开启」让 N 请用户「再发一次提交开发」 | 作废只改台账，会话里旧指令一直有效；拒绝不分「从未授权」与「授权已作废」 | 台账另记 `submit_revocations`（步骤 → 被作废的授权、时间、原因），与 `submit_grants` 由同三个方法写：作废时记下（step 被删除时没有 N 可告诉，不记），新授权或该 step 的开发提交清掉它。作废时给该 N 投一条「[提交授权已作废] …（原因）；提交开发前先和用户确认」：在跑就投递，停着就进它的启动 backlog（按内容哈希只送达一次），用户 Stop 时先停再作废，消息等恢复会话时送达。非用户开启的轮次提交开发被拒时，有作废记录则写明授权来源、作废时间与原因，要求先和用户确认交接与待办；从未授权维持原文案。n.md 同步 |
| O-52 | 打开已停止的 N 只看到空白终端 | 终端区只区分「有 PTY」与「启动中」；TUI 没有 PTY 时的状态字写在底图层，被画布的背景填充（覆盖层）盖住，连「启动中」也看不见 | 停止且没在跑的节点：TUI 终端区显示「Agent 已停止。右键 → 开启 Agent」（与右键菜单的启动入口一致），没有 PTY 时的状态字改为覆盖层；GUI 显示「Agent 已停止。」与 [开启 Agent] 按钮（与工作区 Agent 页一致）。打开不会自动启动 |
| O-55 | 启动失败的原因被 [F7 Back] 截掉、树上没有标记；N 带 `--plan` 调 `ask-n` 得到给 K 的拒绝；全部合入后车道图 x 轴 -1…1；M 回答 ask 前没 `show` | 原因只放在一行标题里；`ask-n` 的拒绝不看角色；全零数值域按对称扩展；m.md 只在 escalate 的条目里提了 show | TUI 终端标题只留名字、CLI 与 provider，完整原因以金色多行显示在终端上方（GUI 本就是横幅）；树行（及 Repo / Project 标题栏）未就绪时带金色「未就绪」，整个标题加这个词放不下时用 `⚠`，标题不为它让位（GUI 树行本就有警示点与悬停原因）。`ask-n` 按调用者角色给文案（N 不带 `--plan`、K 必须带）。车道图数值轴 `zero: true`（G2 语义，从 0 起）。m.md：回答 ask 前先在这一轮 `show` 看 `node_decisions`，K 问题里自带的决策号不能代替 |

## 18. 第六轮架构改动（2026-12-11，用户确认 O-53 / O-54 都取 A）

原则不变：只用现有事件与台账，不加监视、轮询。

| # | 问题 | 修订 |
|---|---|---|
| O-53 | 第六轮 21:41 ogbyv0 N `request d24`，21:45 k2 / 21:46 k3 只写 progress「等 d24」后空闲；21:55:57 d24 答复只回到 ogbyv0，k2 / k3 停约 12 分钟，靠碰巧的 amend / tell 才继续；M 答 k2「等 d24」后又报「空闲 · 未交付」 | 「等决策」进台账：阻塞项的 `waits_for` 从变更号改为枚举 `WaitTarget { Change, Decision }`（台账写 `{"change":"c7"}` / `{"decision":"d24"}`，旧台账的纯字符串读作 Change）。种类由台账判定（`NmkState::wait_target`：未合入的变更、用户还能答复的决策），不看前缀。K `depend dX` 与 M 的 `block … 等 dX`（原因里恰好写了一个未合入变更号或待答复决策号，`named_wait`）登记它；dX 已答复时 `depend` 被拒，拒绝原因带答复（`wait_refusal`）。决策只有两个结束写者：`answer`（用户 `done` 发出，`answer_nmk_decision`）与 `withdraw`；两者在同一处理步骤里调用 `nmk_release_decision_waiters`：找出所有等 dX 的 hold，走与变更合入相同的 `nmk_auto_continue`（逐个 redo，整批放行后统一 resume），放行通知里带「dX 已答复（N）：答复正文」或「dX 已撤回：原因」，`nmk_redo` 照旧抄送 M。等决策的 hold 是 Work hold，`worker_waits` 本就视为在等，不报「空闲 · 未交付」。K 卡片（TUI / GUI）与全局视图显示「等 dX」（`nmk_wait_status`：排队、让出 worktree 之外，持有 worktree 的被 hold K 显示 hold 写明在等的变更 / 决策，变更同样显示「等 cN」）。k.md：需要别人在途的决策时 `depend dX`，不要只写 progress；m.md：答 ask「等 dX」时让 K depend 或自己 block |
| O-54 | 21:50 N 先 `spec edit` 加 `daily_window_end`、amend 草稿未发；k3 按「最新版文档」把它做进 c31 plan 0 的交付，交付说明却写「按 plan 0 对照」 | K 的规格来源是 plan 的快照。加载任务记下每个读自规格检出的仓库这次加载所在的提交（`SpecFacts::spec_heads`，同步被挡时取检出所在的旧提交）；每个 plan 第一次派工时 `nmk_assign` 把它记进该变更的 `plan_specs[plan] = {commit, repo, document}`（单一写者 `NmkState::record_plan_spec`，同一 plan 再派工不覆盖；amend / 退回开启的新 plan 第一次派工时记新提交）。K 读规格的唯一入口：派工正文与恢复摘要的「Spec of plan P」一行、`show` / `show CHANGE` 的 `spec`（`read`：`git -C 仓库 show 提交:文档`，`files`：同一提交的文件列表）；有快照时 K 的 `node` 不再给最新的 `document`。N 对有变更正在开发的节点（或其上层）`spec edit` 时，回复带 `note`「cN 正由 kX 按 plan P 的规格快照开发，这次改动不会到 K；要 K 按它做…发 amend」。O-48 的交付说明「按 plan N 对照」不变，补上「该 plan 的规格快照 spec」。没有规格检出（读仓库目录）的仓库没有快照，K 照旧读 `node.document` |

- 偏差：快照取「派工时 gsdv 已加载的规格提交」而不是派工时现读分支头：派工在 drain 里处理，不能做 git IO；M 写派工文本时看到的也是这次加载的树。N 刚提交、重新加载还没完成的一小段时间里派工，快照是上一次加载的提交（N 的这次改动按快照语义要走 amend）。
- 决策只按「答复 / 撤回」放行；K 自己的 ask-n 问题因 plan 结束而失效没有事件，不放行（`depend` 只接受用户还能答复的决策）。


## 19. orbit 体验第七轮修订（2026-12-12）

原则不变：只用现有事件与台账，不加监视、轮询。O-58（决策答复是否算 plan 的规格来源）、O-59（快照覆盖跨仓库引用链）待用户拍板，本节不涉及。

| # | 问题 | 根因 | 修订 |
|---|---|---|---|
| O-57 | 00:22:45 / 49 api step N 在授权提交的那一轮 `ask-n` 开了 d29、d30，与在途的 d28（common N → task-due task N）同一件事；00:24:33 k3 `depend d29` | N 的 `show` 只列问自己的决策；K 的 `show CHANGE` 的 `node_decisions` 只有来源 N 自己的；n.md 没要求先看 | N 的 `show` 加 `decisions_in_flight`：自己发出的 request 与上层节点（父级逐级向上，以及 References 引用它或其上层的协同项，传递）收到或发出的在途决策（只读视图）。`show CHANGE` 的 `node_decisions` 同样带上层的，`scope` 为 `own` / `upper`。n.md：ask-n / request 前先 `show`，同一件事已在途就告诉用户在哪里定；授权提交的那一轮只提交、不新开问题。k.md：depend 优先上层、最早的那条，拿不准先 ask M；m.md 同步 |
| O-60 | 00:26 全局视图窄面板阻塞清单原因截成「k2 waits for decisio…」，在途清单只写「阻塞 1」 | `depend` 的原因是英文句子，决策号在句尾；关注列不看 `waits_for` | `depend` 的原因写成「等 dX 答复」/「等 cN 合入」（`nmk_block::wait_reason`）；阻塞项的显示行（回复区、待确认列表、全局视图）在 hold 写明在等什么而原因不以它开头时（M 的自由文本）前缀「等 dX：」（`NmkBlock::reason_line`）；全局视图同一变更合并时 K 卡片的「等 dX」被「等 dX 答复」说到即不重复；在途变更「关注」列以「等 dX」开头 |
| O-61 | 00:24:33 api N 收到「k3 waits for decision d29 … click [Continue] there or type done here」 | hold 的通知对所有阻塞项一句话 | `nmk_hold_waiting` 是 `waits_for` 的唯一写者，新 hold 的通知按它说明：决策写「等 dX：去 <决策所在节点路径（引用写法）> 的 N 答复」（就是本 N 时写「就在你这里答复」），答复 done 发出或撤回时自动放行；变更写「cN 合入时自动放行」；并说明 [Continue] / done 会让 K 不等结论继续。n.md「阻塞项」同步 |
| O-62 | 00:52:20 3df242 N 首条 digest 先是「用户指令：提交开发…任意一轮有效」，后是「[提交授权已作废]」 | 00:50:55 启动时授权进了邮箱，4 秒后 Stop、没投出去；作废只改台账，邮箱里的授权留着，再启动时与 backlog 的作废说明一起投 | 投递时（与丢弃旧 plan 消息同一处，`nmk_flush`）丢掉该 N 已作废的授权条目（按授权内容哈希），只投作废说明 |
| O-56 | 00:17:11 add-task bftc，00:17:13 add-step 被拒「没有节点」，13 秒后重试成功 | spec 命令提交后请求重新加载规格树，回复立即返回；下一条命令按旧的投影解析 | 新建节点的 spec 命令（init / add-project / add-task / add-step）的回复交给 drain，等到规格树加载出该节点再发（`SpecReplyWait`，由加载安装事件唤醒，不轮询）；最多等两次加载（提交之后至多一次加载是提交前开始的），仍不见时带 note 回复。后改（23:33 现场：稀疏部分克隆的仓库 `spec init` 后 add-project 的回复带 note、新 project 一直不在树里）：不再数加载次数（只有一次加载时回复会一直挂着）——回复与 `done` 用同一个判断（`workspace/nmk/load_check.rs`）：装入的加载里该仓库的规格分支头是提交本身或在它之后 -> 已含；更旧 -> 等下一次（提交自己的刷新一定会带来）；加载读不到该仓库（`SpecFacts::unread`）或没列出它 -> 停下并说原因；还没有它的规格（init 之前的加载）-> 等。节点在就回复，加载已含提交而节点不在就是真失败：note 说那次加载读到了什么或为什么没读到。加载读不到某仓库的规格分支（git 出错、分支或规格不见了）一律有提示（WARN，仓库 + 原因）；之前读到过的仓库保留检出停留的内容并标明不是分支头，节点与它们的 N 不消失；从没有规格的仓库照旧安静地不进树。根因之一：用户仓库开着 sparse-checkout 时仓库配置漏进 gsdv 的私有检出，新加的 `ps/…` 被标成 skip-worktree、不写文件；检出的 git 命令现以命令行级 `core.sparseCheckout=false` 运行，以前被跳过的条目同步时写回 |
| O-56 | 00:48:12 api 项目 N 的 notify（task-due 接口表）唤醒了无关的 tags task N | notify 投给全部在跑的下层与直接部分，gsdv 无从判断与哪个相关 | `notify TEXT --to 节点[,节点…]`：只投给这些节点和通知者与它们之间（父级链上）的 N；名不在通知范围内时拒绝并列出范围。不加时照旧全部。n.md 说明何时用 |
| O-56 | 树上 task 标题被截成「task-」「versi」 | 行内标记（交接、已阻塞、协同…）只给标题留 4 格 | 标题至少留 10 格（短标题按自身宽度），标记先退到短形式（⇢、×、⋈）再让位；未就绪的 ⚠ 仍只要求 4 格 |
| O-56 | versi（6zrr）第三轮的交接一直没人打开，树上只有「交接」一个词 | 全局视图不含交接 | 全局视图加「待打开的交接」表（需求路径、说明首行、交接于）。交接本身是正常状态，不改 |

- 已知限制：用户在某个 N 输入 `done`（为发出别的待发出项）时，这个 N 待确认区里等决策 / 变更的阻塞项也会被一起继续（K 不等结论继续）。通知已写明后果；是否让 `done` 跳过 `waits_for` 的阻塞项待定（已定：跳过，见第 20 节）。

## 20. 第七轮架构改动（2026-12-12，用户确认 O-58 / O-59 都取 A）

原则不变：只用现有事件与台账，不加监视、轮询；事件处理路径不做 git IO（快照提交取已加载的 `spec_heads`，同 O-54）。

| # | 问题 | 修订 |
|---|---|---|
| O-58 | c34 plan 0 快照 4034262 写「格式待定」；00:28:49 bftc task N 写定契约，note 说「改动不会到 K」；00:29:33 用户 done 发出 d28，放行通知带答复正文到 k3，k3 照做；api N 随后提议 amend 重开 plan 0 | 决策答复算 plan 的规格来源：plan 依据 = 快照 + 已发 amend + 该 K 被放行时收到的决策答复。台账 `NmkChange::plan_answers[plan] = [{decision, from, worker, answer}]`，唯一写者 `NmkState::record_plan_answer`，唯一调用点是放行路径 `nmk_release_decision_waiters`（答复时，在 `nmk_auto_continue` 之前；按被放行 K 的 `dispatch_rounds` 记；M 自己的 hold 不记；撤回不记）。依据对之后的 plan 累计（`NmkChange::plan_basis_answers(plan)` 取不晚于该 plan 的，之后的 amend 覆盖它们）。读者：`show` 的 `spec.decisions`、派工与 K 恢复摘要的 `Spec of plan P` 行、交付说明（`answers_note`：「plan 依据包含放行时 K 收到的决策答复…不要为 K 已收到的答复再发 amend」）、O-48 过时草稿说明的对照口径。放行通知加一句「这条答复从此是本 plan 的规格依据之一」。spec edit 的 note 对在途变更写明「dX 的答复已经到 K（plan P 的规格依据）」/「dX 的答复将随放行到 K」与「文档里除这些答复之外的改动不会到 K」。k.md / n.md / m.md 同步 |
| O-59 | 3538f0（orbit-common）写「格式见 task-due 协同契约」，契约在 orbit-api 的 bftc；c32 的 `show` 只给 orbit-common 一个提交；bftc 的 note 只点了同仓库的 c34 | 快照覆盖引用链：`NmkSpecSnapshot::references = [{node, commit, repo, document}]`，记录沿 References 逐层向上到达的每个协同节点（含其父级再被引用的）在其仓库的已加载提交。走查复用 O-57 的上层走查，抽到 `workspace/nmk/upper.rs`：`nmk_upper_walk` 返回（节点，Parent / Reference），`nmk_upper_nodes` 是它的集合；seen-guard 防环。所在仓库没有规格检出的协同节点不记。`show` 的 `spec.references` 每条给 `read`（`git -C 仓库 show 提交:文档`）与 `files`；派工 / 恢复摘要的 spec 行同样列出。spec edit 的 note 覆盖所有仓库里引用链下游的在途 plan：变更的 step 就是被改节点，或被改节点在它的上层走查里；每条写「cN（仓库）正由 kX 按 plan P…」；变更不是改动方自己的时，写明由它的 N（路径）经 `notify` 得知后和用户决定 amend |
| 补充 | 用户在 N 输入 `done`（为发出别的待发出项）时，等 dX / 等 cN 的阻塞项也被继续，K 不等结论继续 | `done` 只继续 `waits_for` 为空的阻塞项（回车时取候选与执行时都过滤）；等待型阻塞项由自动放行负责，单条 [Continue] 仍可让 K 不等直接继续。阻塞通知（`nmk_hold_settles`）改为「在这里输入 done 不会动它；不要让用户点 [Continue]」，n.md 同步 |

- 取舍：答复按被放行 K 当时被派的 plan 记，而不是变更的 `plan_round()`：K 放行后继续做的是它被派的那个 plan；amend 已开新 plan 时，旧 plan 的答复照样进入新 plan 的依据（累计）。
- 取舍：快照的 `references` 只记经 References 到达的节点；它们的父级（project / 仓库根）和 step 自己的父级都在同一提交里，由该仓库的 `files` 覆盖，不逐个列出。
- 已知限制：回复区 / 待确认区阻塞项的标题仍是「点继续或输入 done 重试」；全部是等待型时这句话对 `done` 不准确，等待型的行本身以「等 dX / 等 cN」开头。


## 21. orbit 体验第八轮修订（2026-12-12，O-66 取 C，O-64 取 B：G12 改为 b）

原则不变：只用现有事件与台账，不加监视、轮询；事件处理路径不做 git IO（需要 git 的都在后台任务里，结果回事件）。O-64 用户拍板 B：允许只读联网（G12 改为 b），规格小提交不压缩（不改写历史）。

| # | 问题 | 根因 | 修订 |
|---|---|---|---|
| O-66 交付检查 | 11:49:02 c39 派给 k2，分支切自本地 main 的 2fec66c（其下 f9e5724 / 2fec66c 两个还没 push 的 spec 提交）；11:49:28 用户 `git pull --rebase` 把它们改写成 9b0fa29 / 5415228；11:52:37 k2 `result c39` 被拒「changes requirement documents: …gy4g.task-task-priority.md」，k2 根本没改文档 | `check_result` 按「分支独有提交（`trunk...head`）改过的路径」判断；spec 提交与代码共用目标分支，rebase 后同一内容在主干上换了新 ID，旧 ID 的副本还留在 K 的分支上 | 按内容判断：先 `merge-tree` 算候选树（目标分支 + K 的分支），K 改了需求文档 = 候选树与目标分支头在 `gsdv-spec/` 下有差异；`files`（交付改动的路径、空交付判断）也改为候选树对目标分支树的差异。冲突仍交给 K（合入目标分支、留冲突标记）；冲突文件里有 `gsdv-spec/` 时说明「取目标分支的版本」。「分支含别的在途变更的提交」的判断改用 `rev-list --cherry-pick --right-only --no-merges trunk...head`：与目标分支 patch 相同的旧副本（被 rebase 改写的 NMK 提交）不算谁的变更，否则两个都切自改写前 main 的分支会互相「含有对方的提交」 |
| O-66 快照保活 | c36 / c37 / c38 的 plan 快照 b3e6e48、c39 的 2fec66c 在 rebase 后只靠 reflog / 归档 tag 可达，gc 后 `git show 快照:文档` 会失败 | 快照按提交 ID 记，不随改写迁移 | 每个 plan 的快照第一次记下时（`nmk_record_plan_spec`，台账 `record_plan_spec` 返回新记录），后台给快照涉及的每个仓库（step 所在仓库与 `references` 各仓库，同一仓库只一条）写 `refs/nmk/snap/<变更>/<plan>/<仓库键>` → 该仓库的快照提交；变更合入（`land` 成功、归档分支之后）时删除该变更在这些仓库的全部快照引用（`LandInput::snapshots`）。单一所有者：只有这两条路径写（`nmk_snapshot_ref::keep` / `drop_change`）。`show` / 派工里的读法不变（仍是 `git show 提交:文档`），引用只负责让提交可达 |
| O-66 识别改写 | 11:33:54 用户 rebase 改写 7 个 NMK 提交后，events 无记录，规格检出的 `.head` 停在旧 SHA 直到下一次 spec 写入 | 没有任何时机比较「之前看到的分支头」和「现在的分支头」 | 在已有的规格加载里识别（不新增轮询 / 监视）：加载请求带上一次装入的（规格分支，分支头）（`NmkLoad::known_heads`，取自 `SpecFacts`；进程刚启动、还没装入过时取检出记录 `.head`），加载任务同步检出后若旧头不是新头的祖先（`nmk_trunk::left_branch`：`merge-base --is-ancestor`，旧提交已被 gc 也算），产出 `SpecRewrite{repo, branch, old, new}`；装入时 `nmk_spec_rewritten` 记 journal `trunk_rewritten`，并给该车道（仓库 · 目标分支）上还在开发的 K（有未交付派工、门槛不在跑）发「[目标分支被改写] … 先 `git merge 目标分支`（不要 rebase；冲突时 gsdv-spec/ 取目标分支版本）再交付；快照照旧可读」。规格检出本就随加载跟到新分支头。spec 命令之后的加载、文件检查触发的加载、合入后的加载都是识别时机 |
| O-66 约定 | 多数团队 pull 习惯 rebase | G12：pull / push 归用户 | n.md「远端与 pull / push」：有在途变更时建议 `git pull --no-rebase`（merge）；rebase 也能工作，但 K 要多合入一次。k.md：收到「目标分支被改写」怎么做；`result` 按内容比较 |
| O-63 模型不可用 | 11:19:24 n-ws 提需求，provider 回「The 'gpt-6.3' model is not supported when using Codex with a ChatGPT account.」，gsdv 记 `provider_retry`（events 0）并显示「30 秒后重试」，之后没有任何重试，那句需求丢了 | 失败不分暂时 / 确定性；`provider_retry` 只重投 NMK 事件，N 自己的轮次（events 0）也显示「将重试」 | 轮次结果识别（`codex_turns`）的 `Failure` 加 `Rejected`（模型不支持 / 找不到 / 无权访问，按错误文本识别，判别用枚举），`Failure::retried()` 只对 Busy / Interrupted 为真；`TurnEnd::Failed` 带上这一轮用户键入的原文（`typed`，rollout 里的 user_message，去掉 gsdv 信封）。轮次结束的处理移到 `workspace/nmk/turn_end.rs`：Rejected 不退避、不计时，节点标未就绪（`stalled`，树行 ⚠ / Not ready，状态「agent 未就绪（模型不可用）：原因；在 NMK 设置里换模型后重新打开它。未发送：「用户那句」」），这一轮的批次放回信箱留到修好后，journal `not_ready {rejected, unsent}`；被拒节点不再投递（`nmk_flush` 跳过 `stalled`），下一轮正常结束时清掉标记。暂时性错误照旧退避重投；N 自己的轮次（没有 gsdv 的批次）不再显示「将重试」，改为「这一轮没有完成，gsdv 不会自动重试。未发送：「…」」，journal `provider_failed` |
| O-63 保存设置 | 11:22:03 保存 NMK 设置，在跑的 n-ws 被静默结束，events 无 stop | `apply_nmk_workspace_models` 直接清空 live | 清空前对每个在跑的节点记 `stop {reason: "settings", busy}`；正在一轮中的节点按「轮次被中断」处理：把这一轮的批次连同一条说明（「上一轮因 NMK 设置变更被结束…接着做被打断的事」）放回信箱，重启后投递 |
| O-65 task N 交接新 step | 11:46:57 gy4g task N add-step 085292，11:47:01 `handoff` 被拒「handoff is for the workspace N only」，改用 `request d36` 冒充交接，085292 N 首条消息变成要答复的决策 | 交接只允许工作区 N；台账只记 n-ws 新建的节点 | 台账 `ws_created`（集合）改为 `created`（节点 → 新建它的 N，旧台账的列表读作全是 n-ws 的），唯一写者 `nmk_spec_created`（N 新建节点的 spec 命令提交后）；第一次提交释放其上的节点（`release_created`），交接删除该节点。`handoff` 允许工作区 N（任何节点，同前）和节点的新建者（还没交接、上下都还没有变更时）；交接后归该节点的 N。撤回只撤自己发出的交接。交接说明对非工作区 N 的新建者写「上层 N 新建并交给你…这是交接，不是决策，不用答复」。n.md：建完 step 用 handoff，不要用 request 代替 |
| O-67 | 11:27 425788 N 第一轮只收到交接就 `request d34` 项目 N；11:41:46 gsdv 撤回交付后的新派工署名「from m1」；用户 `git worktree list` 列出 gsdv 的 worktree | n.md 没要求先和用户说；`nmk_assign` 的署名固定取变更的 M | n.md：request / ask-n 前先和用户说，用户同意再发。`nmk_assign` 带 `by`（派工者）：gsdv 自己的再派工（`nmk_after_return`：退回或 gsdv 撤回交付后派回同一 K）署名 gsdv，台账 `NmkChange::dispatchers` 记下（排队稍后送达时同样署名），journal 另记 `redispatch {by: "gsdv"}`（M 的派工是它的 `dispatch` 命令行）。worktree 列表属正常，n.md 写明不要删 |
| O-64 远端可见（G12=b） | 11:30:43 teammate 推 1ac6326，11:33:09 c35 合入本地 main 后 `git status` 只显示 ahead 7，gsdv 无任何远端信息；11:41:08 用户 pull 进与 c37 冲突的 99bf407，c37 的交付与试用树仍按旧 main 呈现，直到 11:41:46 accept 才重建、发现冲突 | 设计上不联网；主干变化只在 gsdv 自己推进或命令触发重建时被看见 | 只读 fetch：在已有时机——派工（`nmk_assign`）、交付呈现给 N（`nmk_publish_review`）、打开 N（`launch_nmk_node`）、起草 accept、规格加载发现分支变化——后台跑用户自己的 git `fetch --no-tags --no-write-fetch-head <remote> +refs/heads/<b>:refs/remotes/<remote>/<b>`（remote 取目标分支的 upstream，没有就 origin，都没有就跳过；`GIT_TERMINAL_PROMPT=0`，没有自定 ssh 命令时 `BatchMode=yes`，60 秒超时），再数 `本地...远端` 的 ahead / behind；结果回事件 `RemoteFetched`，`nmk_remote_fetched` 是 `WorkspaceNodes::remotes` 的唯一写者（同一车道同时只有一个 fetch）。落后时：派工回复与 accept 回复带 `remote`「本地 main 落后 origin/main N 个提交，请先 pull（建议 `git pull --no-rebase`）」，该车道每个待验交付的 N 收到「[目标分支落后远端] …」（同一远端头只发一次），全局视图阻塞清单每条落后车道一行（`pull`）。失败（离线、认证）安静降级：不显示，journal `remote_fetch {ok: false}`，同一原因只记一次。远端没有这个分支（本地独有、用户还没 push，fetch 失败后 `git ls-remote --exit-code` 退出码 2 判定）不是失败：没有可比的远端、不提示落后，journal `remote_fetch {ok: true, remote: "none", tracking}`，同样只在结果变化时记。K 仍从本地目标分支切出：从 origin/<target> 切会让 squash 把同事的改动算进 NMK 的提交 |
| O-64 pull 后重新试用 | 同上：pull 之后到下一次 accept 之间，N 介绍的交付、用户试用的都不是将来要合入的结果 | 同上 | 与 O-66 的改写识别合并为一处判断：规格加载比较「上一次装入看到的分支头」与新头，产出 `SpecMove{rewritten, code}`（`code`：两头在 `gsdv-spec/` 之外内容不同，`nmk_trunk::code_moved`；只有规格文档变了的前进不报）。`code` 且该车道的试用目录基于别的头时：journal `trunk_moved`，该车道每个待验交付的 N 收到「[目标分支已变化] …需要重新试用」，并让车道重新检查试用目录（`trials_checked` 去掉该车道，由车道任务自己按新头重建；合不进的交付照现有路径撤回、派回 K）。任何分支变化之后都再 fetch 一次，pull 之后「落后」提示随之消失 |
| 第七轮遗留 | 回复区阻塞项标题「点继续或输入 done 重试」在全是等待型阻塞项时不准 | 标题不看列表内容 | `nmk_replies::BlocksHeading` 按列表给文案：都不在等待 →「点继续或输入 done 重试 N 项」；都在等待 →「N 项在等待，等的事完成时自动放行」；混合 →「点继续或输入 done 重试不在等待的项，等待中的会自动放行」。GUI 与 TUI 共用，三种语言 |

- 取舍：改写识别以「上一次装入的加载看到的分支头」为基准，而不是检出 `.head`：spec 命令提交后会立即同步检出、改写 `.head`，用它会让 rebase 之后的第一次 spec 写入吞掉这次改写。进程刚启动时没有装入过，才退回 `.head`（覆盖 gsdv 不在运行时发生的改写）。
- 取舍：被通知的 K 只看车道（变更的 `base` 与改写的仓库、分支相同）与「还在开发」，不逐个检查分支是否真的切自改写前：多一条「先合入目标分支」对切自新头的分支是空操作，而逐个检查要在事件处理里做 git IO。已交付待验收的变更不通知：accept 时按新头重建试用树，合不进就按现有路径撤回交付并派回 K（第八轮 11:41:46 已验证）。
- 已知限制：内容比较在一种情况下仍会误拒：改写前的旧规格提交加了一行、改写后 N 又在新主干上删掉了这一行，三方合并会把这一行带回来。拒绝说明给的解法（合入目标分支、`git checkout 目标分支 -- gsdv-spec`）照样适用。
- 已知限制：rebase 过程中用户解决冲突改了 patch，`--cherry-pick` 认不出旧副本，两条切自改写前的分支仍可能互相「含有对方的提交」；照拒绝说明合入目标分支、重建分支即可。
- 已知限制：smoke / research 由 gsdv 直接派工，署名仍是变更的 M（不在本轮范围）。
- 取舍（O-64）：fetch 用用户自己的 git 配置（凭据助手、`insteadOf`、ssh 设置），而不是 NMK 的隔离配置：fetch 不改用户的工作，要连得上用户平时连的远端；它只写远端跟踪引用 `refs/remotes/<remote>/<b>`（与用户自己 fetch 一样），不写 FETCH_HEAD、不动本地分支。
- 取舍（O-64）：「落后」提示用最近一次 fetch 的结果（派工、accept 的回复不等这次 fetch），本次 fetch 的结果回来后才更新，并在落后时通知待验交付的 N：事件处理不等网络。
- 不做（O-64）：NMK 推到共享 main 的规格小提交不压缩（不改写已经在本地主干上的历史）。
- 已知限制（O-64）：分支变化与远端都只按仓库的规格分支看（规格检出跟随的分支）；目标分支是发版线（`目标分支：release/x`）的车道只在派工、交付、accept 时 fetch，不做「已变化」判断。

## 22. orbit 体验第九轮修订（2026-12-12，O-69 取 C）

原则不变：只用现有事件与台账，不加监视、轮询；事件处理路径不做 git IO（合并、fetch、stat 都在后台任务里，结果回事件）。单一所有权：K 从不拥有 `gsdv-spec/`（交付检查本来就拒收 K 改规格），所以 gsdv 合并 K 的分支时，`gsdv-spec/` 的冲突由 gsdv 按目标分支的版本解决。

| # | 问题 | 根因 | 修订 |
|---|---|---|---|
| O-69 | 16:36:15 c40（k2，只改测试）交付；16:37:16 用户 `git pull --rebase` 把 4 个规格提交改写成新 ID；17:02:29 xsls task N add-step 再改文档，17:02:32 重建试用目录时 c40 与 main 在 `gsdv-spec/ps/cmyr.api/xsls…md` 冲突 → gsdv 撤回第 1 轮、派回 k2，用户多验收一轮；k2 收到的冲突通知没有「规格文件取目标分支版本」 | 改写后 merge-base 早于文档的创建提交，三方合并把交付分支上的旧规格副本与主干之后的写入当成冲突；冲突处理不区分「全在 `gsdv-spec/`」 | `nmk_trunk::merge_tree`（试用目录、合入 squash、Suite 候选、`result` 候选树四处共用，`ours` 恒为目标分支一侧、`theirs` 为 K 的分支）：冲突全部在 `gsdv-spec/` 时，用 `mktree` 把合并树的 `gsdv-spec` 顶层项换成 `ours` 的，返回 `Merged::TrunkSpec(tree, 文档)`，调用方当作合并成功；还有别的冲突时照旧 `Conflict`，走现有撤回 / 派回路径。journal `integration` 加 `spec_taken`（["c40/k2"]）。改写通知（`nmk_tell_rewritten`）也写给已交付的 K（门槛中、等验收、合入中）：「…c40 的交付照常等待验收，你不需要做什么…gsdv-spec/ 下的冲突取 main 的版本」，不唤醒它（随它下一条消息读到，plan 变了就丢弃），journal `trunk_rewritten` 加 `delivered`。gsdv 把目标分支合入 K 的 worktree 留下冲突标记时（`nmk_worktree_ready`）与 `result` 冲突一样，标记里有 `gsdv-spec/` 时补「For files under gsdv-spec/ take main's version」（`nmk_branch::spec_conflict_note`） |
| O-68 | 16:32:36 打开 xsls task N 时 fetch 得 main behind 1；16:36:15 c40 交付投给 e4f699 N，交付说明没有落后提示，之后的 fetch 结果没变化，N 也没收到「[目标分支落后远端]」 | 「落后」只在 fetch 结果变化时发给当时待验的交付；新交付发布时状态没变就早退，交付说明不带 `remote` | 交付呈现给 N 时（`nmk_publish_review`）读车道最近一次 fetch 的状态（`WorkspaceNodes::remotes`，唯一写者仍是 `nmk_remote_fetched`），落后时交付正文末尾直接带「[目标分支落后远端] …c40 第 1 轮交付的试用目录基于本地的 main…」（`nmk_review_remote_note`，与 fetch 通知同一句话；放在哈希之外，离线补投的同一交付不重复）。不为此多 fetch：交付本来就触发一次 fetch，结果没变就不再说，变了照旧通知所有待验交付 |
| O-70 | 18:01:40 k2 开始处理放行通知 ba43989（busy），18:01:45 右键 Set model 重启：`stop {}`，ba43989 没有重投，也没有说明 | 「设置变更导致的中断」只接在 `apply_nmk_workspace_models`；节点级 Model / ModelProvider / Switch 走 `stop_nmk_node + start_nmk_node` | 两条路径共用 `stop_nmk_node_for_settings(index, id, SettingsChange)`：记 `stop {reason: "settings", scope: "workspace" / "node", busy}`；正在一轮中的节点把这一轮的批次（`unconfirmed`）连同一条说明放回信箱最前面，重启后投递。说明按来源：「上一轮因 NMK 设置变更被结束…」/「上一轮因这个节点的设置变更被结束（用户改了它的模型 / provider…）…」。节点级 Set model、Set model provider（Codex / Claude）与切换 CLI 都走它 |
| O-71 | 16:40:29 orbit-web `pull --rebase`，之后 F7 切视图（16:46:43）、切换仓库树（16:47:15）都没有识别，16:48:05 FocusGained 后 1 秒内 `trunk_rewritten`（等了 7.5 分钟） | 文件检查（它 stat 规格分支的 ref 文件，变了就重新加载规格树，加载比较分支头）只在路由变化时算「切视图」；TUI 的 F7、顶栏换仓库、开关回复区，NMK 画布上打开 / 关闭节点都不是路由变化 | 不新增时机，把「切视图」补全：`queue_route_file_check(frontend_view)` 比较（路由，键），键 = 前端自己的视图键 + 该工作区 NMK 画布的视图键（`nmk_view_key`：打开的节点、预览的 step、workflow 节点、M 标签、展开的分支）。TUI 传 `NmkTui::view_key`（Workflow 选择路径（顶栏仓库在内）、焦点、回复区的 N、上方终端的节点），GUI 的画布状态都在 core，传 0。每批事件结束算一次键（哈希，不做 IO），变了排一次 `CheckFiles`；stat 在后台，结果回 `FilesChecked`，分支 ref 变了才重新加载规格树、比较分支头 |
| O-72 | 17:13 节点级 `gpt-nope-9` 被拒，状态说「在 NMK 设置里换模型」；回复区「1 items wait…」；17:58:57 config task N 在 c43 生成前起草 d40 答复；16:34:58 M 把 xsls 协同 task 文档里的待定 escalate 给 web step N | — | 未就绪文案按来源：节点有自己的模型 / provider 覆盖时「右键它 → Set model（或 Set model provider）改掉或清空覆盖」，否则仍指 NMK 设置。回复区标题单复数（`BlocksHeading::source(count)`、`nmk_replies::pending_heading`，GUI / TUI 共用）。`answer` 草稿校验：正文里独立出现的变更号（`c` 加不以 0 开头的数字，不算 `#c001` 这类 case 锚点、路径片段）都要在台账里，否则拒绝并说明「变更号在 step 提交时才有」；n.md 同步。m.md：待定写在哪个文档就问那个文档的 N（上层 / 协同 task 的用 `report 仓库#pppp/tttt`） |

- 取舍（O-69）：取 `ours` 的整个 `gsdv-spec/`，而不是逐个冲突文件：K 的分支对 `gsdv-spec/` 没有合法改动（交付检查按内容拒收），`ours` 的整棵就是对的；只换冲突文件反而可能留下旧副本里没冲突的那部分。只在冲突全部落在 `gsdv-spec/` 时这样做（协调者定的范围）；干净合并照旧，第 21 节「旧规格提交加的行被三方合并带回」的已知限制不变。
- 取舍（O-69）：`result` 的候选树同样取目标分支的文档：K 只是带着旧副本（没合入改写后的主干）交付时不再被要求先合入。代价：K 故意改了一个同时冲突的规格文件时，改动被静默丢掉而不是被拒（K 本来就不能改规格，要改走 `ask`）。
- 取舍（O-69）：给已交付 K 的改写说明不唤醒它：它不需要动作；之后真有代码冲突被派回时，派工会唤醒它，那时一起读到。
- 取舍（O-71）：「gsdv 自己写文件」里，规格写入（spec 命令、编辑器保存规格文件、合入）本来就直接重新加载规格树，加载即比较分支头；编辑器保存非规格文件不排 stat（保存的文档会被当成外部改动重读），它也不会让分支头变化。
- 已知限制（O-71）：用户在 gsdv 内置终端里 pull 之后，如果没有切视图、没有任何 agent 一轮结束，也没有回到 gsdv 的焦点事件，仍要等下一个时机（不加轮询的代价）。
- E2E：`tests/e2e/third_party/nmk_multirepo.sh` 第九轮段（接在第八轮的 delta 仓库、本地 bare 远端与同事克隆之后，`NMK_MR_ONLY=r8` 时一起跑）。

## 23. 给工作区 N 的提议（2026-12-15，用户确认）

| 问题 | 根因 | 修订 |
|---|---|---|
| 多仓库工作区里某个仓库的 N 需要新建 project / task / step（或跨仓库协调）时，`request n-ws` 被拒「the workspace N has no document」，用户只能把话手抄给工作区 N | `request` 只当「改你的文档」用，工作区 N 没有文档就一律拒绝 | `request n-ws TEXT` 照常成为工作区 N 的待确认项（`kind: request`，同一套去重、投递、离线补投、回复区、`answer` 经 `request_answer_entry` 回到请求方）。只换话术：digest 为 `proposal ID from …`（讲给用户、一起决定；同意就建项并 `handoff`，再 `answer` 写明建了什么），请求方回复的 `next` 是「已交给工作区 N…不要自己建」。工作区 N 的 `show` 加 `pending_decisions` 与 `drafts`；O-57 的「上层在途决策」只到仓库为止，不含 `n-ws`（提议只关系请求方，不让全工作区的 N 与 K 都看到）。report 给 repo / project N 的「开发」说明与 spec 拒绝 project / task 新建时都指向 `request n-ws` |

- E2E：`tests/e2e/third_party/nmk_multirepo.sh` 第 7 段（工作区 N）之后：rollout task N `request n-ws`，n-ws 收到 `proposal`（不是「change your document」）、`show` 列出、回复区有工作区一行，`answer` + `done` 后答复回到 rollout N。
