//! Workspace ownership of the N:M:K canvas and the selected structured conversation.
use super::*;
impl WorkspaceApp {
    /// Expose the workspace mode in the terminal Agents page, e.g. auxiliary Terminal remains independent.
    pub(super) fn tui_nmk_active(&self) -> bool {
        self.ctl.router.current().page.is_some() && self.ctl.nmk_view_visible()
    }
}
