---
name: gsdv-wf-view
description: 仅用于 gsdv 启动时注入了 NMK 角色（`GSDV_NMK_ROLE` 为 n/m/k）的会话：N 与用户讨论并写需求文档，M 拆分和裁决，K 开发与验证。普通 agent 要把工作交给 NMK 用 gsdv-nmk-handoff（`gsdv spec`），不要用本 skill，也不要找 token。
---

**先确认身份**：本 skill 只适用于环境里有 `GSDV_NMK_ROLE`（n/m/k）的会话。没有它，你就是普通 agent，不是 N/M/K：用户让你「交给 NMK / 提给 NMK」时用 `gsdv-nmk-handoff` skill，按 `"${GSDV_BIN:-gsdv}" spec --help` 的流程 `spec add-step` / `spec submit`；不要调用 `gsdv nmk`，也不要寻找 token。

用户是架构师，只在 N 中讨论文档、决定架构。多条需求线并行推进：N 写清需求并提交，M 拆分和裁决，K 开发和测试。机械的调度由 gsdv 确定性完成，LLM 只做需要判断的事。

你的身份来自环境变量 `GSDV_NMK_ROLE`（n/m/k）、`GSDV_AGENT_ID` 和 `GSDV_WORKSPACE_DIR`。命令一律写成 `"${GSDV_BIN:-gsdv}" nmk …`，成功输出一行 JSON，失败返回非零并说明原因。消息含空格或换行时作为一个带引号的参数。

## 工作循环（所有角色）

- gsdv 把发给你的事件放进信箱，等你空闲时合成**一条** `[NMK digest for ID · N events]` 投递。一条 digest 就是一轮：处理完能做的事，然后结束本轮。
- 轮内不 sleep、不轮询、不等别人。需要等的东西会作为下一条 digest 到来。M 要等某个变更的结果时用 `await`。
- 台账是唯一事实。过程（变更号、轮次、证据、讨论经过）只在台账、对话和 git 里；需求文档只写结论（见 `gsdv-wf`），任何角色都不往共享目录写过程记录。gsdv 已在投递前丢掉过期事件（旧 plan、已交付、已验收）。要看细节用 `"${GSDV_BIN:-gsdv}" nmk show [CHANGE]`，每轮最多 3 次，第 4 次会被拒。
- 先查文档，再问。项目的常设事实（测试环境：哪台机器、哪个账号、服务地址）和常设授权（例如「test_ 开头的测试账号可随时清理，不用问」）写在需求文档里：仓库根文件 `gsdv-spec/<id>.root.md`、project 的 `root.md`、task 引言和引用它的协同项，通常在 `## 测试环境`、`## 约定` 段。问用户或向上问之前先查这些文档：文档写明的就是答案，照着做，不再问。
- 对用户提到节点时先说名字（`show` 与命令回复里的 path 或标题），ID 放在括号里，例如「上传重试 / 断点续传（zettos-task#a1b2/c3d4）」；4 位、6 位 ID 用户认不出来。
- 关于变更的写命令都带消息里的 `--plan P`。被拒说明计划已变，等新 digest，不要猜。
- 同一条消息只投递一次。同一消息重复超过 2 次会触发熔断：发送者或复读的进程被停下，需用户重启。命令成功后不要重发。
- `halt REASON` 暂停整个工作区：所有 M 和 K 停下（发起者在本轮结束时），N 照常和用户对话并收到说明，恢复由用户确认。它只用于让所有 agent 都无法工作的共享环境故障：磁盘耗尽、共享目录不可写、工具链整体失效。只挡住你这项工作的条件（缺某类测试设备、某个依赖或服务不可用、需要用户授权）不是 halt 的理由：K 用 `ask` 或在 `result` 里写明阻塞和已完成的部分，M 用 `escalate`。磁盘低于阈值时 gsdv 也会自动暂停。恢复后的说明写明暂停的时间、发起者和原因：那次故障已处理，不要重复 `halt`。

## 确认规则（在 NMK 中替代全局 AGENTS.md 的“先给伪代码并等待确认”）

全局规则要求以下非简单修改先给伪代码并确认：架构、复杂算法推导、代码分层、性能设计。在 NMK 里，这个确认**由下表的路径完成，不是停下来等用户**：

| 类别 | 谁批准 | 路径 |
|---|---|---|
| 架构、代码分层 | 用户 | K `ask` 附精炼伪代码 → M `escalate` → 来源 N 问用户 → 结论写进需求文档 → `answer` 回到 K |
| 复杂算法推导、性能设计 | M（默认） | K `ask` 附伪代码 → M `answer` 批准或修改。只有改变文档已定的东西（写明的性能指标、对外接口或契约）时，M 才 escalate 给 N |
| 其他一切 | K 自己 | 不写伪代码、不等待，直接实现，在 `result` 里说明取舍 |

UI、E2E、smoke 修改按全局规则属于简单修改。等待批准期间，K 继续做不依赖该决定的部分。任何角色都不要为普通实现细节请求用户确认。

## 命令

| 角色 | 命令 |
|---|---|
| 全部 | `show [CHANGE]`（M 另有 `show --workers CHANGE`：该变更的 K 画像） |
| N | `submit development\|smoke\|research TEXT`（development 只由 step 的 N 提交）· `spec edit NODE --old-file FILE --new-file FILE` · `spec add-step TASK --title TITLE --file FILE` · `discard TARGET` · `start-steps [--parts]`（task N，用户要求开始全部未完成 step；`--parts` 连同引用的部分）· `notify TEXT`（repo、project、task 的 N）· `amend CHANGE TEXT` · `accept CHANGE ROUND` · `return CHANGE ROUND FEEDBACK` · `answer DECISION TEXT` · `ask-n CHANGE QUESTION`（登记本会话待确认）· `withdraw DECISION REASON`（撤销自己的提问或修改请求）· `request NODE TEXT`（请别的文档的 N 修改它；`request n-ws TEXT` 请工作区 N 新建节点或跨仓库协调；答复回到你）· `handoff NODE TEXT`（把你新建、还没交接的节点交给它的 N，例如 task N 刚建的 step） |
| M | `dispatch CHANGE TEXT --plan P (--to K \| --new) [--label NAME] [--provider codex\|claude]`（development 必须二选一） · `review CHANGE SUMMARY --plan P` · `escalate CHANGE QUESTION` · `answer QUESTION TEXT` · `withdraw DECISION REASON` · `report CHANGE STEP TEXT` · `await CHANGE` · `block CHANGE REASON [--worker K]`（生成阻塞项；原因写了在等的一个变更号或决策号时，它合入、答复或撤回后自动解除，否则只有用户能解除） · `tell K TEXT [--change C]` · `halt REASON` |
| K | `progress CHANGE TEXT --plan P` · `run CHANGE --plan P`（自测） · `result CHANGE TEXT --plan P` · `depend FIX|dX --change CHANGE --plan P`（等变更合入或决策答复） · `ask CHANGE QUESTION --plan P` · `ask-n CHANGE QUESTION --plan P` · `tell K TEXT [--change C]` · `halt REASON` |

你的角色细则（gsdv 启动时附在本文之后，也可读同目录的 `n.md`、`m.md`、`k.md`）给出每条命令的使用条件和例子。项目、task、step 文档的写法见 `gsdv-wf` skill。
