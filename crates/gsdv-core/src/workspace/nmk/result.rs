//! K `result` on its branch (D14, R6): the ledger is checked in the drain, the branch in the
//! background (committed, only its own commits, no force-added ignored files, merges into the
//! trunk), and only then is the result recorded and the caller answered. A refusal leaves
//! the ledger untouched, so the K fixes its branch and runs `result` again. A development
//! result is recorded once its Suite gate passed: the gate is written to the ledger first
//! (`change.suite`) and runs in the background (suite.rs).
use super::*;
use crate::nmk_block::{BlockedAction, Blocks};
use crate::nmk_branch::{self, Checked};
use crate::nmk_contract::Reported;
use crate::nmk_journal;
use crate::nmk_journal::NmkEvent;
use crate::nmk_model::{NmkDelivery, NmkMergeStatus, NmkTaskKind};
use crate::nmk_runs::Purpose;
use crate::nmk_socket::Reply;
use crate::nmk_suite_run::{NmkSuiteRun, NmkSuiteState};
use crate::{nmk_runs, nmk_trunk};
use serde_json::{Value, json};

/// Journal value of a result check's outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ResultOutcome {
    /// Recorded; the branch waits for the trial worktree.
    Queued,
    /// Recorded; the branch changes nothing.
    Empty,
    /// Refused: uncommitted work, another change's commits or ignored files.
    Refused,
    /// Refused: the branch conflicts with the trunk, which gsdv merged into the tree.
    Conflict,
}

/// A `result` waiting for the git check of its branch.
pub struct ResultCheck {
    /// Workspace of the K.
    path: PathBuf,
    /// The K, e.g. "k3".
    actor: String,
    /// Change, e.g. "c84".
    change_id: String,
    /// Result text.
    text: String,
    /// Plan the result answers.
    plan: u64,
    /// The K's branch, e.g. "nmk/c84".
    branch: String,
    /// The command as journaled.
    command: Value,
    /// The K's 实测 verdicts resolved against the step by full name, or why they were refused.
    reported: Result<BTreeMap<String, Reported>, String>,
    /// The caller waiting for the reply.
    reply: Option<tokio::sync::oneshot::Sender<Reply>>,
    /// What the check found, once it ran.
    outcome: Option<Result<Checked, String>>,
}

impl std::fmt::Debug for ResultCheck {
    /// Show what is checked, not the reply channel, e.g. "ResultCheck(k3 c84 nmk/c84)".
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ResultCheck({} {} {})",
            self.actor, self.change_id, self.branch
        )
    }
}

/// How a request is answered: now, or once a `result` check finished.
pub enum Handled {
    /// The reply is ready.
    Now(Reply),
    /// Run a self-check of this branch for the waiting K.
    Probe(nmk_runs::Job, String),
    /// A K's branch in this workspace is checked first; [`WorkspaceRuntime::nmk_result_checked`]
    /// answers.
    Check(PathBuf, ResultBegin),
    /// A spec edit is authorized and needs a background Git transaction.
    Spec(super::spec::Job),
    /// The spec command of an N the user has not typed into: checked against the spec branch in
    /// the background, then drafted for the user's `done`.
    SpecDraft {
        /// The authorized edit.
        job: super::spec::Job,
        /// The N that gave it.
        actor: String,
        /// The node as the N wrote it (kept for `init`).
        named: String,
        /// Jobs of its spec drafts queued before it in the same repository, checked first.
        earlier: Vec<super::spec::Job>,
        /// The N's checked `--for-user` text the draft carries.
        for_user: String,
    },
    /// Verify the committed cases before creating a development change.
    Submit(super::spec::SubmitJob),
}

