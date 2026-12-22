//! `--cmd` runs of a delivery (gate) and of an accepted change before it lands on a moved
//! trunk (land). A run is written to the ledger (`change.verify`) before it starts, started in
//! the background at most once per change, resumed after a restart (before the lease gate
//! passes too) and finished in the drain. A failed command goes back to the K as mail on the
//! change (a gate) or turns the accepted round into a return (a landing); gsdv's own failure
//! to run it is retried twice with a pause, then NMK is paused and the run waits for the resume.
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_ledger::{Delivery, EnvironmentPause, MailKind};
use crate::nmk_verify::{CmdJob, CmdOutcome, NmkCaseProof, NmkVerifyRun, NmkVerifyState, Purpose};
use serde_json::json;
use std::time::Duration;

/// Consecutive failed runs after which the change's M is told with their summaries.
const FAILURES_TO_M: usize = 3;
/// Runs gsdv itself could not carry out before NMK pauses.
const ERRORS_TO_PAUSE: u32 = 3;
/// Pause before running again after gsdv's own failure, per earlier failure.
const ERROR_BACKOFF: Duration = Duration::from_secs(20);

/// One finished run for the drain, e.g. c84 attempt 81 passed.
pub struct VerifyDone {
    /// Workspace of the change.
    pub(super) path: PathBuf,
    /// Change, e.g. "c84".
    change: String,
    /// Attempt identity of the run it answers.
    attempt: u64,
    /// What came out.
    outcome: CmdOutcome,
}

impl WorkspaceRuntime {
    /// Record a gate or landing run and start it, e.g. k3's c84 result -> gate queued.
    pub(super) fn nmk_verify_queue(&mut self, index: usize, change_id: &str, run: NmkVerifyRun) {
        let path = self.slots[index].data.path.clone();
        nmk_journal::record(
            &path,
            NmkEvent::Verify,
            json!({"change": change_id, "purpose": run.purpose.name(), "agent": run.worker,
                "plan": run.plan, "head": run.head, "state": "queued"}),
        );
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        let Some(change) = ledger.changes.get_mut(change_id) else {
            return;
        };
        change.verify = Some(run);
        self.nmk_verify_dispatch(index, change_id);
    }

    /// Start a change's recorded run in the background unless it already runs here or the
    /// line waits (pause, engine, first workflow load). Example: c84 gate queued -> running.
    pub(super) fn nmk_verify_dispatch(&mut self, index: usize, change_id: &str) {
        let path = self.slots[index].data.path.clone();
        if !self.nmk_line_ready(index) {
            // The first load after the engine is in resumes every recorded run.
            return;
        }
        if self.nmk_line(index).verifies_live.contains(change_id) {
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
        // A landing runs the commands of exactly the deliveries whose heads it squashes.
        let (heads, cases) = match run.purpose {
            Purpose::Land => {
                let deliveries = super::lane::landing_deliveries(ledger, change_id);
                (
                    deliveries
                        .iter()
                        .map(|(_, delivery)| delivery.head.clone())
                        .collect(),
                    deliveries
                        .iter()
                        .flat_map(|(_, delivery)| delivery.verified.commands())
                        .collect(),
                )
            }
            Purpose::Gate => (vec![run.head.clone()], run.verified.commands()),
        };
        let job = self.nmk_change_repo(index, change).map(|repo| CmdJob {
            workspace: path.clone(),
            repo: self.nmk_repo_path(index, &repo),
            repo_key: self.nmk_repo_key(index, &repo),
            trunk,
            heads,
            change: change_id.to_owned(),
            cases,
        });
        let delay = ERROR_BACKOFF * run.errors;
        let attempt = rand::random::<u64>() >> 12;
        self.nmk_line(index)
            .verifies_live
            .insert(change_id.to_owned());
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
            json!({"change": change_id, "purpose": run.purpose.name(), "agent": run.worker,
                "plan": run.plan, "state": "running", "attempt": attempt}),
        );
        let sink = self.nmk_line_sink();
        let change = change_id.to_owned();
        crate::task::spawn_on(&self.background_runtime, async move {
            tokio::time::sleep(delay).await;
            let outcome = match job {
                Some(job) => crate::nmk_verify::run(&job).await,
                None => CmdOutcome::Error("the change has no repository yet".into()),
            };
            sink(line::LineDone::Verify(Box::new(VerifyDone {
                path,
                change,
                attempt,
                outcome,
            })));
        });
    }

