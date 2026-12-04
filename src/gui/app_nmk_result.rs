//! K `result` on its branch (D14, R6): the ledger is checked in the drain, the branch in the
//! background (committed, only its own commits, no force-added ignored files, merges into the
//! trunk), and only then is the result recorded and the caller answered. A refusal leaves
//! the ledger untouched, so the K fixes its branch and runs `result` again.
use super::*;
use crate::gui::nmk_branch::{self, Checked};
use crate::gui::nmk_journal::NmkEvent;
use crate::gui::nmk_model::{NmkDelivery, NmkMergeStatus};
use crate::gui::nmk_socket::Reply;
use crate::gui::nmk_journal;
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
    /// Evidence checklist (until the suite gate replaces it).
    evidence: Option<String>,
    /// The K's branch, e.g. "nmk/c84".
    branch: String,
    /// The command as journaled.
    command: Value,
    /// The caller waiting for the reply.
    reply: tokio::sync::oneshot::Sender<Reply>,
    /// What the check found, once it ran.
    outcome: Option<Result<Checked, String>>,
}

impl std::fmt::Debug for ResultCheck {
    /// Show what is checked, not the reply channel, e.g. "ResultCheck(k3 c84 nmk/c84)".
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ResultCheck({} {} {})", self.actor, self.change_id, self.branch)
    }
}

/// How a request is answered: now, or once a `result` check finished.
pub(super) enum Handled {
    /// The reply is ready.
    Now(Reply),
    /// A K's branch in this workspace is checked first; [`GsdvGuiApp::nmk_result_checked`]
    /// answers.
    Check(PathBuf, ResultBegin),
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
    /// Evidence checklist.
    evidence: Option<String>,
    /// The K's branch.
    branch: String,
    /// The K's tree.
    tree: PathBuf,
    /// Trunk branch, e.g. "main".
    trunk: String,
    /// Other in-flight branches, e.g. [("c85", "nmk/c85")].
    others: Vec<(String, String)>,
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
        evidence: Option<&str>,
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
            change.results.get(actor).map(String::as_str) == Some(text)
                && change.evidence.get(actor).map(String::as_str) == evidence.map(str::trim)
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
        Ok(Some(ResultBegin {
            actor: actor.to_owned(),
            change_id: change_id.to_owned(),
            text: text.to_owned(),
            plan,
            evidence: evidence.map(str::to_owned),
            others: state.other_branches(change_id, actor),
            branch,
            tree,
            trunk,
        }))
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
            let outcome =
                nmk_branch::check_result(&begin.tree, &begin.branch, &begin.trunk, &begin.others)
                    .await
                    .map_err(|error| format!("{error:#}"));
            let check = ResultCheck {
                path,
                actor: begin.actor,
                change_id: begin.change_id,
                text: begin.text,
                plan: begin.plan,
                evidence: begin.evidence,
                branch: begin.branch,
                command,
                reply,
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
            evidence,
            branch,
            command,
            reply,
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
                evidence.as_deref(),
                &branch,
                outcome.unwrap_or_else(|| Err("not checked".into())),
            ),
        };
        nmk_journal::record(
            &path,
            NmkEvent::Cmd,
            json!({"agent": actor, "command": command, "ok": result.is_ok(),
                "reply": result.as_ref().ok(), "error": result.as_ref().err()}),
        );
        let _ = reply.send(result);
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
        evidence: Option<&str>,
        branch: &str,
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
        state.result(actor, change_id, text, Some(plan), evidence)?;
        let change = state.changes.get_mut(change_id).expect("checked change");
        change.deliveries.insert(
            actor.to_owned(),
            NmkDelivery {
                plan,
                branch: branch.to_owned(),
                head,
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
        Ok(json!({"change_id":change_id,"branch":branch,"files":files.len(),"merge":"queued",
            "next":"gsdv puts your branch in the trial worktree for the user; the trunk gets it once the user accepts. Your next queued assignment (if any) follows. End this turn."}))
    }
}
