---
name: gsdv-ask-me
description: Whenever you would ask me something, or have me choose or confirm, use this skill's question format in a question panel of your own (with gsdv-panel; open one if there is none, update it if there is), not in the reply. Never call a question tool - AskUserQuestion (Claude Code), request_user_input or request_user_input_async (Codex).
---

Questions go into a question panel you created yourself: open one if you have none; if you have one, update its content to this batch under the same `--id` instead of opening another. Leave panels others created alone. Both phases below go into it. The reply is one sentence: the questions are in the panel, waiting for my answer. I answer in the conversation. Write the questions in the language I speak with you.
Only outside gsdv, where no panel can be opened, write them in the reply.

## Use what a panel can do

A panel is more than plain text: figures, tables, columns side by side and number cards all fit (how to write them is in gsdv-panel, figures in gsdv-chart). Give each question the form that lets me understand it fastest and judge it best:

- The options differ in structure, flow or order: one small figure per option, side by side (`row`), with what choosing it leads to and what it costs under the figure; mark the one you recommend.
- How a screen is laid out: build the layouts with `row` / `col`, one per option.
- The options differ in numbers: a chart or `stat`, with the limit and today's value beside them.
- Many options compared on several points: a table, one row per option, the recommended one first.
- The question is what gets touched and who is affected: a relation graph with what changes marked.

Say enough: I have not seen the files and code you have read, so bring in the excerpts that matter, how things are today, and why it has to be settled now; state what each option leads to, and why you recommend yours. A question that takes one sentence gets one sentence; do not draw for the sake of drawing.

When you ask me, you are in one of two phases.

- 1 Context and references

This part is a list:

1. A summary; when the title does not say enough, the detail goes here, not too long
2. ...

Then loop:

loop
  - 2 Planning the questions
  Plan this batch from my earlier answers and questions, at most 5 at a time.
  Answer each question yourself first; I reply with a diff, and what I do not mention is right as you answered it.
  Exception: a choice that creates, splits, merges or deletes documents or work, or that cannot be undone, is confirmed only when I name it. If I left it out, ask it again on its own.
  Start each question with [$type], the kind of situation it is about.
  Use color in the text where it helps, so that the points stand out while reading.

  if you know everything you wanted to know, and have asked about what I worry about and what I have not noticed
    break