    /// Start every recorded run again after a restart; a run that was running when gsdv
    /// stopped runs once more from the start. Example: c84's gate "running" in ledger.json ->
    /// queued, then running.
    pub(super) fn nmk_verify_resume(&mut self, index: usize) {
        let live = self.nmk_line(index).verifies_live.clone();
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

    /// Apply a finished run: a pass records the delivery (gate) or lets the landing go on; a
    /// failed command goes back to the K; gsdv's own failure runs it again (the third pauses
    /// NMK). A run superseded meanwhile is dropped.
    pub(super) fn nmk_verify_done(&mut self, done: VerifyDone) {
        let VerifyDone {
            path,
            change,
            attempt,
            outcome,
        } = done;
        let Some(index) = self.slot_index_by_path(&path) else {
            return;
        };
        self.nmk_line(index).verifies_live.remove(&change);
        let current = self
            .nmk_ledger(index)
            .ok()
            .and_then(|ledger| ledger.changes.get(&change))
            .and_then(|entry| entry.verify.clone());
        let Some(run) = current.filter(|run| run.attempt == attempt) else {
            // Superseded meanwhile (a newer run waited for this task to end).
            self.nmk_verify_dispatch(index, &change);
            return;
        };
        let verdict = match &outcome {
            CmdOutcome::Passed(_) => "passed",
            CmdOutcome::Failed { .. } => "failed",
            CmdOutcome::Conflict(_) => "conflict",
            CmdOutcome::Error(_) => "error",
        };
        nmk_journal::record(
            &path,
            NmkEvent::Verify,
            json!({"change": change, "purpose": run.purpose.name(), "agent": run.worker,
                "plan": run.plan, "verdict": verdict,
                "tree": match &outcome { CmdOutcome::Passed(tree) => Some(tree), _ => None },
                "case": match &outcome { CmdOutcome::Failed { case, .. } => Some(case), _ => None }}),
        );
        if let CmdOutcome::Error(error) = outcome {
            let errors = run.errors + 1;
            if errors < ERRORS_TO_PAUSE {
                if let Ok(ledger) = self.nmk_ledger_mut(index)
                    && let Some(run) = ledger
                        .changes
                        .get_mut(&change)
                        .and_then(|entry| entry.verify.as_mut())
                {
                    run.errors = errors;
                    run.state = NmkVerifyState::Queued;
                }
                self.nmk_verify_dispatch(index, &change);
                return;
            }
            // gsdv's own fault, not the K's nor the user's: NMK stops until it is fixed. The run
            // stays recorded: 「确认恢复」 starts it again, nobody has to deliver once more.
            let reason = format!(
                "gsdv could not run the --cmd cases of {change} {ERRORS_TO_PAUSE} times: {error}"
            );
            if let Ok(ledger) = self.nmk_ledger_mut(index) {
                if let Some(run) = ledger
                    .changes
                    .get_mut(&change)
                    .and_then(|entry| entry.verify.as_mut())
                {
                    run.errors = 0;
                    run.state = NmkVerifyState::Queued;
                }
                ledger.environment_pause.get_or_insert(EnvironmentPause {
                    reported_by: "gsdv".into(),
                    reason: reason.clone(),
                    at: crate::file_sink::now_ms(),
                    stopped: Vec::new(),
                });
            }
            self.push_toast(reason, ToastLevel::Error);
            return;
        }
        if let Ok(ledger) = self.nmk_ledger_mut(index)
            && let Some(entry) = ledger.changes.get_mut(&change)
        {
            entry.verify = None;
        }
        match outcome {
            CmdOutcome::Passed(tree) => match run.purpose {
                Purpose::Land => {
                    // The run checked the squash of exactly the landing deliveries.
                    if let Ok(ledger) = self.nmk_ledger_mut(index) {
                        let landing: Vec<String> = super::lane::landing_deliveries(ledger, &change)
                            .into_iter()
                            .map(|(k, _)| k.clone())
                            .collect();
                        if let Some(entry) = ledger.changes.get_mut(&change) {
                            for k in &landing {
                                if let Some(delivery) = entry.deliveries.get_mut(k) {
                                    delivery.verified.tree = Some(tree.clone());
                                }
                            }
                        }
                    }
                    // The lane takes the change again; an unchanged tree lands directly.
                    self.nmk_run_merge(index);
                }
                Purpose::Gate => {
                    let mut run = run;
                    run.verified.tree = Some(tree);
                    // A result the ledger moved past meanwhile is dropped (and logged).
                    let _ = self.nmk_delivery_verified(index, &change, &run);
                }
            },
            CmdOutcome::Failed { case, detail } => {
                let summary = format!("case {case} 的 --cmd 没有通过：{detail}");
                self.nmk_verify_failed(index, &change, &run, &summary);
            }
            CmdOutcome::Conflict(files) => {
                let detail = format!("conflicts in {}", files.join(", "));
                if run.purpose == Purpose::Land {
                    // The trunk moved under the accepted change: the landing's conflict path.
                    self.nmk_landed(index, &change, super::lane::Landed::Conflict(detail));
                } else {
                    let summary = format!(
                        "The candidate (trunk plus your branch) no longer merges: {detail}. Merge the trunk into your branch, commit and run result again."
                    );
                    self.nmk_verify_failed(index, &change, &run, &summary);
                }
            }
            CmdOutcome::Error(_) => unreachable!("handled above"),
        }
    }

    /// Count a failed run (the third in a row is also mailed to the M in full) and send the
    /// work back: a gate as VerifyFailed mail on the change, a landing as a returned round.
    /// Example: c84 gate failed -> mail on c84 "你的 result c84 plan 0 没有记下：case a1 …".
    fn nmk_verify_failed(
        &mut self,
        index: usize,
        change_id: &str,
        run: &NmkVerifyRun,
        summary: &str,
    ) {
        let now = crate::file_sink::now_ms();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        let Some(change) = ledger.changes.get_mut(change_id) else {
            return;
        };
        change.verify_failures.push_back(summary.to_owned());
        let m = change.m.clone();
        let notice = (change.verify_failures.len() >= FAILURES_TO_M).then(|| {
            let attempts = change
                .verify_failures
                .drain(..)
                .collect::<Vec<_>>()
                .join("\n\n");
            format!("{change_id} 连续三次 --cmd 没有通过。\n{attempts}")
        });
        if let Some(notice) = notice {
            let _ = ledger.append_mail(&m, None, MailKind::VerifyFailed, &notice, now);
        }
        match run.purpose {
            Purpose::Land => {
                let feedback = format!("--cmd failed on the landing candidate.\n{summary}");
                if let Some(round) = ledger.fail_landing(change_id, &feedback) {
                    self.nmk_after_return(index, change_id, round, &feedback, "gsdv");
                }
            }
            Purpose::Gate => {
                let text = format!(
                    "你的 result {change_id} plan {} 没有记下：{summary}\n修好（或换一种方式验证那条 case），提交后再 result。",
                    run.plan
                );
                let _ = ledger.append_mail(&m, Some(change_id), MailKind::VerifyFailed, &text, now);
            }
        }
    }

    /// Record a K's delivery once every case is verified (directly from `result`,
    /// or when its `--cmd` run passed). Example: c84/k3 with 55b0 passed on tree 4be1 ->
    /// delivery queued for the trial worktree.
    pub(super) fn nmk_delivery_verified(
        &mut self,
        index: usize,
        change_id: &str,
        run: &NmkVerifyRun,
    ) -> Result<&'static str, String> {
        let path = self.slots[index].data.path.clone();
        let ledger = self.nmk_ledger_mut(index)?;
        ledger.refuse_settled(change_id)?;
        let change = ledger
            .changes
            .get(change_id)
            .ok_or_else(|| format!("no change {change_id}"))?;
        if change.plan_round() != run.plan || change.branch != run.branch {
            let error = format!("{change_id} moved on while the result was verified");
            log::info!(
                "NMK dropped the verified result of {change_id}/{}: {error}",
                run.worker
            );
            return Err(error);
        }
        let delivery = Delivery {
            plan: run.plan,
            branch: run.branch.clone(),
            head: run.head.clone(),
            verified: run.verified.clone(),
            conflict: false,
        };
        ledger.record_delivery(change_id, &run.worker, &run.text, delivery, run.empty);
        let outcome = if run.empty { "empty" } else { "queued" };
        let machines: Vec<&String> = run
            .verified
            .cases
            .iter()
            .filter(|(_, proof)| matches!(proof, NmkCaseProof::On { .. }))
            .map(|(case, _)| case)
            .collect();
        nmk_journal::record(
            &path,
            NmkEvent::Merge,
            json!({"agent": run.worker, "change": change_id, "plan": run.plan,
                "branch": run.branch, "outcome": outcome, "review": run.verified.review,
                "on": machines}),
        );
        if run.empty {
            self.nmk_route_result(index, change_id, &run.worker);
        } else {
            self.nmk_run_merge(index);
        }
        Ok(outcome)
    }
}
