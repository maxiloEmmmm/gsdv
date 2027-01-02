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
- Older per-script variables (`NMK_MR_ONLY`, `GSDV_TUI_E2E_SCENE`) still work as aliases when
  `E2E_ONLY` is unset.
- Scripts find their gsdv binary themselves (`tests/e2e/fixtures/gsdv_binary.sh`); set
  `GSDV_E2E_BINARY` or pass a path to test another one.
- The filter lives in `tests/e2e/fixtures/e2e_cases.rb` (Ruby scripts) and
  `tests/e2e/fixtures/e2e_cases.sh` (shell scripts).

A script listed with a single bullet marked "(single case)" is one sequence; run it whole.

## NMK (N:M:K scheduling)

All NMK scripts are v2 (docs/nmk-v2.md) and use the fake provider v2; none starts a real Claude or
Codex. Scenarios marked ★ (pitfalls D/E/F) are meant to be run repeatedly. The v2 fixtures:
`tests/e2e/fixtures/nmk_v2_tui.rb` (NmkV2Tui: workspace with one project `workspace#p001`, ledger
written before start, agents opened like the user), `nmk_v2_docs.rb` (spec files, restarts with
an edited ledger, `saved` waits for the debounced ledger), `nmk_v2_scene.rb` (NmkScene: steps
with one case each, M / K flows), `nmk_v2_nav.rb` (NS tabs, tabs, `>_`, the right-click menu).

### NMK v2 fixtures and live harness (docs/nmk-v2.md §9)
- `tests/e2e/fixtures/nmk_provider_v2.rb` — fake `codex` / `claude` for v2 E2E (symlink it as both on PATH): records every input (`.inputs`: argv, terminal, queue, inbox) and gsdv's nudges (`.nudges`, `codex queue` and the Claude inbox socket); `.run` / `.on-line` / `.on-nudge` make the agent run `gsdv nmk …`, `{"as":"k13"}` as K k13 inside M (Codex sub-thread CODEX_THREAD_ID), a batch runs concurrently; `.hold` keeps the CLI from reading keys at launch; `.hook` sends any hook event; states are reported by OSC 7501 like the real CLIs, `.status` prints any report, `.no-status` is a CLI without it; SessionStart reported at launch (Claude) or first turn (Codex); `.busy`, `.busy-run`, `.spawn`, `.storm`, `.queue-error`, `reject-queue`, `fail-start-*`, `dialog-<id>` (held at launch, no session). Its header lists every file
- `sh tests/e2e/live/claude_session.sh run -- CMD…` — runs a live check under `~/.cache/gsdv-work/nmk-live/live.lock` with the one Claude session: fixed `ws/` git repository, persistent `store.json` as GSDV_STORE_PATH, guard shim first on PATH; afterwards the Claude project folder holds only `<session-id>.jsonl` and the guard rejected nothing (`check`, `status` alone)
- `sh tests/e2e/live/claude_session.sh selftest` — the harness, the guard and claude_keys.sh against `tests/e2e/fixtures/claude_stub.sh` in a throwaway state (never starts Claude): first launch pins the id, `--resume`/`-r`/`--resume=` pass, `--session-id`, `--continue`/`-c`, `--fork-session`, `-p`/`--print`, another id, a bare launch and flag clusters exit 97 without reaching claude, a second transcript or a lost id fails, a second run waits on the lock (75), `/clear` and kin refused
- `tests/e2e/fixtures/claude_guard.sh` — the `claude` guard shim: only `--resume <stored id>` once an id exists (the first launch gets `--session-id` from the shim), refusals exit 97 and are logged in `guard.log`
- `tests/e2e/live/claude_keys.sh [-L SOCKET] [--no-enter] TARGET TEXT` — types into a live Claude pane through tmux; refuses `/clear`, `/reset`, `/new`, `/resume`, `/continue`, `/branch`, `/fork` (exit 2)
- `sh tests/e2e/live/codex_live.sh env [DIR]` / `run -- CMD…` — isolated CODEX_HOME for live L1 / L2: only one provider table from `~/.codex/config.toml` (`CODEX_LIVE_PROVIDER`, else its `model_provider`), model gpt-6.2-sol (`CODEX_LIVE_MODEL` names another), effort high, `service_tier = "fast"`, auth.json copied when it needs it (`CODEX_LIVE_PROVIDER=openai`, the built-in one, always: only while its token outlasts the run); prints no secrets, never writes `~/.codex`
- `ruby tests/e2e/live/nmk_live.rb DIR up|down|screen|show ID|click TEXT|type TEXT|events|rounds` — drives gsdv's real TUI in DIR (its `workspace/` is made by the caller) for L1-L3 step by step, with real CLIs: every role pinned to that provider / gpt-6.2-sol / high, gsdv's skills copied into the isolated CODEX_HOME; `NMK_LIVE_M=claude` inside `claude_session.sh run` for L3

### nmk_antispin.sh — spin breaker (§11 「空转熔断」, pitfall 15)
- `sh tests/e2e/third_party/nmk_antispin.sh` — (single case) 5 rounds of redispatching an amended change and 5 own turns with new commands are not marked; empty turns mark 疑似空转 (journal `spin`), the process keeps running, progress clears it

### nmk_autocrlf.sh — the user's git settings (pitfall 24)
- `sh tests/e2e/third_party/nmk_autocrlf.sh` — (single case) global `core.autocrlf=true` and a sparse checkout without gsdv-spec: loads stay stable (no route question or mail for unchanged nodes, also for two project folders sharing one ID), a spec edit replies, a delivery with CRLF bytes lands byte for byte

