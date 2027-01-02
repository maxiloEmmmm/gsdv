# NMK 多仓库

一个 gsdv 工作区（左侧栏打开的顶层目录）可以有多个 git 仓库，顶层也不必是仓库；单仓库工作区只是特例。本文写 NMK v2 怎么跨仓库：仓库发现、规格分支与检出、引用与前置、目标分支、车道和各类目录。现行协议见 [nmk-workflow.md](nmk-workflow.md)，设计见 [nmk-v2.md](nmk-v2.md)。代码位置相对 `crates/gsdv-core/src/`。

贯穿示例：工作区 `/w/shop`（不是 git 仓库），仓库 `core/shop-build`、`svc/shop-task`；协同 task `shop-task#a1b2/c3d4` 引用 `shop-build#c77e01` 和 `shop-task#k3f9aa`。

## 1. 仓库发现

`workspace_repos.rs`，同步纯函数，只读目录和 `.git`，不调用 git；加载在 `spawn_blocking` 里调用它（`workflow_load.rs`）。

- 从工作区根递归。有 `.git`（目录或文件）的目录就是仓库，不再往下扫；工作区根是例外，根仓库里的嵌套仓库照常发现。
- `.git` 文件指向 `…/worktrees/…` 的是某个仓库的链接 worktree，不算仓库（工作区根本身是链接 worktree 时仍算）。
- 跳过符号链接、隐藏目录和 `SKIP_DIRS`（`node_modules`、`target`、`build`、`dist`、`out`、`vendor`、`__pycache__`、`venv`、`Pods`、`DerivedData`），不限深度。
- 仓库名取目录名（根仓库取工作区目录名）。重名的放进 `collisions`：重名仓库照常工作，但按名引用它们时报冲突、列出路径，不猜。
- `repo_key = <名字>-<相对路径哈希前 8 位>`：gsdv 自管目录里代表一个仓库的目录名，重名也不冲突。
- 仓库清单会缓存；第一次打开、用户重新扫描、遇到未知仓库名时重扫。
- 只有有 `gsdv-spec` 的仓库进需求树。非 git 顶层下不属于任何仓库的旧 `gsdv-spec` 仍显示在树里，但不进 NMK。

## 2. 规格分支与规格检出

- 每个仓库有一条**分支**，文档和代码都在它上面：`gsdv-spec` 以它为准（所以也叫规格分支），变更从它切出、合回它。spec 命令、勾选和 case 读取都在规格分支上。
- 这条分支由人定：`gsdv nmk branch 仓库 分支`（台账 `branches`）；还没设时认仓库 `root.md` 里旧的 `目标分支：` 行。**都没有就是没定，gsdv 不猜**：不写文档、不激活、不切变更，回复里写明怎么定；已有的文档照仓库目录里的显示（`nmk_target.rs`）。远端的默认分支不算数：它常是旧版本，照它写，新版本的文档就进了旧分支。
- 读旧台账时，已经读过文档的仓库，那条分支记成设置（`Ledger::keep_branches`）：以前 gsdv 自己取的，升级后接着用。`branch 仓库 --unset` 回到没定。
- **规格检出**（`spec_source.rs`）：gsdv 为每个有规格的仓库维护一份只含 `gsdv-spec/` 的检出 `<nmk 目录>/spec/<repo-key>`，始终在规格分支头：
  - 用私有索引 `spec/<repo-key>.index` 和独立工作树（`GIT_INDEX_FILE` / `GIT_WORK_TREE`），当前提交记在 `spec/<repo-key>.head`；
  - 首次建时 `read-tree` + `checkout-index`，之后用两树 `read-tree -m -u` 只改变化的文件；检出里挡路的未提交改动原样保留并报出来；
  - 不用 `git worktree add`、不用 sparse-checkout，用户仓库的配置、索引和目录都不碰（命令行级 `core.sparseCheckout=false` 盖过用户自己的 sparse 设置）。
- 加载不论视图、不论 NMK 是否运行，都读这份检出（`workflow_load.rs`），所以仓库目录切到别的分支、有未提交的规格改动，都不影响需求树。只有规格分支不可用时才读仓库目录。
- spec 写入在后台把编辑合到规格分支头上，以用户身份提交，不碰任何工作树，用 `nmk_trunk::advance` 推进分支，然后同步检出（`workspace/nmk/spec_commit.rs`）。

