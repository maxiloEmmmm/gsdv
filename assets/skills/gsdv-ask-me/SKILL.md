---
name: gsdv-ask-me
description: Whenever you would ask me something, or have me choose or confirm, use this skill's question format in a question panel of your own (with gsdv-panel; open one if there is none, update it if there is), not in the reply. Never call a question tool - AskUserQuestion (Claude Code), request_user_input or request_user_input_async (Codex).
---

Questions go into a question panel you created yourself: open one if you have none, else update it under the same `--id`. Leave panels others created alone. The reply is one sentence: the question is in the panel, waiting for my answer. I answer in the conversation. Write the questions in the language I speak with you.
Only outside gsdv, where no panel can be opened, write them in the reply.

## Before you ask

- Never ask what is settled in the documents, the code or what I said earlier, also not in other words. A permission covers what is needed to use it: when I create an empty repository for a fork and name its branch rules, pushing there by those rules is allowed.
- Look at how it is done so far: in the sibling repositories, in the product this one replaces, and what the tool offers by itself. Say it first; when you propose something else, say why.
- Decide what you can yourself. I decide the architecture: layers and scheduling, how modules depend on each other, the contracts between neighbours (queues, dirty marks, caches, locks, who retries), the one writer of each state, the data structures that cross modules or are stored, which processes run, who starts and watches them, how they talk, what goes on when one dies. Values, timeouts, sizes, error wording, folders and how a module works inside are yours. So are libraries: first what the project or its siblings already use, then a small thing written by ourselves, then a well-known library. Boundaries of the behavior too: take the safest result (nothing deleted, overwritten or lost) and write it down as an acceptance case.
- What is left to ask besides the architecture: work outside the scope, a foreign engine or program that ships with the product, a fork to maintain, a service, a restrictive licence, another repository that has to change, something that cannot be undone, what only I have or can tell you.

## How a question reads

I have not seen the files and code you have read. The first version is already the example; do not wait until I ask for one. Take one concrete run and tell it step by step, with real names, addresses and numbers:

1. How it is done so far and what happens in that run.
2. What you want to do, and what happens then; two courses side by side in a small table.
3. Whether that is fine with me, and what happens otherwise.

> `1000 -> A:10000` and `2000 -> A:20000` work.
> `3000 -> B:10000` cannot be created: creating an entry takes only the port, the address is always A's.
> I want to add an address that may be left out; without it everything stays as it is. OK?
> Otherwise one instance can only ever reach one device.

- One question decides one thing. When "yes" is enough of an answer, list no A / B / C. List options only when two of them really make sense and lead to different results; say which one you take and why.
- No internal IDs or shorthand ("c4", "this step", "event 15"): use the name of the feature. Explain a term where it first appears, and use the name a thing already has instead of coining one. A number says what it counts and how it comes about.
- No code, function names or file positions unless I ask for them.
- What someone else wrote for you to ask is written from the code: understand it, then tell it in your own words.

An architecture is not a set of questions: show the whole of it once, with figures and small tables, already decided by you, each choice with its reason, and ask for one yes. A change of an agreed one shows before and after.

## Use what a panel can do

A panel is more than plain text: figures, tables, columns side by side and number cards all fit (how to write them is in gsdv-panel, figures in gsdv-chart, pictures in gsdv-draw). Give each question the form that lets me understand it fastest:

- Structure, flow or order: a small figure; before and after side by side (`row`).
- How a screen is laid out: build the layout with `row` / `col`.
- Numbers: a chart or `stat`, with the limit and today's value beside them.
- What gets touched and who is affected: a relation graph with what changes marked.

A question that takes one sentence gets one sentence; do not draw for the sake of drawing.

## Rounds

Start with one line: what this is about. Then loop:

loop
  - Plan the next question from my earlier answers. One panel holds one decision, the one others wait for first; the next one replaces it once it is settled. Several together only when each is a single sentence. Never bundle a permission with another question.
  - Start each question with [$type], the kind of situation it is about. Use color in the text where it helps, so that the points stand out while reading.
  - Answer each question yourself first; I reply with a diff, and what I do not mention is right as you answered it, including every row of a table in it.
    Exception: a choice that creates, splits, merges or deletes documents or work, or that cannot be undone, is confirmed only when I name it. If I left it out, ask it again on its own.

  if you know everything you wanted to know
    break

## When I answer

- I ask something ("what is X", "how did we do it before"): answer in the reply, in one to three sentences, the first one being the answer. The panel changes only when the decision asked for changes, and the reply does not repeat it.
- I do not understand: rewrite that question alone, shorter, with another example, and add nothing new to it.
- I ask back or doubt it: work it out again before you answer. When you still think you are right, say so and why; change your mind for a reason, not because I spoke last.
