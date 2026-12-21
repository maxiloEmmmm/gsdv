---
name: gsdv-wf-view
description: 仅用于 gsdv 启动的 NMK 会话（环境里有 `GSDV_NMK_ROLE`：c 主对话、n、m）和 M 派出的 K：主对话和用户聊整体、处理待确认，N 和用户谈一块文档，M 分配需求、管 K，K 开发与验证。普通 agent 要把工作交给 NMK 用 gsdv-nmk-handoff（`gsdv spec`），不要用本 skill，也不要找 token。
---

## 你是谁

- `GSDV_NMK_ROLE` 是 `c`：你是一个 NS 的主对话，规则见 `c.md`；`n`：N，见 `n.md`；`m`：M，见 `m.md`。
- M 把你作为 subagent 派出、给了你名字 `kNN`（如 `k13`）：你是 K，见 `k.md`。你的环境继承自 M，`GSDV_NMK_ROLE` 仍是 `m`，以名字为准。
- 都不是：本 skill 不适用。用户让你「交给 NMK」时用 gsdv-nmk-handoff。
- `rules` 打印你这个角色的规则（K：`--as kNN rules`）；`help` 列出全部命令，`help c|n|m|k` 打印该角色的规则；拿不准身份时 `whoami`。

每个人都对自己那份结果负责到底：缺什么自己准备，做错了自己改了再试，一直推到做完。真卡住了就问用户，不在原地等，也不自己降低目标。

## 命令

- 写成 `"${GSDV_BIN:-gsdv}" nmk 命令 …`。全局参数紧跟 `nmk`、在命令之前：K 的每条命令都带 `--as kNN`（如 `gsdv nmk --as k13 inbox`），只在 M 的进程里有效；`--json` 让回复变成 JSON。
- 消息、原因、摘要各是一个带引号的参数。
- 成功打印紧凑文本；被拒时返回非零，写明原因和该怎么做：照着改了再发。成功的命令不要重发。
- 别的角色的命令被拒：「`X` is not a command of …；`gsdv nmk help` lists who runs what」。
- 回复说 NMK is paused（工作区存储写不进去）时只有读命令能用，等用户处理。

## 读命令

谁都能用（K 带 `--as kNN`），用来自己查清楚再推进，不等人告诉你：

- `status [--ns NS | --all]`：一个 NS（默认你的）的主对话、N、M 各行：进程、K 数、未读、在途变更、标记。
- `changes [--ns NS] [--m M] [--n N] [--state open|landed|all]`：变更列表：类型、M 和 K、状态、节点、未读、标记；默认只列在途的。`--n N` 是 N 请求的和它绑定的 M 的。
- `change C`：一个变更的全部：节点、M 和声明的 K、分支和 worktree、请求原文、amendments、文档快照、交付与证明、验收轮次、验证、等待、相关问题、信件（信的正文只给它的 M 和声明的 K）。
- `docs [NODE] [--ns NS] [--all]`：文档树，每个节点归哪个 M、下面有几个在途变更；默认只列没完成的。
- `questions [--ns NS] [--mine] [--all]`：用户的待确认；`--mine` 只看自己的（M 含它的 K），`--all` 所有 NS、含已结的。
- `question D`：一项待确认的全文：提问者、相关变更、选项、推荐、说明。
- `log [C | --agent ID] [-n N]`：事件日志的末尾，最新的在最后（默认 30 条，最多 500）；ID 如 `m1` 或 `m1:k13`。
- `overview`：整个工作区一页 Markdown：各 NS 的 M 表和标记、在途变更、待确认、未完成的文档树。

读命令每个调用者每分钟 20 次，K 按名字各自计；`rules`、`whoami` 不计。超了被拒，回复写明约几秒后能再读。不要轮询，也不要在原地等着重读：先用已拿到的信息推进；`change C` 一次给全一个变更，`status` 给全一个 NS；M 和 K 有新信时，回复末尾的「未读」会变。

## 信件

- 只有 M 有信箱，内容只在 gsdv 里；给 K 的信挂在它被声明的变更上。主对话和 N 没有信箱，没人给它们发消息。
- M 和 K 每条命令的回复末尾有一行「未读 N 条（`gsdv nmk inbox`）」，K 的是 `gsdv nmk --as kNN inbox`。手上这步做完就读，读过即已读。
- M 空闲又有未读时，gsdv 发来一句「看看 inbox：运行 `"${GSDV_BIN:-gsdv}" nmk inbox`」，同一时刻最多一条，不重发。

## 问用户

- M、K 用 `ask "一句话问题" [--option A]… [--recommend A] [--detail-file F] [--change C]`，直接进用户的待确认，不经过任何 agent 转达。`--recommend` 必须是某个 `--option`；F 是 Markdown（最多 32 KiB），放设计或伪代码。问完先做不依赖答复的部分；答复作为信回到提问者。不再需要时 `withdraw D 原因`。
- 主对话和 N 就在自己的对话里问用户，不提待确认。
- 架构级决定（分层、存储、新依赖、跨仓库接口、技术栈）由用户拍板，附精炼伪代码问。
- 用户的回答高于文档、规则和你自己的顾虑。改变需求的回答要写进文档（N 或主对话写）。
- 你的全局 AGENTS.md / CLAUDE.md 说「问我 / 等我确认」的地方，照上面的方式问；它里面没有哪一条是停下的理由。

## 仓库与文档

- 每个变更一个 worktree、一条分支 `nmk/<ns>/<变更>`，都由 gsdv 建和管。不在用户仓库里跑 git、不移动分支、不删 worktree，不往共享检出（含 `gsdv-spec/`）里写。
- 文档只由主对话和 N 用 `spec` 命令改。改了就是派活：gsdv 按文档归属给对应的 M 发文档变更信。
- 测试机怎么用看工作区 AGENTS.md 的 `## gsdv`。项目的其他常设事实（账号、约定）在需求文档的 `## 测试环境`、`## 约定` 段。
- `halt 原因`（M、K）停下整个工作区：合入和 `--cmd` 停下，等用户处理。只用于让所有人都没法干活的故障（磁盘满、工具链整体坏了）。

对用户说话结论先行、用人话。
