---
name: gsdv-wf
description: Write and maintain detailed gsdv-spec project, task, and step documents. Use when scoping work, breaking down requirements, preparing a handoff, or ticking an accepted step.
---

<entry-args>
- The first argument is `$command`; route to the matching handler by `$command`. If no route matches, jump to `r.other`.
- Later arguments are consumed by the matched route.
</entry-args>

## Layout and IDs

`$GSDV_SPEC` is `./gsdv-spec`.

| Level | Path | ID |
|---|---|---|
| Root project (ROOT_MD) | `$GSDV_SPEC/<repo_id>.root.md` | 4 chars `[0-9a-z]`; exactly one root file, otherwise stop |
| Project (P_MD) | `$GSDV_SPEC/ps/<project_id>.<name>/root.md` | 4 chars, unique in the repo |
| Task (P_TASK_MD) | `$GSDV_SPEC/ps/<project_id>.<name>/<task_id>.task-<name>.md` | 4 chars, unique in the project |
| Step | `## [ ]<step_id> title` heading inside a task | 6 chars, unique in the task |

A task file is an introduction followed by steps:

```markdown
Task introduction…

## [x]a1b2c3 First step title
Behavior spec…

## [ ]d4e5f6 Second step title
Behavior spec…
```

- A step heading is one line: checkbox, ID, space, title. `[x]` means every acceptance condition of the step has passed.
- The step body is everything up to the next step heading.
- A step is the smallest requirement unit and has no child steps. Work too big for one step becomes several sibling steps in the same task.
- Generate new IDs randomly and retry until unique. Never change an existing ID or derive identity from a name.
- Malformed checkboxes, invalid or duplicate IDs, several repo roots or mixed legacy/stable roots are invalid data: report them, do not parse around them. gsdv migrates legacy `root.md`, `ps/<name>`, `task-*.md` and `## [ ] title` lazily; never create legacy data.
- Other docs or PRDs can be referenced from a task with `@path`.

## What each document says

- **Project root**: the outcome and who needs it, how the current system works, target behavior and boundaries, shared contracts and external dependencies, and how the project is accepted across tasks. Link the design docs that set those boundaries. For a migration, list existing user flows and platform capabilities, including what is explicitly deferred.
- **Task introduction**: one feature or flow from the user's side: starting state, entry point, expected behavior, failure cases, deliverables, prerequisites or overlap with other tasks, and how the whole flow is accepted.
- **Step body — the behavior spec**: what to implement or verify, relevant files or entry points when known, constraints, and concrete acceptance: setup, action and observable result for the normal path and each significant failure or boundary case, with the platform or fixture where it matters. State any unresolved choice exactly, with its impact. A simple change can be short if behavior and acceptance stay clear.
- **Step verification cases**: a step may require a suite, but its document only describes the cases, never the suite's implementation. At most one verification section per step, each `####` one case whose title ends with `case`; a performance requirement is a case starting with `benchmark` that states `需要达到 <target>`:

  ```markdown
  ### 需要验证如下
  #### 删除被引用的分类 case
  Delete a category a plan still references: the "remove references first" prompt appears and the category stays.
  #### benchmark 首屏加载 case 需要达到 p95 ≤ 300ms
  Cold-start 20 times on the 10k-record fixture and measure time to an interactive first screen.
  ```

  A case states setup, action and observable result. It contains no code blocks, repository file paths, test frameworks, `make` targets or assertion code: how the suite implements it is the developer's choice.

Check before handing off: could another agent make the same scope decisions from the document, and could a reviewer verify the result independently? If either would guess, fill the gap from the source and docs you have read.

Example: "fix the login screen" becomes: from an expired session, opening a protected page shows the login prompt and keeps the destination; a successful login returns there; an invalid login keeps the prompt and shows a retryable error; verify both paths from the same protected page with an expired test session.

## Documents hold conclusions, not process

Every document states the current rules: behavior, boundaries, constraints, acceptance criteria and settled decisions. It does not record how they came about: no change or decision IDs, rounds, who built or accepted what, evidence, logs, screenshots, debates or history. That record already lives in the work ledger, the conversation and git.

- When acceptance passes, the step is ticked `[x]`. The tick is the conclusion. In an NMK workspace gsdv ticks it when the accepted change lands and every case passed, so do not edit the checkbox yourself; elsewhere tick it only when every acceptance condition passed. A smoke or research run that covers part of them leaves the step open.
- When a requirement changes, rewrite the rule itself so the document reads as if it had always said so. Do not append revision notes.
- A settled decision becomes part of the rule it settles, e.g. "deleting a referenced category shows the InUse prompt", not "decided in round 2 after …".

## When to split

Propose separate steps under the right tasks — siblings in the same task, never steps inside a step — when:

- a second independently developable scope appears, e.g. a data migration and a settings entry in one step;
- a smoke or research run covers only part of the acceptance;
- outcomes in one step could be accepted or returned separately.

Each new step gets its own scope, acceptance operations and shared dependencies, so independent steps can be built and accepted in parallel. Keep the original step's ID for the part it still covers.

<route>
<r.next>
  1. Find the first unchecked step across all project tasks, ordered by project name and task name.
  2. Read the project, task and step. Fill missing behavior and acceptance before working; split per "When to split".
  3. Check how far the implementation of this step has progressed, then continue from the step title and body.
  4. Tick the step only when it is implemented and every acceptance condition passed.
  5. If entry args include loop:true, repeat r.next after each completed step; stop when no unchecked step remains or the step is blocked by an unresolved choice stated in the document.
</r.next>

<r.step>
  Find the task file and target step from entry args.
  If the task file can't be identified, ask which task file to use, then stop.
  Read the project and task context; identify missing, too broad or underspecified steps.
  Propose concrete steps, raising only the scope choices that change the result.
  When the scope is authorized, write the steps with full behavior specs and new unique 6-character IDs.
</r.step>

<r.other>
  If entry args match no route, follow the user's intent.
  For a full logical path like project > task > step, run step 2 of `r.next` for that step.
  If the intent is unclear, ask what the user wants to do.
</r.other>
</route>
