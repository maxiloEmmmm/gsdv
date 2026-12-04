//! K `result` on its branch (D14, R6): the ledger is checked in the drain, the branch in the
//! background (committed, only its own commits, no force-added ignored files, merges into the
//! trunk), and only then is the result recorded and the caller answered. A refusal leaves
//! the ledger untouched, so the K fixes its branch and runs `result` again.
use super::*;
use crate::gui::nmk_branch::{self, Checked};
use crate::gui::nmk_journal;
use crate::gui::nmk_journal::NmkEvent;
use crate::gui::nmk_model::{NmkDelivery, NmkMergeStatus, NmkTaskKind};
use crate::gui::nmk_socket::Reply;
use crate::gui::{nmk_qa, nmk_runs, nmk_trunk, nmk_worktree};
use serde_json::{Value, json};

/// Journal value of a result check's outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResultOutcome {
    /// Recorded; the branch waits for the trial worktree.
    Queued,
    /// Recorded; the branch changes nothing.
    Empty,
    /// Refused: uncommitted work, another change's commits or ignored files.
    Refused,
    /// Refused: the branch conflicts with the trunk, which gsdv merged into the tree.
    Conflict,
}

impl ResultOutcome {
    /// `merge` row value, e.g. Refused -> "refused".
    fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Empty => "empty",
            Self::Refused => "refused",
            Self::Conflict => "conflict",
        }
    }
}

/// A `result` waiting for the git check of its branch.
pub(crate) struct ResultCheck {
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
    /// The caller waiting for the reply.
    reply: Option<tokio::sync::oneshot::Sender<Reply>>,
    /// Gate evidence and the exact trunk it was tested against.
    gate: Option<Result<(String, nmk_runs::Finished), String>>,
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
pub(super) enum Handled {
    /// The reply is ready.
    Now(Reply),
    /// A K's branch in this workspace is checked first; [`GsdvGuiApp::nmk_result_checked`]
    /// answers.
    Check(PathBuf, ResultBegin),
    /// A spec edit is authorized and needs a background Git transaction.
    Spec(super::app_nmk_spec::Job),
    /// Verify the committed cases before creating a development change.
    Submit(super::app_nmk_spec::SubmitJob),
}

/// The ledger part of a `result`, before the git check, e.g. k3 c84 plan 0 on nmk/c84.
pub(super) struct ResultBegin {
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
    /// Other in-flight branches, e.g. [("c85", "nmk/c85")].
    others: Vec<(String, String)>,
    /// Committed verification manifest for development.
    gate: Option<nmk_runs::Job>,
}

impl GsdvGuiApp {
    /// Check a K's `result` against the ledger; Ok(None) for a repeat of the recorded result.
    /// Example: k3 result c84 on plan 0 with its tree on nmk/c84 -> Check.
    pub(super) fn nmk_result(
        &mut self,
        index: usize,
        actor: &str,
        change_id: &str,
        text: &str,
        plan: u64,
    ) -> Result<Option<ResultBegin>, String> {
        let state = &self.workspaces[index].nmk;
        if let Some(blocker) = state
            .changes
            .get(change_id)
            .filter(|change| change.workers.contains(actor))
            .and_then(|change| state.blocking_change(change, actor))
        {
            return Err(format!("This assignment is waiting for {blocker}"));
        }
        let duplicate = state.changes.get(change_id).is_some_and(|change| {
            change.plan_round() == plan
                && change.results.get(actor).map(String::as_str) == Some(text)
        });
        if duplicate {
            return Ok(None);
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
            .trunk
            .as_ref()
            .map(|trunk| trunk.branch.clone())
            .ok_or("NMK has no trunk yet")?;
        let change = &state.changes[change_id];
        let gate = if change.kind == NmkTaskKind::Development {
            Some(self.nmk_suite_job(index, change_id, "gate")?)
        } else {
            None
        };
        Ok(Some(ResultBegin {
            actor: actor.to_owned(),
            change_id: change_id.to_owned(),
            text: text.to_owned(),
            plan,
            others: state.other_branches(change_id, actor),
            gate,
            branch,
            tree,
            trunk,
        }))
    }

    /// Capture the committed requirements for one Suite purpose, e.g. c84 gate.
    pub(super) fn nmk_suite_job(
        &self,
        index: usize,
        change_id: &str,
        purpose: &'static str,
    ) -> Result<nmk_runs::Job, String> {
        let workspace = &self.workspaces[index];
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
            document: node.document.clone(),
            step: target.rsplit('-').next().unwrap_or(target).to_owned(),
            change: change_id.to_owned(),
            purpose,
        })
    }

