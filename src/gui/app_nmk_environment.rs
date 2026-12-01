//! Pause all execution in a workspace when its shared environment fails.

use super::*;
use crate::gui::nmk_model::NmkEnvironmentPause;

/// Error shared by dispatch and new PTY requests while confirmation is pending.
pub(super) const PAUSED: &str = "NMK is paused pending workspace environment confirmation";

impl GsdvGuiApp {
    /// Revoke this workspace's live generations. Example: an ENOSPC report from K2 stops all K.
    pub(in crate::gui::app) fn pause_nmk_environment(
        &mut self,
        index: usize,
        manager: &str,
        actor: &str,
        reason: &str,
    ) {
        let workspace = &mut self.workspaces[index];
        if workspace.nmk.environment_pause.is_some() {
            return;
        }
        workspace.nmk.environment_pause = Some(NmkEnvironmentPause {
            manager: manager.to_owned(),
            reported_by: actor.to_owned(),
            reason: reason.chars().take(2000).collect(),
        });
        let view = self.nmk_views.entry(workspace.path.clone()).or_default();
        view.active_manager = Some(manager.to_owned());
        view.selected = None;
        // Removing each live generation aborts its delivery queue and shuts down its PTY.
        // Late spawn results are rejected by the same generation check as a normal Stop.
        for (id, _) in std::mem::take(&mut view.live) {
            view.statuses.insert(id, PAUSED.into());
        }
        crate::gui::nmk_journal::record(
            &workspace.path,
            "pause",
            serde_json::json!({"by": actor, "manager": manager, "reason": reason}),
        );
        // Pausing is for damage control: detached test runners and servers stop as well.
        self.nmk_reap(index, None);
        self.mark_workspace_store_dirty();
        self.mark_render_dirty();
    }

    /// The user's own pause from a node menu, e.g. disk at 13 GB -> stop everything now.
    pub(super) fn pause_nmk_by_user(&mut self, index: usize) -> Result<(), String> {
        let state = &self.workspaces[index].nmk;
        if state.environment_pause.is_some() {
            return Err("NMK is already paused".into());
        }
        let path = &self.workspaces[index].path;
        let manager = self
            .nmk_views
            .get(path)
            .and_then(|view| view.active_manager.clone())
            .filter(|id| state.managers.contains_key(id))
            .or_else(|| state.managers.keys().next().cloned())
            .unwrap_or_else(|| "m1".into());
        self.pause_nmk_environment(index, &manager, "user", "Paused by the user");
        Ok(())
    }

    /// A failed shared snapshot writer affects every NMK workbench on this store.
    /// Example: one ENOSPC pauses two open NMK workspaces.
    pub(in crate::gui::app) fn pause_nmk_for_store_failure(&mut self, error: &str) {
        for index in 0..self.workspaces.len() {
            if self.workspaces[index].nmk.enabled {
                self.pause_nmk_environment(index, "m1", "workspace store", error);
            }
        }
    }

    /// Pause on any write failure caused by a full disk: provider delivery, worktree or merge.
    /// Example: Codex SQLite FULL, or git "No space left on device" -> workspace paused.
    pub(in crate::gui::app) fn pause_nmk_for_delivery_failure(
        &mut self,
        path: &Path,
        actor: &str,
        error: &str,
    ) {
        if !crate::gui::nmk_guard::is_disk_full(error) {
            return;
        }
        let Some(index) = self
            .workspaces
            .iter()
            .position(|workspace| workspace.path == path)
        else {
            return;
        };
        let nmk = &self.workspaces[index].nmk;
        let manager = nmk
            .workers
            .get(actor)
            .map(|worker| worker.manager.as_str())
            .or_else(|| nmk.managers.contains_key(actor).then_some(actor))
            .unwrap_or_else(|| nmk.manager_for(actor))
            .to_owned();
        self.pause_nmk_environment(index, &manager, actor, error);
    }

    /// Resume after a user clicks the owning M's action. Example: live workers stay off until recovery audit.
    pub(super) fn resume_nmk_environment(
        &mut self,
        index: usize,
        manager: &str,
    ) -> Result<(), String> {
        if *self.workspace_store_paused.borrow() {
            return Err(crate::gui::nmk_native_delivery::STORAGE_PAUSED.into());
        }
        let workspace = &mut self.workspaces[index];
        if workspace
            .nmk
            .environment_pause
            .as_ref()
            .is_none_or(|pause| pause.manager != manager)
        {
            return Err("This manager has no pending environment confirmation".into());
        }
        workspace.nmk.environment_pause = None;
        crate::gui::nmk_journal::record(
            &workspace.path,
            "resume",
            serde_json::json!({"manager": manager}),
        );
        self.mark_workspace_store_dirty();
        if index == self.active_workspace() {
            self.enter_nmk_workspace();
        }
        Ok(())
    }
}
