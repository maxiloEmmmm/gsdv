//! The order of the Ks under each M tab: the runtime is the one place that knows which K's
//! turn runs, so it groups the Ks after every event and hands the groups to the canvas cache,
//! which both frontends draw.
use super::*;
use crate::nmk_canvas::WorkerRank;
use crate::nmk_model::NmkState;

impl WorkspaceRuntime {
    /// Regroup every open workspace's Ks; the canvas rebuilds only when a group changed.
    /// Example: k10's turn starts -> its M's list becomes [k10, k2, …].
    pub(super) fn nmk_rank_workers(&mut self) {
        for slot in &mut self.slots {
            let Some(view) = slot.nmk.as_mut() else {
                continue;
            };
            let state = &slot.data.nmk;
            let ranks = state
                .workers
                .keys()
                .map(|id| (id.clone(), worker_rank(state, view, id)))
                .collect();
            view.canvas.rank_workers(ranks);
        }
    }
}

/// A K's activity group: a running turn, then idle with work, then waiting, then free or
/// stopped. Example: k3 queued for a worktree -> Waiting; k4 without an assignment -> Free.
fn worker_rank(state: &NmkState, view: &WorkspaceNodes, id: &str) -> WorkerRank {
    if view.live.get(id).is_some_and(|node| node.busy) {
        WorkerRank::Busy
    } else if state.agent_config(id).stopped {
        WorkerRank::Free
    } else if view.worktree_queue.iter().any(|queued| queued == id)
        || crate::nmk_scheduler::worker_held(state, id)
    {
        WorkerRank::Waiting
    } else if state.active_assignment(id).is_some() {
        WorkerRank::Assigned
    } else {
        WorkerRank::Free
    }
}
