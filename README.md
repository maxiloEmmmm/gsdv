# gsdv

和编程 agent 一起干活的工作台。Codex、Claude Code 跑在真实终端里，gsdv 在旁边放上需求文档、实时面板和待你定的问题；事情多了，还能按文档把活派给一组 agent，隔离开发、逐条验收、自动合入。

有三个入口，背后是同一个进程：终端界面（TUI，推荐）、桌面界面（GUI）、网页（手机上也能看、能回话）。不依赖 tmux。

```text
 工作区        │ agent 终端（可分行、分列、开标签）      │ 面板
 ○ shop       │                                       │ 上传流程
 ● gateway    │ › 给导出加一个 --json                  │ ┌────────┐   ┌────────┐
   docs       │                                       │ │ client ├──▶│ server │
              │ • 改好了，图在右边                     │ └────────┘   └────────┘
──────────────┴───────────────────────────────────────┴──────────────────────────
```

## 快速开始

要有 [Codex](https://github.com/openai/codex) 或 [Claude Code](https://claude.com/claude-code)，以及 git（用 N:M:K 时需要 2.40 以上）。

**下载**：到 [Releases](https://github.com/maxiloEmmmm/gsdv/releases/latest) 取对应的包，解开后运行：

| 平台 | 文件 |
| --- | --- |
| Linux x86_64 | `linux-amd64.tgz` |
| macOS Apple 芯片 | `macos-arm64.tgz` |
| macOS Intel | `macos-intel.tgz` |
| Windows x86_64 | `windows-amd64.tgz` |

```sh
gsdv tui --fps 60    # 终端界面
gsdv                 # 桌面界面
```

**自己编译**：需要 Rust 工具链和 `pnpm`（编网页用）。

```sh
make run-tui fps=60  # 终端界面，不编译 GUI
make run             # 桌面界面
```

`--fps` 是刷新上限，画面没变就不重画；远程连接想省带宽时调低它。

## 能做什么

### 同时跑多个 agent

每个工作区有自己的一组 agent，各自选模型、供应商、推理强度和工作目录，停掉再开会接着原来的会话。agent 输出里的网址、`path/to/file.rs:42`、Markdown 文件都能直接点开。

### 面板：别让 agent 用字符画图

agent 能在对话旁边开一个面板，放 Markdown、表格、进度和图，边说边更新。图是真图：G2 图表、G6 关系图、Mermaid，在终端、桌面和网页里都能画，点一下铺满全屏。桌面界面还能排公式、TikZ 和 Typst。

脚本也能用。下面这条命令照常运行，进度和日志显示在面板里：

```sh
gsdv watch --panel -- cargo test
```

重要的面板可以存进仓库，在文档里引用，以后点开就能看。

### 要你定的事，集中问

gsdv 自带的技能让 agent 把问题整理到一个面板里：背景、每个选项的后果和它的推荐都写清楚。你用自己的话回答就行，没提到的按推荐办。

### 需求写成文档

需求放在仓库的 `gsdv-spec/` 里，就是普通 Markdown：仓库、project、task、step 四级，每个 step 写清行为和验收 case。界面里有文档树，点开就能看、能改。

```text
gsdv-spec/
  <仓库 ID>.root.md
  ps/<project ID>.<名字>/
    root.md
    <task ID>.task-<名字>.md     ## [ ]a1b2c3 一个 step
```

## N:M:K：按文档派活

一个 agent 忙不过来时，按 `F8` 切到 N:M:K 视图。你只管谈需求和拍板，中间的事由 gsdv 安排：

- **主对话**谈整体和调度，**N** 谈一份文档，两个都直接跟你聊；
- **M** 领活、分给 **K** 去开发和验证，再读改动验收。

```mermaid
flowchart LR
  you(["你"]) <--> talk["主对话 · N<br/>陪你谈"]
  talk --> doc[("需求文档")]
  doc -->|改了就是派活| m["M<br/>派活、验收"]
  m --> k["K<br/>开发、验证"]
  k -->|交付| g{{"gsdv<br/>跑验证、合入"}}
  g -->|通过| repo[("目标分支")]
  k -.->|拿不准的| q["待确认"]
  q -.-> talk
```

- **改文档就是派活**：文档归哪个 M，改动就发给哪个 M。
- **互不踩脚**：每个变更有自己的 worktree 和分支。
- **按 case 验收**：每条 case 都要有交代：能用命令验证的由 gsdv 亲自跑，其余的交证据，由 M 看过再收。全过了才排队合入。
- **拿不准就问你**：M、K 的问题进「待确认」，你点开一项，谈这份文档的 N 会把相关问题一次摆出来。
- **一眼看全局**：概览页列出谁在做什么、卡在哪、哪些在等你。

完整规则见 [N:M:K 协议](docs/nmk-workflow.md)，为什么这样设计见 [设计定稿](docs/nmk-v2.md)。

## 常用按键

| 按键 | 作用 |
| --- | --- |
| `F2` | 专注模式 |
| `F8` | 切换 Agents 和 N:M:K 视图 |
| `F7` | 从打开的终端或文档返回 |
| `F3` / `F4` / `F6` | 面板：收起或展开 / 换位置 / 下一个 |
| `Alt+↑` / `Alt+↓` | 换 agent |
| 右键 | 快捷操作 |
| `Ctrl+Q` | 退出 |

NMK 视图里，agent 的终端拿着键盘时，`F7` 以外的按键都交给它，面板用鼠标操作。

## 网页

gsdv 运行时打开 `http://<这台机器>:20050`，就能看会话、回话、处理待确认、看面板里的图。

> [!WARNING]
> 网页**默认就开着**，监听所有网卡，而且没有登录验证：能访问这个端口的人就能指挥你的 agent。只在信任的网络里用；不需要就在设置里关掉，或把监听地址改成 `127.0.0.1`。

## 它会动你的哪些东西

- `~/.gsdv/`：工作区、设置、面板、日志和 N:M:K 的台账。
- Codex 和 Claude Code 的用户配置：启动时加上 gsdv 的 hook，并安装名字以 `gsdv-` 开头的技能。
- 你的仓库：N:M:K 运行时，会以你的 git 身份提交文档和验收通过的改动。只提交到本地，gsdv 不替你 push。

## 文档

| 想了解 | 看这里 |
| --- | --- |
| N:M:K 怎么运作 | [docs/nmk-workflow.md](docs/nmk-workflow.md) |
| 多个仓库一起做 | [docs/nmk-multirepo-design.md](docs/nmk-multirepo-design.md) |
| 图表怎么写 | [docs/chart-authoring.md](docs/chart-authoring.md) |
| 面板协议 | [docs/live-panel-design.md](docs/live-panel-design.md) |
| 代码结构和开发约定 | [AGENTS.md](AGENTS.md) |

终端界面、图表、排版这些部件都是仓库里的独立 Rust 库，在 [`crates/`](crates)。
