//! Background upkeep of the NMK runtime: the periodic tick and keeping the host awake while an
//! agent works.
use super::*;

impl WorkspaceRuntime {
    /// Start the tick and the sleep guard once the agent socket is up. Example: SocketReady ->
    /// a `Tick` every `GSDV_NMK_TICK_MS` and one `hold_awake` task watching the busy flag.
    pub(super) fn start_nmk_guards(&mut self) {
        let tx = self.app_event_tx.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let interval = crate::nmk_guard::tick_interval();
            loop {
                tokio::time::sleep(interval).await;
                if !(tx)(RuntimeEvent::Tick) {
                    return;
                }
            }
        });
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
