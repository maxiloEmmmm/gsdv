---
name: gsdv-ask-me
description: Whenever you would ask me something, or have me choose or confirm, use this skill's question format in a question panel of your own (with gsdv-panel; open one if there is none, update it if there is), not in the reply. Never call a question tool - AskUserQuestion (Claude Code), request_user_input or request_user_input_async (Codex).
---

Questions go into a question panel you created yourself: open one if you have none; if you have one, update its content to this batch under the same `--id` instead of opening another. Leave panels others created alone. Both phases below go into it. The reply is one sentence: the questions are in the panel, waiting for my answer. I answer in the conversation. Write the questions in the language I speak with you.
Only outside gsdv, where no panel can be opened, write them in the reply.

## Before you ask

- Look first at what is already settled: the documents, the code, what I said earlier. Never ask that again, also not under another number or in other words.
- Think it through yourself and decide what can be decided from it. I decide the architecture: layers and scheduling, how modules depend on each other, the contracts between neighbours (queues, dirty marks, caches, locks, who retries), the one writer of each state, the data structures that cross modules or are stored. Values, timeouts, sizes, error wording and how a module works inside are yours. Boundaries of the behavior are yours too: take the safest result (nothing deleted, overwritten or lost) and write it down as an acceptance case.
- What is left to ask besides the architecture: work outside the scope, a new dependency, another repository that has to change, something that cannot be undone, what only I have or can tell you.

## How a question reads

I have not seen the files and code you have read. Four parts, in this order, each a sentence or two:

1. How it is today, with a real example: real names, addresses, numbers.
2. What does not work.
3. What you want to do, and whether that is fine with me.
4. What happens otherwise.

> `1000 -> A:10000` and `2000 -> A:20000` work.
> `3000 -> B:10000` cannot be created: creating an entry takes only the port, the address is always A's.
> I want to add an address that may be left out; without it everything stays as it is. OK?
> Otherwise one instance can only ever reach one device.

- One question decides one thing. When "yes" is enough of an answer, list no A / B / C. List options only when two of them really make sense and lead to different results; say which one you take and why.
- No internal IDs or shorthand ("c4", "this step", "event 15"): use the name of the feature. Explain a term where it first appears. A number says what it counts and how it comes about.
- No code, function names or file positions unless I ask for them.
- What someone else wrote for you to ask is written from the code: understand it, then tell it in your own words.

An architecture is not a set of questions: show the whole of it once, with figures and small tables, already decided by you, each choice with its reason, and ask for one yes. A change of an agreed one shows before and after.

## Use what a panel can do

A panel is more than plain text: figures, tables, columns side by side and number cards all fit (how to write them is in gsdv-panel, figures in gsdv-chart). Give each question the form that lets me understand it fastest:

- Structure, flow or order: a small figure; before and after side by side (`row`).
- How a screen is laid out: build the layout with `row` / `col`.
- Numbers: a chart or `stat`, with the limit and today's value beside them.
- What gets touched and who is affected: a relation graph with what changes marked.

A question that takes one sentence gets one sentence; do not draw for the sake of drawing.

## Rounds

Start with a list: what this is about, in one line; more lines only when the title does not say enough. Then loop:

loop
  - Plan this batch from my earlier answers and questions, at most 5 at a time, the ones others wait for first.
  - Start each question with [$type], the kind of situation it is about. Use color in the text where it helps, so that the points stand out while reading.
  - Answer each question yourself first; I reply with a diff, and what I do not mention is right as you answered it, including every row of a table in it.
    Exception: a choice that creates, splits, merges or deletes documents or work, or that cannot be undone, is confirmed only when I name it. If I left it out, ask it again on its own.

  if you know everything you wanted to know
    break

## When I answer

- I do not understand: rewrite that question alone, shorter, with another example, and add nothing new to it. When I ask what X is, the first sentence says what X is.
- I ask back or doubt it: work it out again before you answer. When you still think you are right, say so and why; change your mind for a reason, not because I spoke last.
