//! Each K's queue: one active change at a time. Later dispatches wait and are handed over,
//! worktree switched, when the active one is delivered or retired, most urgent first
//! (`schedule::nmk_order_queue`). The K keeps its session, so its context carries over.
use super::*;
use crate::nmk_mailbox::MailEntry;
use crate::nmk_scheduler;

impl WorkspaceRuntime {
    /// Whether a K's tree may move to other work now: no tree operation and no running turn.
    /// Example: k2 mid-turn -> false; retried when it idles.
    pub(super) fn nmk_can_switch(&self, index: usize, worker: &str) -> bool {
        let view = self.nmk_view(&self.slots[index].data.path);
        view.is_none_or(|view| {
            !view.awaiting_tree(worker) && view.live.get(worker).is_none_or(|live| !live.busy)
        })
    }

    /// Hand the K its next queued assignment once the active one is delivered or retired,
    /// e.g. k9 delivered c72 -> c75 announced and the tree switched. Nothing happens while the
    /// ledger's active assignment is the one already handed over, or while the K may not run
    /// (parked, stopped, breaker, waiting for a prerequisite; its recovery summary covers it).
    pub(super) fn nmk_advance_queue(&mut self, index: usize, worker: &str) {
        // The K's work moved (delivered, cancelled, amended): uses of test machines that
        // belonged to it are over, and waiting ones may go on.
        self.nmk_env_settle(index);
        let state = &self.slots[index].data.nmk;
        // Before the git check no tree may switch; it advances every K when done.
        let checked = self
            .nmk_view(&self.slots[index].data.path)
            .is_some_and(|view| view.git_ready);
        if state.environment_pause.is_some() || !checked {
            return;
        }
        // The next change is the most urgent one waiting (gsdv's priority, not dispatch order).
        self.nmk_order_queue(index, worker);
        let state = &self.slots[index].data.nmk;
        let Some(next) = state.active_marker(worker) else {
            return;
        };
        let Some(k) = state.workers.get(worker) else {
            return;
        };
        if k.active.as_ref() == Some(&next)
            || nmk_scheduler::resume_blocker(state, worker).is_some()
            || !self.nmk_can_switch(index, worker)
        {
            return;
        }
        let manager = state.changes[&next.change].manager.clone();
        let change = next.change.clone();
        self.slots[index]
            .data
            .nmk
            .workers
            .get_mut(worker)
            .expect("checked worker")
            .active = Some(next);
        self.mark_workspace_store_dirty();
        self.nmk_announce(index, &manager, worker, &change);
    }

    /// Advance every K of a workspace, e.g. from the periodic tick after a K went idle.
    pub(super) fn nmk_advance_all(&mut self, index: usize) {
        let workers: Vec<String> = self.slots[index].data.nmk.workers.keys().cloned().collect();
        for worker in workers {
            self.nmk_advance_queue(index, &worker);
        }
    }

    /// Hand one assignment to its K: unpark, put its tree on the change, one mailbox entry.
    /// A delivery that stopped applying adds the conflict note.
    /// Example: c4 plan 1 for k2 -> "assignment c4 plan 1 from m1 …" with its worktree path.
    pub(super) fn nmk_announce(
        &mut self,
        index: usize,
        manager: &str,
        worker: &str,
        change_id: &str,
    ) {
        let state = &mut self.slots[index].data.nmk;
        let Some(change) = state.changes.get(change_id) else {
            return;
        };
        let round = change.plan_round();
        let instructions = change
            .instructions
            .get(worker)
            .unwrap_or(&change.text)
            .clone();
        // Signed by whoever sent it: M, or gsdv for its own re-dispatch (O-67).
        let by = change
            .dispatchers
            .get(worker)
            .cloned()
            .unwrap_or_else(|| manager.to_owned());
        // `last_assignment` reads this header back from an old session's record (O-49).
        let header = format!(
            "{}{change_id} plan {round} from {by}; source_n={}; kind={}",
            crate::nmk_digest::ASSIGNMENT_HEADER,
            change.source_n,
            change.kind
        );
        let conflict = change
            .deliveries
            .get(worker)
            .filter(|delivery| delivery.conflict)
            .map(|_| match change.merges.get(worker) {
                Some(crate::nmk_model::NmkMergeStatus::Conflict { detail }) => format!(
                    "\nYour last delivery of {change_id} came back to you:\n{detail}\ngsdv merges the trunk (accepted work only) into your branch. Resolve any conflict markers, commit and keep your change."
                ),
                _ => String::new(),
            })
            .unwrap_or_default();
        let queued = state.queued_assignments(worker);
        let queued = if queued.is_empty() {
            String::new()
        } else {
            format!(
                "\nQueued for you after this one (gsdv hands them over one at a time): {}.",
                queued.join(", ")
            )
        };
        if let Some(k) = state.workers.get_mut(worker) {
            k.parked = false;
        }
        // A new K's tree is still being prepared (or queued); name where it will be.
        let private = self.nmk_prepare_worktree(index, worker);
        let state = &self.slots[index].data.nmk;
        let branch = state
            .changes
            .get(change_id)
            .and_then(|change| change.branches.get(worker))
            .cloned()
            .unwrap_or_default();
        let lane = state
            .changes
            .get(change_id)
            .and_then(|change| change.base.clone())
            .or_else(|| {
                let node = self.nmk_requirement(index, state.changes.get(change_id)?.target())?;
                self.nmk_node_lane(index, node).ok()
            });
        let trunk = lane
            .as_ref()
            .map(|lane| lane.branch.clone())
            .unwrap_or_default();
        let repo = lane
            .as_ref()
            .map(|lane| self.nmk_repo_path(index, &lane.repo).display().to_string())
            .unwrap_or_default();
        let path = &self.slots[index].data.path;
        let worktree = state
            .worktrees
            .get(worker)
            .map(|tree| tree.path.clone())
            .or_else(|| {
                private
                    .then(|| crate::nmk_worktree::workspace_dir(path))
                    .flatten()
                    .map(|dir| dir.join("worktrees").join(worker))
            })
            .map(|tree| format!("\nYour private worktree: {}, on branch {branch} (made from {trunk} of the repository {repo}). It holds only this change. Commit your work there yourself (git add, git commit). On `result` gsdv checks the branch (all committed, only your own commits, no ignored files added) and puts it in the trial worktree for the user to try; {trunk} gets it as one commit once the user accepts. Never edit gsdv-spec/: requirement documents change only through N (ask M when one must change).", tree.display()))
            .unwrap_or_default();
        // The plan's spec snapshot (O-54): the K reads the step from it, not the latest checkout.
        let spec = self.nmk_plan_spec_line(index, change_id, round);
        let entry = MailEntry::new(
            Some((change_id, round)),
            format!(
                "{header}\n{instructions}{spec}{conflict}{worktree}{queued}\nCheckpoint: `gsdv nmk progress {change_id} TEXT --plan {round}`. Deliver: `gsdv nmk result {change_id} TEXT --plan {round}`."
            ),
        );
        // gsdv itself is no sender the repeat breaker could stop.
        let from = (by != crate::nmk_model::GSDV_ACTOR).then_some(manager);
        self.nmk_notify(index, worker, from, entry);
    }
}
