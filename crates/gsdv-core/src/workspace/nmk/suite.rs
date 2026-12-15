//! Suite gate and landing runs. A run is written to the ledger (`change.suite`) before it
//! starts, started in the background at most once per change, resumed after a restart and
//! finished in the drain. A run without valid evidence becomes a generic block item; the
//! user's continue runs it once more.
use super::result::ResultOutcome;
use super::*;
use crate::nmk_block::{BlockedAction, Blocks};
use crate::nmk_contract::Verdict;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::{GSDV_ACTOR, NmkDelivery, NmkMergeStatus};
use crate::nmk_runs::Purpose;
use crate::nmk_suite_run::{NmkSuiteRun, NmkSuiteState, purpose_name};
use crate::{nmk_git, nmk_runs, nmk_trunk};
use serde_json::json;

/// Consecutive failed runs that wake M with their summaries (B17).
const FAILURES_TO_M: usize = 3;

/// Separator between K's result text and the gate's Suite summary in the recorded result.
const GATE_SUMMARY: &str = "\n\nSuite gate:\n";

/// Whether a recorded result is this `result` text, with or without its gate summary.
/// Example: ("Done\n\nSuite gate:\nPassed: …", "Done") -> true.
pub(super) fn same_result(stored: &str, text: &str) -> bool {
    stored == text
        || stored
            .strip_prefix(text)
            .is_some_and(|rest| rest.starts_with(GATE_SUMMARY))
}

/// What a background run came to.
pub enum SuiteOutcome {
    /// The Suite ran on a candidate with this tree, e.g. ("4be1…", Passed).
    Ran(String, nmk_runs::Finished),
    /// The delivery no longer merges into the current trunk: conflicting paths.
    Conflict(Vec<String>),
    /// gsdv could not prepare or run the Suite, e.g. "workspace is not a Git repository".
    Error(String),
}

/// One finished run for the drain, e.g. c84 attempt 81 passed.
pub struct SuiteDone {
    /// Workspace of the change.
    path: PathBuf,
    /// Change, e.g. "c84".
    change: String,
    /// Attempt identity of the run it answers.
    attempt: u64,
    /// What came out.
    outcome: SuiteOutcome,
}

impl std::fmt::Debug for SuiteDone {
    /// Name the run, not its report, e.g. "SuiteDone(c84 81)".
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SuiteDone({} {})", self.change, self.attempt)
    }
}

/// Squash `heads` onto the head of the change's target branch and run the Suite on it in the
/// change's repository; background only.
/// Example: (main, [9f1e2a], gate c84) -> Ran(tree of the candidate, Passed).
async fn run_candidate(trunk: &str, heads: &[String], job: &nmk_runs::Job) -> SuiteOutcome {
    let outcome = async {
        let repo = job.repo.clone();
        let old = nmk_trunk::branch_head(&repo, trunk)
            .await?
            .ok_or_else(|| anyhow::anyhow!("target branch {trunk} is gone"))?;
        let candidate =
            match nmk_trunk::squash_commit(&repo, &old, heads, "NMK suite candidate").await? {
                nmk_trunk::Squashed::Commit(commit, _) => commit,
                nmk_trunk::Squashed::Conflict(files) => {
                    return Ok(SuiteOutcome::Conflict(files));
                }
            };
        let tree =
            nmk_git::git(&repo, &["rev-parse", &format!("{candidate}^{{tree}}")], &[]).await?;
        let finished = nmk_runs::execute(&repo, &candidate, job, &Default::default()).await?;
        Ok::<_, anyhow::Error>(SuiteOutcome::Ran(tree, finished))
    }
    .await;
    outcome.unwrap_or_else(|error| SuiteOutcome::Error(format!("{error:#}")))
}

impl WorkspaceRuntime {
    /// Record a gate or landing run and start it, e.g. k3's c84 result -> gate queued.
    pub(super) fn nmk_suite_queue(&mut self, index: usize, change_id: &str, run: NmkSuiteRun) {
        let path = self.slots[index].data.path.clone();
        let Some(change) = self.slots[index].data.nmk.changes.get_mut(change_id) else {
            return;
        };
        nmk_journal::record(
            &path,
            NmkEvent::Suite,
            json!({"change": change_id, "purpose": purpose_name(run.purpose), "agent": run.worker,
                "plan": run.plan, "head": run.head, "state": "queued"}),
        );
        change.suite = Some(run);
        // A held run of the change is replaced, and so is its block item.
        self.nmk_unhold(index, change_id, &BlockedAction::Suite);
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        self.nmk_suite_dispatch(index, change_id);
    }

