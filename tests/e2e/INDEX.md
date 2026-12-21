# E2E index

Every end-to-end script under `tests/e2e/`, its cases and the behavior each covers, so a change
can run only the cases of its scenario. Grep a behavior word to find the command:

```sh
grep -n -i 'branch' tests/e2e/INDEX.md
```

## Running one case

- `E2E_ONLY=<case>[,<case>…]` runs only those cases, in script order; each case sets up what it
  needs, so it never depends on another case having run.
- `E2E_ONLY=list` prints a script's cases with a one-line description and exits 0.
- Unset runs every case (the default run). An unknown name stops the script before it does
  anything.
- Older per-script variables (`NMK_MR_ONLY`, `NMK_PROTOCOL_ONLY`, `NMK_WY_ONLY`,
  `NMK_SCHED_ONLY`, `GSDV_TUI_E2E_SCENE`) still work as aliases when `E2E_ONLY` is unset.
- Scripts find their gsdv binary themselves (`tests/e2e/fixtures/gsdv_binary.sh`); set
  `GSDV_E2E_BINARY` or pass a path to test another one.
- The filter lives in `tests/e2e/fixtures/e2e_cases.rb` (Ruby scripts) and
  `tests/e2e/fixtures/e2e_cases.sh` (shell scripts).

A script listed with a single bullet marked "(single case)" is one sequence; run it whole.

## NMK (N:M:K scheduling)

The TUI scripts reach tree rows through `tests/e2e/fixtures/nmk_tree.rb` (unfold until a row shows,
its `>_`, its menu, one repository shown).

### NMK v2 fixtures and live harness (docs/nmk-v2.md §9)
- `tests/e2e/fixtures/nmk_provider_v2.rb` — fake `codex` / `claude` for v2 E2E (symlink it as both on PATH): records every input (`.inputs`: argv, terminal, queue, inbox) and gsdv's nudges (`.nudges`, `codex queue` and the Claude inbox socket); `.run` / `.on-line` / `.on-nudge` make the agent run `gsdv nmk …`, `{"as":"k13"}` as K k13 inside M (Codex sub-thread CODEX_THREAD_ID, Claude PreToolUse / SubagentStop with agent_id / agent_type), a batch runs concurrently; `.hook` sends any hook event; SessionStart reported at launch (Claude) or first turn (Codex), no `nmk connect`; `.busy`, `.busy-run`, `.spawn`, `.storm`, `.queue-error`, `fail-start-*` kept from v1. Its header lists every file
- `sh tests/e2e/live/claude_session.sh run -- CMD…` — runs a live check under `~/.cache/gsdv-work/nmk-live/live.lock` with the one Claude session: fixed `ws/` git repository, persistent `store.json` as GSDV_STORE_PATH, guard shim first on PATH; afterwards the Claude project folder holds only `<session-id>.jsonl` and the guard rejected nothing (`check`, `status` alone)
- `sh tests/e2e/live/claude_session.sh selftest` — the harness, the guard and claude_keys.sh against `tests/e2e/fixtures/claude_stub.sh` in a throwaway state (never starts Claude): first launch pins the id, `--resume`/`-r`/`--resume=` pass, `--session-id`, `--continue`/`-c`, `--fork-session`, `-p`/`--print`, another id, a bare launch and flag clusters exit 97 without reaching claude, a second transcript or a lost id fails, a second run waits on the lock (75), `/clear` and kin refused
- `tests/e2e/fixtures/claude_guard.sh` — the `claude` guard shim: only `--resume <stored id>` once an id exists (the first launch gets `--session-id` from the shim), refusals exit 97 and are logged in `guard.log`
- `tests/e2e/live/claude_keys.sh [-L SOCKET] [--no-enter] TARGET TEXT` — types into a live Claude pane through tmux; refuses `/clear`, `/reset`, `/new`, `/resume`, `/continue`, `/branch`, `/fork` (exit 2)
- `sh tests/e2e/live/codex_frank.sh env [DIR]` / `run -- CMD…` — isolated CODEX_HOME for live L1 / L2: only the `frank` provider table from `~/.codex/config.toml`, model gpt-6.2-sol, effort high, `service_tier = "fast"`, auth.json copied when frank needs it; prints no secrets, never writes `~/.codex`

### nmk_block_wait.sh — NMK block items' wait flow: M `block --wait/--user`, K `depend`, release on landing / answer / withdrawal
- `E2E_ONLY=wait-flow sh tests/e2e/third_party/nmk_block_wait.sh` — r1-r12, r14-r18 (one interleaved sequence on one scene): block --worker --wait c1 --wait c2 (still waits for c2 after c1), auto release (auto_continue) when targets land, mixed wait on change + decision, withdrawn decision releases, refusals (no --wait/--user, K id, both, landed target, ids in REASON), re-block replaces (--user relayed question closed), depend accumulates, M's own block, restart persists waits, user list only kind-user questions, block --user -> question for the intent's N, spec edit note, N prepare start, --cmd auto-accept, legacy `user: true` hold after restart
- `E2E_ONLY=old-store-format sh tests/e2e/third_party/nmk_block_wait.sh` — r13: old store format (waits_for a single object) shows the "Store unreadable (file kept…)" banner and the file is not overwritten

### nmk_breaker.sh — the repeat breaker stops loops, not work (M restart once, then a stall with [Restart] in the TUI)
- `E2E_ONLY=progress-no-trip sh tests/e2e/third_party/nmk_breaker.sh` — row 1: four amends reach m1 as digests and are worked off in four redispatching turns; no `breaker` row, not unhealthy, same m1 process
- `E2E_ONLY=loop-restart-stall sh tests/e2e/third_party/nmk_breaker.sh` — rows 2-4 (one sequence): a provider replay storm trips the breaker and gsdv restarts m1 once (resumed session); a second loop leaves m1 stopped, mail waits, `show` names the stall; its [Restart] in 待确认 runs m1, which gets the waiting mail