/// The ledger part of a `result`, before the git check, e.g. k3 c84 plan 0 on nmk/c84.
pub struct ResultBegin {
    /// The K.
    actor: String,
    /// Change.
    change_id: String,
    /// Result text.
    text: String,
    /// Plan.
    plan: u64,
    /// The K's branch.
    branch: String,
    /// The K's tree.
    tree: PathBuf,
    /// Trunk branch, e.g. "main".
    trunk: String,
    /// Other in-flight branches of the change's repository, e.g. [("c85", "nmk/c85")].
    others: Vec<(String, String)>,
    /// Gate job of a development result: where the step's cases are read.
    job: Option<nmk_runs::Job>,
    /// `--case` verdicts by case full name, not yet checked against the step, e.g.
    /// {"marjie/op01": passed}.
    reported: BTreeMap<String, Reported>,
}

/// The step ID of a change target, e.g. "r001-p001-t001-marjie" -> "marjie".
fn step_of(target: &str) -> &str {
    target.rsplit('-').next().unwrap_or(target)
}

/// Resolve the committed branch and answer the original K once, e.g. c4 -> verdict and evidence.
pub(super) async fn run_probe(
    job: &nmk_runs::Job,
    branch: &str,
    progress: &crate::nmk_socket::Progress,
) -> Reply {
    let run = async {
        let repo = job.repo.clone();
        let head = nmk_trunk::branch_head(&repo, branch)
            .await?
            .ok_or_else(|| anyhow::anyhow!("assignment branch is missing"))?;
        let finished = nmk_runs::execute(&repo, &head, job, progress).await?;
        Ok::<_, anyhow::Error>(json!({"change_id": job.change, "candidate": head,
            "probe": finished.report.verdict, "assessment": finished.report, "evidence": finished.evidence}))
    };
    run.await.map_err(|error| format!("{error:#}"))
}

