//! Trusting a K's ledger worktree entry: the entry is used only once
//! [`crate::nmk_worktree::check`] passed for it in this process (or gsdv built the tree here).
//! Every entry is checked on load (the git start), a K whose entry is unchecked waits for its
//! check before it starts, and a failed delivery to a K checks its tree again before the next
//! one. A failed check drops the entry ([`WorkspaceRuntime::nmk_forget_worktree`]); the K then
//! gets a fresh tree from its branch the normal way.
use super::*;
use crate::nmk_model::{NmkRole, NmkWorktree};
use crate::nmk_worktree::{self, TreeProblem};

/// A finished check of one K's ledger tree.
pub struct TreeChecked {
    /// Workspace the K belongs to.
    path: PathBuf,
    /// The K, e.g. "k3".
    worker: String,
    /// The entry as checked; a result for an entry that changed meanwhile is dropped.
    tree: NmkWorktree,
    /// Passed, or why not.
    result: Result<(), TreeProblem>,
}

impl WorkspaceRuntime {
    /// Check every ledger tree not trusted yet, e.g. on load: 6 entries with 2 folders left ->
    /// 4 dropped and their slots free. Each K waits for its own check.
    pub(super) fn nmk_check_trees(&mut self, index: usize) {
        let workers: Vec<String> = self.slots[index]
            .data
            .nmk
            .worktrees
            .keys()
            .cloned()
            .collect();
        for worker in workers {
            self.nmk_check_tree(index, &worker);
        }
    }

    /// Check `worker`'s ledger tree in the background unless it is trusted already or its tree
    /// is being checked or built; the K waits for its tree meanwhile.
    /// Example: k3 on load -> "Checking worktree…", a `TreeChecked` follows.
    pub(super) fn nmk_check_tree(&mut self, index: usize, worker: &str) {
        let state = &self.slots[index].data.nmk;
        let Some(tree) = state.worktrees.get(worker).cloned() else {
            return;
        };
        // The branch of the change the tree holds, when the ledger knows it.
        let branch = tree
            .change
            .as_ref()
            .and_then(|change| state.changes.get(change))
            .and_then(|change| change.branches.get(worker))
            .cloned();
        let repo = self.nmk_repo_path(index, &tree.repo);
        let path = self.slots[index].data.path.clone();
        let view = self.slots[index].nmk.get_or_insert_default();
        if view.trees_checked.contains(worker) || !view.worktree_pending.insert(worker.to_owned()) {
            return;
        }
        view.statuses
            .insert(worker.to_owned(), "Checking worktree…".into());
        let tx = self.app_event_tx.clone();
        let worker = worker.to_owned();
        crate::task::spawn_on(&self.background_runtime, async move {
            let result = nmk_worktree::check(&repo, &tree, branch.as_deref()).await;
            let checked = TreeChecked {
                path,
                worker,
                tree,
                result,
            };
            (tx)(RuntimeEvent::TreeChecked(Box::new(checked)));
        });
    }

    /// Apply a finished check: a passed tree is trusted and a K that is not running starts the
    /// way a resume or its mail would start it; a running K (its delivery failed) gets its mail
    /// again on the next tick. A failed tree is dropped and its slot freed.
    /// Example: k3's folder deleted -> forgotten, k3 queued for a fresh tree; k2's tree fine ->
    /// trusted, k2 resumed.
    pub(super) fn nmk_tree_checked(&mut self, checked: TreeChecked) {
        let TreeChecked {
            path,
            worker,
            tree,
            result,
        } = checked;
        let Some(index) = self.slot_index_by_path(&path) else {
            return;
        };
        let view = self.slots[index].nmk.get_or_insert_default();
        view.worktree_pending.remove(&worker);
        view.statuses.remove(&worker);
        // The entry changed meanwhile (rebuilt, removed): whatever changed it decides.
        if self.slots[index].data.nmk.worktrees.get(&worker) == Some(&tree) {
            match result {
                Err(problem) => self.nmk_forget_worktree(index, &worker, &problem),
                Ok(()) => {
                    self.slots[index]
                        .nmk
                        .get_or_insert_default()
                        .trees_checked
                        .insert(worker.clone());
                    if !self.nmk_host_running(index, &worker) {
                        self.nmk_start_checked(index, &worker);
                    }
                }
            }
        }
        self.nmk_drain_worktree_queue(index);
    }

    /// Start a K whose tree just passed its check when gsdv would start it anyway: it has open
    /// work gsdv resumes, or mail and nothing keeps it down. Its tree first follows its active
    /// change. Example: k2 with open c2 after a restart -> started; k5 stopped by the user ->
    /// stays down.
    fn nmk_start_checked(&mut self, index: usize, worker: &str) {
        let path = self.slots[index].data.path.clone();
        let state = &self.slots[index].data.nmk;
        let mail = self
            .nmk_view(&path)
            .and_then(|view| view.mailboxes.get(worker))
            .is_some_and(|mailbox| mailbox.has_pending());
        let resume = crate::nmk_scheduler::resume_blocker(state, worker).is_none();
        let down = state.workers.get(worker).is_none_or(|k| k.parked)
            || state.unhealthy.contains_key(worker)
            || state.agent_config(worker).stopped
            || state.environment_pause.is_some()
            // The test-machine lease gate starts it once it passes.
            || !state.lease_gate.passed()
            || *self.workspace_store_paused.borrow();
        if NmkRole::of(worker) != Some(NmkRole::K) || down || !(resume || mail) {
            return;
        }
        if self.nmk_prepare_worktree(index, worker) {
            return;
        }
        if let Err(error) = self.start_nmk_node(index, worker) {
            self.push_toast(format!("{worker}: {error}"), ToastLevel::Error);
        }
        self.nmk_schedule_flush(&path, worker);
    }
}