### nmk_block_wait.sh — M `block` / `continue` (pitfalls D, 25)
- `sh tests/e2e/third_party/nmk_block_wait.sh` — (single case) `block C REASON --wait c --wait d`: the K's result refused naming both, one done keeps it, both -> one DependencyMet mail; a second block replaces; itself / landed / unknown / other M's change refused; `--hold land` lands only after its target; a hold survives a restart; the trunk in another worktree of the user with an overlapping edit pauses the landing naming worktree and path, M mailed once (合入受阻), not retracted; cleared + `continue` lands; `continue` with nothing held refused; `depend` / `block` that would close a circle, through holds or 前置, refused naming it; an accepted change whose delivery is missing in the ledger is held naming that, M mailed, nothing lands, the step stays open

### nmk_cancel.sh — `cancel C REASON` and mail that follows a change (pitfalls 9, 10)
- `sh tests/e2e/third_party/nmk_cancel.sh` — (single case) the main dialogue cancels c1: its question withdrawn, its worktree gone with unfinished work as wip on the kept branch, its K reads the earlier mail and the cancel once each, the change waiting on c1 gets one DependencyMet (「c1 已取消」), a later result refused, c1's read mail moved from the ledger to `log c1` while k2's unread one stays; refusals (another NS, M, K, twice, no reason, landed); mail on c3 moves with it from k3 to k4 and is read once, two equal mails both read, an unclaimed change's mail is M's; after a restart c1 stays cancelled and the Resume mail names only K with open changes; a cancel stops the running test, supersedes the pending round and lets the delivery waiting behind it go on; a change being squashed is not cancelled; a step deleted while its change lands: overtaken on the same branch it writes nothing and stays cancelled, on another target branch it goes in and ends landed

### nmk_capacity.sh — ★ how many K work under one M (pitfall F, scenarios 11, 16)
- `sh tests/e2e/third_party/nmk_capacity.sh` — (single case) 25 ready steps under m1: 25 `start` in one turn (status: 25 unclaimed, 有在途变更没人做), 20 `declare` in one turn (20 worktrees; status lists the 5 without K), 60 sibling reads at once (none refused), 20 deliveries at once, each landing frees its K for one of the 5 left, all 25 land within `GSDV_E2E_CAPACITY_SECS` (300); the M is asked about other code on main for one change at a time and at most once each; afterwards nothing open or marked, no nudge pile-up; prints the timings

### nmk_ledger.sh — ledger and command skeleton through the real TUI
- `sh tests/e2e/third_party/nmk_ledger.sh` — (single case) a fresh store gets NS Main in `<store dir>/nmk/<xxh3(workspace)>/ledger.json`; the v1 `nmk` store key is neither read nor migrated (gone after the next save); sessions in the ledger survive restarts (the main dialogue resumes its thread); a failed ledger write pauses NMK (write commands refused, `whoami --json` names it, a toast) and keeps the old file, the next good save resumes; `whoami` for the main dialogue, an N and an M; `--as k1` inside M is m1:k1 (journal too), `--as` from an N and a K context without `--as` are refused; every M / K reply ends with 「未读 N 条」

### nmk_done.sh — finished work in files of its own (docs/nmk-workflow.md 「台账」)
- `sh tests/e2e/third_party/nmk_done.sh` — (single case) a landed change, a cancelled one and an answered question leave ledger.json for `done/<ID>.json`; `change`, `question`, `questions --all` still say everything, the mail that lets a waiting change go on quotes the answer, a verdict on a finished round is refused; `done/` not writable: the change stays in the ledger in full and goes with the next write; a file gone: the reply names it; a full older ledger is moved out at the start by itself with nothing lost, another start changes nothing

### nmk_joint.sh — joint acceptance (docs/nmk-workflow.md 「谁做联合验收」)
- `sh tests/e2e/third_party/nmk_joint.sh` — (single case) `joint STEP --wait STEP…` by a main dialogue; a task, the step itself, a circle and an M refused; no start or `activate` without a case titled 联合验收…; the K's early `result` refused naming what is left, shown as waiting in `change`, the ledger and on the step's row, kept over a restart; one [等待结束] when all landed; `--note` refused for such a case; a step taken up again holds it once more; a step without a commit lands and is checked off; a step added while under way counts at once and mails the M; the step dropped or `--off` lets the K go on; delivered and not landed: a part taken up again and cancelled, an unrelated landing or a step less lands it as delivered, a part landed again or a step added sends it back naming the changes, a delivery without the record (older gsdv) lands

### nmk_lifecycle.sh — process lifecycle (§3, scenarios 18, 35)
- `sh tests/e2e/third_party/nmk_lifecycle.sh` — (single case) an M with work comes back on each of three gsdv starts with a Resume mail naming only K with open changes and, as first prompt, the rules and then the inbox; an M without work or stopped by its main dialogue does not; Codex flags per role; an unshown idle N parks and resumes its own session, the main dialogue keeps running and resumes after a gsdv restart (also after a nested `codex exec` SessionStart); `m stop` without open changes ends the M and its runner, mail does not restart it; with open changes it is refused until `--force`; `m start` brings it back to its inbox; an NS and an M renamed by a right click without a restart, an NS removed that way and back with its session; remembered Agents view: the M with work come back without opening N:M:K, nothing starts before the lease gate passed, without work or without a ledger; no git identity (empty `GIT_CONFIG_GLOBAL`) holds the M with reason and fix, it starts once set, no worktree without one; an M and a Claude N held by a dialog are marked 没连上 until they register, a Codex N waiting for the user is not; runners left by a killed M or a killed gsdv end before the M starts again, the new M's stay

