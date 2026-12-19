---
name: gsdv-nmk-handoff
description: "Use only within gsdv. Use only when the user explicitly asks to hand work over to NMK (N:M:K scheduling), e.g. \"交给 NMK\", \"提给 NMK\", \"give this to NMK\", \"open a task / step for NMK\", \"let N:M:K build it\". The plain agent's path (not gsdv-wf-view or `gsdv nmk`). Covers finding the place with `gsdv spec graph`, adding a step with `gsdv spec add-step` and submitting it with `gsdv spec submit`, each only after the user replied ok in this conversation. Not for ordinary work in this conversation."
---

The user asked you to hand work over to gsdv's N:M:K scheduler: the N of the step's intent owns the requirement, M schedules it and a K builds and verifies it in its own worktree. You prepare the step and submit it; you do not build it here. Every command prints one JSON line on success, and on failure exits non-zero with the reason. Run gsdv as `"${GSDV_BIN:-gsdv}"`: a `gsdv` earlier on PATH may be another version. `"${GSDV_BIN:-gsdv}" spec --help` prints the same rules from the running gsdv.

**Never edit files under `gsdv-spec/` yourself** (no editor, patch or shell writes, not even to fix a typo): the documents live on each repository's spec branch, other nodes have their own owners, and what you change in a repository directory is invisible to NMK and blocks its merges. `spec add-step` and `spec submit` are the only writes you make; a change to an existing project, task or step document belongs to that node's N — tell the user which one.

## 1. Find the place

```sh
"${GSDV_BIN:-gsdv}" spec graph            # read-only JSON, no confirmation needed
```

`nodes` lists every repository, project, task and step with its `id` (`repo#pppp`, `repo#pppp/tttt`, `repo#ssssss`), `title`, `document`, `done` and `target_branch` (set in gsdv, not in the documents). Pick the task the work belongs to, read its document and the project root above it, and check whether an open step already covers the work. A repository without `gsdv-spec` has no documents; tell the user it needs a spec first (an N:M:K workspace N writes it), and stop.

## 2. Propose, then wait for ok

Tell the user, in this conversation, exactly what you will do:

- for a new step: the task `id`, the title and the step body (behavior, constraints, acceptance, and a `### 需要验证如下` section of `#### … case` items, written as `gsdv-wf` describes);
- the step you will submit and a one-paragraph development brief.

Then end your turn and wait. Run the write commands only after the user replies exactly `ok` (any case, nothing else in the message). The permission covers only the turn that reply opens: finish add-step and submit in that turn. Without that ok gsdv refuses both with 「先请用户在本对话里回复 ok」; then ask again, never retry on your own. If the user changes the proposal instead of saying ok, revise it and ask again.

## 3. Write and submit

```sh
body=$(mktemp)                    # step body, without the heading line
cat > "$body" <<'EOF'
…behavior, acceptance, verification cases…
EOF
"${GSDV_BIN:-gsdv}" spec add-step repo#pppp/tttt --title 'Short title' --file "$body"
# -> {"node": "k3f9aa", …}: gsdv picks the 6-character ID and commits to the repository's spec branch

"${GSDV_BIN:-gsdv}" spec submit repo#k3f9aa 'Implement …; see the step body'
# -> {"change_id": "c12", "manager": "m1", "source_n": "n-…-k3f9aa"}
```

- `submit` works in either gsdv view; N:M:K does not need to be open. The first submit of a workspace waits a moment while gsdv checks git. A refusal starting with 「NMK 无法启动」 names the git problem; tell the user and stop.
- gsdv may still be loading the specs (the first command in a workspace, or right after add-step): when a command is refused as not in the workflow (yet) or with 「没有节点」 for the step you just added, retry it a few times within the same turn.
- A step whose repository has no default branch is refused with 「无法确定默认分支」 and how to fix it; relay that to the user.
- After a successful submit tell the user the change ID and that the step's N gets the delivery to accept. Do not wait for it, poll it or build it yourself.
