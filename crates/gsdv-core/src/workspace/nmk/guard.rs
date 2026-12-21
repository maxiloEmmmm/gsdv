//! Keeping the host awake while an NMK agent works.
use super::*;

impl WorkspaceRuntime {
    /// Start the sleep guard once the agent socket is up. Example: SocketReady -> one
    /// `hold_awake` task watching the busy flag.
    pub(super) fn start_nmk_guards(&mut self) {
        crate::task::spawn_on(
            &self.background_runtime,
            crate::nmk_guard::hold_awake(self.nmk_awake.subscribe()),
        );
    }

    /// Hold the system awake while any NMK agent is busy, e.g. m1's turn running -> awake.
    pub(super) fn nmk_publish_awake(&self) {
        let busy = self
            .slots
            .iter()
            .filter_map(|slot| slot.nmk.as_ref())
            .any(WorkspaceNodes::any_busy);
        self.nmk_awake.send_if_modified(|current| {
            let changed = *current != busy;
            *current = busy;
            changed
        });
    }
}
