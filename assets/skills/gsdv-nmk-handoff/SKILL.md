---
name: gsdv-nmk-handoff
description: "Use only within gsdv. Use only when the user explicitly asks to hand work over to NMK (N:M:K scheduling), e.g. \"交给 NMK\", \"提给 NMK\", \"give this to NMK\", \"open a task / step for NMK\", \"let N:M:K build it\". The plain agent's path (not gsdv-wf-view or `gsdv nmk`). Covers finding the place with `gsdv spec graph`, adding a step with `gsdv spec add-step` and submitting it to an M with `gsdv spec submit`, each only after the user replied ok in this conversation. Not for ordinary work in this conversation."
---

The user asked you to hand work over to gsdv's N:M:K scheduler. You add a step under an existing task and submit it to an M, which decides when to start it and has one of its K build and verify it. You do not build it here. Run gsdv as `"${GSDV_BIN:-gsdv}"`: a `gsdv` earlier on PATH may be another version. `"${GSDV_BIN:-gsdv}" spec --help` prints the same rules. A command prints its result as text; a refusal exits non-zero and says why.

`add-step` is the only document write you make. Do not edit files under `gsdv-spec/`: an uncommitted edit in a checkout of the spec branch blocks NMK's merges there. A change to an existing document is made by an N or the NS's main conversation (主对话); tell the user that.

## 1. Find the place

```sh
"${GSDV_BIN:-gsdv}" spec graph            # read-only JSON, no confirmation needed
```

`nodes` lists every project, task and step with its `id` (`repo#pppp`, `repo#pppp/tttt`, `repo#pppp/tttt/ssssss`), `title`, `document` and `done`. Pick the task the work belongs to, read its document and the project root above it, and check whether an open step already covers the work. A repository without `gsdv-spec` has no nodes and you cannot add a step to it: tell the user an N or the main conversation has to write its spec first, and stop.

## 2. Propose, then wait for ok

Tell the user, in this conversation:

- the task `id`, the step title and the step body (behavior, constraints, acceptance, and a `### 需要验证如下` section of `#### … case` items, written as `gsdv-wf` describes);
- the one-paragraph brief you will submit with it, and the M if the user named one.

Then end your turn. Run the write commands only after the user replies exactly `ok` (any case, nothing else in the message), and only in the turn that reply opens. gsdv does not check this, so it is up to you. If the user changes the proposal instead, revise it and ask again.

## 3. Write and submit

```sh
body=$(mktemp)                    # step body, without the heading line
cat > "$body" <<'EOF'
…behavior, acceptance, verification cases…
EOF
"${GSDV_BIN:-gsdv}" spec add-step repo#pppp/tttt --title 'Short title' --file "$body"
# 已写入 repo#pppp/tttt/k3f9aa（repo 的规格分支 main @1a2b3c4d）
# 文档变更 repo#pppp/tttt/k3f9aa → m1     (or: … 已进待确认 d7 …, when no M owns the new step)

"${GSDV_BIN:-gsdv}" spec submit repo#pppp/tttt/k3f9aa 'Implement …; see the step body' [--m M]
# 已交给 m1：repo#pppp/tttt/k3f9aa 由它安排开发
```

- gsdv picks the step's 6-character ID and commits it to the repository's spec branch. The reply comes once gsdv has loaded that commit, so `submit` finds the step right away.
- `submit` mails the step and your brief to one M: the one named with `--m`; otherwise the M that owns the step in gsdv's ledger (assigned to the step or the nearest assigned task, project or repository above it); otherwise the workspace's only M. If no M owned the step, it now belongs to that M, and a pending "交给哪个 M" question about the step is closed.
- Refused because the step belongs to no M and the workspace has several (the message lists them): ask the user in this conversation which M, and end your turn. Once they name one, run `submit` again with `--m M`. Never pick an M yourself.
- Refused with 「这个工作区还没有 M」: tell the user to create an M in the main conversation first, and stop.
- Both commands work only while this workspace's NMK runs. Otherwise they are refused with "NMK is not running on this workspace". Ask the user to open the N:M:K view once; retry after they say it is open. Other refusals: "NMK is paused" (gsdv could not save the workspace store); "missing … in agent environment" (not a gsdv Agent terminal); 「无法确定默认分支」 from add-step (the repository has no default branch; the message says how to set one). Tell the user the reason, and stop.
- After a successful submit, tell the user which M has the step and that it decides when to start it. Do not wait for it, poll it or build it yourself.
