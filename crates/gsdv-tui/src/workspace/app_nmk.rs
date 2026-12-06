//! Workspace ownership of the N:M:K canvas and the selected structured conversation.
use super::*;
use gsdv_core::nmk_model::NmkRole;
pub(super) use gsdv_core::workspace::nmk::WorkspaceNodes;
impl WorkspaceApp {
    /// Expose the workspace mode in the terminal Agents page, e.g. auxiliary Terminal remains independent.
    pub(super) fn tui_nmk_active(&self) -> bool {
        self.common.router.current().page == Some(tui_runtime::TuiMainView::Agents)
            && !self.common.router.current().spotlight
            && self.current_workspace().is_some_and(|ws| ws.nmk.enabled)
    }

    /// Resume agents on the NMK page, e.g. switching back from the workspace terminal.
    pub(super) fn enter_nmk_workspace(&mut self) {
        if self.tui_nmk_active() {
            let active = self.active_workspace();
            self.common.workspace.resume_nmk_workspace(active);
        }
    }
}

/// Show a Git entry failure above the terminal workspace, e.g. an old Git version.
fn nmk_entry_error_layer(message: String) -> AppLayer {
    tui_runtime::TuiOverlay::nmk_entry_error(message)
}

impl WorkspaceApp {
    /// Whether the active route allows NMK managers to resume.
    pub(super) fn nmk_view_visible(&self) -> bool {
        self.tui_nmk_active()
    }
    /// Apply a shared request in the workspace event drain, for example a Git version failure.
    pub(super) fn apply_nmk_presentation(&mut self, ctx: &FrontendWake, event: Presentation) {
        match event {
            Presentation::Repaint => self.mark_render_dirty(),
            Presentation::Toast(message, color) => self.push_toast(message, color),
            Presentation::EntryError(path, message) => {
                if self
                    .common
                    .workspace
                    .workspaces
                    .iter()
                    .any(|w| w.path == path)
                {
                    self.common.overlays.push(ScopedLayer {
                        owner: Some(path),
                        layer: nmk_entry_error_layer(message),
                    });
                }
            }
            Presentation::Models(path) => {
                if let Some(ws) = self.current_workspace().filter(|ws| ws.path == path) {
                    self.set_active_app_dialog(Some(AppDialog::NmkWorkspaceModels {
                        path,
                        models: ws.nmk.models.clone(),
                    }));
                }
            }
            Presentation::Refresh(path) => {
                if let Some(i) = self
                    .common
                    .workspace
                    .workspaces
                    .iter()
                    .position(|w| w.path == path)
                {
                    self.request_workflow_tree_refresh(ctx, i);
                }
            }
            Presentation::Resume(path, selected) => {
                let i = self.active_workspace();
                if self
                    .common
                    .workspace
                    .workspaces
                    .get(i)
                    .is_some_and(|w| w.path == path && w.nmk.enabled)
                {
                    self.enter_nmk_workspace();
                    if let Some(id) = selected {
                        match self.common.workspace.start_nmk_node(i, &id) {
                            Ok(()) => {
                                self.common
                                    .workspace
                                    .nmk_views
                                    .entry(path)
                                    .or_default()
                                    .selected = Some(id)
                            }
                            Err(err) => self.push_toast(err, theme::danger()),
                        }
                    }
                }
            }
        }
    }
}
