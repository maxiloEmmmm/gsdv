---
name: gsdv-wf
description: Write and maintain detailed gsdv-spec project, task, and step documents. Use when scoping work, breaking down requirements, preparing a handoff, or recording acceptance.
---

<entry-args>
- The first argument is `$command`; route to the matching handler by `$command`. If no route matches, jump to `r.other`.
- Later arguments are consumed by the matched route.
</entry-args>

<desc>
This is a lightweight task management convention. The core directory `$GSDV_SPEC` is fixed as ./gsdv-spec.

**Root project: `$GSDV_SPEC`/`<repo_id>.root.md`**

`repo_id` is exactly 4 lowercase ASCII letters or digits. The root project mainly indexes the whole project overview. If exactly one valid root file does not exist, stop. It is called ROOT_MD below.

**Subproject: `$GSDV_SPEC`/ps/`<project_id>.<project_name>`/root.md**

`project_id` is exactly 4 lowercase ASCII letters or digits and is unique within the repo. Example: `$GSDV_SPEC`/ps/a1b2.some/root.md`. The file describes the core mechanism of this project. It is called P_MD below.

**Task: `<project_id>.<project_name>`/`<task_id>.task-<task_name>.md`**

`task_id` is exactly 4 lowercase ASCII letters or digits and is unique within its project. These task description Markdown files are called P_TASK_MD below.

**This Markdown layout is**

desc... about this task before first step.

## [x]a1b2c3 step1 title
Step description...

## [ ]d4e5f6 step2 title
Step description...

- Each step is a Markdown level-2 heading with a checkbox immediately followed by a stable ID: `## [ ]<step_id> title` or `## [x]<step_id> title`.
- `step_id` is exactly 6 lowercase ASCII letters or digits and is unique within its task, including nested steps.
- A step title is exactly one heading line. It may contain spaces or Chinese text, but must not contain a newline.
- The step description is the Markdown content after the step heading and before the next step heading.
- Document every new or materially changed project, task, and step using the guidance below.
- Preserve every existing repo, project, task, and step ID when editing or renaming. Never derive identity from a display name.
- When creating an item, generate a random lowercase `0-9a-z` ID of the required length and retry until it is unique in the stated scope.
- Treat malformed checkbox headings, invalid IDs, duplicate IDs, multiple repo roots, or mixed legacy/stable roots as invalid workflow data; do not silently parse around them.
- Legacy `root.md`, `ps/<name>`, `task-*.md`, and `## [ ] title` data is migrated lazily by GSDV when opened. Do not create new legacy-format data.

<some/docs>
some docs or prd can @ref in `*.task-*.md`
</some/docs>

</desc>

## Write enough detail to hand off the work

Read the matching product docs, source, and existing workflow items before writing. Refer to the paths and flows you verified. Separate confirmed behavior, proposed behavior, and unresolved choices. Recheck upstream scope and keep established IDs when expanding old documents.

- **Project root** explains the outcome and who needs it, how the existing system works, the target behavior and boundaries, shared contracts and external dependencies, and how the project will be accepted across its tasks. Link any source docs or decisions that define those boundaries. For a migration, account for existing user flows and platform capabilities, including what has been explicitly deferred.
- **Task introduction** describes one feature or flow from the user's perspective. Include the starting state, entry point, expected behavior and failure cases, the deliverables, prerequisites or overlap with other tasks, and how the whole flow will be accepted. Supply this context before the first step so each step can focus on its own outcome.
- **Step body** explains what to implement or verify, the relevant files or entry points when known, behavior and constraints, and concrete acceptance. Specify the setup, action, and observable result for the normal path and any significant failure or boundary case. Name the platform or fixture where it matters. When a decision is unresolved, state the exact choice and its impact. Record evidence when marking a step complete.

Before submitting or implementing, check whether another agent could make the same scope decisions from the document and whether a reviewer could independently verify the result. If either would need to guess, fill in the gap using the available evidence. If one step bundles outcomes that can be accepted or returned separately, propose separate steps under the right tasks. A simple change can be brief when its behavior and acceptance are still clear.

For example, expand “fix the login screen” into the affected flow. From an expired session, opening a protected page should show the login prompt and preserve the original destination. A successful login returns the user there. An invalid login keeps the prompt active and shows a retryable error. Verify both paths from the same protected page with an expired test session.

<route>
<r.next>
  1. find the first unchecked step across all project tasks, ordered by project name and task name.
  2. Read the project, task and step. Fill missing implementation and acceptance details before working. Propose a split if the scope is too broad, and discuss only open choices that materially change the result.
  3. check the current implementation progress of this step, then continue implementing it based on the step title and step description.
  4. mark the step as complete only when the implementation is actually finished and no known blocker remains. If the work is partial, blocked, or needs user confirmation, do not mark it complete.
  5. if entry args include loop:true
     repeat r.next after each completed step
     stop when no unchecked step remains, work is blocked, or user confirmation is needed
</r.next>

<r.step>
  find the project task file and target step from entry args
  if the task file can't be identified
    ask user which task file to use, then stop
  read the project and task context, then identify missing steps and underspecified existing steps
  if the steps are missing, too broad, or underspecified
    propose concrete changes and highlight any scope decision requiring user input
    when the user has authorized the scope, write the steps with detailed bodies and unique 6-character IDs for new steps
</r.step>

<r.other>
  if the entry args do not match any route above, follow the user's intent from the entry args
  if user gives a full workflow logical path like: project > task > step
    run step 2 of `r.next` directly for that target step
  if entry args not clear
    ask what the user wants to do
</r.other>
</route>