    /// Start a change's recorded run in the background unless it already runs here, is held
    /// by a block item the user did not continue, or the workspace waits (pause, git check,
    /// first workflow load). Example: c84 gate queued -> running.
    pub(super) fn nmk_suite_dispatch(&mut self, index: usize, change_id: &str) {
        let path = self.slots[index].data.path.clone();
        if self.slots[index].data.nmk.environment_pause.is_some() || !self.nmk_git_ready(index) {
            // Resumed with the workspace or after the git check.
            return;
        }
        if !self.nmk_facts(index).loaded {
            // The step document, repository and spec branch come from the first workflow load,
            // which resumes the recorded runs.
            return;
        }
        let slot = &mut self.slots[index];
        let (state, view) = (&slot.data.nmk, slot.nmk.get_or_insert_default());
        let Some(change) = state.changes.get(change_id) else {
            return;
        };
        let Some(run) = change.suite.clone() else {
            return;
        };
        // A spent wait (all its targets done) is a redo in progress, also after a restart.
        if change
            .blocks
            .held(&BlockedAction::Suite)
            .is_some_and(|block| !view.continuing.contains(&block.id) && !block.spent(state))
            || view.suites_live.contains(change_id)
        {
            return;
        }
        let Some(trunk) = change.base.as_ref().map(|base| base.branch.clone()) else {
            return;
        };
        // 实测 cases are judged by the verdicts of what is tested: a gate's own, a landing's
        // from exactly the deliveries whose heads it squashes.
        let (heads, reported) = match run.purpose {
            Purpose::Land => {
                let deliveries = super::lane::landing_deliveries(state, change_id);
                (
                    deliveries
                        .iter()
                        .map(|(_, delivery)| delivery.head.clone())
                        .collect(),
                    deliveries
                        .iter()
                        .flat_map(|(_, delivery)| delivery.reported.clone())
                        .collect(),
                )
            }
            _ => (vec![run.head.clone()], run.reported.clone()),
        };
        let job = self
            .nmk_suite_job(index, change_id, run.purpose)
            .map(|job| nmk_runs::Job { reported, ..job });
        let attempt = rand::random::<u64>() >> 12;
        let view = self.slots[index].nmk.get_or_insert_default();
        view.suites_live.insert(change_id.to_owned());
        if let Some(run) = self.slots[index]
            .data
            .nmk
            .changes
            .get_mut(change_id)
            .and_then(|change| change.suite.as_mut())
        {
            run.state = NmkSuiteState::Running;
            run.attempt = attempt;
        }
        nmk_journal::record(
            &path,
            NmkEvent::Suite,
            json!({"change": change_id, "purpose": purpose_name(run.purpose), "agent": run.worker,
                "plan": run.plan, "state": "running", "attempt": attempt}),
        );
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        let tx = self.app_event_tx.clone();
        let change = change_id.to_owned();
        crate::task::spawn_on(&self.background_runtime, async move {
            let outcome = match job {
                Ok(job) => run_candidate(&trunk, &heads, &job).await,
                Err(error) => SuiteOutcome::Error(error),
            };
            let done = SuiteDone {
                path,
                change,
                attempt,
                outcome,
            };
            (tx)(RuntimeEvent::SuiteDone(Box::new(done)));
        });
    }

    /// Start every recorded run again after a restart or a resumed workspace; a run that
    /// was running when gsdv stopped runs once more from the start (G8).
    pub(super) fn nmk_suite_resume(&mut self, index: usize) {
        let path = self.slots[index].data.path.clone();
        let live = self
            .nmk_view(&path)
            .map(|view| view.suites_live.clone())
            .unwrap_or_default();
        let mut queued = Vec::new();
        for (id, change) in &mut self.slots[index].data.nmk.changes {
            let Some(run) = change.suite.as_mut() else {
                continue;
            };
            if !live.contains(id) {
                run.state = NmkSuiteState::Queued;
                queued.push(id.clone());
            }
        }
        for id in queued {
            self.nmk_suite_dispatch(index, &id);
        }
    }

