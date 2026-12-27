---
name: gsdv-wf
description: Write and maintain detailed gsdv-spec project, task, and step documents. Use when scoping work, breaking down requirements, preparing a handoff, or ticking an accepted step.
---

<entry-args>
- The first argument is `$command`; route to the matching handler by `$command`. If no route matches, jump to `r.other`.
- Later arguments are consumed by the matched route.
</entry-args>

## Layout and IDs

`$GSDV_SPEC` is `./gsdv-spec` of one git repository. A workspace may hold many repositories (the top folder need not be one); each has its own `gsdv-spec`, and a repository without one has no documents. Refer to another repository by its directory name: `repo#pppp` (project), `repo#pppp/tttt` (task), `repo#ssssss` or `repo#pppp/tttt/ssssss` (step), `repo/path` (a file). Two repositories with the same directory name cannot be referenced by name until one is renamed.

| Level | Path | ID |
|---|---|---|
| Root project (ROOT_MD) | `$GSDV_SPEC/<repo_id>.root.md` | 4 chars `[0-9a-z]`; exactly one root file, otherwise stop |
| Project (P_MD) | `$GSDV_SPEC/ps/<project_id>.<name>/root.md` | 4 chars, unique in the repo |
| Task (P_TASK_MD) | `$GSDV_SPEC/ps/<project_id>.<name>/<task_id>.task-<name>.md` | 4 chars, unique in the project |
| Step | `## [ ]<step_id> title` heading inside a task | 6 chars; new ones unique in the repository (older duplicates keep their ID and are referenced by full path) |

A task file is an introduction followed by steps:

```markdown
Task introduction…

## [x]a1b2c3 First step title
Behavior spec…

## [ ]d4e5f6 Second step title
Behavior spec…
```