    /// Queue a K self-check on its current branch head, e.g. k3 runs c84 plan 0.
    pub(super) fn nmk_probe_suite(
        &self,
        index: usize,
        actor: &str,
        change_id: &str,
        plan: u64,
    ) -> Reply {
        let state = &self.workspaces[index].nmk;
        let change = state.changes.get(change_id).ok_or("unknown change")?;
        if change.kind != NmkTaskKind::Development
            || change.plan_round() != plan
            || state.active_assignment(actor) != Some(change_id)
        {
            return Err(
                "run requires the K's active development assignment and its current plan".into(),
            );
        }
        let branch = change
            .branches
            .get(actor)
            .cloned()
            .ok_or("assignment has no branch")?;
        let job = self.nmk_suite_job(index, change_id, "probe")?;
        let actor = actor.to_owned();
        let tx = self.app_event_tx.clone();
        self.background_runtime.spawn(async move {
            let outcome = async {
                let repo = nmk_worktree::repo_root(&job.workspace)
                    .await
                    .ok_or_else(|| anyhow::anyhow!("workspace is not a Git repository"))?;
                let head = nmk_trunk::branch_head(&repo, &branch)
                    .await?
                    .ok_or_else(|| anyhow::anyhow!("assignment branch is missing"))?;
                Ok::<_, anyhow::Error>(nmk_runs::execute(&repo, &head, &job).await.summary())
            }
            .await;
            let summary = outcome.unwrap_or_else(|error| format!("{error:#}"));
            let _ = tx.send(AppEvent::NmkSuiteProbe(
                job.workspace,
                actor,
                job.change,
                plan,
                summary,
            ));
        });
        Ok(json!({"change_id": change_id, "probe": "queued"}))
    }

    /// Retry a held landing after its Suite environment was repaired.
    pub(super) fn nmk_retry_landing(
        &mut self,
        index: usize,
        actor: &str,
        change_id: &str,
        plan: u64,
    ) -> Result<bool, String> {
        let state = &mut self.workspaces[index].nmk;
        if !state.landing(change_id) {
            return Ok(false);
        }
        let change = state.changes.get_mut(change_id).ok_or("unknown change")?;
        if !change.land_waiting_for_qa {
            return Ok(false);
        }
        let assigned = change
            .reviews
            .last()
            .is_some_and(|review| review.results.contains_key(actor));
        if (change.manager != actor && !assigned) || change.plan_round() != plan {
            return Err("only this landing's M or K may retry its current plan".into());
        }
        change.land_waiting_for_qa = false;
        self.mark_nmk_topology_dirty(index);
        self.nmk_run_merge(index);
        Ok(true)
    }

    /// Send one probe outcome to its K, e.g. a failed case and its evidence directory.
    pub(super) fn nmk_suite_probe_finished(
        &mut self,
        path: &Path,
        actor: &str,
        change: &str,
        plan: u64,
        summary: String,
    ) {
        if let Some(index) = self
            .workspaces
            .iter()
            .position(|workspace| workspace.path == path)
        {
            self.nmk_notify(
                index,
                actor,
                None,
                crate::gui::nmk_mailbox::MailEntry::new(
                    Some((change, plan)),
                    format!("Suite probe {change}\n{summary}"),
                ),
            );
        }
    }

    /// Run the git check of a `result` in the background; the reply waits for it.
    pub(super) fn nmk_result_spawn(
        &mut self,
        path: PathBuf,
        begin: ResultBegin,
        command: Value,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) {
        let tx = self.app_event_tx.clone();
        self.background_runtime.spawn(async move {
            let mut reply = Some(reply);
            let outcome =
                nmk_branch::check_result(&begin.tree, &begin.branch, &begin.trunk, &begin.others)
                    .await
                    .map_err(|error| format!("{error:#}"));
            let gate = match (&begin.gate, &outcome) {
                (Some(job), Ok(Checked::Ready(head, _))) => {
                    if let Some(reply) = reply.take() {
                        let _ =
                            reply.send(Ok(json!({"change_id": begin.change_id, "gate": "queued"})));
                    }
                    Some(run_development_gate(&begin.trunk, head, job).await)
                }
                _ => None,
            };
            let check = ResultCheck {
                path,
                actor: begin.actor,
                change_id: begin.change_id,
                text: begin.text,
                plan: begin.plan,
                branch: begin.branch,
                command,
                reply,
                gate,
                outcome: Some(outcome),
            };
            let _ = tx.send(AppEvent::NmkResultChecked(Box::new(check)));
        });
    }