## 3. 引用、前置与协同项

`spec_refs.rs` 解析与 lint，`spec_graph.rs` 建图。

**References**（论文格式）：正文里写 `[1]`；条目放在 step 正文尾的 `### References`、task 文件尾的 `## References`，或 project / 仓库 `root.md` 尾的 `## References`。

```markdown
## References
1. shop-build#c77e01 — 构建产物写入 task 元数据
2. shop-task#k3f9aa — 任务端读取元数据（前置：[1]）
[3] shop-build/docs/artifact.md
[4] https://example.com/rfc
```

- 条目是 Markdown 有序列表：`n. <目标>`（旧写法 `[n] <目标>` 照样读，但 Markdown 会把那样的几行并成一段），可选 ` — 说明`，可选行尾 `（前置：[a]，[b]）`（半角括号、逗号也认）。`n` 从 1 开始连续编号。
- 目标的分类：
  - 含 `://` 的是 URL；
  - `名#pppp` 是 project，`名#pppp/tttt` 是 task，`名#pppp/tttt/ssssss` 或 `名#ssssss` 是 step，这三类统称**部分**；
  - `名/路径` 是文档或代码。
  - `./`、`../` 和绝对路径一律拒绝。
- step 和仓库 `root.md` 的 References 不能列部分（self first：协同写在 task 或 project 里）。列有部分的 task / project 就是**协同项**。
- **前置**只能写在部分条目上，也只能指向同一列表里的部分条目，意思是「本条目的部分要等这些部分完成后才合入」。
- 写入时（`spec edit`、`add-step` 等）做 lint，并在最新的图上解析部分条目（`workspace/nmk/spec_commit.rs`）：未知仓库名、仓库重名、仓库内 step ID 重复（要求写全路径）、不存在的节点都被拒。写入之后目标才消失的，只在图里记为未解析，不回头拒绝。
- `意图：` 行 NMK 不读：文档归哪个 M 只看台账（`assign`）。写了只做格式检查。

**图**（`spec_graph.rs`）