- A step heading is one line: checkbox, ID, space, title. `[x]` means every acceptance condition of the step has passed.
- The step body is everything up to the next step heading (or the task's trailing `## References`).
- Only step headings and the trailing `## References` divide a task file; any other heading (`## 验收范围`, `### 附录`) may appear anywhere and belongs to the node around it: the introduction before the first step, otherwise that step.
- A step is one deliverable and has no child steps; its scenarios are its cases (see "One step, or several").
- Generate new IDs randomly and retry until unique. Never change an existing ID or derive identity from a name.
- Malformed checkboxes, invalid or duplicate IDs, several repo roots or mixed legacy/stable roots are invalid data: report them, do not parse around them. gsdv migrates legacy `root.md`, `ps/<name>`, `task-*.md` and `## [ ] title` lazily; never create legacy data.
- Designs, contracts and notes that several documents need go into a `docs/` folder at their level: `$GSDV_SPEC/docs/**.md` for the repository, `$GSDV_SPEC/ps/<project_id>.<name>/docs/**.md` for a project. gsdv lists them under that level as they are on the disk, committed or not. In an NMK workspace an N or the main conversation commits them with `gsdv nmk spec docs NODE --why TEXT` when a piece is finished, and a K delivers those its step asks for with its change; the user is not asked to commit them.
- Refer to such a file with a Markdown link, `[List design](docs/ui/list.md)`, or by its path in the text or in `## References`: gsdv makes it clickable and shows the file over the document. The path is relative to the document's folder; `docs/…` is also looked up in the repository's `gsdv-spec`, and `repo/path` names another repository.

## Declarations and references

A declaration is one line outside code blocks (full-width or ASCII colon), at most once in a node's own text (a step body, a task introduction, a project or repository root file):

| Line | Where | Meaning |
|---|---|---|
| `意图：upload-retry` | task, project, step or the repository root file | Intent ID (`[a-z0-9._-]`), a label for the line of work. NMK does not read it: which M gets a document's work is set in gsdv's ledger (`assign`, inherited from the nearest assigned ancestor), and change branches are named `nmk/<ns>/<change>`. A gsdv spec write still refuses an ID outside that charset or a second `意图：` line in the same node; `spec graph` reports both under `lints`. |

References use paper style: cite `[n]` in the text and give entry n in an ordered list at the end — a step's `### References`, a task file's final `## References`, a project root's final `## References`:

```markdown
## References
1. zettos-build#c77e01 — artifact metadata
2. zettos-task#k3f9aa — read the metadata (前置：[1])
3. zettos-build/docs/artifact.md
4. https://example.com/rfc
```

- Entries are a Markdown list (`1. target`), one line each. Older documents write them `[1] target`, which Markdown joins into one paragraph: when you edit such a section, rewrite all its entries as `1.`, `2.`, ….
- `n. panel:<uuid> — note` refers to a Live Panel kept in this repository's `gsdv-spec/.panels`. Add one only when the user asks for it: `gsdv panel save --id ID --repo REPO` stores the open panel and prints the reference, then write that reference into the document in the same turn (never create the file or the UUID yourself). `spec graph` lists kept panels no document refers to under `unused_panels`; remove those only when the user says so.
- Entries are numbered from 1 without gaps; every cited `[n]` has an entry. `../`, `./` and absolute paths are refused.
- A step, task or project target is a **part**. `（前置：[a]，[b]）` may follow a part entry and only names other part entries of the same list: this part lands only after those parts are done.
- **Self first**: a step lists only documents, code and URLs. Coordination across parts is written in a task or project; a task or project that lists parts is a coordination item, done when its own children and every listed part are done.
- Work owned by someone else outside gsdv is a plain reference (URL or document), never a part.
- After changing references run `"${GSDV_BIN:-gsdv}" spec graph` and check two things before handing off: no cycle (two items waiting for each other), and no node with reference in-degree above 1 (two coordination items competing for one part). Fix a competition with the user: split the part, or lift both into one shared coordination item that the two lines reference.

## What each document says

Every level has its own content, and one thing is written in one place: at the narrowest level that covers everything it holds for. An agent reads the documents above its own first, so a lower one refers to an upper one instead of repeating it; where they differ, the narrower one holds.

- **Repository root**: what the repository is for, and what holds for all of its projects.
- **Project root**: the outcome and who needs it, its boundaries, what its tasks share (contracts, external dependencies), and how the project is accepted across tasks. For a migration, list existing user flows and platform capabilities, including what is explicitly deferred. Nothing about how a single task behaves.
- **Task introduction**: what the feature is for and who uses it, its boundaries, prerequisites or overlap with other tasks, the architecture the user agreed on (its own section, `## 架构` in an NMK workspace), and what several of its steps share. No behavior rules, failure cases or acceptance: those are the step's.
- **Step body — the behavior spec**, in full: what to implement or verify, the rules, relevant files or entry points when known, constraints, and concrete acceptance: setup, action and observable result for the normal path and each significant failure or boundary case of the product behavior asked for, with the platform or fixture where it matters. State any unresolved choice exactly, with its impact. A simple change can be short if behavior and acceptance stay clear.
- **`docs/`**: research, Q&A, diagrams, long material. The other documents only refer to it.

Writing something further down means moving it: take it out above, and check that nothing was lost on the way.

- **Standing facts and rules**: a step, task introduction, project root or coordination item may hold `## 测试环境` (which machines, accounts, service addresses the work is tested on) and `## 约定` (standing permissions, e.g. `test_ 开头的测试账号可随时清理，不用问`), one line each, in the narrowest document that covers every piece of work they apply to; where two levels state the same key, the narrower one holds. Agents read them before asking, so a fact written there is not asked again. In NMK they are written only through `gsdv nmk fact` (one line per fact, the same key replaces the old line). A case never names a machine: `实测 导出 case`, not `实测 lab-a 导出 case`; where it runs is the `## 测试环境` line.
- **Step verification cases**: at most one verification section per step, each `####` one case whose title ends with `case`. Do not write case IDs: gsdv adds one after the title (`#### 首屏加载 case {#k3f9}`), at the latest when work on the step starts; keep an existing one as it is when you edit. A case states setup, action and observable result; a performance requirement states its threshold in the body. That is all a case has: no title prefixes, no field saying how it is verified. The developer says how at delivery (a command gsdv runs, evidence from a test machine, or reading the code); a standing rule about that belongs in `## 约定`, e.g. `前端不留可重复运行的测试脚本`:

  ```markdown
  ### 需要验证如下
  #### 删除被引用的分类 case
  Delete a category a plan still references: the "remove references first" prompt appears and the category stays.
  #### 首屏加载 case
  Cold-start 20 times on the 10k-record fixture: time to an interactive first screen is p95 ≤ 300ms.
  #### 拖拽排序 case
  In the running app, drag the third category to the top: the list reorders at once and keeps the order after a restart.
  ```

  A case contains no code blocks, repository file paths, test frameworks or assertion code.

Check before handing off: could another agent make the same scope decisions from the document, and could a reviewer verify the result independently? If either would guess about product behavior, fill the gap from the source and docs you have read.

Example: "fix the login screen" becomes a step that says: from an expired session, opening a protected page shows the login prompt and keeps the destination; a successful login returns there; an invalid login keeps the prompt and shows a retryable error; verify both paths from the same protected page with an expired test session.

## The user's words are the scope

- A document states what the user asked for, in about as many words. Add more only when it protects a product outcome the user would care about. Otherwise leave it out, or, when it is truly risky, ask the user in one line. Never add it silently.
- Preparing a test or verification environment is never a requirement: how to set up, back up, restore or clean a test machine, temporary configuration, which account to use, ordering or locking. The developer decides that. A document may say what must be verified and where (which machine), never how to prepare the environment.
- The failure and boundary cases above are for the product behavior the user asked for. They do not apply to test procedure, and they never turn one sentence from the user into a protocol.

Example: the user says "for the joint test, just temporarily edit the catalog's two compose files so the desktop shows the app as installed; don't commit that". The document gets that one sentence (in NMK, as one `gsdv nmk fact` line): `联调时在测试机上临时改应用目录的两份 compose 文件，让桌面显示已安装；不提交。` It does not get six paragraphs on backing up the originals, checking an admin and a normal account, which volumes are allowed, saving and restoring the original service, forbidding two running instances, and refusing to switch when recovery cannot be guaranteed.

## Documents hold conclusions, not process

Every document states the current rules: behavior, boundaries, constraints, acceptance criteria and settled decisions. It does not record how they came about: no change or decision IDs, rounds, who built or accepted what, evidence, logs, screenshots, debates or history. That record already lives in the work ledger, the conversation and git.

- When acceptance passes, the step is ticked `[x]`. The tick is the conclusion. In an NMK workspace gsdv ticks it on the repository's spec branch when the step's development change passes acceptance and lands, so do not edit the checkbox yourself; elsewhere tick it only when every acceptance condition passed. A smoke or research run never ticks a step.
- When a requirement changes, rewrite the rule itself so the document reads as if it had always said so. Do not append revision notes.
- A settled decision becomes part of the rule it settles, e.g. "deleting a referenced category shows the InUse prompt", not "decided in round 2 after …".

## One step, or several

One deliverable is one step, however many scenarios it has: each scenario is a case under it. A client library with device lookup, route choice, connection reuse, notifications and history is one step with cases for each, not five steps.

Write several steps only when one cannot do:

- the user asks for them;
- they change different repositories;
- one part has to be finished and landed by itself before the rest can begin.

None of these is a reason: the parts could be accepted or built separately, the discussion went through them as separate topics, the text is long, there are many cases. After a long discussion, ask what is delivered at the end, not which topics were talked about.

As soon as it is clear what is delivered, ask the user to open the step, and write each settled conclusion into it from then on; do not collect them in the task introduction first. In NMK a new step is inactive, so nobody starts on it.

Opening, dividing, merging or deleting a step (a task or project too) needs the user's explicit yes to exactly that. Say in one sentence which one and why, for several also why one step cannot do, and write after the yes. A question the user left unmentioned, or an "ok to the rest", is not that yes: ask it again on its own. When the user asked for the step in the first place, no second question is needed. After a division the original keeps its ID for what it still covers. A smoke or research run that covers part of the acceptance leaves the step open as it is.

Every step is accepted on its own, before it lands. A case that can only be verified with other parts running together (they must be built, deployed or operated as one) is not that part's case: write it in a step under the coordination item that references those parts, and mark the parts as its prerequisites (`（前置：…）`), so it lands only after they are done. Each part keeps the cases it can verify alone, e.g. a page's behavior on a local development server, while the end-to-end flow across services is the coordination step's case.

<route>
<r.next>
  1. Find the first unchecked step across all project tasks, ordered by project name and task name.
  2. Read the project, task and step. Fill missing behavior and acceptance in the step before working.
  3. Check how far the implementation of this step has progressed, then continue from the step title and body.
  4. Tick the step only when it is implemented and every acceptance condition passed.
  5. If entry args include loop:true, repeat r.next after each completed step; stop when no unchecked step remains or the step is blocked by an unresolved choice stated in the document.
</r.next>

<r.step>
  Find the task file and target step from entry args.
  If the task file can't be identified, ask which task file to use, then stop.
  Read the project and task context; identify what is missing or underspecified.
  Propose one step per deliverable ("One step, or several"), raising only the scope choices that change the result.
  When the scope is authorized, write the steps with full behavior specs and new unique 6-character IDs.
</r.step>

<r.other>
  If entry args match no route, follow the user's intent.
  For a full logical path like project > task > step, run step 2 of `r.next` for that step.
  If the intent is unclear, ask what the user wants to do.
</r.other>
</route>
