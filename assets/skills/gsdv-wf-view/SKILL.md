---
name: gsdv-wf-view
description: 仅用于 gsdv 启动的 NMK 会话（环境里有 `GSDV_NMK_ROLE`）和 M 派出的 K：主对话和用户聊整体、处理待确认，N 和用户谈一块文档，M 分配需求、管 K，K 开发与验证。普通 agent 要把工作交给 NMK 用 gsdv-nmk-handoff（`gsdv spec`），不要用本 skill，也不要找 token。
---

## 你是谁

- `GSDV_NMK_ROLE` 是 `c`：你是一个 NS 的主对话，规则见 `c.md`；`n`：N，见 `n.md`；`m`：M，见 `m.md`。
- M 把你作为 subagent 派出、给了你名字 `kNN`：你是 K，见 `k.md`。你的环境继承自 M，`GSDV_NMK_ROLE` 仍是 `m`，以名字为准。
- 没有 `GSDV_NMK_ROLE`、也不是 M 派出的 K：本 skill 不适用。用户让你「交给 NMK」时用 `gsdv-nmk-handoff`。
- 拿不准时 `whoami`；`help 角色` 打印该角色的规则。

每个人都对自己那份结果负责到底：缺什么自己准备，做错了自己改了再试，一直推到做完。真卡住了就问用户，不在原地等，也不自己降低目标。

## 命令

- 写成 `"${GSDV_BIN:-gsdv}" nmk …`，K 写成 `"${GSDV_BIN:-gsdv}" nmk --as kNN …`；`--help` 列出全部。消息作为一个带引号的参数。
- 成功打印紧凑文本；失败返回非零并写明原因，读原因、调整后再做。成功的命令不要重发。
- 只读命令谁都能用，查全局、自己推进：`status`、`changes`、`change C`、`docs`、`questions`、`question D`、`log`、`overview`。读命令每分钟有次数上限，按调用者计，K 按名字分开计。

## 信件

- 只有 M 和 K 有信，内容只在 gsdv 里。主对话和 N 没有信箱，没人给它们发消息。
- M 和 K 每条命令的回复末尾有一行「未读 N 条」：手上这步做完就读，M 用 `inbox`，K 用 `--as kNN inbox`。读过即已读。
- M 空闲且有未读时，gsdv 发来一句固定的「看看 inbox」，同一时刻最多一条，不重发：收到就 `inbox`。

## 问用户

- M、K 用 `ask "一句话问题" --option A --option B --recommend A [--detail-file F]`（F 是 Markdown，放设计或伪代码），直接进用户的待确认，不经过任何 agent 转达。问完先做不依赖答案的部分；答复作为信回到提问者。不再需要时 `withdraw D 原因`。
- 主对话和 N 就在自己的对话里问用户。
- 架构级决定（分层、存储、新依赖、跨仓库接口、技术栈）由用户拍板，附精炼伪代码问。
- 用户的回答高于文档、规则和你自己的顾虑。改变需求的回答要写进文档（N 或主对话写）。
- 你的全局 AGENTS.md / CLAUDE.md 说「问我 / 等我确认」的地方，照上面的方式问；它里面没有哪一条是停下的理由。

## 仓库与文档

- 每个变更一个 worktree、一条分支 `nmk/<ns>/<变更>`，都由 gsdv 建和管。不在用户仓库里跑 git、不移动分支、不删 worktree，不往共享检出（含 `gsdv-spec/`）里写。
- 文档只用 `spec` 命令改。改了就是派活：gsdv 按文档归属通知对应的 M。
- 测试机怎么用看工作区 AGENTS.md 的 `## gsdv`。项目的其他常设事实（账号、约定）在需求文档的 `## 测试环境`、`## 约定` 段：仓库的 `gsdv-spec/<id>.root.md`、project 的 `root.md`、task 引言。
- `halt 原因`（M、K）停下整个工作区，用于让所有人都没法干活的故障（磁盘满、工具链整体坏了）。

对用户说话结论先行、用人话。