### nmk_mail_nudge.sh — the fallback nudge (§4, pitfalls 1-4)
- `sh tests/e2e/third_party/nmk_mail_nudge.sh` — (single case, four runs) 50 mails in a second -> one nudge, read + one mail -> one more, mail read in time -> none, a busy M gets one all the same; a failed `codex queue` is retried once an interval later; Claude through its inbox socket, a sub-agent's hook events never mark the M busy; N and main dialogue get no input; no /tmp/gsdv files; the 50 read mails of cancelled changes leave ledger.json (it shrinks) and `log C` has the full text. Quiet run: an M without a command of its own or its K for `GSDV_NMK_QUIET_NUDGE_SECS` gets the todo text (open change to move, step never started; 「看看 inbox」 when only mail is left, also after a lost nudge), once per interval, not while its K runs commands nor when its work waits; a Claude command registers session and socket, a nested claude replaces neither; nothing while the user paused the workspace. Urgent run: a failed test (twice in a row) and the answer to a K's question nudge the M at once, still one until `inbox`; ordinary mail waits its time, the waiting mail once resumed

### nmk_multirepo.sh — several repositories under a non-git top level (pitfalls G)
- `sh tests/e2e/third_party/nmk_multirepo.sh` — (single case) svc/alpha and svc/beta: beta's directory on feature with an uncommitted spec edit, the load still reads main, nothing in the directory moves, no worktree registered; n1's `spec add-step beta#p001/t001` lands on beta's main before References; `branch beta release/1.0 --from main` creates the target; the beta change's worktree and branch live in beta and land on release/1.0, alpha's on alpha's main; nothing crosses repositories; svc/gamma joining later is only a baseline (no mail, no 待确认), a later direct edit of one step is routed; `spec init delta` in a repository without a spec is routed

### nmk_pending_flow.sh — 待确认 items go to the agent that answers them (§6)
- `sh tests/e2e/third_party/nmk_pending_flow.sh` — (single case) a click on an item opens its step's N, created when there is none, with every item of the step in one line, each once per session; a new item alone; the N answers its own only; an item about no document goes to the main dialogue; items of several steps of one task go to the task's N at once, those in talk at a step's N too, which still answers its own

### nmk_pending_auto.sh — 待确认 items left lying are clicked by gsdv (§6)
- `sh tests/e2e/third_party/nmk_pending_auto.sh` — (single case, 5 and 10 minutes are 5 and 12 s) no N runs: both N and the main dialogue start, each with all its items, the center stays; running ones get a new item 12 s after their last turn or key, never in a turn; what gsdv or a click gave is not given again, nor after a restart; a refused or failed start is tried every 5 s and told once

### nmk_commands.sh — what the user agrees to in a conversation, and document routing (§1, §6, §11; pitfalls 33, 36)
- `sh tests/e2e/third_party/nmk_commands.sh` — (single case) `m|n|ns new`, `bind`, `unbind` take effect at once, nothing in 待确认, each role its own; an NS and an M renamed (IDs stay, a name stands for its NS), an NS removed and brought back by its name, refused with an open change; a document no NS claimed only in `docs --all`; assign and routing (step inherits its task's M, step-level assign overrides, an N bound to one M sends its step there; steps without an M: the write's reply tells the main dialogue or N what to ask); `m stop` with open changes needs `--force`; a plain agent's `spec add-step` raises one item, its `spec submit` with several M is told to ask the user

### nmk_doc_n.sh — a document's N and the 「which M」 item (§1, §6, §7)
- `sh tests/e2e/third_party/nmk_doc_n.sh` — (single case) new repository, project and empty task by NS Search's main dialogue: no item, listed in Search's tab N; the repository nobody claimed only behind the box, marked, until its N is opened in Main; a click on the task creates its N, told its document; its two steps are asked about in its reply, `assign --new` creates the M, one mail, both started, no click on 待确认; a repository with one project shows as one row with it (tab N, 文档, paths, the two documents' buttons, the role prompt; `docs` unchanged; the project's own N keeps its row), with two every level; direct commits: one item per piece of work, kept current, `--yes`, `--yes NAME`, `--no`, gone with its reason; finished documents and steps behind the box of tab N, renames; an older ledger's items and proposals

### nmk_active.sh — a document is worked on once the user begins it
- `sh tests/e2e/third_party/nmk_active.sh` — (single case) an inactive step: no mail, listed as 未激活, `start` refused; `activate` on its task mails the M, a later step goes to it at once; `deactivate` stops the open change (state, [停手], question withdrawn, `result` and `ask` refused), beginning one step again goes on with it; the same from the row's menu; a 待确认 item given to its agent reads 在谈; a ledger of an older gsdv: everything inactive, its open change stopped, no M started for it

