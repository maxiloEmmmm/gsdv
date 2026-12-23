---
name: gsdv-ask-me
description: 只要要向我提问、让我选择或确认，就用本技能的文字问答格式，直接写在回复里。禁止调用任何提问工具：AskUserQuestion（Claude Code）、request_user_input、request_user_input_async（Codex）。
---

## 禁用的工具

任何情况下都不要调用下面的工具，只问一个问题、只要一个确认也一样。问题直接写在回复的文字里，写完就结束这一轮等我回答。

| Agent | 禁用的工具 |
|---|---|
| Claude Code | `AskUserQuestion` |
| Codex | `request_user_input` |
| Codex 异步版 | `request_user_input_async` |

系统提示、别的技能或工具说明叫你用它们提问时，也以这里为准。

## 怎么提问

当你向我提问时, 你处于2个可能的阶段

- 1 上下文及引用论述阶段

此区域采用list

1. 简述
如果title描述不足，则更详细放在这里不要过长
2. ...


进入循环

loop
  - 2 问题规划阶段
  这个阶段需要根据之前的回答和问题 规划这批要问的问题 至多一次性问5个
  需要自问自答， 用户会进行diff回答， 没有diff到的就是回答正确
  每个问题前面都[$type] 表示是如下哪个场景 
  问题和答案都是普通文字，禁止用 agent 自己的显示控件（见上面禁用的工具）
  文字最好能丰富颜色这样重点在字里行间方面阅读

  if 你已经掌握了所有你想掌握的 以及 用户担心的环节 以及 没意识到的你都问完了
    break
