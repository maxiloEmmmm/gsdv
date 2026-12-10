//! Workspace ownership of the N:M:K canvas and the selected structured conversation.
use super::*;
impl WorkspaceApp {
    /// Expose the workspace mode in the terminal Agents page, e.g. auxiliary Terminal remains independent.
    pub(super) fn tui_nmk_active(&self) -> bool {
        self.common.router.current().page == Some(Page::Agents)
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
