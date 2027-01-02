//! Runs of a change's tests: of a delivery (gate), and the ones its M wants to pass before the
//! accepted change lands (land). A run is written to the ledger (`change.verify`) before it starts, started
//! in the background at most once per change, resumed after a restart (before the workspace's gate
//! passes too) and finished in the drain. Every case that did not pass goes back to the K in one
//! mail on the change (a gate); a landing turns the accepted round into a return when a test failed
//! and asks the M when one came to anything else than a pass; gsdv's own
//! failure to run them is retried twice with a pause, then NMK is paused and the run waits for the
//! resume. A run the ledger no longer names (cancelled, amended, delivered again) is stopped.
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_ledger::{Delivery, EnvironmentPause, MailKind, MergeStatus};
use crate::nmk_verify::{
    CaseResult, Keep, NmkCaseProof, NmkVerified, NmkVerifyRun, NmkVerifyState, Purpose, RunAt,
    RunJob, RunOutcome,
};
use crate::verify::Verdict;
use serde_json::json;
use std::collections::BTreeMap;
use std::time::Duration;

/// Consecutive failed runs after which the change's M is told with their summaries.
const FAILURES_TO_M: usize = 3;
/// Runs gsdv itself could not carry out before NMK pauses.
const ERRORS_TO_PAUSE: u32 = 3;
/// Pause before running again after gsdv's own failure, per earlier failure.
const ERROR_BACKOFF: Duration = Duration::from_secs(20);
/// Shortest time between two words on what a run is at; the last one always arrives.
const AT_EVERY: Duration = Duration::from_millis(500);

/// A run going on in this process, e.g. attempt 81 of c84.
pub struct LiveRun {
    /// The attempt, which the ledger's run names too; the outcome of any other is ignored.
    attempt: u64,
    /// What it is at, e.g. "lab1 · 1/3 · 重启后还在：重启".
    at: RunAt,
    /// Dropped with this entry, which stops the run.
    _keep: Keep,
}

/// One finished run for the drain, e.g. c84 attempt 81 passed.
pub struct VerifyDone {
    /// Workspace of the change.
    pub(super) path: PathBuf,
    /// Change, e.g. "c84".
    change: String,
    /// Attempt identity of the run it answers.
    attempt: u64,
    /// What came out.
    outcome: RunOutcome,
}

/// A run goes on, e.g. c84 attempt 81 is at 重启.
pub struct VerifyAt {
    /// Workspace of the change.
    path: PathBuf,
    /// Change, e.g. "c84".
    change: String,
    /// Attempt identity of the run.
    attempt: u64,
    /// What it is at.
    at: RunAt,
}