- 节点：所有仓库的 project / task / step，ID 用引用写法；仓库重名时前缀为 `名@相对路径`。
- 边：`contains`（层级）、`ref`（引用，带所在文档和编号）、`before`（前置）。
- 完成是递归的：step 完成就是在规格分支上已勾选；task / project 完成要求有工作（子节点或直接部分），而且它们全部完成。所有递归都带遍历保护：沿当前路径再次遇到的节点算未完成，只防死循环，不识别环。
- 入度 > 1（同一部分被两处引用，竞争）gsdv 不判断、不拦截，只在图里如实给出入度。
- `gsdv spec graph [--format json|g6]`：只读，在 CLI 进程内计算（`spec_cli.rs`），所有 agent 都能用；`g6` 输出可直接放进 ```` ```g6 ```` 块或 Live Panel。改完引用看一次，消掉成环和竞争。

**前置挡合入**（`workspace/nmk/lane.rs`）：车道轮到一个开发变更时先算等待集合：从它的 step 沿层级父边和引用入边向上，收集经过的每个节点的前置。还有没完成的前置，就挡住这次合入，原因写「前置未完成：shop-build#c77e01（shop-task#a1b2/c3d4 [1]）」，后面的变更照常合入。每次文档重新加载后再试一次。前置不挡开发；K 可以用 `depend`（不带 ID）等前置里的在途变更。

**跨仓库的 step**：`spec add-step 仓库 --coord 协同节点 --title T --file F --why T`（主对话或 N）。gsdv 在那个仓库补齐缺的仓库根、以协同节点命名的 project 和 task（task 的 References 引用协同节点的文档），再把 step 加进这个 task（`workspace/nmk/scaffold.rs`、`nmk_spec.rs` 的 `scaffold`）。

## 4. 目标分支

- 目标分支归 gsdv（台账 `branches`，`nmk_target.rs`），不写在文档里：step 自己的设置 → 仓库的分支（见第 2 节）。step 自己的只管代码，文档仍在仓库的分支上；仓库没定分支时 step 也设不了。不跟随仓库目录当前所在的分支。
- `gsdv nmk branch [仓库|仓库#step [分支 [--from 基线] | --unset]]`（主对话或 N，用户要求时）：不带参数列出全部；设置前先查分支是否存在，本地没有而 `--from` 给了基线时，以 create-only 从基线建本地分支，不切换任何检出（`workspace/nmk/branch.rs`）。设置只影响之后切出的变更。
- 目标分支本地没有、`origin/<分支>` 有时，切变更前从它建本地分支（不设上游，不改仓库配置）。两边都没有时，这个变更的 worktree 建不起来，变更被挡住并写明原因。
- spec 写入不能新加 `目标分支：` 行（`nmk_spec.rs`）。

## 5. 车道与合入

- 车道键 `LaneKey { repo, branch }`：同一车道串行，不同车道并行（`workspace/nmk/lane.rs`）。`land_queue` 是一条按验收顺序排列的队列，每条车道取队列里第一个属于自己的变更，所以同一车道内的顺序不变。
- 变更记下切出时的车道（`Change::base`）。
- 车道内的作业顺序：合入，然后补勾选，最后重建试用树。
- **推进分支**（`nmk_trunk::advance`，gsdv 移动目标分支和规格分支的唯一途径）：用 `update-ref` CAS 移动引用；检出了这个分支的每个工作树（仓库目录，或该仓库的任一其他工作树）都用两树 `read-tree -m -u old new` 更新，只写有差异的路径，用户别的改动和暂存不动；`docs/` 里没提交、内容已经和新提交一样的文件不算挡路，直接记为已提交；没人检出时只动引用。任一检出里的未提交改动挡住要写的路径时什么都不写，合入被挡住，原因写明是哪个检出、哪些路径，由 M `continue` 重试。全部是 plumbing，用户的 hook 和合并设置不参与。仓库目录在哪个分支上都不挡合入。
- **勾选**：目标分支就是规格分支时，勾选和 squash 在同一个提交里；否则代码进目标分支后，再在规格分支上补一个勾选提交（规格检出有未提交改动挡住时，下一次再补）。
- **试用树**（`nmk_integration.rs`）：每条车道一棵 `<nmk 目录>/trial/<repo-key>/<分支键>`，内容是目标分支头，加上该车道所有等待验收的交付按顺序合并，给用户试用。合并在内存里做（`merge-tree`），检出一次，只重写内容变了的文件。没有等待验收的交付时删除。验证从不在这里跑。

## 6. 各类目录

都在 `<nmk 目录>` = `<store 目录>/nmk/<工作区路径的 xxh3>/` 下：

| 对象 | 位置 | 规则 |
|---|---|---|
| 变更的 worktree | `worktrees/<change>` | 在变更的 step 所在的仓库，分支 `nmk/<ns>/<change>` 从车道的目标分支切出；目录里留着别的仓库的旧树时，先把它没提交的改动 wip 提交，再重建 |
| 规格检出 | `spec/<repo-key>` | 第 2 节 |
| 试用树 | `trial/<repo-key>/<分支键>` | 第 5 节 |
| 跑测试的目录 | `runs/<repo-key>/r<随机>` | 候选（目标分支加上变更分支的 squash）的 detached worktree，每次运行一个、用完即删，没有池也没有上限；K 交的测试测的就是这份代码 |
| 证据、测试的日志和报告 | `evidence/<change>/…` | 变更 ID 在工作区内唯一 |

worktree、跑测试的目录和试用树里被 git 忽略的构建状态，都从共享检出写时复制进来（`nmk_seed.rs`）。

K 的分支改了需求文档时，`result` 拒收：文档只能经 spec 命令修改。`gsdv-spec/` 里 `docs/` 文件夹的文件不算文档，K 可以交付，和代码一样合入。

## 7. 普通 agent 的入口

- 普通 Agent 终端启动时注入 `GSDV_SPEC_TOKEN`，它由 gsdv 进程的密钥按工作区和 agent ID 推出，随进程失效（`workspace/nmk/spec_agent.rs`）。
- 命令：`gsdv spec graph`（只读）、`gsdv spec add-step 仓库#pppp/tttt --title T --file F`、`gsdv spec submit 仓库#step TEXT [--m M]`（`workspace/nmk/cmd/plain.rs`）。写命令要求这个工作区的 NMK 已在运行。
- `submit` 不开变更，只给一个 M 发 [请求] 信：`--m`，否则 step 的 M，否则工作区唯一的 M；有多个 M 而 step 没有归属时被拒，让 agent 在对话里问用户。用法只写在 `gsdv-nmk-handoff` skill 里，只在用户明确要求交给 NMK 时用。