    /// Apply a finished run: a pass records the delivery (gate) or lets the landing go on;
    /// a failure goes back to the K; no valid evidence holds the run as a block item.
    /// A run withdrawn, reassigned or returned meanwhile is dropped.
    pub(super) fn nmk_suite_done(&mut self, done: SuiteDone) {
        let SuiteDone {
            path,
            change,
            attempt,
            outcome,
        } = done;
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        else {
            return;
        };
        self.slots[index]
            .nmk
            .get_or_insert_default()
            .suites_live
            .remove(&change);
        let current = self.slots[index]
            .data
            .nmk
            .changes
            .get(&change)
            .and_then(|entry| entry.suite.clone());
        let Some(run) = current.filter(|run| run.attempt == attempt) else {
            // Superseded meanwhile (a new plan's gate waited for this task to end).
            self.nmk_suite_dispatch(index, &change);
            return;
        };
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        let (verdict, summary, tree) = match outcome {
            SuiteOutcome::Ran(tree, finished) => {
                (finished.report.verdict, finished.summary(), Some(tree))
            }
            SuiteOutcome::Conflict(files) => {
                let detail = format!("conflicts in {}", files.join(", "));
                if let Some(entry) = self.slots[index].data.nmk.changes.get_mut(&change) {
                    entry.suite = None;
                }
                self.nmk_unhold(index, &change, &BlockedAction::Suite);
                if run.purpose == Purpose::Land {
                    // The trunk moved under the accepted change: the landing's conflict path.
                    self.nmk_landed(index, &change, super::lane::Landed::Conflict(detail));
                } else {
                    let summary = format!(
                        "The candidate (trunk plus your branch) no longer merges: {detail}. Merge the trunk into your branch, commit and run result again."
                    );
                    self.nmk_suite_failed(index, &change, &run, &summary);
                }
                return;
            }
            SuiteOutcome::Error(error) => (Verdict::Invalid, error, None),
        };
        nmk_journal::record(
            &path,
            NmkEvent::Suite,
            json!({"change": change, "purpose": purpose_name(run.purpose), "agent": run.worker,
                "plan": run.plan, "verdict": verdict, "tree": tree}),
        );
        match verdict {
            Verdict::Passed => {
                if let Some(entry) = self.slots[index].data.nmk.changes.get_mut(&change) {
                    entry.suite = None;
                }
                self.nmk_unhold(index, &change, &BlockedAction::Suite);
                let tree = tree.unwrap_or_default();
                match run.purpose {
                    Purpose::Land => {
                        // The run tested the squash of exactly the landing deliveries.
                        let landing: Vec<String> =
                            super::lane::landing_deliveries(&self.slots[index].data.nmk, &change)
                                .into_iter()
                                .map(|(worker, _)| worker.clone())
                                .collect();
                        if let Some(entry) = self.slots[index].data.nmk.changes.get_mut(&change) {
                            for worker in &landing {
                                if let Some(delivery) = entry.deliveries.get_mut(worker) {
                                    delivery.tested_tree = Some(tree.clone());
                                }
                            }
                        }
                        // The lane takes the change again; an unchanged tree lands directly.
                        self.nmk_run_merge(index);
                    }
                    _ => self.nmk_gate_passed(index, &change, &run, tree, &summary),
                }
            }
            Verdict::Failed | Verdict::Missing => {
                if let Some(entry) = self.slots[index].data.nmk.changes.get_mut(&change) {
                    entry.suite = None;
                }
                self.nmk_unhold(index, &change, &BlockedAction::Suite);
                self.nmk_suite_failed(index, &change, &run, &summary);
            }
            Verdict::Invalid => {
                if let Some(run) = self.slots[index]
                    .data
                    .nmk
                    .changes
                    .get_mut(&change)
                    .and_then(|entry| entry.suite.as_mut())
                {
                    run.state = NmkSuiteState::Queued;
                }
                let reason = format!(
                    "{} Suite produced no valid evidence after one automatic retry (environment problem?).\n{summary}",
                    purpose_name(run.purpose)
                );
                let held = self.nmk_hold(index, &change, BlockedAction::Suite, &reason);
                if held {
                    // The K and M wait for this run; tell them who decides now.
                    let manager = self.slots[index]
                        .data
                        .nmk
                        .changes
                        .get(&change)
                        .map(|entry| entry.manager.clone())
                        .unwrap_or_default();
                    let text = format!(
                        "{change} plan {} {} Suite is held: {reason}\nThe user continues it from the pending list once the environment is fixed; nothing to do for you now.",
                        run.plan,
                        purpose_name(run.purpose)
                    );
                    for recipient in [run.worker.as_str(), manager.as_str()] {
                        self.nmk_notify(
                            index,
                            recipient,
                            None,
                            MailEntry::new(Some((&change, run.plan)), text.clone()),
                        );
                    }
                }
                // A held landing does not hold the changes behind it (B4, B5).
                self.nmk_run_merge(index);
            }
        }
    }