/// The `results` that are not `good`, one line each with the test, why and where to look.
/// Example: {a1: Pass, r4p2: Fail} -> "case r4p2 没有通过：任务少了 3 个（停在「检查」）\n  测试
/// tasks/重启后还在（lab1），细节 `gsdv verify show OUT 'tasks/重启后还在'`"; a test its M named has
/// no case before it.
fn told(
    verified: &NmkVerified,
    results: &BTreeMap<String, CaseResult>,
    good: fn(&CaseResult) -> bool,
) -> String {
    results
        .iter()
        .filter(|(_, result)| !good(result))
        .map(|(case, result)| {
            let asked = verified.asked.iter().find(|ran| ran.name() == *case);
            let (name, test) = match (verified.cases.get(case), asked) {
                (Some(NmkCaseProof::Run(ran)), _) => (ran.name(), ran.test.as_str()),
                (_, Some(ran)) => (ran.name(), ran.test.as_str()),
                _ => (String::new(), ""),
            };
            let show = format!(
                "细节 `gsdv verify show {} '{}'`",
                result.out,
                test.replace('\'', "'\\''")
            );
            match asked {
                Some(_) => format!("测试 {name} {}\n  {show}", result.words()),
                None => format!("case {case} {}\n  测试 {name}，{show}", result.words()),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl WorkspaceRuntime {
    /// Record a gate or landing run and start it; a gate takes what the change delivered before
    /// out of play. Example: k3's c84 result -> gate queued.
    pub(super) fn nmk_verify_queue(&mut self, index: usize, change_id: &str, run: NmkVerifyRun) {
        let path = self.slots[index].data.path.clone();
        nmk_journal::record(
            &path,
            NmkEvent::Verify,
            json!({"change": change_id, "purpose": run.purpose.name(),
                "plan": run.plan, "head": run.head, "state": "queued"}),
        );
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        match run.purpose {
            Purpose::Gate => ledger.queue_gate(change_id, run),
            Purpose::Land => {
                if let Some(change) = ledger.changes.get_mut(change_id) {
                    change.verify = Some(run);
                }
            }
        }
        self.nmk_verify_dispatch(index, change_id);
    }

    /// Stop every run going on here that its change's ledger entry no longer names. Example:
    /// c84 cancelled while attempt 81 runs -> its tests and all they started end.
    pub(super) fn nmk_end_stale_runs(&mut self, index: usize) {
        let slot = &mut self.slots[index];
        let (Some(view), Ok(ledger)) = (slot.nmk.as_mut(), slot.data.nmk_ledger.get()) else {
            return;
        };
        view.line.verifies_live.retain(|id, live| {
            ledger
                .changes
                .get(id)
                .and_then(|change| change.verify.as_ref())
                .is_some_and(|run| run.attempt == live.attempt)
        });
    }

    /// Start a change's recorded run in the background unless it already runs here or the
    /// line waits (pause, engine, first workflow load, what an earlier gsdv left running).
    /// Example: c84 gate queued -> running.
    pub(super) fn nmk_verify_dispatch(&mut self, index: usize, change_id: &str) {
        let path = self.slots[index].data.path.clone();
        if !self.nmk_line_ready(index) || !self.nmk_line(index).resumed {
            // Every recorded run starts once the line resumed after this start.
            return;
        }
        self.nmk_end_stale_runs(index);
        if self.nmk_line(index).verifies_live.contains_key(change_id) {
            return;
        }
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        if ledger.environment_pause.is_some() {
            return;
        }
        let Some(change) = ledger.changes.get(change_id) else {
            return;
        };
        let Some(run) = change.verify.clone() else {
            return;
        };
        let Some(trunk) = change.base.as_ref().map(|base| base.branch.clone()) else {
            return;
        };
        let mut cases = run.verified.runs();
        let job = self.nmk_change_repo(index, change).map(|repo| {
            for case in &mut cases {
                case.said = ledger.said(&repo, &case.test).cloned();
            }
            repo
        });
        let job = job.map(|repo| RunJob {
            workspace: path.clone(),
            purpose: run.purpose,
            repo: self.nmk_repo_path(index, &repo),
            repo_key: self.nmk_repo_key(index, &repo),
            repo_in: repo,
            trunk,
            head: run.head.clone(),
            change: change_id.to_owned(),
            cases,
        });
        let delay = ERROR_BACKOFF * run.errors;
        let attempt = rand::random::<u64>() >> 12;
        let (keep, kept) = tokio::sync::watch::channel(());
        let live = LiveRun {
            attempt,
            at: RunAt::default(),
            _keep: keep,
        };
        self.nmk_line(index)
            .verifies_live
            .insert(change_id.to_owned(), live);
        if let Ok(ledger) = self.nmk_ledger_mut(index)
            && let Some(run) = ledger
                .changes
                .get_mut(change_id)
                .and_then(|change| change.verify.as_mut())
        {
            run.state = NmkVerifyState::Running;
            run.attempt = attempt;
        }
        nmk_journal::record(
            &path,
            NmkEvent::Verify,
            json!({"change": change_id, "purpose": run.purpose.name(),
                "plan": run.plan, "state": "running", "attempt": attempt}),
        );
        let sink = self.nmk_line_sink();
        let events = self.app_event_tx.clone();
        let change = change_id.to_owned();
        let (told, heard) = tokio::sync::watch::channel(RunAt::default());
        self.nmk_tell_at(path.clone(), change.clone(), attempt, heard);
        crate::task::spawn_on(&self.background_runtime, async move {
            tokio::time::sleep(delay).await;
            let outcome = match job {
                Some(job) => crate::nmk_verify::run(&job, &events, &told, kept).await,
                None => RunOutcome::Error("the change has no repository yet".into()),
            };
            sink(line::LineDone::Verify(Box::new(VerifyDone {
                path,
                change,
                attempt,
                outcome,
            })));
        });
    }

    /// Pass on what a run is at, at most every [`AT_EVERY`], until the run ends.
    /// Example: 重启, 200 ms later 检查 -> 重启 at once, 检查 after 500 ms.
    fn nmk_tell_at(
        &self,
        path: PathBuf,
        change: String,
        attempt: u64,
        mut heard: tokio::sync::watch::Receiver<RunAt>,
    ) {
        let sink = self.nmk_line_sink();
        crate::task::spawn_on(&self.background_runtime, async move {
            while heard.changed().await.is_ok() {
                let at = heard.borrow_and_update().clone();
                sink(line::LineDone::VerifyAt(Box::new(VerifyAt {
                    path: path.clone(),
                    change: change.clone(),
                    attempt,
                    at,
                })));
                tokio::time::sleep(AT_EVERY).await;
            }
        });
    }

    /// A run goes on: what the views show of it. One that begins to wait for a machine lets the
    /// changes behind it land. Example: c84 at 重启 -> its row says so.
    pub(super) fn nmk_verify_at(&mut self, told: VerifyAt) {
        let Some(index) = self.slot_index_by_path(&told.path) else {
            return;
        };
        let live = self.nmk_line(index).verifies_live.get_mut(&told.change);
        let Some(live) = live.filter(|live| live.attempt == told.attempt) else {
            return;
        };
        let waits = told.at.waiting && !live.at.waiting;
        live.at = told.at;
        if waits {
            self.nmk_run_merge(index);
        }
        self.mark_render_dirty();
    }

    /// Whether a change's run only waits for a machine. Example: c84 before landing,
    /// lab1 taken -> true.
    pub(super) fn nmk_verify_waits(&mut self, index: usize, change: &str) -> bool {
        let live = self.nmk_line(index).verifies_live.get(change);
        live.is_some_and(|live| live.at.waiting)
    }

    /// What each run going on is at, and each job a K handed in, by change.
    /// Example: {c84: "lab1 · 1/3 · 重启后还在：重启", c85: "t12 等 lab1：排在 t9 后面"}.
    pub(super) fn nmk_verifying(&self, index: usize) -> BTreeMap<String, String> {
        let line = self.slots[index].nmk.as_ref().map(|view| &view.line);
        line.into_iter()
            .flat_map(|line| &line.verifies_live)
            .filter(|(_, live)| !live.at.text.is_empty())
            .map(|(change, live)| (change.clone(), live.at.text.clone()))
            .chain(self.nmk_queue_by_change(index))
            .collect()
    }

    /// Start every recorded run that does not run here: after a restart (one that was running
    /// when gsdv stopped runs once more from the start) and after a pause.
    /// Example: c84's gate "running" in ledger.json -> queued, then running.
    pub(super) fn nmk_verify_resume(&mut self, index: usize) {
        let line = self.nmk_line(index);
        let live: Vec<String> = line.verifies_live.keys().cloned().collect();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        let mut queued = Vec::new();
        for (id, change) in &mut ledger.changes {
            let Some(run) = change.verify.as_mut() else {
                continue;
            };
            if !live.contains(id) {
                run.state = NmkVerifyState::Queued;
                queued.push(id.clone());
            }
        }
        for id in queued {
            self.nmk_verify_dispatch(index, &id);
        }
    }

    /// A run finished: apply it unless it is a stranger's (its change moved on, or another
    /// attempt runs here), then run the lanes: whatever came out may let a change go on, this
    /// one or one behind it. Example: c4's run before landing failed -> c4 returned, c6 lands.
    pub(super) fn nmk_verify_done(&mut self, done: VerifyDone) {
        let Some(index) = self.slot_index_by_path(&done.path) else {
            return;
        };
        let live = &mut self.nmk_line(index).verifies_live;
        if live.get(&done.change).map(|run| run.attempt) != Some(done.attempt) {
            return;
        }
        live.remove(&done.change);
        self.nmk_verify_apply(index, &done.change, done.outcome);
        self.nmk_run_merge(index);
    }

    /// The outcome of a change's recorded run: a pass records the delivery (gate) or lets the
    /// landing go on; cases that did not pass go back to the K; gsdv's own failure runs it again (the
    /// third pauses NMK). Example: c84's gate passed on tree 4be1 -> delivery recorded.
    fn nmk_verify_apply(&mut self, index: usize, change: &str, outcome: RunOutcome) {
        let path = self.slots[index].data.path.clone();
        let recorded = self
            .nmk_ledger(index)
            .ok()
            .and_then(|ledger| ledger.changes.get(change))
            .and_then(|entry| entry.verify.clone());
        let Some(run) = recorded else {
            return;
        };
        let failed: Vec<&String> = match &outcome {
            RunOutcome::Ran { results, .. } => results
                .iter()
                .filter(|(_, result)| !result.delivers())
                .map(|(case, _)| case)
                .collect(),
            _ => Vec::new(),
        };
        let verdict = match &outcome {
            RunOutcome::Ran { .. } if failed.is_empty() => "passed",
            RunOutcome::Ran { .. } => "failed",
            RunOutcome::Conflict(_) => "conflict",
            RunOutcome::Error(_) => "error",
        };
        nmk_journal::record(
            &path,
            NmkEvent::Verify,
            json!({"change": change, "purpose": run.purpose.name(),
                "plan": run.plan, "verdict": verdict,
                "tree": match &outcome { RunOutcome::Ran { tree, .. } => Some(tree), _ => None },
                "results": match &outcome { RunOutcome::Ran { results, .. } => Some(results), _ => None },
                "case": failed.first()}),
        );
        if let RunOutcome::Error(error) = outcome {
            let errors = run.errors + 1;
            if errors < ERRORS_TO_PAUSE {
                if let Ok(ledger) = self.nmk_ledger_mut(index)
                    && let Some(run) = ledger
                        .changes
                        .get_mut(change)
                        .and_then(|entry| entry.verify.as_mut())
                {
                    run.errors = errors;
                    run.state = NmkVerifyState::Queued;
                }
                self.nmk_verify_dispatch(index, change);
                return;
            }
            // gsdv's own fault, not the K's nor the user's: NMK stops until it is fixed. The run
            // stays recorded: 「确认恢复」 starts it again, nobody has to deliver once more.
            let reason = format!(
                "gsdv could not run the tests of {change} {ERRORS_TO_PAUSE} times: {error}"
            );
            if let Ok(ledger) = self.nmk_ledger_mut(index) {
                if let Some(run) = ledger
                    .changes
                    .get_mut(change)
                    .and_then(|entry| entry.verify.as_mut())
                {
                    run.errors = 0;
                    run.state = NmkVerifyState::Queued;
                }
                ledger.environment_pause.get_or_insert(EnvironmentPause {
                    reported_by: "gsdv".into(),
                    reason: reason.clone(),
                    at: crate::file_sink::now_ms(),
                });
            }
            self.push_toast(reason, ToastLevel::Error);
            return;
        }
        if let Ok(ledger) = self.nmk_ledger_mut(index)
            && let Some(entry) = ledger.changes.get_mut(change)
        {
            entry.verify = None;
        }
        match outcome {
            RunOutcome::Ran { results, .. }
                if results.values().any(|one| one.verdict == Verdict::Fail)
                    || run.purpose == Purpose::Gate
                        && results.values().any(|one| !one.delivers()) =>
            {
                let summary = told(&run.verified, &results, CaseResult::delivers);
                // A run that tested nothing says nothing about the code.
                let tested = results.values().any(|one| one.verdict == Verdict::Fail);
                self.nmk_verify_failed(index, change, &run, &summary, tested);
            }
            RunOutcome::Ran { tree, results } => match run.purpose {
                // The lane takes the change again, unless a test the M wanted did not simply pass.
                Purpose::Land => {
                    let pass = |one: &CaseResult| one.verdict == Verdict::Pass;
                    let left = told(&run.verified, &results, pass);
                    if let Ok(ledger) = self.nmk_ledger_mut(index)
                        && let Some(delivery) = ledger
                            .changes
                            .get_mut(change)
                            .and_then(|entry| entry.delivery.as_mut())
                    {
                        delivery.verified.tree = Some(tree.clone());
                        delivery.verified.record(results);
                    }
                    if !left.is_empty() {
                        let why = format!(
                            "{change} 已验收，还没合入：合入前要跑的测试没有都通过。\n{left}"
                        );
                        self.nmk_ask_m(index, change, &tree, &why);
                    }
                }
                Purpose::Gate => {
                    let mut run = run;
                    // Tests taken over ran on the K's code, without what the target got since.
                    run.verified.tree.get_or_insert(tree);
                    run.verified.record(results);
                    self.nmk_delivery_verified(index, change, run);
                }
            },
            RunOutcome::Conflict(files) => {
                let detail = format!("conflicts in {}", files.join(", "));
                if run.purpose == Purpose::Land {
                    // The trunk moved under the accepted change: the landing's conflict path.
                    self.nmk_landed(index, change, super::lane::Landed::Conflict(detail));
                } else {
                    let summary = format!(
                        "The candidate (trunk plus your branch) no longer merges: {detail}. Merge the trunk into your branch, commit and run result again."
                    );
                    self.nmk_verify_failed(index, change, &run, &summary, true);
                }
            }
            RunOutcome::Error(_) => unreachable!("handled above"),
        }
    }

    /// Send the work back: a gate as VerifyFailed mail on the change, a landing as a returned
    /// round. A run that `tested` the code counts as failed, and the third in a row is also mailed
    /// to the M in full. Example: c84 gate failed -> mail on c84 "你的 result c84 plan 0
    /// 没有记下：\ncase a1 …".
    fn nmk_verify_failed(
        &mut self,
        index: usize,
        change_id: &str,
        run: &NmkVerifyRun,
        summary: &str,
        tested: bool,
    ) {
        let now = crate::file_sink::now_ms();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        let Some(change) = ledger.changes.get_mut(change_id) else {
            return;
        };
        if tested {
            change.verify_failures.push_back(summary.to_owned());
        }
        let m = change.m.clone();
        let notice = (tested && change.verify_failures.len() >= FAILURES_TO_M).then(|| {
            let attempts = change
                .verify_failures
                .drain(..)
                .collect::<Vec<_>>()
                .join("\n\n");
            format!("{change_id} 连续三次测试没有通过。\n{attempts}")
        });
        if let Some(notice) = notice {
            let _ = ledger.append_mail(&m, None, MailKind::VerifyFailed, &notice, now);
        }
        match run.purpose {
            Purpose::Land => {
                let feedback = format!("合入前在最新的目标分支上跑测试，没有过：\n{summary}");
                if let Some(round) =
                    ledger.return_round(change_id, &feedback, MergeStatus::Withdrawn)
                {
                    self.nmk_after_return(index, change_id, round, &feedback, "gsdv");
                }
            }
            Purpose::Gate => {
                let text = format!(
                    "你的 result {change_id} plan {} 没有记下：\n{summary}\n没有通过的修好；没有测成的是什么都没测到，先看部署和机器。提交后再 result。",
                    run.plan
                );
                let _ = ledger.append_mail(&m, Some(change_id), MailKind::VerifyFailed, &text, now);
            }
        }
    }

    /// Record a change's delivery once every case is verified (directly from `result`, or when
    /// its tests passed): one that changes files waits for the trial worktree, one that
    /// changes nothing opens its round at once. The caller runs the lanes.
    /// Example: c84 with 55b0 passed on tree 4be1 -> delivery queued for the trial worktree.
    pub(super) fn nmk_delivery_verified(
        &mut self,
        index: usize,
        change_id: &str,
        run: NmkVerifyRun,
    ) {
        let path = self.slots[index].data.path.clone();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        nmk_journal::record(
            &path,
            NmkEvent::Merge,
            json!({"change": change_id, "plan": run.plan, "head": run.head,
                "outcome": if run.empty { "empty" } else { "queued" },
                "review": run.verified.review}),
        );
        let delivery = Delivery {
            plan: run.plan,
            head: run.head,
            text: run.text,
            verified: run.verified,
            merge: if run.empty {
                MergeStatus::Empty
            } else {
                MergeStatus::Queued
            },
        };
        ledger.record_delivery(change_id, delivery);
        if run.empty {
            self.nmk_route_result(index, change_id, None);
        }
    }
}