impl ResultOutcome {
    /// `merge` row value, e.g. Refused -> "refused".
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Empty => "empty",
            Self::Refused => "refused",
            Self::Conflict => "conflict",
        }
    }
}
impl WorkspaceRuntime {
    /// Check a K's `result` against the ledger; Ok(None) for a repeat of the recorded result.
    /// `cases` (`--case`) only goes with a development result; its names are checked later.
    /// A result is its text and its verdicts: the same text with other verdicts is a new
    /// result, just like another text.
    /// Example: k3 result c84 on plan 0 with its tree on nmk/c84 -> Check; the recorded text
    /// again with `--case op01=failed:x` instead of passed -> Check (not a repeat).
    pub(super) fn nmk_result(
        &mut self,
        index: usize,
        actor: &str,
        change_id: &str,
        text: &str,
        plan: u64,
        cases: Vec<(String, Reported)>,
    ) -> Result<Option<ResultBegin>, String> {
        let state = &self.slots[index].data.nmk;
        if let Some(blocker) = state
            .changes
            .get(change_id)
            .filter(|change| change.workers.contains(actor))
            .and_then(|change| state.blocking_change(change, actor))
        {
            return Err(format!(
                "This assignment is held by M: {blocker}. Wait until the user continues it."
            ));
        }
        let step = state
            .changes
            .get(change_id)
            .map_or("", |change| step_of(change.target()));
        let reported = Reported::by_full_name(step, cases)?;
        let duplicate = state.changes.get(change_id).is_some_and(|change| {
            change.plan_round() == plan
                && change
                    .results
                    .get(actor)
                    .is_some_and(|stored| super::suite::same_result(stored, text))
                && change
                    .deliveries
                    .get(actor)
                    .map_or(reported.is_empty(), |delivery| {
                        Reported::same(&delivery.reported, &reported)
                    })
        });
        if duplicate {
            return Ok(None);
        }
        // The gate of this result is recorded and queued or running: a repeat (same text and
        // verdicts) is the same result, another text or other verdicts wait for its verdict
        // (G7). A held gate (block item) is not in flight; a new result replaces it.
        if let Some((change, run)) = state.changes.get(change_id).and_then(|change| {
            let run = change.suite.as_ref().filter(|run| {
                run.purpose == Purpose::Gate && run.worker == actor && run.plan == plan
            })?;
            Some((change, run))
        }) && change.blocks.held(&BlockedAction::Suite).is_none()
        {
            if run.text == text && Reported::same(&run.reported, &reported) {
                return Ok(None);
            }
            return Err(format!(
                "The Suite gate of your result {change_id} plan {plan} is still running; its verdict comes as a digest. End this turn."
            ));
        }
        state.check_result(actor, change_id, text, plan)?;
        let tree = state
            .worktrees
            .get(actor)
            .filter(|tree| tree.change.as_deref() == Some(change_id))
            .ok_or_else(|| {
                format!("your worktree does not hold {change_id} yet; wait for the assignment's worktree, then commit there")
            })?
            .path
            .clone();
        let branch = state
            .changes
            .get(change_id)
            .and_then(|change| change.branches.get(actor))
            .cloned()
            .ok_or("this assignment has no branch yet")?;
        let trunk = state
            .changes
            .get(change_id)
            .and_then(|change| change.base.as_ref())
            .map(|base| base.branch.clone())
            .ok_or("this assignment has no target branch yet; wait for its worktree")?;
        // The branch may not carry commits of another change of its own repository; other
        // repositories reuse the name for the same intent (2.9), so they are not compared.
        // The change has a lane here, so its repository is known.
        let others = self
            .nmk_change_repo(index, &state.changes[change_id])
            .map(|repo| {
                self.nmk_repo_branches(index, repo)
                    .into_iter()
                    .filter(|(change, worker, _)| !(*change == change_id && *worker == actor))
                    .map(|(change, _, branch)| (change.to_owned(), branch.to_owned()))
                    .collect()
            })
            .unwrap_or_default();
        let job = if state.changes[change_id].kind == NmkTaskKind::Development {
            // The gate needs the step's committed cases; refuse early when it cannot run.
            Some(self.nmk_suite_job(index, change_id, Purpose::Gate)?)
        } else if !reported.is_empty() {
            return Err(
                "--case reports a development step's 实测 cases; this result has none".into(),
            );
        } else {
            None
        };
        Ok(Some(ResultBegin {
            actor: actor.to_owned(),
            change_id: change_id.to_owned(),
            text: text.to_owned(),
            plan,
            others,
            branch,
            tree,
            trunk,
            job,
            reported,
        }))
    }

    /// Capture the committed requirements for one Suite purpose, e.g. c84 gate.
    pub(super) fn nmk_suite_job(
        &self,
        index: usize,
        change_id: &str,
        purpose: Purpose,
    ) -> Result<nmk_runs::Job, String> {
        let workspace = &self.slots[index].data;
        let target = workspace
            .nmk
            .changes
            .get(change_id)
            .ok_or("unknown change")?
            .target();
        let node = self
            .nmk_requirements(index)
            .iter()
            .find(|node| node.id == target)
            .ok_or("could not find the step document")?;
        Ok(nmk_runs::Job {
            workspace: workspace.path.clone(),
            repo: self.nmk_repo_path(index, &node.repo),
            repo_key: self.nmk_repo_key(index, &node.repo),
            spec_branch: self.nmk_spec_branch(index, &node.repo)?,
            document: node.repo_document.clone(),
            step: step_of(target).to_owned(),
            change: change_id.to_owned(),
            purpose,
            reported: BTreeMap::new(),
        })
    }

    /// Authorize a K self-check on its current branch head, e.g. k3 runs c84 plan 0.
    pub(super) fn nmk_probe_suite(
        &self,
        index: usize,
        actor: &str,
        change_id: &str,
        plan: u64,
    ) -> Result<Handled, String> {
        let state = &self.slots[index].data.nmk;
        let change = state.changes.get(change_id).ok_or("unknown change")?;
        if change.kind != NmkTaskKind::Development {
            return Err("run requires a development assignment".into());
        }
        change.check_worker_plan(change_id, actor, Some(plan))?;
        if state.active_assignment(actor) != Some(change_id) {
            return Err("run requires the K's active assignment".into());
        }
        let branch = change
            .branches
            .get(actor)
            .cloned()
            .ok_or("assignment has no branch")?;
        let job = self.nmk_suite_job(index, change_id, Purpose::Probe)?;
        Ok(Handled::Probe(job, branch))
    }

