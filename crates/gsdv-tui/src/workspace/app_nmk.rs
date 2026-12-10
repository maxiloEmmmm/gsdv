//! Workspace ownership of the N:M:K canvas and the selected structured conversation.
use super::*;
impl WorkspaceApp {
    /// Expose the workspace mode in the terminal Agents page, e.g. auxiliary Terminal remains independent.
    pub(super) fn tui_nmk_active(&self) -> bool {
        self.common.router.current().page == Some(tui_runtime::TuiMainView::Agents)
            && !self.common.router.current().spotlight
            && self
                .current_workspace()
                .is_some_and(|ws| ws.nmk.mode.is_nmk())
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
    /// Apply a shared request in the workspace event drain, for example a Git version failure.
    pub(super) fn apply_nmk_presentation(&mut self, ctx: &FrontendWake, event: Presentation) {
        match event {
            Presentation::Repaint => self.mark_render_dirty(),
            Presentation::Toast(message, level) => self.push_toast(message, level),
            Presentation::Steps(outcome) => {
                self.push_toast(outcome.message(self.common.app_language), outcome.level())
            }
            // The TUI paints no toasts: a background failure (plain agent's submit, restored
            // ledger) gets the same dismissable notice; the Agents view goes on behind it.
            Presentation::EngineUnavailable(path, problem)
            | Presentation::EntryError(path, problem) => {
                let message = problem.message(self.common.app_language);
                if self
                    .common
                    .workspace
                    .slots
                    .iter()
                    .map(|slot| &slot.data)
                    .any(|w| w.path == path)
                {
                    self.common.overlays.push(ScopedLayer {
                        owner: Some(path),
                        layer: nmk_entry_error_layer(message),
                    });
                }
            }
            Presentation::Models(path) => self.open_nmk_settings_table(&path),
            Presentation::Refresh(path) => {
                if let Some(i) = self
                    .common
                    .workspace
                    .slots
                    .iter()
                    .map(|slot| &slot.data)
                    .position(|w| w.path == path)
                {
                    self.request_workflow_tree_refresh(ctx, i);
                }
            }
            Presentation::Rescan(path) => {
                if let Some(i) = self
                    .common
                    .workspace
                    .slots
                    .iter()
                    .map(|slot| &slot.data)
                    .position(|w| w.path == path)
                {
                    self.request_workflow_tree_refresh_with_scan(ctx, i, true);
                }
            }
            Presentation::CheckFiles(path) => {
                if let Some(ws) = self.common.workspace.slot_index_by_path(&path) {
                    let ws = self.common.workspace.slots[ws].id;
                    self.check_files(ctx, ws, FileCheckMode::Stat);
                }
            }
            Presentation::Resume(path, selected) => {
                let i = self.active_workspace();
                if self
                    .common
                    .workspace
                    .slots
                    .get(i)
                    .map(|slot| &slot.data)
                    .is_some_and(|w| w.path == path && w.nmk.mode.is_nmk())
                {
                    self.enter_nmk_workspace();
                    if let Some(id) = selected {
                        match self.common.workspace.start_nmk_node(i, &id) {
                            Ok(()) => {
                                self.common.workspace.slots[i]
                                    .nmk
                                    .get_or_insert_default()
                                    .selected = Some(id)
                            }
                            Err(err) => self.push_toast(err, ToastLevel::Error),
                        }
                    }
                }
            }
        }
    }
}
