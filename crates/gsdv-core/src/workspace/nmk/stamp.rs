//! When each change entered its current state ("3 分钟" in every view): the one place that writes
//! [`crate::nmk_ledger::Change::state_since`], after every event that changed a ledger, whatever
//! changed it.
use super::*;

impl WorkspaceRuntime {
    /// Stamp the changes of the workspace at `index` that entered another state since the last
    /// look; nothing to do while its ledger did not change. Example: c4's result queued a gate
    /// -> c4 {verifying, now}; the next event without a ledger change -> nothing.
    pub(super) fn nmk_stamp_states(&mut self, index: usize) {
        let rev = self.slots[index].data.nmk_ledger.rev();
        let Some(view) = self.slots[index].nmk.as_ref() else {
            return;
        };
        if view.stamped == Some(rev) {
            return;
        }
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let stamps = crate::nmk_read::stamps(ledger, crate::file_sink::now_ms());
        if !stamps.is_empty()
            && let Ok(ledger) = self.nmk_ledger_mut(index)
        {
            for (id, stamp) in stamps {
                if let Some(change) = ledger.changes.get_mut(&id) {
                    change.state_since = Some(stamp);
                }
            }
        }
        let rev = self.slots[index].data.nmk_ledger.rev();
        if let Some(view) = self.slots[index].nmk.as_mut() {
            view.stamped = Some(rev);
        }
    }
}
