//! Entry validation for one NMK workspace.
use crate::nmk_model::NmkState;
use tokio::runtime::Handle;

/// Only a result for the current request may enable the workspace.
#[derive(Default)]
pub struct NmkEntry {
    /// A fresh token also distinguishes a closed and reopened workspace at the same path.
    pending: Option<u128>,
}

impl NmkEntry {
    /// Schedule a Git check for a disabled workspace, e.g. two clicks → one completion.
    pub fn request(
        &mut self,
        state: &NmkState,
        runtime: &Handle,
        complete: impl FnOnce(u128, Result<(), crate::nmk_git::GitProblem>) + Send + 'static,
    ) {
        if state.enabled || self.pending.is_some() {
            return;
        }
        let generation = rand::random();
        self.pending = Some(generation);
        crate::task::spawn_on(&runtime, async move {
            complete(generation, crate::nmk_git::require_version().await)
        });
    }

    /// Leave NMK and discard a pending check, e.g. a late success keeps Agents active.
    pub fn leave(&mut self, state: &mut NmkState) {
        self.pending = None;
        state.enabled = false;
    }

    /// Apply the matching result, e.g. old Git → a message for this workspace's dialog.
    pub fn finish(
        &mut self,
        state: &mut NmkState,
        generation: u128,
        result: Result<(), crate::nmk_git::GitProblem>,
    ) -> Option<Result<(), crate::nmk_git::GitProblem>> {
        if self.pending != Some(generation) {
            return None;
        }
        self.pending = None;
        state.enabled = result.is_ok();
        Some(result)
    }
}
