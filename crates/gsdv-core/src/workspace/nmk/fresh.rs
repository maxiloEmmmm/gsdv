//! The user's 「全部新会话」 (after the frontend's confirmation): every NMK agent stops, every
//! K leaves the workspace with its worktree and TMPDIR (branches and commits stay), every saved
//! session is forgotten, and the Ms with open work start over in new sessions with their
//! recovery summary; they dispatch again and gsdv creates new Ks. Ns stay stopped until the
//! user starts one. The ledger part is [`crate::nmk_fresh::remove_workers`].
use super::*;
use crate::nmk_journal::{self, NmkEvent};

impl WorkspaceRuntime {
    /// Run 「全部新会话」 on one workspace. Example: m1, n-i-x, k1 on c1 and k2 on c2 running ->
    /// all stopped, worktrees/k1 and worktrees/k2 removed (nmk/c1, nmk/c2 kept), no K in the
    /// ledger, m1 starts a new session with its recovery summary, n-i-x stays stopped.
    pub(in crate::workspace::nmk) fn nmk_fresh_sessions(&mut self, index: usize) {
        let path = self.slots[index].data.path.clone();
        let running: Vec<String> = self
            .nmk_view(&path)
            .map(|view| view.live.keys().cloned().collect())
            .unwrap_or_default();
        for id in &running {
            self.stop_nmk_node(index, id);
        }
        let workers: Vec<String> = self.slots[index].data.nmk.workers.keys().cloned().collect();
        for worker in &workers {
            // Test runners and servers it left behind go with it, then its tree (wip commit
            // on its branch first) and TMPDIR, the way a parked K's go.
            self.nmk_reap(index, Some(worker));
            self.nmk_remove_worktree(index, worker);
        }
        let removed = crate::nmk_fresh::remove_workers(&mut self.slots[index].data.nmk);
        self.nmk_forget_worker_views(index, &removed.workers);
        // A withdrawn question releases what waited for it.
        for id in &removed.withdrawn {
            self.nmk_release_decision_waiters(index, id);
        }
        let forgotten = self.slots[index].data.nmk.forget_sessions();
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        nmk_journal::record(
            &path,
            NmkEvent::FreshSessions,
            serde_json::json!({"stopped": running, "forgotten": forgotten,
                "removed": removed.workers, "holds": removed.holds,
                "withdrawn": removed.withdrawn}),
        );
        // Like a full stop for new settings: the Ms with open work start again, each in a new
        // session (none is saved any more), with their recovery summary.
        let view = self.slots[index].nmk.get_or_insert_default();
        view.live.clear();
        view.statuses.clear();
        view.resumed = false;
        self.resume_nmk_workspace(index);
        self.mark_render_dirty();
    }

    /// Drop the runtime state of Ks that left the ledger: mail, queue places, idle clocks, an
    /// open terminal. Example: k2 queued for a tree with two messages -> neither is left.
    fn nmk_forget_worker_views(&mut self, index: usize, workers: &[String]) {
        let path = self.slots[index].data.path.clone();
        let Some(view) = self.nmk_view_mut(&path) else {
            return;
        };
        let gone = |id: &String| workers.contains(id);
        view.mailboxes.retain(|id, _| !gone(id));
        view.flush_scheduled.retain(|id| !gone(id));
        view.idle_since.retain(|id, _| !gone(id));
        view.worktree_queue.retain(|id| !gone(id));
        if view.selected.as_ref().is_some_and(gone) {
            view.selected = None;
        }
    }
}
