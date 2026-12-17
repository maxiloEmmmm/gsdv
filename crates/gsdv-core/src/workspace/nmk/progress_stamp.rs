//! When each change entered its current progress state: after every drain event that changed
//! a ledger, [`crate::nmk_progress::stamp`] records it on the changes of every workspace. This
//! is the one place that calls it, so the progress view's "已 20 小时" has a single owner.
use super::*;

impl WorkspaceRuntime {
    /// Stamp the changes of every workspace when a ledger changed since the last stamp; a
    /// stamp that wrote anything schedules a store snapshot like any ledger change.
    /// Example: k5 `depend c2` on c9 (ledger_rev 41 -> 42) -> c9 {waiting, now}, rev 43; the
    /// next event without a ledger change -> nothing.
    pub fn stamp_progress(&mut self) {
        if self.progress_rev == self.ledger_rev {
            return;
        }
        let now = crate::file_sink::now_ms();
        let mut wrote = false;
        for slot in &mut self.slots {
            wrote |= crate::nmk_progress::stamp(&mut slot.data.nmk, now);
        }
        if wrote {
            self.mark_workspace_store_dirty();
        }
        self.progress_rev = self.ledger_rev;
    }
}