    /// Count a failed run (the third in a row wakes M) and send the work back: a gate to its
    /// K, a landing as a returned round. Example: c84 gate failed -> k3 gets the summary.
    fn nmk_suite_failed(
        &mut self,
        index: usize,
        change_id: &str,
        run: &NmkSuiteRun,
        summary: &str,
    ) {
        let Some(change) = self.slots[index].data.nmk.changes.get_mut(change_id) else {
            return;
        };
        change.suite_failures.push_back(summary.to_owned());
        let manager = change.manager.clone();
        let notice = (change.suite_failures.len() >= FAILURES_TO_M).then(|| {
            let attempts = change
                .suite_failures
                .drain(..)
                .collect::<Vec<_>>()
                .join("\n\n");
            format!("{change_id} failed three consecutive Suite runs.\n{attempts}")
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
                let feedback = format!("Suite failed on the landing candidate.\n{summary}");
                if let Some(round) = self.slots[index].data
                    .nmk
                    .fail_landing(change_id, &feedback)
                {
                    self.mark_nmk_topology_dirty(index);
                    self.nmk_after_return(index, change_id, round, &feedback, GSDV_ACTOR);
                }
            }
            _ => self.nmk_notify(
                index,
                &run.worker,
                None,
                MailEntry::new(
                    Some((change_id, run.plan)),
                    format!(
                        "Suite gate of your result {change_id} plan {} failed; the result is not recorded. Fix the branch, commit and run result again.\n{summary}",
                        run.plan
                    ),
                ),
            ),
        }
    }

    /// Record a K's result once its gate passed, the way `result` records any other delivery.
    /// Example: c84/k3 gate passed on tree 4be1 -> delivery queued for the trial worktree.
    fn nmk_gate_passed(
        &mut self,
        index: usize,
        change_id: &str,
        run: &NmkSuiteRun,
        tree: String,
        summary: &str,
    ) {
        let path = self.slots[index].data.path.clone();
        let state = &mut self.slots[index].data.nmk;
        let current = state
            .check_result(&run.worker, change_id, &run.text, run.plan)
            .and_then(|()| {
                let branch = state
                    .changes
                    .get(change_id)
                    .and_then(|change| change.branches.get(&run.worker));
                if branch != Some(&run.branch) {
                    return Err("assignment branch changed while the gate ran".to_owned());
                }
                Ok(())
            })
            .and_then(|()| {
                // The Suite summary travels with K's text to M or N.
                let text = format!("{}{GATE_SUMMARY}{summary}", run.text);
                state.result(&run.worker, change_id, &text, Some(run.plan))
            });
        if let Err(error) = current {
            log::info!(
                "NMK dropped the gate of {change_id}/{}: {error}",
                run.worker
            );
            return;
        }
        let change = state.changes.get_mut(change_id).expect("checked change");
        change.deliveries.insert(
            run.worker.clone(),
            NmkDelivery {
                plan: run.plan,
                branch: run.branch.clone(),
                head: run.head.clone(),
                tested_tree: Some(tree),
                conflict: false,
                reported: run.reported.clone(),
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
            ResultOutcome::Empty
        } else {
            ResultOutcome::Queued
        };
        nmk_journal::record(
            &path,
            NmkEvent::Merge,
            json!({"agent": run.worker, "change": change_id, "plan": run.plan,
                "branch": run.branch, "outcome": outcome.as_str()}),
        );
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        if run.empty {
            self.nmk_route_result(index, change_id, &run.worker);
        } else {
            self.nmk_run_merge(index);
        }
        self.nmk_advance_queue(index, &run.worker);
    }
}
