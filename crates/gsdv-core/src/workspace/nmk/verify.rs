//! `--cmd` runs of a delivery (gate) and of an accepted change before it lands on a moved
//! trunk (land). A run is written to the ledger (`change.verify`) before it starts, started in
//! the background at most once per change, resumed after a restart and finished in the drain.
//! A failed command goes back to the K (a gate) or turns the accepted round into a return (a
//! landing); gsdv's own failure to run it is retried twice with a pause, then NMK is paused.
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::{GSDV_ACTOR, NmkDelivery, NmkMergeStatus};
use crate::nmk_verify::{CmdJob, CmdOutcome, NmkCaseProof, NmkVerifyRun, NmkVerifyState, Purpose};
use serde_json::json;

/// Consecutive failed runs that wake M with their summaries (B17).
const FAILURES_TO_M: usize = 3;
/// Runs gsdv itself could not carry out before NMK pauses.
const ERRORS_TO_PAUSE: u32 = 3;
/// Pause before running again after gsdv's own failure, per earlier failure.
const ERROR_BACKOFF: Duration = Duration::from_secs(20);

/// One finished run for the drain, e.g. c84 attempt 81 passed.
pub struct VerifyDone {
    /// Workspace of the change.
    path: PathBuf,
    /// Change, e.g. "c84".
    change: String,
    /// Attempt identity of the run it answers.
    attempt: u64,
    /// What came out.
    outcome: CmdOutcome,
}

impl std::fmt::Debug for VerifyDone {
    /// Name the run, not its outcome, e.g. "VerifyDone(c84 81)".
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "VerifyDone({} {})", self.change, self.attempt)
    }
}

impl WorkspaceRuntime {
    /// The environment object's variables for `--cmd` cases: every machine's, in name order
    /// (a later machine's value wins). Example: lab1 {URL: a}, lab2 {TOKEN: b} -> {URL: a, TOKEN: b}.
    pub(super) fn nmk_env_vars(&self, index: usize) -> BTreeMap<String, String> {
        self.slots[index]
            .data
            .nmk
            .envs
            .machines
            .values()
            .flat_map(|machine| machine.vars.clone())
            .collect()
    }

    /// Record a gate or landing run and start it, e.g. k3's c84 result -> gate queued.
    pub(super) fn nmk_verify_queue(&mut self, index: usize, change_id: &str, run: NmkVerifyRun) {
        let path = self.slots[index].data.path.clone();
        let Some(change) = self.slots[index].data.nmk.changes.get_mut(change_id) else {
            return;
        };
        nmk_journal::record(
            &path,
            NmkEvent::Verify,
            json!({"change": change_id, "purpose": run.purpose.name(), "agent": run.worker,
                "plan": run.plan, "head": run.head, "state": "queued"}),
        );
        change.verify = Some(run);
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        self.nmk_verify_dispatch(index, change_id);
    }

