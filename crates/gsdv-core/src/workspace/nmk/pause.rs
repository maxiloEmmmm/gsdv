//! 「确认恢复」 of a workspace pause (`halt` of an M or K, or gsdv's own repeated failure): the
//! user lifts it, the agents it stopped come back and the verification and landing line goes
//! on where it stopped.
use super::*;
use crate::nmk_journal::NmkEvent;

impl WorkspaceRuntime {
    /// Lift the pause of the workspace at `index`: clear it, start the agents it stopped, queue
    /// the recorded `--cmd` runs again and run the lanes. Example: m1:k13 `halt "磁盘满"` then
    /// the click -> no pause, journal `resume`, c34's gate runs; no pause -> nothing.
    pub(super) fn nmk_resume_pause(&mut self, index: usize) -> Result<(), String> {
        let path = self.slots[index].data.path.clone();
        let Some(pause) = self.nmk_ledger_mut(index)?.environment_pause.take() else {
            return Ok(());
        };
        crate::nmk_journal::record(
            &path,
            NmkEvent::Resume,
            serde_json::json!({"by": "user", "reported_by": pause.reported_by, "reason": pause.reason}),
        );
        for id in &pause.stopped {
            if let Err(error) = self.nmk_ensure_running(index, id) {
                log::warn!("NMK could not start {id} after the pause: {error}");
            }
        }
        self.nmk_verify_resume(index);
        self.nmk_run_merge(index);
        self.mark_render_dirty();
        Ok(())
    }
}