    /// Finish a `result` after its branch check: record it (the ledger is checked again, it
    /// may have moved meanwhile) or refuse with what to fix, then answer the K.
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
            reply,
            gate,
            outcome,
        } = check;
        let result = match self.workspaces.iter().position(|w| w.path == path) {
            None => Err("workspace closed before completion".to_owned()),
            Some(index) => self.nmk_result_record(
                index,
                &actor,
                &change_id,
                &text,
                plan,
                &branch,
                gate,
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
            && let Some(index) = self.workspaces.iter().position(|w| w.path == path)
        {
            self.nmk_notify(
                index,
                &actor,
                None,
                crate::gui::nmk_mailbox::MailEntry::new(Some((&change_id, plan)), error),
            );
        }
    }

    /// The drain half of [`Self::nmk_result_checked`] for a live workspace.
    #[allow(clippy::too_many_arguments)]
    fn nmk_result_record(
        &mut self,
        index: usize,
        actor: &str,
        change_id: &str,
        text: &str,
        plan: u64,
        branch: &str,
        gate: Option<Result<(String, nmk_runs::Finished), String>>,
        outcome: Result<Checked, String>,
    ) -> Reply {
        let path = self.workspaces[index].path.clone();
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
                let trunk = self.workspaces[index]
                    .nmk
                    .trunk
                    .as_ref()
                    .map(|t| t.branch.clone())
                    .unwrap_or_default();
                return Err(format!(
                    "{branch} conflicts with the trunk {trunk}: gsdv merged {trunk} into your worktree and left conflict markers in {}. Resolve them, commit the merge, then run result again.",
                    nmk_branch::sample(&markers)
                ));
            }
            Checked::Ready(head, files) => (head, files),
        };
        let state = &mut self.workspaces[index].nmk;
        state.check_result(actor, change_id, text, plan)?;
        if state
            .changes
            .get(change_id)
            .and_then(|change| change.branches.get(actor))
            .map(String::as_str)
            != Some(branch)
        {
            return Err("assignment branch changed while result was checked".into());
        }
        let mut gate_trunk = None;
        let mut suite_evidence = None;
        if let Some(gate) = gate {
            let (trunk, finished) = gate?;
            let summary = finished.summary();
            if finished.report.verdict != nmk_qa::Verdict::Passed {
                let change = state.changes.get_mut(change_id).expect("checked change");
                let manager = change.manager.clone();
                let failure_notice = match finished.report.verdict {
                    nmk_qa::Verdict::Failed | nmk_qa::Verdict::Missing => {
                        change.gate_failures.push_back(summary.clone());
                        (change.gate_failures.len() == 3).then(|| {
                            let attempts = change
                                .gate_failures
                                .drain(..)
                                .collect::<Vec<_>>()
                                .join("\n\n");
                            format!("{change_id} failed three consecutive Suite gates.\n{attempts}")
                        })
                    }
                    nmk_qa::Verdict::Invalid => Some(format!(
                        "{change_id} could not run its Suite after a retry.\n{summary}"
                    )),
                    nmk_qa::Verdict::Passed => None,
                };
                self.mark_workspace_store_dirty();
                if let Some(notice) = failure_notice {
                    self.nmk_notify(
                        index,
                        &manager,
                        None,
                        crate::gui::nmk_mailbox::MailEntry::new(Some((change_id, plan)), notice),
                    );
                }
                return Err(summary);
            }
            gate_trunk = Some(trunk);
            suite_evidence = Some(summary);
        }
        state.result(
            actor,
            change_id,
            text,
            Some(plan),
            suite_evidence.as_deref(),
        )?;
        let change = state.changes.get_mut(change_id).expect("checked change");
        change.gate_failures.clear();
        change.deliveries.insert(
            actor.to_owned(),
            NmkDelivery {
                plan,
                branch: branch.to_owned(),
                head,
                gate_trunk,
                conflict: false,
                legacy_base: None,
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

/// Build an immutable trunk-plus-delivery candidate and run the committed suite contract.
async fn run_development_gate(
    trunk: &str,
    head: &str,
    job: &nmk_runs::Job,
) -> Result<(String, nmk_runs::Finished), String> {
    let run = async {
        let repo = nmk_worktree::repo_root(&job.workspace)
            .await
            .ok_or_else(|| anyhow::anyhow!("workspace is not a Git repository"))?;
        let old = nmk_trunk::branch_head(&repo, trunk)
            .await?
            .ok_or_else(|| anyhow::anyhow!("no NMK trunk head"))?;
        let candidate =
            match nmk_trunk::squash_commit(&repo, &old, &[head.to_owned()], "NMK suite candidate")
                .await?
            {
                nmk_trunk::Squashed::Commit(commit, _) => commit,
                nmk_trunk::Squashed::Conflict(files) => {
                    anyhow::bail!("candidate conflicts: {}", files.join(", "))
                }
            };
        let finished = nmk_runs::execute(&repo, &candidate, job).await;
        Ok::<_, anyhow::Error>((old, finished))
    };
    run.await.map_err(|error| format!("{error:#}"))
}