### nmk_reads.sh — read commands of every role (plan §5)
- `sh tests/e2e/third_party/nmk_reads.sh` — (single case) `status` / `changes` (open changes and states, 停摆 on an M not running, 有在途变更没人做 on an idle M, 疑似空转), `change C`, `docs`, `todo` (each group, a waiting step, a cancelled change's step again, a step without an M), `questions` / `question D`, `log`, `overview` (its figures pass `chart-check --strict --render`), `--json`, the read limit per caller and K name (20 K in parallel pass, the 21st read of one K is refused with when to retry); a target branch behind a local bare remote is marked with its open change, no branch moves, the pull clears it, no / level / unreachable remote is silent

### nmk_reported_cases.sh — delivery proofs per case (§8 「保留」, pitfall 38)
- `sh tests/e2e/third_party/nmk_reported_cases.sh` — (single case) unknown case, case twice, `--machine` without `--run`, `--evidence` without `--ui`, the former `--cmd` and `--on`, missing case refused before anything runs; a failing `--run` tells the K the case and output and is not recorded; `--ui --evidence` runs nothing and goes to M review with the K's words and the kept file, accept lands; `--note` for a case naming lab1 is refused naming `--machine lab1`, for a plain case it goes to M, return reaches the K; AGENTS.md `## gsdv` and the Makefile include of `.gsdv/lease.mk` in the user's checkout stay out of the K branch and main, the result is not refused; a step written by hand without case IDs lands and is ticked, IDs written before the snapshot, no mail about them; cases added by hand meanwhile get theirs at `declare` / `result`; a malformed verification section or uncommitted edits in the way are refused at `start` with document and line

### nmk_restart.sh — unanswered questions over a restart (§10.7)
- `sh tests/e2e/third_party/nmk_restart.sh` — (single case) an M and its K each ask; after a restart the M's `inbox` lists both, the K's its own; only the asker withdraws; withdrawn questions leave both lists; a workspace closed during a test and opened again runs it once more and lands; gsdv killed (SIGKILL) during a test and started again: the old processes, checkouts and git records go, the run is done again, a run another gsdv holds stays

### nmk_roles.sh — identity of K inside M (pitfalls 7, 8)
- `sh tests/e2e/third_party/nmk_roles.sh` — (single case) `--as k13` inside m1 is m1:k13 (journal too); undeclared K, another K's change, another M's change, an M-only command, two changes without `--change` refused naming the holder; a script or nested CLI in a K's thread without `--as` refused; the caller is its process (m1's environment outside m1 and a detached process of m1 refused), a classic hook report from inside m1 dropped; `gsdv lease --as k13` holds as `<workspace>/m1/k13`

### nmk_spec.sh — spec writes and document change routing (§1, pitfalls I, 5, 11, 30, 31)
- `sh tests/e2e/third_party/nmk_spec.sh` — (single case) add-step replies once a load has it and names the M it went to; `fact`, `amend` (needs --invalidates, the new plan gets its document snapshot with an ID on every case, hand-written ones included); `spec drop` cancels the step's change and withdraws its question; a direct commit is found by gsdv's own look (30 s, no focus event, no command): the owning M is mailed, a deleted step's change is cancelled, and a look with nothing moved loads no documents; both remove its worktree; the main dialogue edits the step, then answers its K's question: the snapshot is renewed and the answer says the document rules, no `declare` left to the M; gsdv killed mid-commit leaves no lasting `main.lock`; `branch` lists the spec branch; `spec init` / `add-project` / `add-task` in a new repository, a task's first step reports only itself; `--coord` scaffolding; the plan snapshot records the coordination node above the step and `change C` names it; the feed counts the user's words (原话); switching the repository to a spec branch without the steps in progress, and back, cancels nothing

### nmk_spec_sections.sh — spec edit node boundaries
- `sh tests/e2e/third_party/nmk_spec_sections.sh` — (single case) paragraphs and `##` headings under a task or a step's appendix are body text (commit); a task edit carrying a step heading and text glued onto a step heading are refused; a References entry edit commits; add-step lands before `## References`

### nmk_stall.sh — ★ open changes nobody moves (§11 「停摆可见」, pitfalls D/E/F, scenarios 2, 12, 13, 18, 19, 20, 37)
- `sh tests/e2e/third_party/nmk_stall.sh` — (single case) 10 unclaimed changes on an idle M are marked for the main dialogue (有在途变更没人做) and the M (⚠无人认领); a busy M gets exactly one nudge for its unread mail, a K's reply carries 「未读」; empty turns (provider storm) mark 疑似空转 with the process kept and at most one nudge, then work lands; m1 killed by a signal twice while gsdv runs: gsdv sees it exit, does not restart it, marks 停摆 for every open change, `m start` resumes with the Resume mail; a forced stop with open changes is 停摆 with nothing lost, `m start` re-claims; the exclusive lease its K held stays listed and can be taken over and released; after a restart the K finds its refused last command and the reason with `log`

### nmk_land_tests.sh — the target branch got other code after the tests of a delivery: the M decides (docs/nmk-workflow.md 「合入」)
- `E2E_ONLY=before sh tests/e2e/third_party/nmk_land_tests.sh` — main moved before the round: [看代码] names the files and commits; `accept` lands, nothing run or asked again
- `E2E_ONLY=after sh tests/e2e/third_party/nmk_land_tests.sh` — main moves between the round and the landing: held, one [合入受阻] with the code, shown as being accepted; `continue` lands without a run; moved again before the answer: asked again about that alone
- `E2E_ONLY=run sh tests/e2e/third_party/nmk_land_tests.sh` — `continue --run` on lab1: while it waits another accepted change lands; the tests ran in one deployment; asked only about what landed meanwhile
- `E2E_ONLY=accept-run sh tests/e2e/third_party/nmk_land_tests.sh` — `accept … --run` behind a change still on its way in: the tests run in its turn, on main with that change, pass and it lands; a fail sends the round back to the K
- `E2E_ONLY=broken sh tests/e2e/third_party/nmk_land_tests.sh` — an unknown test, an unknown command and an unregistered machine: the M is asked again, the round stays accepted, `continue` lands
- `E2E_ONLY=documents sh tests/e2e/third_party/nmk_land_tests.sh` — only requirement documents moved: not asked, lands
- `E2E_ONLY=old sh tests/e2e/third_party/nmk_land_tests.sh` — an older gsdv's ledger with a `cmd` and an `on` proof loads; the M is asked about the moved main, `continue` lands it without running the command again

