//! The workspace pause by hand and its 「确认恢复」. A pause (the user's, a `halt` of an M or K,
//! or gsdv's own repeated failure) means one thing: the work stops. Every M ends at once with its
//! K ([`WorkspaceRuntime::nmk_reconcile`]) and no landing, test or build starts; what already
//! runs on a test machine finishes there, so the machine comes back clean. The main dialogues and
//! the N stay, the user talks with them. Lifting it brings the M's with work back to their
//! sessions, and the verification and landing line goes on where it stopped.
use super::*;
use crate::nmk_journal::NmkEvent;
use crate::nmk_ledger::EnvironmentPause;

impl WorkspaceRuntime {
    /// The user pauses the workspace at `index`; an existing pause stays as it is. Example: the
    /// click on 「暂停工作区」 -> pause {reported_by: "user"}, journal `halt` {"by":"user"},
    /// c34's landing waits, m1 ends.
    pub(super) fn nmk_pause(&mut self, index: usize) -> Result<(), String> {
        if self.nmk_ledger(index)?.environment_pause.is_some() {
            return Ok(());
        }
        let reason = "手动暂停";
        self.nmk_ledger_mut(index)?.environment_pause = Some(EnvironmentPause {
            reported_by: EnvironmentPause::USER.to_owned(),
            reason: reason.to_owned(),
            at: crate::file_sink::now_ms(),
        });
        crate::nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::Halt,
            serde_json::json!({"by": EnvironmentPause::USER, "reason": reason}),
        );
        self.mark_render_dirty();
        Ok(())
    }

    /// Lift the pause of the workspace at `index`: clear it, queue the recorded test
    /// runs again and run the lanes. Example: m1:k13 `halt "磁盘满"` then
    /// the click -> no pause, journal `resume`, m1 starts, c34's gate runs; no pause -> nothing.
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
        self.nmk_verify_resume(index);
        self.nmk_run_merge(index);
        self.mark_render_dirty();
        Ok(())
    }
}