    /// Start a change's recorded run in the background unless it already runs here or the
    /// workspace waits (pause, git check, first workflow load). Example: c84 gate queued -> running.
    pub(super) fn nmk_verify_dispatch(&mut self, index: usize, change_id: &str) {
        let path = self.slots[index].data.path.clone();
        if self.slots[index].data.nmk.environment_pause.is_some() || !self.nmk_git_ready(index) {
            // Resumed with the workspace or after the git check.
            return;
        }
        if !self.nmk_facts(index).loaded {
            // The repository and target branch come from the first workflow load, which
            // resumes the recorded runs.
            return;
        }
        if self
            .nmk_view(&path)
            .is_some_and(|view| view.verifies_live.contains(change_id))
        {
            return;
        }
        let state = &self.slots[index].data.nmk;
        let Some(change) = state.changes.get(change_id) else {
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
                let deliveries = super::lane::landing_deliveries(state, change_id);
                (
                    deliveries
                        .iter()
                        .map(|(_, delivery)| delivery.head.clone())
                        .collect(),
                    deliveries
                        .iter()
                        .filter_map(|(_, delivery)| delivery.verified.as_ref())
                        .flat_map(|verified| verified.commands())
                        .collect(),
                )
            }
            Purpose::Gate => (vec![run.head.clone()], run.verified.commands()),
        };
        let repo = self.nmk_change_repo(index, change).map(Path::to_path_buf);
        let job = repo.map(|repo| CmdJob {
            workspace: path.clone(),
            repo: self.nmk_repo_path(index, &repo),
            repo_key: self.nmk_repo_key(index, &repo),
            trunk,
            heads,
            change: change_id.to_owned(),
            cases,
            vars: self.nmk_env_vars(index),
        });
        let delay = ERROR_BACKOFF * run.errors;
        let attempt = rand::random::<u64>() >> 12;
        let view = self.slots[index].nmk.get_or_insert_default();
        view.verifies_live.insert(change_id.to_owned());
        if let Some(run) = self.slots[index]
            .data
            .nmk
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
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        let tx = self.app_event_tx.clone();
        let change = change_id.to_owned();
        crate::task::spawn_on(&self.background_runtime, async move {
            tokio::time::sleep(delay).await;
            let outcome = match job {
                Some(job) => crate::nmk_verify::run(&job).await,
                None => CmdOutcome::Error("the change has no repository yet".into()),
            };
            let done = VerifyDone {
                path,
                change,
                attempt,
                outcome,
            };
            (tx)(RuntimeEvent::VerifyDone(Box::new(done)));
        });
    }

    /// Start every recorded run again after a restart or a resumed workspace; a run that was
    /// running when gsdv stopped runs once more from the start (G8).
    pub(super) fn nmk_verify_resume(&mut self, index: usize) {
        let path = self.slots[index].data.path.clone();
        let live = self
            .nmk_view(&path)
            .map(|view| view.verifies_live.clone())
            .unwrap_or_default();
        let mut queued = Vec::new();
        for (id, change) in &mut self.slots[index].data.nmk.changes {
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
    /// NMK). A run withdrawn, reassigned or returned meanwhile is dropped.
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
        self.slots[index]
            .nmk
            .get_or_insert_default()
            .verifies_live
            .remove(&change);
        let current = self.slots[index]
            .data
            .nmk
            .changes
            .get(&change)
            .and_then(|entry| entry.verify.clone());
        let Some(run) = current.filter(|run| run.attempt == attempt) else {
            // Superseded meanwhile (a new plan's gate waited for this task to end).
            self.nmk_verify_dispatch(index, &change);
            return;
        };
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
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
                if let Some(run) = self.slots[index]
                    .data
                    .nmk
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
            // gsdv's own fault, not the K's nor the user's: NMK stops until it is fixed.
            if let Some(entry) = self.slots[index].data.nmk.changes.get_mut(&change) {
                entry.verify = None;
            }
            let manager = self.nmk_pause_manager(index, Some(&run.worker));
            let reason = format!(
                "gsdv could not run the --cmd cases of {change} {} times: {error}",
                ERRORS_TO_PAUSE
            );
            self.pause_nmk_environment(index, &manager, GSDV_ACTOR, &reason, None);
            self.nmk_run_merge(index);
            return;
        }
        if let Some(entry) = self.slots[index].data.nmk.changes.get_mut(&change) {
            entry.verify = None;
        }
        match outcome {
            CmdOutcome::Passed(tree) => match run.purpose {
                Purpose::Land => {
                    // The run checked the squash of exactly the landing deliveries.
                    let landing: Vec<String> =
                        super::lane::landing_deliveries(&self.slots[index].data.nmk, &change)
                            .into_iter()
                            .map(|(worker, _)| worker.clone())
                            .collect();
                    if let Some(entry) = self.slots[index].data.nmk.changes.get_mut(&change) {
                        for worker in &landing {
                            if let Some(verified) = entry
                                .deliveries
                                .get_mut(worker)
                                .and_then(|delivery| delivery.verified.as_mut())
                            {
                                verified.tree = Some(tree.clone());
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

    /// Count a failed run (the third in a row wakes M) and send the work back: a gate to its
    /// K, a landing as a returned round. Example: c84 gate failed -> k3 gets the summary.
    fn nmk_verify_failed(
        &mut self,
        index: usize,
        change_id: &str,
        run: &NmkVerifyRun,
        summary: &str,
    ) {
        let Some(change) = self.slots[index].data.nmk.changes.get_mut(change_id) else {
            return;
        };
        change.verify_failures.push_back(summary.to_owned());
        let manager = change.manager.clone();
        let notice = (change.verify_failures.len() >= FAILURES_TO_M).then(|| {
            let attempts = change
                .verify_failures
                .drain(..)
                .collect::<Vec<_>>()
                .join("\n\n");
            format!("{change_id} failed three consecutive --cmd runs.\n{attempts}")
        });
        self.mark_workspace_store_dirty();
        if let Some(notice) = notice {
            self.nmk_notify(
                index,
                &manager,
                None,
                MailEntry::new(Some((change_id, run.plan)), notice),
            );
        }
        match run.purpose {
            Purpose::Land => {
                let feedback = format!("--cmd failed on the landing candidate.\n{summary}");
                if let Some(round) = self.slots[index]
                    .data
                    .nmk
                    .fail_landing(change_id, &feedback)
                {
                    self.mark_nmk_topology_dirty(index);
                    self.nmk_after_return(index, change_id, round, &feedback, GSDV_ACTOR);
                }
            }
            Purpose::Gate => self.nmk_notify(
                index,
                &run.worker,
                None,
                MailEntry::new(
                    Some((change_id, run.plan)),
                    format!(
                        "Your result {change_id} plan {} is not recorded: {summary}\nFix it (or verify that case another way), commit and run result again.",
                        run.plan
                    ),
                ),
            ),
        }
    }

    /// Record a K's development delivery once every case is verified (directly from `result`,
    /// or when its `--cmd` run passed), the way `result` records any other delivery.
    /// Example: c84/k3 with 55b0 passed on tree 4be1 -> delivery queued for the trial worktree.
    pub(super) fn nmk_delivery_verified(
        &mut self,
        index: usize,
        change_id: &str,
        run: &NmkVerifyRun,
    ) -> Result<super::result::ResultOutcome, String> {
        let path = self.slots[index].data.path.clone();
        let state = &mut self.slots[index].data.nmk;
        state
            .check_result(&run.worker, change_id, &run.text, run.plan)
            .and_then(|()| {
                let branch = state
                    .changes
                    .get(change_id)
                    .and_then(|change| change.branches.get(&run.worker));
                if branch != Some(&run.branch) {
                    return Err(
                        "assignment branch changed while the result was verified".to_owned()
                    );
                }
                Ok(())
            })
            .and_then(|()| state.result(&run.worker, change_id, &run.text, Some(run.plan)))
            .inspect_err(|error| {
                log::info!(
                    "NMK dropped the verified result of {change_id}/{}: {error}",
                    run.worker
                );
            })?;
        let change = state.changes.get_mut(change_id).expect("checked change");
        // A case verified on a machine stays a machine case (no `--note` for it later).
        for (case, proof) in &run.verified.cases {
            if let NmkCaseProof::On { machine, .. } = proof {
                change.machine_cases.insert(case.clone(), machine.clone());
            }
        }
        change.deliveries.insert(
            run.worker.clone(),
            NmkDelivery {
                plan: run.plan,
                branch: run.branch.clone(),
                head: run.head.clone(),
                verified: Some(run.verified.clone()),
                conflict: false,
            },
        );
        change.merges.insert(
            run.worker.clone(),
            if run.empty {
                NmkMergeStatus::Empty
            } else {
                NmkMergeStatus::Queued
            },
        );
        let outcome = if run.empty {
            super::result::ResultOutcome::Empty
        } else {
            super::result::ResultOutcome::Queued
        };
        nmk_journal::record(
            &path,
            NmkEvent::Merge,
            json!({"agent": run.worker, "change": change_id, "plan": run.plan,
                "branch": run.branch, "outcome": outcome.as_str(),
                "review": run.verified.review}),
        );
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        if run.empty {
            self.nmk_route_result(index, change_id, &run.worker);
        } else {
            self.nmk_run_merge(index);
        }
        self.nmk_advance_queue(index, &run.worker);
        Ok(outcome)
    }
}