### nmk_run_tests.sh — gsdv runs the tests of a delivery on the machine they name (docs/nmk-workflow.md 「跑测试」, 「反复验证」)
- `E2E_ONLY=accept sh tests/e2e/third_party/nmk_run_tests.sh` — three cases on lab1: one deployment, each script once, lab1 held for what they name and free afterwards; the M gets [看代码] with each result, nothing lands without `accept`, then it lands and is ticked, not run again
- `E2E_ONLY=fail sh tests/e2e/third_party/nmk_run_tests.sh` — two of three fail: one mail on the change names both with where they stopped, not the third, its `gsdv verify show` works; a failed deployment is 「没有测成」 and does not count towards the three failures the M is told of; lab1 is free after each
- `E2E_ONLY=busy sh tests/e2e/third_party/nmk_run_tests.sh` — lab1 taken: `change C` says it waits and for whom, nothing is deployed; given back, the run goes on
- `E2E_ONLY=cancel sh tests/e2e/third_party/nmk_run_tests.sh` — `cancel` during the run: the script and the checkout are gone, lab1 is free
- `E2E_ONLY=ran sh tests/e2e/third_party/nmk_run_tests.sh` — what the K ran with `gsdv verify run` on exactly the delivered code is taken and not run again; a second run there only tells the results, unless `--again`; what the K still has of lab1 (borrowed or taken itself) goes back with `result`; uncommitted work does not count; a test that also failed on that code, or names another machine, gsdv runs
- `E2E_ONLY=ui sh tests/e2e/third_party/nmk_run_tests.sh` — `--ui` with evidence: nothing run, the M reads the words and the file, which is kept; other code on main is no question
- `E2E_ONLY=unknown sh tests/e2e/third_party/nmk_run_tests.sh` — a machine that is not registered, a test its script does not print, no such script or command: 「没有测成」, the mail names those there are, nothing counts towards the three failures
- `E2E_ONLY=make sh tests/e2e/third_party/nmk_run_tests.sh` — the workspace Makefile's own verify-* targets: an unknown name is 「没有测成」 naming theirs, what passed beside it is not run again, one pass and one fail, fixed it lands

### nmk_machine_queue.sh — the queue for the test machines (docs/nmk-workflow.md 「测试机排队」): four machines that do not exist in a lease service that fails on demand
- `E2E_ONLY=run sh tests/e2e/third_party/nmk_machine_queue.sh` — a K hands in tests: queued, run, one mail with each result; the same again only tells the results; uncommitted work and unknown machines refused; `result` waits for them, then takes them over
- `E2E_ONLY=order sh tests/e2e/third_party/nmk_machine_queue.sh` — small tests that come later do not overtake a whole machine; two machines are taken together or not at all; `queue --first`; the tab 机器 lists who waits and why
- `E2E_ONLY=borrow sh tests/e2e/third_party/nmk_machine_queue.sh` — a borrowed machine runs uncommitted code at once, is extended once, given back, taken back after its time once nothing runs there; `--keep` after a failure; `result` gives it back
- `E2E_ONLY=faults sh tests/e2e/third_party/nmk_machine_queue.sh` — a failing release holds no result up and is tried until it works; the lease service down; the process that runs the tests killed once and twice
- `E2E_ONLY=restart sh tests/e2e/third_party/nmk_machine_queue.sh` — gsdv killed (SIGKILL) during a test, while a test ends and while a machine is being taken: each job runs once, one mail each
- `E2E_ONLY=stop sh tests/e2e/third_party/nmk_machine_queue.sh` — `return` of a waiting and a running job, `cancel`, `queue --stop` / `--go`, an outsider's lease
- `E2E_ONLY=build sh tests/e2e/third_party/nmk_machine_queue.sh` — with the workspace's `verify-prepare` the tests are built before they get a machine: together, what does not build is mailed, gsdv and the build killed, returned, for a delivery
- `E2E_ONLY=turns sh tests/e2e/third_party/nmk_machine_queue.sh` — two M's take turns at one machine; `queue --first` goes before
- `E2E_ONLY=chaos sh tests/e2e/third_party/nmk_machine_queue.sh` — jobs of four K's, gsdv killed at random moments, every fifth lease request fails (`CHAOS_SEED`, `CHAOS_ROUNDS`): one result and one mail for each job, no two on a machine that may not share, nothing left held

### nmk_verify.sh — verification and landing line (§8 「保留」, §10.3, pitfalls 14, 26-29)
- `sh tests/e2e/third_party/nmk_verify.sh` — (single case) `--run` gate, one [看代码] mail with its result and nothing lands before the M accepts, landing with check-off and Landed mail (the M reads the landing without waking the K), `result` and `worktree` afterwards refused; a test-only round is marked as such, return, next round lands; the land queue lands one at a time and one tested before the other landed is asked about and lands on `continue` without another run; a delivery with no diff lands as a check-off; a rewritten trunk does not retract deliveries; a target rewritten under open changes mails each on itself (merge first / goes on); a gate gsdv could not run three times pauses NMK and runs again after 「确认恢复」; `depend` on a landing and a question -> one DependencyMet mail in either order; a gate recorded as running reruns after a restart before the workspace's gate passes, its round waits for the M; an M stopped by its main dialogue mid-gate stays down and unnudged over a restart while the gate runs, and accepts once started again; the same for an accepted change that only waits to land, restarted in the Agents view: it lands without the M; a pause by hand keeps an accepted change from landing and a test from starting (over a document load and a restart) until 「确认恢复」; evidence of changes closed over 7 days ago is deleted (and the K's own runs of code nobody ran since), that of open, recent and unknown ones and a symlinked folder stay; a delivery (and its running gate) stays with the change when it is declared to another K; a second `result` supersedes the round the M reads (`accept C 1` refused, the accepted commit lands); a test wanted before landing (`accept … --run`) that fails lets the change behind it land; a step without cases goes to the M and is checked off; a check-off refused by a locked branch is tried again by itself; `amend` takes the pending round and the running test with it, refused once accepted