### nmk_cancel.sh — `gsdv nmk cancel CHANGE REASON` by the change's N takes effect at once (dispatch dropped, K stopped / reassigned, holds released, restart keeps it)
- `sh tests/e2e/third_party/nmk_cancel.sh` — (single case: rows r1-r9 interleave on one ledger) cancel drops a waiting dispatch (dispatch_dropped), stops the K and hands it the next dispatch, withdraws decisions / user questions (「c1 已取消」), releases waits as done ([等待结束]), wip (gsdv) commit of uncommitted files, deleted tree / branch tolerated, refusals (other intent's N, K, M, twice, landed), cancel in a gsdv-started turn after restart, cancelled changes stay cancelled over restart and leave M's recovery summary. `NMK_CANCEL_BASELINE=1` runs r0 against an older binary

### nmk_env_verify.sh — NMK verification v2 with test machines: the K deploys and tests itself, delivers `--on MACHINE --evidence`, M reads it (one scene per run)
- `E2E_ONLY=args-refused sh tests/e2e/third_party/nmk_env_verify.sh` — missing case, unknown case, `run`, `env use` and `env set --probe` are refused before anything runs ("`env` was removed", one line)
- `E2E_ONLY=on-machine-evidence sh tests/e2e/third_party/nmk_env_verify.sh` — `--cmd` + `--on lab1 --evidence`: cmd passes, machine + evidence kept, M reads the diff (manager_review, no auto-accept, the N gets nothing), m1 accepts and it lands; no env rows / deploy refs; an old ledger's `envs` dropped
- `E2E_ONLY=test-only-review sh tests/e2e/third_party/nmk_env_verify.sh` — a change only under tests/ goes to M review (改动全在测试路径), not the N; `accept c2 1` lands it
- `E2E_ONLY=note-review sh tests/e2e/third_party/nmk_env_verify.sh` — a `--note` case goes to M; the N's accept is refused (decided by m1); m1 `return` reaches the K
- `E2E_ONLY=cmd-fail sh tests/e2e/third_party/nmk_env_verify.sh` — a failing `--cmd` (exit 3) is not recorded; the K hears which case failed and its output

### nmk_fidelity.sh — intent fidelity: gsdv, not the LLM, keeps the user's words from growing (facts, edit notes, amend, drop, scaffold, feed size)
- `E2E_ONLY=fact-scope sh tests/e2e/third_party/nmk_fidelity.sh` — rows 1+7: `nmk fact` writes / replaces the 「## 测试环境」 line on main (约定 for other facts), k1 reads 「[约定更新]」 at once, no new plan; spec edit writing ## 测试环境 refused; `--scope` names the node (repo / none refused), a step's line overrides the project for the K (`show` standing)
- `E2E_ONLY=edit-note sh tests/e2e/third_party/nmk_fidelity.sh` — row 2: a spec edit while k1 develops: the note says 「K 会在下次派工读到」 and names --invalidates, no amend push; the redispatch records the edit's commit as the plan spec
- `E2E_ONLY=amend-invalidates sh tests/e2e/third_party/nmk_fidelity.sh` — row 3: `amend` without --invalidates or with an unknown case is refused (lists the cases); a named case opens plan 1 and m1 reads 「作废：…」
- `E2E_ONLY=drop-step sh tests/e2e/third_party/nmk_fidelity.sh` — row 4: `spec drop` deletes the step on main in one commit and gsdv cancels its change (by that N, the user's words)
- `E2E_ONLY=scaffold-repo sh tests/e2e/third_party/nmk_fidelity.sh` — row 5: `add-step --coord` into a repo without a spec writes empty root / project and a task citing the coordination task in References; spec graph clean
- `E2E_ONLY=change-feed sh tests/e2e/third_party/nmk_fidelity.sh` — row 6 (runs fact-scope, drop-step, scaffold-repo first): document change feed rows carry `growth` (said, added, steps) in the ledger
- `E2E_ONLY=vanished-step sh tests/e2e/third_party/nmk_fidelity.sh` — row 8: a step deleted by a plain commit on main (no `spec drop`) cancels its open change on the next load by the intent N (「step 已从规格中删除」): K told to stop and its tree released, M's question withdrawn, the N reads 「[NMK] c3 的 step 已从规格中删除」; c1 on a present step untouched

### nmk_handoff_awaiting.sh — takeover notes are news for the intent N (never the user's); question rows show how long they waited and what waits on them
- `E2E_ONLY=takeover-prepare sh tests/e2e/third_party/nmk_handoff_awaiting.sh` — the workspace N writes an intent task while its N is not running: gsdv prepares n-i-export with 「[接手 from n-ws]」 (delivered once, gone from the ledger and `show` inbox); it submits development at once
- `E2E_ONLY=takeover-backlog sh tests/e2e/third_party/nmk_handoff_awaiting.sh` — an undelivered takeover (N hangs before connecting) survives restarts, arrives from the startup backlog of a prepare start, exactly once, not prepared again
- `E2E_ONLY=question-age-blocks sh tests/e2e/third_party/nmk_handoff_awaiting.sh` — M holds c2..c4 waiting for d1 (ledger); the N's `show` lists d1 in its inbox with its age (10 h)

### nmk_immediate.sh — one N per intent, every N command takes effect at once (old per-step-N ledger upgraded), one scene
- `E2E_ONLY=upgrade-rehome sh tests/e2e/third_party/nmk_immediate.sh` — 0: per-step Ns' changes, user question and notes move to the intent's N on load (n_rehome); N↔N request withdrawn
- `E2E_ONLY=prepare-acts sh tests/e2e/third_party/nmk_immediate.sh` — 1: the intent's N gsdv started (never opened, [NMK prepare] digest) gets m1's escalation; spec edit --why commits at once (doc_changes row), amend and answer act at once
- `E2E_ONLY=step-opens-intent-n sh tests/e2e/third_party/nmk_immediate.sh` — 2: a step's >_ opens the intent's N; silent, it commits, accepts c3 and returns c4 at once
- `E2E_ONLY=one-n-decision sh tests/e2e/third_party/nmk_immediate.sh` — 3: one user decision -> the intent's N writes the task and two steps itself (three commits, three feed rows), no N↔N mail / handoff / request / notify
- `E2E_ONLY=why-required sh tests/e2e/third_party/nmk_immediate.sh` — 4: spec write without --why or with a why over 120 chars is refused; request / notify / handoff / start-steps are removed
- `E2E_ONLY=drafts-dropped sh tests/e2e/third_party/nmk_immediate.sh` — 5: old drafts are not run (drafts_dropped, no drafts in the store); the intent's N reads one 升级说明 upgrade note per old N

### nmk_multi_manager.sh — one M per intent line: gsdv routes each change by its document's intent, holds changes without one
Alias: `NMK_MR_ONLY=last` (= last-command-recovery).
- `E2E_ONLY=last-command-recovery sh tests/e2e/third_party/nmk_multi_manager.sh` — rl (own scene): after an intent N's failed command and a gsdv restart, M's recovery lists each agent's last command and result (「N … 最后：… → 失败：…」), not other intent lines' Ns; M `tell`s its own line's N (prepare start, note received), another line's N is refused
- `E2E_ONLY=question-recovery sh tests/e2e/third_party/nmk_multi_manager.sh` — rq (own scene): after a gsdv restart an intent N with an open `ask-user` question gets 「[NMK recovery for n-…]」 listing 「- dN: … (options: …)」 for its own and its K's relayed question and the `withdraw dN <why>` hint; the K's worker recovery does not list the relayed one; an N without one gets no recovery; an M with two intent lines is refused `ask-user` without `--change`, and with `--change c1` the question goes to c1's N
- `E2E_ONLY=fresh-intents sh tests/e2e/third_party/nmk_multi_manager.sh` — r0 (own scene): fresh workspace, the first intent takes the idle m1 (no manager_created), the second intent creates m2
- `E2E_ONLY=intent-routing sh tests/e2e/third_party/nmk_multi_manager.sh` — r1–r11 (one sequence): old ledger intents seeded (intent_seeded), new M per intent (route + manager_created), cross-M dispatch/answer/block/tell/show refused ("belongs to m2"), M gets only its own K, changes without intent held (route anchor) in the workspace N inbox, amend while held, restart keeps routes, workspace N writes 意图 via spec edit -> m3, idle M parks (no open change) and resumes its session, pause recovery confirmed on the M2 tab

### nmk_multi_repo_spec.sh — NMK multi-repository specs: gsdv-owned spec checkouts per repository on the spec branch
- `E2E_ONLY=repo-specs sh tests/e2e/third_party/nmk_multi_repo_spec.sh` — points 1-4 (two launches, one sequence): spec checkout per repository holds only gsdv-spec at main while the directory sits on feature (no repo config change, no worktree); old `目标分支：main` imported into the ledger and removed by one gsdv commit (feed row); intent N `spec add-step REPO#p001/t001` lands on that repo's spec branch before ## References (--why feed row); editor save in the checkout commits as the user
- `E2E_ONLY=single-repo sh tests/e2e/third_party/nmk_multi_repo_spec.sh` — point 5: a single repository (spec at the root) loads from its checkout, node IDs keep scope root, add-step lands on main

### nmk_multirepo.sh — NMK across several repositories under a non-git top level (separate gsdv per case; orbit main gsdv is one sequence)
Alias: `NMK_MR_ONLY=agent|xrepo|branch|parts|init|r8|main` (branch = branch-import + branch-from, main = orbit-full).
- `E2E_ONLY=agents-view sh tests/e2e/third_party/nmk_multirepo.sh` — Agents view decoupled from NMK: no M or spec checkout until needed, submit refused without ok, too-old git -> "NMK 无法启动", M started on demand, view switch keeps the K running
- `E2E_ONLY=xrepo-lanes sh tests/e2e/third_party/nmk_multirepo.sh` — same intent, same branch name in two repos (queued worktree, no lane) is not a mix-in for result; a branch really carrying another change's commit is refused (contains commit)
- `E2E_ONLY=tree-other-repo sh tests/e2e/third_party/nmk_multirepo.sh` — a K's `worktrees/<k>` folder that is still another repository's worktree is rebuilt in the change's repository (its work committed as `wip (gsdv)` there, unregistered there, no worktree_failed); a folder blocking `worktree add` holds the change with 「worktree: …」 and worktree_failed does not grow
- `E2E_ONLY=branch-import sh tests/e2e/third_party/nmk_multirepo.sh` — target branch owned by gsdv: old `目标分支：release/1.0` imported into the ledger and removed by a gsdv spec commit (doc change feed), c1 lands on release/1.0; `nmk branch bws main` removes the line on main without re-import, c2 lands on main
- `E2E_ONLY=branch-from sh tests/e2e/third_party/nmk_multirepo.sh` — `nmk branch REPO BRANCH --from BASE`: a missing branch is refused with the --from hint; with --from main it is created at main without touching the checkout (created_from), then set back
- `E2E_ONLY=one-n-parts sh tests/e2e/third_party/nmk_multirepo.sh` — one N per intent: "Schedule all unfinished steps" gives the intent N one [开工]; it submits the task's and cross-repo parts' steps itself, start-steps removed; O-59 plan snapshots of the coordination task, contract edit note and amend (O-58)
- `E2E_ONLY=first-spec sh tests/e2e/third_party/nmk_multirepo.sh` — new repository's first spec: workspace N `branch` -> `spec init` -> add-project -> add-task, each succeeds once without a note on the set branch; local-only branch fetch journaled remote none, not a failure
- `E2E_ONLY=remote-rewrite sh tests/e2e/third_party/nmk_multirepo.sh` — rounds 8/9 with a local bare remote and a colleague clone: O-63 unsupported model no retry / unsent input, O-64 read-only fetch behind-remote notice, O-66 `git pull --rebase` rewrites NMK spec commits (trunk_rewritten, refs/nmk/snap), auto_accept and landing keep main's docs (O-69), O-70/O-71 Set model / NMK settings stop re-send the cut batch
- `E2E_ONLY=orbit-setup sh tests/e2e/third_party/nmk_multirepo.sh` — orbit main gsdv up to O-01 only: spec checkouts per repository, empty ledger starts no M, O-12 nothing written into repo dirs, O-15 spec graph reads the spec branch, plain agent ok gate (UserPromptSubmit, O-22), orbit-worker "No default branch"
- `E2E_ONLY=orbit-full sh tests/e2e/third_party/nmk_multirepo.sh` — orbit main gsdv, all sections in one sequence (later sections need earlier changes): same-intent same-name branches/lanes, O-10 trust override and ready block, gsdv-spec change refused in result, O-16 failing --cmd, depend / block auto-release (O-25), auto-accept and prerequisite Land block, release line, user worktrees moving with a landing (3b), workspace N takeover notes, O-40/O-43/O-49 provider switch, O-21/O-26 429 retry, O-29/O-42 undelivered turns, O-34 report paths, duplicate repository name, O-50 Ctrl+Q

### nmk_n_prestart.sh — prepare starts of N: gsdv starts at most three Ns at a time to work their inbox
- `sh tests/e2e/third_party/nmk_n_prestart.sh` — (single case: the prepare cap counts every N, so the rows are one sequence) cap of three preparing Ns, [NMK prepare] note without skill tail, block --user becomes a user question (「[待你问用户] dX 来自 m1（c2）：…」), the user opening an N bypasses the cap, restart starts three of six, read Ns not restarted, pause / resume, N stuck before connecting stops counting, intent leaving the documents stops its N, provider failure re-delivers with the note, spec edit reply waits for the load (plan snapshot), workspace N takeover 「[接手 from n-ws]」, NMK settings save, failed start / PTY failure reported once and not retried, failed queue receipt then failed turn hands the item over once

### nmk_overview.sh — NMK global overview panel (`gsdv nmk overview`)
- `E2E_ONLY=overview-panel sh tests/e2e/third_party/nmk_overview.sh` — one sequence: quick actions open NMK overview, c3's landing held 前置未完成 (ledger), `--markdown` g6 / chart blocks pass chart-check --strict --render, the takeover note leaves the ledger (prepare start)

### nmk_protocol.sh — NMK agent protocol end to end in the TUI (separate rounds, then the main gsdv as one sequence)
Alias: `NMK_PROTOCOL_ONLY=decisions|yield|round7|step-starts|blocks|main|restart|worktree|landing` (main = the four main-* stages, restart = main-recovery, worktree = main-restart, landing = main-landing).
- `E2E_ONLY=decision-holds sh tests/e2e/third_party/nmk_protocol.sh` — Ks `depend` on a pending decision and resume with its answer or withdrawal; a `depend` hold has no reason text; plan records its dispatch spec commit; amend leaves decision holds (O-53/O-54/O-57/O-58/O-60/O-61)
- `E2E_ONLY=held-yield sh tests/e2e/third_party/nmk_protocol.sh` — worktree cap 3: a held idle K yields its tree (`wip (gsdv)` commit) to the fix K, deferred tell, gets the slot back rebuilt from its branch (O-47)
- `E2E_ONLY=intent-n-rehome sh tests/e2e/third_party/nmk_protocol.sh` — rounds 7-9 on an old per-node ledger: step N work rehomed to the intent N (n_rehome), development only for steps, `--node`/`notify` refused, M reports a defect to another step's N, gsdv picks the K (`--to` refused), held landing re-runs `--cmd` (purpose land), per-role effort, spec lint
- `E2E_ONLY=step-starts sh tests/e2e/third_party/nmk_protocol.sh` — Start scheduling / Schedule all unfinished ask the intent N once ([开工]) skipping open and shipped steps; `start-steps` and `ask-n` removed; stopped N terminal hint on a step row (O-52)
- `E2E_ONLY=land-queue-blocks sh tests/e2e/third_party/nmk_protocol.sh` — land queue strict FIFO, landing `--cmd` rerun, failed landing bounces to its K signed by gsdv, block items in the N inbox (not the user's list), `continue` redoes once, no polling of the shared checkout, M hold released
- `E2E_ONLY=main-recovery sh tests/e2e/third_party/nmk_protocol.sh` — main gsdv section 1 only: restart recovery summaries (open work, provider backlog dropped), the source N gets the user input
- `E2E_ONLY=main-restart sh tests/e2e/third_party/nmk_protocol.sh` — main gsdv sections 1-4: restart recovery summary, provider backlog dropped, batch digest, show limit, dispatch/await, per-K worktree seeded with ignored build state (copy-on-write), integration worktree
- `E2E_ONLY=main-landing sh tests/e2e/third_party/nmk_protocol.sh` — main gsdv sections 1-9 (runs 1-4 first): resume of open c1, auto-accept, smoke routing, trial worktree and landing, conflict bounce, byte-exact git under hostile core.autocrlf/.gitattributes
- `E2E_ONLY=main-guards sh tests/e2e/third_party/nmk_protocol.sh` — main gsdv sections 1-16 (runs 1-9 first): dedupe and repeat breaker, worktree cap, one active change per K, queued dispatches oldest first, user pause/resume, disk guard, timestamped journal and gsdv.log

### nmk_reported_cases.sh — NMK verification v2 gates and cases on delivery (--cmd run by gsdv, --on / --note to M); one shared multi-repo scene
- `E2E_ONLY=no-cases-step sh tests/e2e/third_party/nmk_reported_cases.sh` — p3: N `submit development` of a step without a verification section is refused
- `E2E_ONLY=spec-branch-cases sh tests/e2e/third_party/nmk_reported_cases.sh` — p2: result cases are read from the repo's spec branch (release/1.0.0), not the K's branch; a branch that edits the step document is refused (would change requirement documents)
- `E2E_ONLY=case-syntax sh tests/e2e/third_party/nmk_reported_cases.sh` — p1: --case by ID, STEP/ID or title; unknown case, case twice, missing case, --cmd without --case, --on without --evidence refused before anything runs; mixed result verifies, auto-accepts and lands
- `E2E_ONLY=gates-land sh tests/e2e/third_party/nmk_reported_cases.sh` — p4/p5/p7 (one sequence): result identity (duplicate / still running / settled after auto-accept), --cmd failure tells the K and records verify_failures then retry passes, land re-runs --cmd only when the target branch moved, --on evidence goes to M review
- `E2E_ONLY=no-code-delivery sh tests/e2e/third_party/nmk_reported_cases.sh` — p6: delivery with no diff: --note goes to M (manager_review, M accepts), --cmd true auto-accepts; landing only ticks the step on the spec branch

### nmk_schedule.sh — gsdv picks the K of every dispatch and orders waiting work (each case its own gsdv)
Alias: `NMK_SCHED_ONLY=a|b|c|d`.
- `E2E_ONLY=spawn-for-busy sh tests/e2e/third_party/nmk_schedule.sh` — dispatches naming no K while k1 is busy start new Ks k2..k4 (no queued_behind)
- `E2E_ONLY=dependee-first sh tests/e2e/third_party/nmk_schedule.sh` — worktree cap 1: the change another waits on (block --wait) gets the freed K before an earlier dispatch
- `E2E_ONLY=amend-same-k sh tests/e2e/third_party/nmk_schedule.sh` — after cancel + amend, a dispatch naming no K returns to the K holding the branch; its tree moves to plan 1 in place (symlinked scene path)
- `E2E_ONLY=ready-all-start sh tests/e2e/third_party/nmk_schedule.sh` — no concurrency cap: five ready changes get five Ks that start at once
- `E2E_ONLY=digest-file sh tests/e2e/third_party/nmk_schedule.sh` — a multi-line digest arrives as `消息在 /tmp/gsdv/<hash>/<id>.agent.md`, the file holds the whole digest (0600), the NMK tick sweeps it once a day old

### nmk_spec_sections.sh — NMK spec edit node boundaries: only step headings and the trailing ## References split a task file (one scene per run)
- `E2E_ONLY=section-paragraph sh tests/e2e/third_party/nmk_spec_sections.sh` — 1: the N edits a paragraph under an ordinary task heading (## 验收范围); it commits to main
- `E2E_ONLY=section-heading sh tests/e2e/third_party/nmk_spec_sections.sh` — 2: the N edits that ## heading line together with its paragraph
- `E2E_ONLY=step-appendix sh tests/e2e/third_party/nmk_spec_sections.sh` — 3: edit under a step's ## 附录 plus a new ## 附录二 section; verification cases and the next step stay
- `E2E_ONLY=step-heading-refused sh tests/e2e/third_party/nmk_spec_sections.sh` — 4: a task edit carrying a step heading line is refused, naming the step heading (node boundary) and the right form
- `E2E_ONLY=boundary-kept sh tests/e2e/third_party/nmk_spec_sections.sh` — 5: gluing text onto a step heading (removing its newline) is refused (node boundary); the heading stays
- `E2E_ONLY=references-add-step sh tests/e2e/third_party/nmk_spec_sections.sh` — 6-7: a ## References entry edit commits; `spec add-step` lands after the last step, before ## References

### nmk_storage_failure.sh — store write failure pauses NMK; recovery, auto-resume, auto-park, worker reuse, delivery-failure breaker, halt
- `sh tests/e2e/third_party/nmk_storage_failure.sh` — (single case: one sequence) an isolated store write failure pauses NMK (dispatch refused while paused), [Confirm recovery] click resumes (typing `r` does not), workers auto-resume / auto-park and are reused, a failing delivery trips the breaker, `halt`

### nmk_upgrade.sh — upgrade hazards of an older NMK ledger (Suite gate, orphaned yielded K, phantom worktree), one aged-ledger scene
- `E2E_ONLY=suite-gate-redeliver sh tests/e2e/third_party/nmk_upgrade.sh` — a: an old held Suite gate becomes k1's redeliver step (suite_dropped); k1 gets a tree back, reads 「验收方式已更新」 and acts; m1 reads one [升级] line
- `E2E_ONLY=orphan-stall sh tests/e2e/third_party/nmk_upgrade.sh` — b: an idle-yielded K with no tree is a stall: show lists it unattended, the journal has a stall row
- `E2E_ONLY=phantom-tree sh tests/e2e/third_party/nmk_upgrade.sh` — c: a deleted worktree folder is dropped on load (worktree_gone, breaker cleared) and rebuilt; deleted while the K runs, a tell rebuilds it instead of tripping the breaker

### nmk_verify_guards.sh — NMK verification guards: --note cannot stand in for a machine case, an accepted change takes no result, provider failures are stalls (one scene per run)
- `E2E_ONLY=note-machine-case sh tests/e2e/third_party/nmk_verify_guards.sh` — a case whose text names lab1 (在 lab1 上): the K's `--note` for it is refused, naming `--on lab1`; nothing recorded
- `E2E_ONLY=note-after-machine sh tests/e2e/third_party/nmk_verify_guards.sh` — hv01 verified `--on lab1 --evidence`, m1 reads the diff and returns it; on plan 1 the K's `--note` for hv01 is refused (verified on the machine before)
- `E2E_ONLY=accepted-no-result sh tests/e2e/third_party/nmk_verify_guards.sh` — `--cmd` delivery auto-accepted, landing waits for its prerequisite (References); a later `result` for the accepted change is refused, no new verify
- `E2E_ONLY=provider-stall sh tests/e2e/third_party/nmk_verify_guards.sh` — three failed provider turns ("Concurrency limit exceeded"): gsdv keeps re-delivering (provider_retry), a provider stall line names the K, then clears

### nmk_wait_items.sh — one wait model for N decisions (`depend … --decision`) and gsdv block items (`block --hold land|ready --wait`): out of the inbox while waiting, back when targets finish
- `sh tests/e2e/third_party/nmk_wait_items.sh` — (single case: rows build one wait graph) Land block items in the N inbox (not the user's list), report decisions, `depend --decision`, `block --hold land --wait`, refusals (suite hold removed, REASON, waits on self), cycle check across decisions / changes / holds (two- and three-hop), persistence over restart without prepare starts, answer releases with [等待结束] once, auto_continue redo, prerequisite release skips holds still waiting, landed target returns the decision, answered target refused

### nmk_worktree_yield.sh — worktree cap (O-47): an idle K with open work yields its worktree to a queued K
Alias: `NMK_WY_ONLY=r1` (= idle-yield).
- `E2E_ONLY=idle-yield sh tests/e2e/third_party/nmk_worktree_yield.sh` — r1: cap 2; the K idle longest yields its tree (worktree_yield, cause idle, `wip (gsdv)` commit on its branch) to a new K; not parked, not stopped, ledger marks what it gave up
- `E2E_ONLY=busy-keeps-tree sh tests/e2e/third_party/nmk_worktree_yield.sh` — r2-r4 (runs r1 first as setup): busy Ks keep their trees while a dispatch waits for a K (dispatch_queued); a told yielded K requeues and is rebuilt from its wip with the taken-back note; a stopped K yields too and gets a tree again on Start agent
- `E2E_ONLY=fresh-sessions sh tests/e2e/third_party/nmk_worktree_yield.sh` — r5 (alone: k1 / k2 on c1 / c2; full run: ends the r1-r4 scene): 全部新会话 from the canvas menu asks first, Cancel changes nothing; Confirm removes every K (ledger, worktrees; branches kept), one `fresh_sessions` journal row, m1 starts a new session (no resume) whose first digest is its recovery summary, no stall rows

### workspace_lease.sh — workspace test-machine lease gate (AGENTS.md `## gsdv`, own Makefile, the workspace N's [测试机租约] note, `gsdv lease setup`) and `gsdv lease` / `make lease-*`
- `E2E_ONLY=own-makefile sh tests/e2e/third_party/workspace_lease.sh` — a Makefile with all four lease targets: no note to n-ws, M starts, Makefile untouched, no lease.mk, AGENTS.md records 「工作区 Makefile（自带）」
- `E2E_ONLY=discuss-once sh tests/e2e/third_party/workspace_lease.sh` — no lease set: n-ws starts with the [测试机租约] note, M and K not started, nothing written; after an n-ws turn still one note
- `E2E_ONLY=setup-gsdv sh tests/e2e/third_party/workspace_lease.sh` — `gsdv lease setup gsdv` (over the socket) appends only the include to an existing Makefile, writes lease.mk, creates AGENTS.md `## gsdv`, prints the line; M starts
- `E2E_ONLY=setup-local sh tests/e2e/third_party/workspace_lease.sh` — `gsdv lease setup local` records 「只在本机测试」, no Makefile or lease.mk; M starts
- `E2E_ONLY=own-later sh tests/e2e/third_party/workspace_lease.sh` — older gsdv's 「自行提供，进行中」 counts as no choice (note, M waits); a Makefile with the four targets and an n-ws turn end pass the gate, AGENTS.md records 「（自带）」, M starts
- `E2E_ONLY=leases sh tests/e2e/third_party/workspace_lease.sh` — machine + resource leases (RESOURCES `name[:shared|:exclusive]`, `*` = whole machine): lease-list usage only where set and `leases` per holder; unknown machine lists the registered ones; bad RESOURCES syntax refused; shared+shared coexist; exclusive conflict names every holder and INFO and changes nothing (all or nothing); omitted RESOURCES = `*` conflicts with any resource, another's `*` with everything; re-acquire `already`, upgrade only without other sharers; partial release; release only by holder; leases survive a restart and an old single-lease leases.json reads as `*` exclusive; take of one share records taken_from and leaves the other sharer; take of a resource FROM does not hold refused

## TUI

### tui_agent_provider_switch.sh — O-38 / O-50: right-click Agent -> Set model provider starts a new session (no resume) with the old session id in developer_instructions; submenu lists None, openai and ~/.codex/config.toml model_providers, Other... free input
- `sh tests/e2e/third_party/tui_agent_provider_switch.sh` — (single case) O-38 / O-50: right-click Agent -> Set model provider starts a new session (no resume) with the old session id in developer_instructions; submenu lists None, openai and ~/.codex/config.toml model_providers, Other... free input cancelled by Esc without a restart

### tui_agent_restart_reap.sh — restarting a plain Agent ends its old process even when it ignores SIGHUP (SIGKILL of its group); launch carries --no-daemon and a new launch id
- `bash tests/e2e/third_party/tui_agent_restart_reap.sh` — (single case) restarting a plain Agent ends its old process even when it ignores SIGHUP (SIGKILL of its group); launch carries --no-daemon and a new launch id

### tui_chart_animation.sh — chart animation in the real TUI measured from tmux captures (one TUI; panel cases run alone open an empty Live Panel first)
- `E2E_ONLY=preview-morph bash tests/e2e/third_party/tui_chart_animation.sh` — Markdown preview plays animate.enter, then morphs when the file is rewritten (focus-in reload)
- `E2E_ONLY=panel-set-morph bash tests/e2e/third_party/tui_chart_animation.sh` — Live Panel chart block enter animation, then morph on `gsdv panel set` data
- `E2E_ONLY=panel-md-morph bash tests/e2e/third_party/tui_chart_animation.sh` — a ```chart inside a Live Panel md block morphs when the block text is replaced
- `E2E_ONLY=keyframe-loop bash tests/e2e/third_party/tui_chart_animation.sh` — timingKeyframe infinite alternate loop keeps changing (marks enter / leave between keyframes)
- `E2E_ONLY=stagger-reveal bash tests/e2e/third_party/tui_chart_animation.sh` — per-element enterDelay reveals bars one after another (staggered enter)

### tui_chart_files.sh — ```chart blocks that reference external files in the TUI Markdown preview (one TUI)
- `E2E_ONLY=report-files bash tests/e2e/third_party/tui_chart_files.sh` — `file=` specs (.json and .json5, reused with a merged body) and fetched CSV / JSON data render without chrome; live reload after a data / spec file changes (focus-in, nothing watches the disk); scroll to the other charts
- `E2E_ONLY=file-errors bash tests/e2e/third_party/tui_chart_files.sh` — inline chart errors name the file and reason: missing file (file not found), path escape (outside the allowed directory)

### tui_close_middle_workspace_refresh.sh — closing the middle of three workspaces: the focus-in file check (outline + workflow) lands on the workspace that owns the files; closing removes the workspace shell history
- `bash tests/e2e/third_party/tui_close_middle_workspace_refresh.sh` — (single case) closing the middle of three workspaces: the focus-in file check (outline + workflow) lands on the workspace that owns the files; closing removes the workspace shell history

### tui_copy_session_id.sh — Agent quick action "Copy session ID" sends the id through OSC 52; after New session its "(after chat)" tile copies nothing
- `bash tests/e2e/third_party/tui_copy_session_id.sh` — (single case) Agent quick action "Copy session ID" sends the id through OSC 52; after New session the "(after chat)" tile copies nothing and keeps Quick actions open

### tui_diagram_anim.sh — diagram animation (termdiagram::anim) in the TUI Markdown preview and Live Panel (one TUI; each case opens its own file)
- `E2E_ONLY=edge-flow bash tests/e2e/third_party/tui_diagram_anim.sh` — (a) mermaid `animate: true` and g6 `ant-line` / `flow` edges move between two moments
- `E2E_ONLY=node-pulse bash tests/e2e/third_party/tui_diagram_anim.sh` — (b) g6 `breathing-circle` / `ripple-circle` nodes pulse
- `E2E_ONLY=rewrite-midway bash tests/e2e/third_party/tui_diagram_anim.sh` — (c) rewriting a mermaid block on disk shows an in-between frame (focus-in reload)
- `E2E_ONLY=fold-midway bash tests/e2e/third_party/tui_diagram_anim.sh` — (d) folding a g6 tree node (double click) shows an in-between frame and the +2 marker
- `E2E_ONLY=offscreen-silence bash tests/e2e/third_party/tui_diagram_anim.sh` — (e) an animated diagram scrolled out of the preview or behind another file makes the TUI write zero bytes (tmux pipe-pane); scrolled back it resumes
- `E2E_ONLY=panel-flow bash tests/e2e/third_party/tui_diagram_anim.sh` — Live Panel md block: the flow animates, updating the block shows an in-between frame, closing the panel stops all output

### tui_directory_markdown_switch.sh — an asynchronously loaded Dir Markdown replaces the previous file without a second click
- `bash tests/e2e/third_party/tui_directory_markdown_switch.sh` — (single case) an asynchronously loaded Dir Markdown replaces the previous file without a second click

### tui_escape_dialog_terminal.sh — dialog Escape and mouse input routing to the Agent terminal and Helix page (one TUI session, cases independent)
- `E2E_ONLY=escape-dialog bash tests/e2e/third_party/tui_escape_dialog_terminal.sh` — Escape closing Quick actions belongs to the dialog only: the Agent terminal never receives ^[ (stub key log reads `ab`)
- `E2E_ONLY=agent-mouse bash tests/e2e/third_party/tui_escape_dialog_terminal.sh` — mouse reporting on: vertical, horizontal (66/67) and Shift+horizontal wheel over the Agent pane reach it as exact SGR reports at the pane-relative cell
- `E2E_ONLY=helix-mouse bash tests/e2e/third_party/tui_escape_dialog_terminal.sh` — Helix page gets press / drag / release in SGR, then in normal (X10) encoding after SGR is turned off, plus a horizontal wheel

### tui_file_checks.sh — gsdv never watches or polls the disk: it stats visible files only at explicit moments (one TUI; a case run alone opens the Dir view / README preview it needs)
- `E2E_ONLY=focus-reload bash tests/e2e/third_party/tui_file_checks.sh` — an external edit stays invisible until the terminal regains focus (focus-in report)
- `E2E_ONLY=dir-new-file bash tests/e2e/third_party/tui_file_checks.sh` — a new Markdown file shows in the Dir view only after switching views
- `E2E_ONLY=workflow-refresh bash tests/e2e/third_party/tui_file_checks.sh` — a project added on disk shows in the Workflow view after the Refresh quick action
- `E2E_ONLY=claude-hook bash tests/e2e/third_party/tui_file_checks.sh` — Claude PostToolUse Write hook (real agent-status-hook) reloads the open preview
- `E2E_ONLY=stop-hook bash tests/e2e/third_party/tui_file_checks.sh` — Codex turn end (Stop hook) reloads the visible file
- `E2E_ONLY=chart-file-focus bash tests/e2e/third_party/tui_file_checks.sh` — a chart's `file=` spec reloads on focus
- `E2E_ONLY=idle-silence bash tests/e2e/third_party/tui_file_checks.sh` — no stat pass while idle for 6 s (GSDV_PERF_LOG fs.check notes); focus-in runs one

### tui_g6.sh — ```g6 graph blocks in the TUI Markdown preview and Live Panel (one TUI; each case opens its own file)
- `E2E_ONLY=service-map bash tests/e2e/third_party/tui_g6.sh` — dagre service map with title / subtitle / legend / hull label drawn in the figure, no chrome or JSON; hover highlights a node and its neighbours, click selects without taking the keyboard, ` keys ` badge and Esc; legend hover dims the other items
- `E2E_ONLY=tree-fold bash tests/e2e/third_party/tui_g6.sh` — indented tree: a second click on the same cell folds the subtree (+2) and unfolds it; keyboard mode Tab / Shift+Tab and `c` fold
- `E2E_ONLY=legend-click bash tests/e2e/third_party/tui_g6.sh` — legend `trigger: click` toggles a category selected; keyboard Tab / Space on legend items
- `E2E_ONLY=error-box bash tests/e2e/third_party/tui_g6.sh` — inline g6 error box with line:col (invalid JSON)
- `E2E_ONLY=wide-browse bash tests/e2e/third_party/tui_g6.sh` — a graph wider than the preview browsed in place; terminal minimap off until `m`; a plain click does not take the arrows
- `E2E_ONLY=minimap-plugin bash tests/e2e/third_party/tui_g6.sh` — G6 `minimap` plugin turns the terminal minimap on (maskStyle border color), `m` hides it, a minimap click only moves the view
- `E2E_ONLY=file-source bash tests/e2e/third_party/tui_g6.sh` — ```g6 file=: rendered from the JSON file, live reload on focus-in, chart-check positioned warnings (unknown option, unsupported plugin)
- `E2E_ONLY=panel-keys bash tests/e2e/third_party/tui_g6.sh` — Live Panel md block graph: clicks select but the keys stay with the agent terminal; the badge's keyboard mode takes them

### tui_ime_cursor.sh — hidden Agent cursor movement cannot move the outer TUI IME anchor (input method cursor position)
- `bash tests/e2e/third_party/tui_ime_cursor.sh` — (single case) hidden Agent cursor movement cannot move the outer TUI IME anchor (input method cursor position)

### tui_live_panel.sh — Live Panel closed loop: `gsdv watch` / `gsdv panel` against a running `gsdv tui` over its hook socket (one TUI)
- `E2E_ONLY=quick-commands bash tests/e2e/third_party/tui_live_panel.sh` — 1: quick `gsdv watch` commands (and `--panel --delay` that ends first) open no panel; stdout kept
- `E2E_ONLY=watch-panels bash tests/e2e/third_party/tui_live_panel.sh` — 2-3: scripted panel (layout, progress, streaming chart, log) with stdout identical minus `::gsdv` markers, exit code passthrough, done green / failed red, default `--panel` panel (running, output tail, final status), tabs (F6 cycles back)
- `E2E_ONLY=panel-md-file bash tests/e2e/third_party/tui_live_panel.sh` — 4: one-shot `gsdv panel open --md-file` refreshes on focus-in, `panel set` / `panel append`; 4b: typo'd panel / block ids rejected with "did you mean" hints, outside gsdv a silent no-op
- `E2E_ONLY=modal-report bash tests/e2e/third_party/tui_live_panel.sh` — 5: modal report: Esc hides it, F3 shows it, a later content update shows it again, x closes
- `E2E_ONLY=interrupted-status bash tests/e2e/third_party/tui_live_panel.sh` — 6: killing `gsdv watch` marks the panel interrupted (amber warning, not red)
- `E2E_ONLY=canvas-scroll bash tests/e2e/third_party/tui_live_panel.sh` — 7: two-way canvas: declared `width` extends it, `panel viewport` reports the visible size, `‹` / `›` edge indicators page on click, Shift+wheel / horizontal wheel / kitty Shift press scroll sideways
- `E2E_ONLY=natural-widths bash tests/e2e/third_party/tui_live_panel.sh` — 8: blocks keep their natural widths in a narrow panel (table, 480 px chart, passage: nothing squeezed), a wider terminal shows the whole row
- `E2E_ONLY=wide-single bash tests/e2e/third_party/tui_live_panel.sh` — 9: a single wide table and a long code line keep their width (scrolled, not wrapped)

### tui_markdown_editor.sh — the Dir view Markdown editor: cursor keys, Save clearing the unsaved state on every way out, keys following the view (each case its own TUI)
- `E2E_ONLY=arrow-keys bash tests/e2e/third_party/tui_markdown_editor.sh` — UTF-8 Markdown editor cursor movement with all four arrow keys
- `E2E_ONLY=saved-leave bash tests/e2e/third_party/tui_markdown_editor.sh` — after [Save] no "Save changes?" prompt: switch file, Back to the Agent view (keys typed there reach the agent), switch workspace on the rail and back, workspace Terminal, Ctrl+Q; every save is on disk
- `E2E_ONLY=edit-again bash tests/e2e/third_party/tui_markdown_editor.sh` — after a save a new edit asks on switch file / Back / Terminal (Esc cancels); the prompt's Save writes the draft and then opens the Terminal
- `E2E_ONLY=keys-follow bash tests/e2e/third_party/tui_markdown_editor.sh` — after leaving the editor typed keys reach the Agent and the workspace terminal, never the hidden editor (file and draft stay as saved)

### tui_markdown_charts.sh — ```chart blocks in the TUI Markdown preview and a Live Panel chart beside the agent
- `E2E_ONLY=preview-charts bash tests/e2e/third_party/tui_markdown_charts.sh` — charts.md as one scroll sequence: no chrome or source, hover tooltip, legendFilter hides a bar, plain wheel scrolls the preview, clicks lock the tooltip without taking the keyboard, ` keys ` badge (wheel zoom, arrow keyboard tooltip, Esc), scroll clipping, enter animation, inline spec error (invalid JSON)
- `E2E_ONLY=panel-chart bash tests/e2e/third_party/tui_markdown_charts.sh` — Live Panel md chart beside the agent terminal: clicks keep the keys with the terminal; the badge's keyboard mode takes the chart keys, Esc leaves

### tui_markdown_colors.sh — TUI Markdown preview dark palette and shared parse options
- `bash tests/e2e/third_party/tui_markdown_colors.sh` — (single case: one preview capture) low-luminance dark palette (heading, body, quote, code, editor), CJK bold beside full-width punctuation, footnotes, smart punctuation, formula placeholder [公式@gui] (not prices / shell vars / code), ```tikz [TikZ@gui] and ```typst [Typst@gui] bold lines

### tui_mermaid.sh — ```mermaid blocks in the TUI Markdown preview and Live Panel (one TUI; each case opens its own file)
- `E2E_ONLY=flowchart-reload bash tests/e2e/third_party/tui_mermaid.sh` — flowchart (subgraphs, decision, LR / TD) renders as a figure without chrome or source; live reload after the Markdown file changes on disk (focus-in)
- `E2E_ONLY=sequence-label bash tests/e2e/third_party/tui_mermaid.sh` — sequence diagram (alt / loop); a message label that spans a participant has no lifeline next to or through it
- `E2E_ONLY=layout-diagram bash tests/e2e/third_party/tui_mermaid.sh` — a mermaid diagram inside a row / col report layout
- `E2E_ONLY=error-box bash tests/e2e/third_party/tui_mermaid.sh` — inline mermaid error box with line:col and hint
- `E2E_ONLY=wide-browse bash tests/e2e/third_party/tui_mermaid.sh` — a diagram wider than the preview is clipped, not squeezed; a plain click keeps the keyboard, the ` keys ` badge enters keyboard mode, arrows / Shift+wheel scroll sideways, Esc releases
- `E2E_ONLY=seq-viewport bash tests/e2e/third_party/tui_mermaid.sh` — long sequence diagram in a viewport: page wheel untouched until focused, focused wheel, PageDown, frozen header, `m` minimap, End, Esc
- `E2E_ONLY=file-source bash tests/e2e/third_party/tui_mermaid.sh` — ```mermaid file=: local .mmd rendered, URL refused (remote data is not supported), live reload of the .mmd, chart-check positions
- `E2E_ONLY=panel-browse bash tests/e2e/third_party/tui_mermaid.sh` — Live Panel md block with a long sequence diagram browsed through the same focus routing (keys badge, PageDown, header pinned, Esc)

### tui_navigation.sh — workspace router, overlay stack and right-click palettes through a real terminal (one TUI; each case starts and ends on the Agent view)
- `E2E_ONLY=column-browser bash tests/e2e/third_party/tui_navigation.sh` — New workspace column browser: browse past five columns, wheel back to an ancestor, blank click keeps descendants, Ctrl+N creates folders
- `E2E_ONLY=sidebar-palette bash tests/e2e/third_party/tui_navigation.sh` — footer right-click quick actions palette (modifier taps stay with the PTY), Collapse / Expand sidebar tile
- `E2E_ONLY=spotlight-routes bash tests/e2e/third_party/tui_navigation.sh` — F2 Spotlight Rank, Alt+Down target typing, Dir / Workflow / Terminal / Helix / Back routes, terminal palette Esc
- `E2E_ONLY=agent-actions bash tests/e2e/third_party/tui_navigation.sh` — Restart agent child and confirmation each closed by one Esc, Enter reopens child
- `E2E_ONLY=pane-header-palette bash tests/e2e/third_party/tui_navigation.sh` — right-click on the empty pane header opens pane operations (Add agent tab...)
- `E2E_ONLY=workspace-actions bash tests/e2e/third_party/tui_navigation.sh` — workspace right-click: Change directory draft survives a palette and the async image gallery, Close workspace confirmation cancelled

### tui_nmk.sh — the terminal NMK UI on a private tmux PTY (two gsdv scenes, each its own process)
Alias: `GSDV_TUI_E2E_SCENE=replies` (= reply-panel).
- `E2E_ONLY=native-ptys sh tests/e2e/third_party/tui_nmk.sh` — canvas / node menus, Codex and Claude native PTYs in the canvas, slash menus, right-click, local replies, draft restore, provider / effort settings
- `E2E_ONLY=reply-panel sh tests/e2e/third_party/tui_nmk.sh` — reply list with only the N's questions (deliveries never shown), native terminal, typed-text restore, manager restoration, O-41 answered N keeps its terminal until F7

### tui_nmk_feed.sh — NMK reply area in the TUI (待确认 │ 文档变更), at 139x69 and 100x30
- `E2E_ONLY=questions-only sh tests/e2e/third_party/tui_nmk_feed.sh` — no M question / report / request / delivery / hold / handoff reaches the user's screen
- `E2E_ONLY=doc-feed sh tests/e2e/third_party/tui_nmk_feed.sh` — a 文档变更 row opens its change in the right panel and the ledger row reads `read: true`; the committer comes to the center; another row switches the panel, the same row again keeps it

### tui_nmk_menu.sh — NMK context actions in the TUI: canvas, node, K and terminal menus; each Escape dismisses one modal
Modes (second argument, not E2E_ONLY): `attention` (--user holds through their Ns, ledger holds released by the answers), `git-entry` (first workflow of a new repository, terminal NMK Git entry).
- `E2E_ONLY=k-row-clicks sh tests/e2e/third_party/tui_nmk_menu.sh` — 1-2: right click on every K row (wrapped rows) opens its menu; left click on a lower K row opens its pane
- `E2E_ONLY=menu-runs-nothing sh tests/e2e/third_party/tui_nmk_menu.sh` — 3: opening M1's menu and clicking beside it (outside click) run no item
- `E2E_ONLY=canvas-actions sh tests/e2e/third_party/tui_nmk_menu.sh` — 4: canvas gaps and the overflow control open the NMK actions; NMK Settings… opens the model settings table; generic Quick actions outside the canvas create no scheduler
- `E2E_ONLY=workflow-typing sh tests/e2e/third_party/tui_nmk_menu.sh` — 5: text typed while the Workflow has focus only navigates: no scheduler, pause kept, ignored-text notice
- `E2E_ONLY=reply-pane-input sh tests/e2e/third_party/tui_nmk_menu.sh` — 7 (O-41, own gsdv): the reply pane closing under the user holds keys with a visible notice (they reach neither terminal nor Workflow), Esc hands them back; the answered N keeps its terminal; F7 returns input to the upper terminal

### tui_nmk_question_detail.sh — a user question end to end in the TUI: with a detail (`ask-user --detail-file`), and asked by a K or an M (relayed to the intent's N)
- `E2E_ONLY=detail sh tests/e2e/third_party/tui_nmk_question_detail.sh` — the ledger keeps the detail (missing file / over 32 KiB refused), the K's hold waits for the question, at 139x69 and 100x30 its row opens the right panel with the detail, the answer releases the hold (auto_continue) and the question leaves the list
- `E2E_ONLY=relayed sh tests/e2e/third_party/tui_nmk_question_detail.sh` — only Ns talk with the user: a K's (`--change` refused) and m1's `ask-user` (one intent line, no `--change`) get `answerer` the intent N (`worker` / `manager` the asker, journal `ask_user` names it), the N reads 「[待你问用户] dX 来自 k1（c1）：…」 with 选项 / 推荐, both sit under the N's row, which opens the N's terminal and panel; the K may not answer; the N answers -> the K reads 「dX 用户答复：…」; m1 `block --wait` on its question reads the answer only in its release note; the N's withdraw reaches the K; an old store's `source_n` decision loads and is written back as `answerer`

### tui_nmk_reply_titles.sh — NMK reply area clicks in the TUI, one N per intent
- `E2E_ONLY=reply-clicks sh tests/e2e/third_party/tui_nmk_reply_titles.sh` — the divider above the M tab row takes no click, the last reply's detail row opens its N and the question panel, the M1 tab opens M1

### tui_nmk_tree.sh — the NMK view's cross-repository tree in the TUI: three repositories, a coordination task with ↗ References, one developing and one waiting change (one TUI session)
- `E2E_ONLY=tree-status bash tests/e2e/third_party/tui_nmk_tree.sh` — all repositories in one tree; narrow titles cut with "…"; F5 widens it: full titles and statuses (`K1 开发中`, `等 d5 · N 分钟`), Esc narrows; the reply area has 待确认 │ 文档变更, no 进度 tab
- `E2E_ONLY=fold bash tests/e2e/third_party/tui_nmk_tree.sh` — the ▾ of a repository folds it (the folded row shows `(1) K1 开发中`), ▸ unfolds it
- `E2E_ONLY=reference-jump bash tests/e2e/third_party/tui_nmk_tree.sh` — a `↗ svc-b#bbbbbb` row under the coordination task jumps into folded svc-b: unfolded, bbbbbb selected
- `E2E_ONLY=row-opens-doc bash tests/e2e/third_party/tui_nmk_tree.sh` — a click on a tree row opens its Markdown in the center
- `E2E_ONLY=change-note bash tests/e2e/third_party/tui_nmk_tree.sh` — F5, `e`, text, Enter on a task: its owner N reads 「用户对 orbitws#p001/t001 fav 说：…」 (mailbox) and opens in the center
- `E2E_ONLY=quit-unsaved bash tests/e2e/third_party/tui_nmk_tree.sh` — Ctrl+Q with an unsaved Markdown edit asks 退出前保存修改？; Cancel keeps the TUI, Discard quits without writing

### tui_nmk_workspace.sh — multi-repo NMK roles in the TUI: workspace N, report to a repository (one TUI session)
- `E2E_ONLY=workspace-n-takeover sh tests/e2e/third_party/tui_nmk_workspace.sh` — workspace N: notify refused as removed, prompt lists the repositories, its spec edit of an intent task hands it to N · fav-delete; the takeover ([接手 from n-ws]) is delivered once, no done
- `E2E_ONLY=report-to-repo sh tests/e2e/third_party/tui_nmk_workspace.sh` — M's `report` to a repository without an intent reaches the workspace N, naming the node

### tui_notices.sh — the TUI's core toasts go on their own after their lifetime and never take keys (one TUI)
- `E2E_ONLY=warning-toast bash tests/e2e/third_party/tui_notices.sh` — Restart agent -> Resume session without a recorded session: warning toast ("No session to resume — started a new session"), keys still reach the agent, gone after the 8 s warning lifetime (not before 5 s)
- `E2E_ONLY=success-toast bash tests/e2e/third_party/tui_notices.sh` — Restart agent -> New session: success toast gone within the 4 s lifetime
- `E2E_ONLY=copy-path-toast bash tests/e2e/third_party/tui_notices.sh` — Workflow -> right-click Root -> Copy path shows "Workflow path copied" and leaves on its own

### tui_pomodoro.sh — Pomodoro: the core clock drives the TUI rest screen, which owns all input while resting (typed text never reaches the Agent) and gives it back after Esc
- `bash tests/e2e/third_party/tui_pomodoro.sh` — (single case) Pomodoro: the core clock drives the TUI rest screen, which owns all input while resting (typed text never reaches the Agent) and gives it back after Esc

### tui_proxy_settings.sh — TUI proxy settings persist and restart open Agent PTYs with the new environment
- `bash tests/e2e/third_party/tui_proxy_settings.sh` — (single case) TUI proxy settings persist and restart open Agent PTYs with the new environment

### tui_shift_selection_freeze.sh — Shift native selection freezes TUI writes while Agent rendering continues
- `bash tests/e2e/third_party/tui_shift_selection_freeze.sh` — (single case) Shift native selection freezes TUI writes while Agent rendering continues

### tui_store_unreadable.sh — a store this version cannot read (old NMK ledger) opens with a warning banner; the file stays byte-for-byte
- `bash tests/e2e/third_party/tui_store_unreadable.sh` — (single case) a store this version cannot read (old NMK ledger) opens with a warning banner; the file stays byte-for-byte through startup saves and quitting

### tui_workflow_agent_quick_reply.sh — the Workflow page agent area has the quick-reply strip ("ok · next"); a chip types its reply and Enter into that Workflow Agent
- `bash tests/e2e/third_party/tui_workflow_agent_quick_reply.sh` — (single case) the Workflow page agent area has the quick-reply strip ("ok · next"); a chip types its reply and Enter into that Workflow Agent

### tui_workflow_column_sort.sh — every TUI Workflow column sorts by visible names, not stable IDs
- `bash tests/e2e/third_party/tui_workflow_column_sort.sh` — (single case) every TUI Workflow column sorts by visible names, not stable IDs

### tui_workflow_external_step_refresh.sh — externally added workflow steps refresh an already-open TUI Workflow tree
- `bash tests/e2e/third_party/tui_workflow_external_step_refresh.sh` — (single case) externally added workflow steps refresh an already-open TUI Workflow tree

## Agents and providers (real CLIs)

### agent_busy_delivery.sh — real codex / claude CLIs against a loopback model: input typed while the agent is busy reaches the provider (needs `codex` and `claude` on PATH, no login)
Explicit args still work: `sh tests/e2e/third_party/agent_busy_delivery.sh <codex|claude> [mode]` runs that one mode; no args runs every case.
- `E2E_ONLY=codex-busy sh tests/e2e/third_party/agent_busy_delivery.sh` — codex TUI: idle input and input typed while busy both reach the provider, reply rendered
- `E2E_ONLY=codex-draft sh tests/e2e/third_party/agent_busy_delivery.sh` — codex TUI: busy input with an unsent composer draft (observes whether the draft joins the message)
- `E2E_ONLY=codex-queue sh tests/e2e/third_party/agent_busy_delivery.sh` — `codex queue --thread` delivers a busy message; the local composer draft survives until a separate Enter
- `E2E_ONLY=codex-queue-idle sh tests/e2e/third_party/agent_busy_delivery.sh` — codex queue to an idle thread after folder trust (thread id registered only after approval); draft preserved
- `E2E_ONLY=codex-app sh tests/e2e/third_party/agent_busy_delivery.sh` — codex app-server: turn/steer into a busy turn, NMK token visible in the provider shell, steer to a finished turn refused
- `E2E_ONLY=claude-busy sh tests/e2e/third_party/agent_busy_delivery.sh` — claude TUI: idle input and input typed while busy both reach the provider, reply rendered
- `E2E_ONLY=claude-draft sh tests/e2e/third_party/agent_busy_delivery.sh` — claude TUI: busy input with an unsent composer draft (observes whether the draft joins the message)
- `E2E_ONLY=claude-inbox sh tests/e2e/third_party/agent_busy_delivery.sh` — claude cross-session inbox (messaging socket from the SessionStart hook) delivers a busy message; draft survives until Enter
- `E2E_ONLY=claude-inbox-idle sh tests/e2e/third_party/agent_busy_delivery.sh` — claude cross-session inbox to an idle session; draft preserved
- `E2E_ONLY=claude-stream sh tests/e2e/third_party/agent_busy_delivery.sh` — `claude -p --input-format stream-json`: busy input reaches the same process and the assistant reply returns

### claude_nested_session.sh — probe with the real `claude` and a loopback Messages API: CLAUDE_PID in a hook names the Claude running it, so the gsdv Agent hook and a nested `claude -p` hook tell apart (needs `claude` on PATH)
- `sh tests/e2e/third_party/claude_nested_session.sh` — (single case) probe with the real `claude` and a loopback Messages API: CLAUDE_PID in a hook names the Claude running it, so the gsdv Agent hook and a nested `claude -p` hook tell apart (needs `claude` on PATH)

### claude_provider.sh — TUI provider selection and Claude provider precedence against a loopback gateway (needs `claude` on PATH)
- `bash tests/e2e/third_party/claude_provider.sh` — (single case) TUI provider selection and Claude provider precedence against a loopback gateway (needs `claude` on PATH)

### claude_retry_probe.sh — Claude retry backoff and budget against a loopback-only gateway (needs `claude` on PATH)
- `bash tests/e2e/third_party/claude_retry_probe.sh` — (single case) Claude retry backoff and budget against a loopback-only gateway (needs `claude` on PATH)

### claude_trust.sh — real Claude Code in a linked worktree of an untrusted repository stops at the trust dialog (trust lands on the main repository; --dangerously-skip-permissions does not skip it) (O-10, needs `claude`)
- `sh tests/e2e/third_party/claude_trust.sh` — (single case) real Claude Code in a linked worktree of an untrusted repository stops at the trust dialog (trust lands on the main repository; --dangerously-skip-permissions does not skip it) (O-10, needs `claude`)

### codex_daemon_hooks.sh — a plain gsdv Codex Agent learns its session while the user's Codex background server runs; Restart agent -> Resume session continues it (hooks carry the Agent id; needs `codex`)
- `sh tests/e2e/third_party/codex_daemon_hooks.sh` — (single case) a plain gsdv Codex Agent learns its session while the user's Codex background server runs; Restart agent -> Resume session continues it (hooks carry the Agent id; needs `codex`)

### codex_trust.sh — real Codex's folder trust rules and the one-shot trust override gsdv gives NMK sessions (O-10); needs `codex` on PATH
- `E2E_ONLY=untrusted-prompt sh tests/e2e/third_party/codex_trust.sh` — 1: a linked worktree of a never-trusted repository stops at "Trust this folder?", naming the main repository root
- `E2E_ONLY=cwd-override sh tests/e2e/third_party/codex_trust.sh` — 2: one-shot `-c projects={"<cwd>"={trust_level="trusted"}}` inline table skips the prompt (path with dots); no trust entry written to CODEX_HOME
- `E2E_ONLY=root-override sh tests/e2e/third_party/codex_trust.sh` — 3: trusting only the main repository root also skips the prompt; no trust entry written
- `E2E_ONLY=dotted-key sh tests/e2e/third_party/codex_trust.sh` — 4: the dotted key form `projects."<path>".trust_level` does not work for paths; no trust entry written

## Git mechanisms

### git_advance_unchecked.sh — git mechanism of NMK `advance` when the target branch is not checked out: update-ref CAS refuses a stale old value, worktree list names the holding worktree, two-tree read-tree there refuses an edited / untracked path, prepared update-ref --stdin locks the ref
- `sh tests/e2e/third_party/git_advance_unchecked.sh` — (single case) git mechanism of NMK `advance` when the target branch is not checked out: update-ref CAS refuses a stale old value, worktree list names the holding worktree, two-tree read-tree there refuses an edited / untracked path, prepared update-ref --stdin locks the ref

### git_byte_exact.sh — git moves bytes verbatim for NMK (I-29): with global / system config ignored, attributes from the empty tree and -c overrides, commit / worktree / checkout / merge / read-tree / migration diff-tree + apply keep every byte (CRLF, autocrlf, .gitattributes); a control run shows the rewrite
- `sh tests/e2e/third_party/git_byte_exact.sh` — (single case) git moves bytes verbatim for NMK (I-29): with global / system config ignored, attributes from the empty tree and -c overrides, commit / worktree / checkout / merge / read-tree / migration diff-tree + apply keep every byte (CRLF, autocrlf, .gitattributes); a control run shows the rewrite

### git_spec_checkout.sh — git mechanism of the gsdv spec checkout (spec_source.rs): private GIT_INDEX_FILE + GIT_WORK_TREE materialize gsdv-spec only, two-tree read-tree -m -u keeps unrelated edits and refuses conflicting ones, write-tree + mktree + commit-tree graft, user directory on another branch untouched
- `sh tests/e2e/third_party/git_spec_checkout.sh` — (single case) git mechanism of the gsdv spec checkout (spec_source.rs): private GIT_INDEX_FILE + GIT_WORK_TREE materialize gsdv-spec only, two-tree read-tree -m -u keeps unrelated edits and refuses conflicting ones, write-tree + mktree + commit-tree graft, user directory on another branch untouched

### git_trunk_advance.sh — prepared ref transactions with fast-forward checkout updates (trunk advance: uncommitted changes, index, concurrent commit CAS)
- `sh tests/e2e/third_party/git_trunk_advance.sh` — (single case) prepared ref transactions with fast-forward checkout updates (trunk advance: uncommitted changes, index, concurrent commit CAS)

## GUI, Web and platform

### cow_clone.sh — the copy-on-write clone gsdv seeds a new tree's ignored build state with (macOS clonefile(2), Linux cp --reflink=always)
- `E2E_ONLY=clone-fidelity sh tests/e2e/third_party/cow_clone.sh` — a 512 MB + 3000-file clone is near-instant, shares blocks (df delta), keeps mtimes, content and symlinks, writes to the clone leave the source alone
- `E2E_ONLY=non-cow-refused sh tests/e2e/third_party/cow_clone.sh` — where the filesystem cannot clone (another volume: HFS+ disk image on macOS, COW_PLAIN_DIR or btrfs nodatacow on Linux) the clone fails and copies nothing; control: macOS `cp -c` silently copies

### egui_antd.sh — macOS cargo test runner for egui-antd display tests: signs a private copy of the test executable (not run on its own)
- `bash tests/e2e/third_party/egui_antd.sh "" --test display_e2e listy` — (single case) macOS cargo test runner for egui-antd display tests: signs a private copy of the test executable (not run on its own)

### egui_kit_devtools.sh — egui devtools inspector against the native antd Gallery window (real window)
- `bash tests/e2e/third_party/egui_kit_devtools.sh` — (single case) egui devtools inspector against the native antd Gallery window (real window)

### egui_strut_fallback.sh — egui 0.38 mechanism behind inline formulas: the U+0091 strut reaches the Lowest-priority GlyphRasterizer and advances exactly the requested width with SystemFontProvider installed (U+FFFC does not)
- `sh tests/e2e/third_party/egui_strut_fallback.sh` — (single case) egui 0.38 mechanism behind inline formulas: the U+0091 strut reaches the Lowest-priority GlyphRasterizer and advances exactly the requested width with SystemFontProvider installed (U+FFFC does not)

### gsdv_hook_macos.sh — macOS launch latency of the installed hook binary vs two isolated copies
- `bash tests/e2e/third_party/gsdv_hook_macos.sh target/release/gsdv 125` — (single case) macOS launch latency of the installed hook binary vs two isolated copies

### spotlight_mode.sh — desktop app under Xvfb: spotlight state from Codex hooks through the remote API and the store (needs Xvfb)
- `bash tests/e2e/third_party/spotlight_mode.sh target/debug/gsdv 20179` — (single case) desktop app under Xvfb: spotlight state from Codex hooks through the remote API and the store (needs Xvfb)

### tmux_sync_capture.sh — tmux and synchronized output (DEC mode 2026): capture-pane mid-frame is half a frame with synchronized_output_flag 1, a finished frame clears it, a stalled frame is cleared after about 1 s (what tmux_capture relies on)
- `sh tests/e2e/third_party/tmux_sync_capture.sh` — (single case) tmux and synchronized output (DEC mode 2026): capture-pane mid-frame is half a frame with synchronized_output_flag 1, a finished frame clears it, a stalled frame is cleared after about 1 s (what tmux_capture relies on)

### web_nmk_page.sh — remote Web NMK page API against the real TUI with stub providers: questions, snapshot pushes, input to an NMK agent, its Live Panel, session stream, served bundle
- `sh tests/e2e/third_party/web_nmk_page.sh` — (single case) `/api/nmk` lists the user's question with its agent, choices, pick and waited minutes, and the shared tree rows; `/api/nmk/tell` (「改」) reaches the owner N; a stopped N's session socket says `agent_not_running`; input starts the N and reaches its terminal; `/api/nmk/ws` pushes again after a new question; the panel socket returns the N's Markdown with the chart as a figure placeholder (other agents see none); session_reset for the running N; `/` serves the NMK bundle

### web_spotlight_mode.sh — served Web bundle spotlight mode through an existing headless Chrome CDP endpoint (needs Chrome CDP)
- `bash tests/e2e/third_party/web_spotlight_mode.sh http://127.0.0.1:9448 http://127.0.0.1:4184` — (single case) served Web bundle spotlight mode through an existing headless Chrome CDP endpoint (needs Chrome CDP)

### web_terminal_real_agent_scroll.sh — Web terminal native session-history scrolling and reconnect with a real agent through Chrome CDP (needs Chrome CDP)
- `bash tests/e2e/third_party/web_terminal_real_agent_scroll.sh http://127.0.0.1:9518 http://127.0.0.1:20051 codex` — (single case) Web terminal native session-history scrolling and reconnect with a real agent through Chrome CDP (needs Chrome CDP)

### system/gui_remote_agent_image.sh — remote Agent image API against the native macOS GUI (real window, not part of regular runs)
- `sh tests/e2e/system/gui_remote_agent_image.sh target/debug/gsdv` — (single case) POST /api/agent/image puts the PNG on the window clipboard and writes the paste key (Ctrl+V) to the Agent PTY (200); a malformed image is refused (400); the user text clipboard is restored

## TeX, fonts and painting

### rtex_corpus.sh — rtex typesets the formula corpus with real LaTeX against the XeTeX reference: coverage, wd/ht/dp in sp, box dumps (Tectonic reference cache)
- `sh tests/e2e/third_party/rtex_corpus.sh` — (single case) rtex typesets the formula corpus with real LaTeX against the XeTeX reference: coverage, wd/ht/dp in sp, box dumps (Tectonic reference cache)

### rtex_etrip.sh — e-TeX's e-TRIP test for rtex (compatibility and extended mode, etrip.diffs)
- `sh tests/e2e/third_party/rtex_etrip.sh` — (single case) e-TeX's e-TRIP test for rtex (compatibility and extended mode, etrip.diffs)

### rtex_latex_format.sh — rtex INITEX reads unmodified latex.ltx with expl3, dumps latex.fmt, and a document with article and amsmath runs without errors
- `sh tests/e2e/third_party/rtex_latex_format.sh` — (single case) rtex INITEX reads unmodified latex.ltx with expl3, dumps latex.fmt, and a document with article and amsmath runs without errors

### rtex_tectonic.sh — rtex vs Tectonic (XeTeX, plain) on the INITEX-level cases of crates/rtex/tests/cases, transcripts compared (STRICT cases line for line)
- `sh tests/e2e/third_party/rtex_tectonic.sh` — (single case) rtex vs Tectonic (XeTeX, plain) on the INITEX-level cases of crates/rtex/tests/cases, transcripts compared (STRICT cases line for line)

### rtex_tfm.sh — rtex TFM loading (read_font_info) prints the same cmr10 fontdimens, character dimensions and kerns as Tectonic
- `sh tests/e2e/third_party/rtex_tfm.sh` — (single case) rtex TFM loading (read_font_info) prints the same cmr10 fontdimens, character dimensions and kerns as Tectonic

### rtex_tikz_corpus.sh — rtex runs real PGF/TikZ: the TikZ corpus typesets through texmath like the Tectonic reference, and gsdv's PGF driver draws like dvipdfmx's
- `sh tests/e2e/third_party/rtex_tikz_corpus.sh` — (single case) rtex runs real PGF/TikZ: the TikZ corpus typesets through texmath like the Tectonic reference, and gsdv's PGF driver draws like dvipdfmx's

### rtex_trip.sh — Knuth's trip test (tripman) for rtex: tripin.log, trip.log, trip.fot within the allowed differences
- `sh tests/e2e/third_party/rtex_trip.sh` — (single case) Knuth's trip test (tripman) for rtex: tripin.log, trip.log, trip.fot within the allowed differences

### texbundle_corpus.sh — texbundle ships the TeX runtime in gsdv: corpus acceptance from the embedded bundle alone (first use timed, 669/669, Type 1 fonts for every glyph, MANIFEST sha256)
- `sh tests/e2e/third_party/texbundle_corpus.sh` — (single case) texbundle ships the TeX runtime in gsdv: corpus acceptance from the embedded bundle alone (first use timed, 669/669, Type 1 fonts for every glyph, MANIFEST sha256)

### texbundle_tikz.sh — texbundle ships PGF/TikZ: the TikZ corpora typeset from the bundle alone give exactly the results of a disk TeX tree
- `sh tests/e2e/third_party/texbundle_tikz.sh` — (single case) texbundle ships PGF/TikZ: the TikZ corpora typeset from the bundle alone give exactly the results of a disk TeX tree

### texmath_corpus.sh — texmath formula sessions on the formula corpus: in-memory latex.fmt equals the disk-built one, box sizes equal the reference, one engine typesets all samples, reuse = fresh
- `sh tests/e2e/third_party/texmath_corpus.sh` — (single case) texmath formula sessions on the formula corpus: in-memory latex.fmt equals the disk-built one, box sizes equal the reference, one engine typesets all samples, reuse = fresh

### texpaint_corpus.sh — texpaint draws the formula corpus like the TeX reference: ink IoU and bounding boxes against CoreGraphics renders of the Tectonic PDFs (macOS)
- `sh tests/e2e/third_party/texpaint_corpus.sh` — (single case) texpaint draws the formula corpus like the TeX reference: ink IoU and bounding boxes against CoreGraphics renders of the Tectonic PDFs (macOS)

### texpaint_stroke.sh — texpaint strokes paths as PDF does: caps, joins, miter limits, dashes, curves, CTMs against CoreGraphics (IoU >= 0.98), dashed 200-segment stroke under 200 µs
- `sh tests/e2e/third_party/texpaint_stroke.sh` — (single case) texpaint strokes paths as PDF does: caps, joins, miter limits, dashes, curves, CTMs against CoreGraphics (IoU >= 0.98), dashed 200-segment stroke under 200 µs

### texpaint_tikz.sh — texpaint draws TikZ pictures (TikZ, driver and paint corpora: shadings, transparency, blend modes, patterns, fadings) like a PDF viewer
- `sh tests/e2e/third_party/texpaint_tikz.sh` — (single case) texpaint draws TikZ pictures (TikZ, driver and paint corpora: shadings, transparency, blend modes, patterns, fadings) like a PDF viewer

### texware_dvitype.sh — texware DVItype on real DVI files: rtex sample at output levels 4 and 2, Tectonic XDV identification lines
- `sh tests/e2e/third_party/texware_dvitype.sh` — (single case) texware DVItype on real DVI files: rtex sample at output levels 4 and 2, Tectonic XDV identification lines

### texware_pltotf.sh — texware PLtoTF / TFtoPL (tripman step 1): trip.pl round trip, cmr10 round trip, the TFM read the same by rtex and Tectonic
- `sh tests/e2e/third_party/texware_pltotf.sh` — (single case) texware PLtoTF / TFtoPL (tripman step 1): trip.pl round trip, cmr10 round trip, the TFM read the same by rtex and Tectonic

### type1_amsfonts.sh — crates/type1 on real Type 1 fonts (AMS fonts, rsfs) through crates/type1/examples/check.rs
- `E2E_ONLY=golden sh tests/e2e/third_party/type1_amsfonts.sh` — spec vectors: charstring encoding and eexec encryption, synthetic PFA / PFB, flex and hint replacement, seac, cmr10 glyphs against the AFM
- `E2E_ONLY=verify sh tests/e2e/third_party/type1_amsfonts.sh` — every glyph of every amsfonts / rsfs pfb: path, advance and bbox equal to fontTools (type1_bounds.py, needs python3 fontTools), bbox / WX / Encoding equal to the AFM, advance equal to the TFM
- `E2E_ONLY=fuzz sh tests/e2e/third_party/type1_amsfonts.sh` — random truncations and byte changes (raw and decrypted program) of a few fonts: errors allowed, panics not