    /// Run the git check of a `result` in the background; the reply waits for it. `--case`
    /// names are checked against the step's committed 实测 cases first, and each verdict
    /// records the fingerprint of its case; a refused name skips the git check.
    /// Example: {"marjie/op01": passed} -> {"marjie/op01": passed (op01's fingerprint)}.
    pub(super) fn nmk_result_spawn(
        &mut self,
        path: PathBuf,
        begin: ResultBegin,
        command: Value,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) {
        let tx = self.app_event_tx.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let reported = match &begin.job {
                Some(job) if !begin.reported.is_empty() => nmk_runs::step_cases(job)
                    .await
                    .map_err(|error| format!("cannot read the step's cases: {error:#}"))
                    .and_then(|cases| {
                        crate::nmk_contract::resolve_reported(&cases, &job.step, begin.reported)
                    }),
                _ => Ok(BTreeMap::new()),
            };
            let outcome = match reported {
                Ok(_) => Some(
                    nmk_branch::check_result(
                        &begin.tree,
                        &begin.branch,
                        &begin.trunk,
                        &begin.others,
                    )
                    .await
                    .map_err(|error| format!("{error:#}")),
                ),
                Err(_) => None,
            };
            let check = ResultCheck {
                path,
                actor: begin.actor,
                change_id: begin.change_id,
                text: begin.text,
                plan: begin.plan,
                branch: begin.branch,
                command,
                reported,
                reply: Some(reply),
                outcome,
            };
            (tx)(RuntimeEvent::ResultChecked(Box::new(check)));
        });
    }

    /// Finish a `result` after its branch check: record it (the ledger is checked again, it
    /// may have moved meanwhile), queue its gate, or refuse with what to fix; answer the K.
    /// Example: k3's branch clean and merging -> queued for the trial worktree.
    pub(super) fn nmk_result_checked(&mut self, check: ResultCheck) {
        let ResultCheck {
            path,
            actor,
            change_id,
            text,
            plan,
            branch,
            command,
            reported,
            reply,
            outcome,
        } = check;
        let result = match self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        {
            None => Err("workspace closed before completion".to_owned()),
            Some(index) => self.nmk_result_record(
                index,
                &actor,
                &change_id,
                &text,
                plan,
                &branch,
                reported,
                outcome.unwrap_or_else(|| Err("not checked".into())),
            ),
        };
        nmk_journal::record(
            &path,
            NmkEvent::Cmd,
            json!({"agent": actor, "command": command, "ok": result.is_ok(),
                "reply": result.as_ref().ok(), "error": result.as_ref().err()}),
        );
        if let Some(reply) = reply {
            let _ = reply.send(result);
        } else if let Err(error) = result
            && let Some(index) = self
                .slots
                .iter()
                .map(|slot| &slot.data)
                .position(|w| w.path == path)
        {
            self.nmk_notify(
                index,
                &actor,
                None,
                crate::nmk_mailbox::MailEntry::new(Some((&change_id, plan)), error),
            );
        }
    }

    /// The drain half of [`Self::nmk_result_checked`] for a live workspace; refused `--case`
    /// names refuse the result before the branch outcome counts.
    #[allow(clippy::too_many_arguments)]
    fn nmk_result_record(
        &mut self,
        index: usize,
        actor: &str,
        change_id: &str,
        text: &str,
        plan: u64,
        branch: &str,
        reported: Result<BTreeMap<String, Reported>, String>,
        outcome: Result<Checked, String>,
    ) -> Reply {
        let reported = reported?;
        let path = self.slots[index].data.path.clone();
        let journal = |outcome: ResultOutcome, files: usize| {
            nmk_journal::record(
                &path,
                NmkEvent::Merge,
                json!({"agent": actor, "change": change_id, "plan": plan, "branch": branch,
                    "outcome": outcome.as_str(), "files": files}),
            );
        };
        let checked = match outcome {
            Ok(checked) => checked,
            Err(error) => {
                self.pause_nmk_for_delivery_failure(&path, actor, &error);
                return Err(format!("gsdv could not check {branch}: {error}"));
            }
        };
        let (head, files) = match checked {
            Checked::Refused(reason) => {
                journal(ResultOutcome::Refused, 0);
                return Err(reason);
            }
            Checked::Conflict(markers) => {
                journal(ResultOutcome::Conflict, markers.len());
                let trunk = self.slots[index]
                    .data
                    .nmk
                    .changes
                    .get(change_id)
                    .and_then(|change| change.base.as_ref())
                    .map(|base| base.branch.clone())
                    .unwrap_or_default();
                let documents = nmk_branch::spec_conflict_note(&trunk, &markers);
                return Err(format!(
                    "{branch} conflicts with the trunk {trunk}: gsdv merged {trunk} into your worktree and left conflict markers in {}. Resolve them, commit the merge, then run result again.{documents}",
                    nmk_branch::sample(&markers)
                ));
            }
            Checked::Ready(head, files) => (head, files),
        };
        let state = &mut self.slots[index].data.nmk;
        state.check_result(actor, change_id, text, plan)?;
        let change = state.changes.get(change_id).expect("checked change");
        if change.branches.get(actor).map(String::as_str) != Some(branch) {
            return Err("assignment branch changed while result was checked".into());
        }
        if change.kind == NmkTaskKind::Development {
            // The gate is in the ledger before it runs; the result is recorded once it passes.
            let run = NmkSuiteRun {
                purpose: Purpose::Gate,
                worker: actor.to_owned(),
                plan,
                head,
                branch: branch.to_owned(),
                text: text.to_owned(),
                empty: files.is_empty(),
                reported,
                state: NmkSuiteState::Queued,
                attempt: 0,
            };
            self.nmk_suite_queue(index, change_id, run);
            return Ok(
                json!({"change_id":change_id,"branch":branch,"gate":"queued",
                "next":"gsdv runs the Suite gate on the trunk plus your branch. A failure comes back as a digest; a pass records the result. End this turn."}),
            );
        }
        state.result(actor, change_id, text, Some(plan))?;
        let change = state.changes.get_mut(change_id).expect("checked change");
        change.deliveries.insert(
            actor.to_owned(),
            NmkDelivery {
                plan,
                branch: branch.to_owned(),
                head,
                tested_tree: None,
                conflict: false,
                reported: BTreeMap::new(),
            },
        );
        let empty = files.is_empty();
        change.merges.insert(
            actor.to_owned(),
            if empty {
                NmkMergeStatus::Empty
            } else {
                NmkMergeStatus::Queued
            },
        );
        self.mark_nmk_topology_dirty(index);
        if empty {
            journal(ResultOutcome::Empty, 0);
            let route = self.nmk_route_result(index, change_id, actor);
            self.nmk_advance_queue(index, actor);
            return Ok(json!({"change_id":change_id,"branch":branch,"route":route,
                "note":"the branch changes nothing against the trunk"}));
        }
        journal(ResultOutcome::Queued, files.len());
        self.nmk_run_merge(index);
        self.nmk_advance_queue(index, actor);
        Ok(
            json!({"change_id":change_id,"branch":branch,"files":files.len(),"merge":"queued",
            "next":"gsdv puts your branch in the trial worktree for the user; the trunk gets it once the user accepts. Your next queued assignment (if any) follows. End this turn."}),
        )
    }
}