### nmk_worktree.sh — per-change worktrees (§5, §10.4, pitfalls 21-23)
- `sh tests/e2e/third_party/nmk_worktree.sh` — (single case) `declare` builds `<nmk dir>/worktrees/<change>` on `nmk/main/<change>` seeded copy-on-write, a second ask returns it; another repository's leftover tree is rebuilt with its work committed as wip; a blocked path fails once per ask (no retry loop) and holds the change, cleared -> built; a deleted folder is rebuilt from the branch; one K on two changes lands each alone; a store reached through a symlink works; work written after `result` is wip in the landed change's archive tag, a failed wip commit keeps tree and branch

### verify_scripts.sh — `gsdv verify list|run|show` by itself: scripts of tests/e2e and a Makefile's own verify-* targets (docs/nmk-workflow.md 「反复验证」)
- `E2E_ONLY=list sh tests/e2e/third_party/verify_scripts.sh` — names, `# resources:` joined with the deployment's, `# minutes:`; deploy.sh is no test
- `E2E_ONLY=scripts sh tests/e2e/third_party/verify_scripts.sh` — deploy once, each script once: pass, fail with its reason, no steps, nothing printed, a whole script, commands; report.json, `show`, one log per script, exit status
- `E2E_ONLY=deploy sh tests/e2e/third_party/verify_scripts.sh` — a failed deployment: every script test broken with its last lines, a command runs
- `E2E_ONLY=hang sh tests/e2e/third_party/verify_scripts.sh` — over its limit: SIGTERM, cleanup, broken; the next script still finds the deployed server; nothing of the run is left
- `E2E_ONLY=stop sh tests/e2e/third_party/verify_scripts.sh` — SIGTERM to `gsdv verify run`: the script cleans up, no process is left
- `E2E_ONLY=own sh tests/e2e/third_party/verify_scripts.sh` — the Makefile's targets get spaces, quotes and `$` unchanged; exit 2 breaks only the test without a result

### workspace_lease.sh — the workspace's gate: how it uses test machines and who runs its tests (§1 「默认 NS Main」, §10.10) and `gsdv lease` / `make lease-*`
- `E2E_ONLY=own-makefile sh tests/e2e/third_party/workspace_lease.sh` — a Makefile with all four lease and all three verify targets: M starts, Makefile untouched, no lease.mk, AGENTS.md records 「工作区 Makefile（自带）」
- `E2E_ONLY=own-verify sh tests/e2e/third_party/workspace_lease.sh` — the lease settled, `verify-list` and `verify-run` only: the item asks who runs the tests; with `verify-show` and a main-dialogue turn AGENTS.md records 「反复验证：工作区 Makefile（自带）」, M starts
- `E2E_ONLY=verify sh tests/e2e/third_party/workspace_lease.sh` — the lease settled, who runs the tests not: M waits, the one item asks only that; `gsdv verify setup gsdv` records it, the item goes, M starts
- `E2E_ONLY=discuss sh tests/e2e/third_party/workspace_lease.sh` — nothing settled: M not started, N and another NS's main dialogue cannot be opened, Main's runs and gets nothing from gsdv, nothing written; exactly one gate 待确认 in NS Main, the same after a restart; a click pastes how to settle it; `answer` / `withdraw` refused
- `E2E_ONLY=setup-gsdv sh tests/e2e/third_party/workspace_lease.sh` — the main dialogue's `gsdv lease setup gsdv` appends only the include to an existing Makefile, writes lease.mk, creates AGENTS.md `## gsdv`, prints the line; the same item then asks who runs the tests, settled M starts
- `E2E_ONLY=setup-local sh tests/e2e/third_party/workspace_lease.sh` — `gsdv lease setup local` records 「只在本机测试」, no Makefile or lease.mk; M starts once who runs the tests is settled too
- `E2E_ONLY=own-later sh tests/e2e/third_party/workspace_lease.sh` — older gsdv's 「自行提供，进行中」 counts as no choice (M waits); four own targets in the Makefile and a main-dialogue turn pass the gate, AGENTS.md records 「（自带）」, M starts
- `E2E_ONLY=early-click sh tests/e2e/third_party/workspace_lease.sh` — clicks before gsdv's lease check answered are kept: only the last one (NS Shop) opens when the gate passes; not settled -> the click on n1 is refused with the reason
- `E2E_ONLY=leases sh tests/e2e/third_party/workspace_lease.sh` — machine + resource leases (RESOURCES `name[:shared|:exclusive]`, `*` = whole machine): usage listed only where set; unknown machine lists the registered ones; bad RESOURCES refused; shared+shared coexist; exclusive conflict names every holder and INFO and changes nothing; omitted RESOURCES = `*`; re-acquire `already`, upgrade only without other sharers; partial release; release only by holder; leases survive a restart and an old single-lease leases.json reads as `*` exclusive; take of one share records taken_from and leaves the other sharer; take of a resource FROM does not hold refused

## TUI

### tui_agent_provider_switch.sh — O-38 / O-50: right-click Agent -> Set model provider starts a new session (no resume) with the old session id in developer_instructions; submenu lists None, openai and ~/.codex/config.toml model_providers, Other... free input
- `sh tests/e2e/third_party/tui_agent_provider_switch.sh` — (single case) O-38 / O-50: right-click Agent -> Set model provider starts a new session (no resume) with the old session id in developer_instructions; submenu lists None, openai and ~/.codex/config.toml model_providers, Other... free input cancelled by Esc without a restart

### tui_agent_restart_reap.sh — restarting a plain Agent ends its old process even when it ignores SIGHUP (SIGKILL of its group); launch carries --no-daemon and a new launch id
- `bash tests/e2e/third_party/tui_agent_restart_reap.sh` — (single case) restarting a plain Agent ends its old process even when it ignores SIGHUP (SIGKILL of its group); launch carries --no-daemon and a new launch id; Ctrl+Q with an agent that prints while it exits and left a process on its terminal ends gsdv within seconds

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
- `E2E_ONLY=turn-end bash tests/e2e/third_party/tui_file_checks.sh` — an agent's turn end (OSC 7501 working -> done, one report cut in two) reloads the visible file
- `E2E_ONLY=chart-file-focus bash tests/e2e/third_party/tui_file_checks.sh` — a chart's `file=` spec reloads on focus
- `E2E_ONLY=idle-silence bash tests/e2e/third_party/tui_file_checks.sh` — no stat pass while idle for 6 s (GSDV_PERF_LOG fs.check notes); focus-in runs one
- `E2E_ONLY=hook-files bash tests/e2e/third_party/tui_file_checks.sh` — a start under a private HOME takes the busy / idle hooks of an older gsdv out of ~/.claude and ~/.codex, keeps the user's entries (and their Codex trust), changes nothing the second time, leaves a broken settings.json alone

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
- `E2E_ONLY=natural-widths bash tests/e2e/third_party/tui_live_panel.sh` — 8: blocks keep their natural widths in a narrow panel (table, 480 px chart, passage: only text wraps), a wider terminal shows the whole row
- `E2E_ONLY=wide-single bash tests/e2e/third_party/tui_live_panel.sh` — 9: a wide table wraps in its cells, a long code line keeps its width (scrolled, not wrapped)

### tui_markdown_editor.sh — the Dir view Markdown editor: cursor keys, Save clearing the unsaved state on every way out, keys following the view (each case its own TUI)
- `E2E_ONLY=arrow-keys bash tests/e2e/third_party/tui_markdown_editor.sh` — UTF-8 Markdown editor cursor movement with all four arrow keys
- `E2E_ONLY=saved-leave bash tests/e2e/third_party/tui_markdown_editor.sh` — after [Save] no "Save changes?" prompt: switch file, Back to the Agent view (keys typed there reach the agent), switch workspace on the rail and back, workspace Terminal, Ctrl+Q; every save is on disk
- `E2E_ONLY=edit-again bash tests/e2e/third_party/tui_markdown_editor.sh` — after a save a new edit asks on switch file / Back / Terminal (Esc cancels); the prompt's Save writes the draft and then opens the Terminal
- `E2E_ONLY=keys-follow bash tests/e2e/third_party/tui_markdown_editor.sh` — after leaving the editor typed keys reach the Agent and the workspace terminal, never the hidden editor (file and draft stay as saved)

### tui_markdown_charts.sh — ```chart blocks in the TUI Markdown preview and a Live Panel chart beside the agent
- `E2E_ONLY=preview-charts bash tests/e2e/third_party/tui_markdown_charts.sh` — charts.md as one scroll sequence: no chrome or source, hover tooltip, legendFilter hides a bar, plain wheel scrolls the preview, clicks lock the tooltip without taking the keyboard, ` keys ` badge (wheel zoom, arrow keyboard tooltip, Esc), scroll clipping, enter animation, inline spec error (invalid JSON)
- `E2E_ONLY=panel-chart bash tests/e2e/third_party/tui_markdown_charts.sh` — Live Panel md chart beside the agent terminal: clicks keep the keys with the terminal; the badge's keyboard mode takes the chart keys, Esc leaves

### tui_markdown_colors.sh — TUI Markdown preview dark palette and shared parse options
- `bash tests/e2e/third_party/tui_markdown_colors.sh` — (single case: one preview capture) low-luminance dark palette (heading, body, quote, code, editor), CJK bold beside full-width punctuation, footnotes, smart punctuation, formula placeholder [公式@gui] (not prices / shell vars / code), ```tikz, ```typst and ```svg one bold line [View in the GUI] each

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
- `E2E_ONLY=dir-columns bash tests/e2e/third_party/tui_navigation.sh` — Dir page: a file seven levels deep reached by clicks and opened at 120x40 and 200x50, path line back to the root, a folder longer than the page by wheel
- `E2E_ONLY=spotlight-routes bash tests/e2e/third_party/tui_navigation.sh` — F2 Spotlight Rank, Alt+Down target typing, Dir / Workflow / Terminal / Helix / Back routes, terminal palette Esc
- `E2E_ONLY=agent-actions bash tests/e2e/third_party/tui_navigation.sh` — Restart agent child and confirmation each closed by one Esc, Enter reopens child
- `E2E_ONLY=pane-header-palette bash tests/e2e/third_party/tui_navigation.sh` — right-click on the empty pane header opens pane operations (Add agent tab...)
- `E2E_ONLY=workspace-actions bash tests/e2e/third_party/tui_navigation.sh` — workspace right-click: Change directory draft survives a palette and the async image gallery, Close workspace confirmation cancelled

### tui_nmk.sh — the terminal NMK v2 view (NS tabs, tabs N / M / Documents, the menu, center, overview page, pause, document change feed) with the fake provider v2
- `sh tests/e2e/third_party/tui_nmk.sh` — (single case) the NS as tabs with counts under the names, the shown NS's tabs and rows; a click on an NS starts its main dialogue (journal `start`); the Documents tree shows only unfinished nodes, folded until unfolded, and a node opens its document in the center; with the document's editor focused, opening an N and typing reaches the N's `.inputs`, the document is unchanged (§10.13); a case ID gsdv writes while its step is edited is no conflict and stays in the save; an M's `halt` shows the pause and 「Confirm resume」 clears `environment_pause` (journal `resume`); 「New NS」 of the menu creates the NS and its main dialogue; an N's spec write is one 文档变更 row (who, commit, --why, growth, unread) in the ledger and under 「Document changes · Unread 1」; a click on it shows the tracked revision in the center (why, size against the user's words, inserted text in its own ink), marks the row read, takes no typing, and F7 closes it (journal `center`); the overview page: opening it starts no process and leaves the ledger, tab counts, next steps in order, zoom, pan, tabs, a change that failed, was asked about and landed while the page is open, the click on 「For you」 as the 待确认 click, its story in the strip, also after a restart; 12 NS: two lines with the chosen one always in sight, the rest counted, wheel, arrows and keys without starting anything; the right-click menu on empty space, rows, NS, the overview and an open terminal (also with its program's mouse reporting on), with `m`; pause and resume through it

### tui_nmk_agents.sh — role settings, per-agent restart / new session / stop, pause by hand, list keys and terminal paths of the terminal NMK view with the fake provider v2
- `sh tests/e2e/third_party/tui_nmk_agents.sh` — (single case) M's Codex model and effort saved in the form reach the store and m1's next launch arguments, not the running m1 (its row says so); Restart of m1 with an open change asks, waits for the old process, resumes the same session and sends a Resume mail; New session starts and records another one; Stop marks `stopped_by_main` and it stays down; N's provider changed: the old session resumes on its own provider with a toast, a new one takes the new; N on Claude: a plain new start, then `--resume` (never `--continue` / `--fork-session` / `-p`); `m` stops the main dialogue; Pause workspace asks, then ledger, journal `halt` / `resume`; ages; End / PageUp / Home over 40 items; a click on `docs/guide.md:3` opens the document; no git identity, 没连上 (M, main dialogue) and a branch behind its remote show on the rows until solved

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

### tui_store_unreadable.sh — a store this version cannot read opens with a warning banner, an unreadable NMK ledger is named in the NMK view; both files stay byte-for-byte
- `bash tests/e2e/third_party/tui_store_unreadable.sh` — (single case) a store with an NMK mode this version does not know opens with the 「Store unreadable」 banner and is kept through startup saves and quitting; a ledger.json it cannot read shows 「NMK ledger unreadable (file kept, NMK stays off): …」 instead of a never-ending start and is kept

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
- `E2E_ONLY=codex-app sh tests/e2e/third_party/agent_busy_delivery.sh` — codex app-server: turn/steer into a busy turn, the NMK process marker visible in the provider shell, steer to a finished turn refused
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

### codex_daemon_hooks.sh — a plain gsdv Codex Agent learns its session while the user's Codex background server runs; Restart agent -> Resume session continues it (hooks carry the Agent id; needs `codex`)
- `sh tests/e2e/third_party/codex_daemon_hooks.sh` — (single case) a plain gsdv Codex Agent learns its session while the user's Codex background server runs; Restart agent -> Resume session continues it (hooks carry the Agent id; needs `codex`)

### codex_process_tree.sh — where agent commands sit in the process table and what still finds a process that outlived its command (basis of `gsdv nmk` identity and of stopping an M, docs/nmk-v2.md §3)
- `E2E_ONLY=leftovers sh tests/e2e/third_party/codex_process_tree.sh` — no Codex: which of parent, session, group, tty, descendant snapshot and inherited marker still names a process its command left behind
- `E2E_ONLY=codex sh tests/e2e/third_party/codex_process_tree.sh` — real Codex: commands of the main thread, a sub-agent and a background terminal descend from the started process, each in its own session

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

### spotlight_mode.sh — desktop app under Xvfb: spotlight state from OSC 7501 reports through the remote API and the store (needs Xvfb)
- `bash tests/e2e/third_party/spotlight_mode.sh target/debug/gsdv 20179` — (single case) desktop app under Xvfb: spotlight state from OSC 7501 reports through the remote API and the store (needs Xvfb)

### tmux_sync_capture.sh — tmux and synchronized output (DEC mode 2026): capture-pane mid-frame is half a frame with synchronized_output_flag 1, a finished frame clears it, a stalled frame is cleared after about 1 s (what tmux_capture relies on)
- `sh tests/e2e/third_party/tmux_sync_capture.sh` — (single case) tmux and synchronized output (DEC mode 2026): capture-pane mid-frame is half a frame with synchronized_output_flag 1, a finished frame clears it, a stalled frame is cleared after about 1 s (what tmux_capture relies on)

### web_nmk_page.sh — remote Web NMK v2 page API against the real TUI with the fake provider v2: NS snapshot, 待确认 click flow (desktop center untouched), Claude resume, refusals, halt resume, + NS, agent page input, Live Panel, session stream, served bundle
- `sh tests/e2e/third_party/web_nmk_page.sh` — (single case) `/api/nmk` is the shared view model (NS Main and Shop, tabs N / M with K only counted, 文档's unfinished tree); `/api/nmk/overview` starts nothing and gives each phase of a change that failed, was asked about and landed, the next step and the tab counts, its socket pushes the questions' rows; `/api/nmk/ws` pushes the 待确认 list grouped by NS; agent page input starts a stopped M and reaches its terminal; `POST /api/nmk/action` pending makes the item its NS's focus and pastes it into that NS's main dialogue exactly once without touching the desktop's center (no `center` journal row, no detail in the snapshot), open_ns starts the Claude main dialogue by resuming its recorded session (`--resume`, one launch) with the desktop center unchanged, its session socket streams and page input reaches it once, a desktop click journals `center`; refused actions return the runtime's reason (409), resume_pause lifts a `halt`, new_ns creates an NS with its main dialogue (empty ID 400, K 404); the panel socket cuts chart, G6 and Mermaid fences out as figures, sends a ```svg board as a document without anything active and its next version with the way there; a stopped N says `agent_not_running` and is not started by viewing, a running M streams session_reset; `/` serves the NMK bundle; open_ns before the lease check answered gets its answer when it does (200 and the main dialogue runs, or 409 with the reason)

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
