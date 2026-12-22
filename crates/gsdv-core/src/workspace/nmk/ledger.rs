//! The runtime's access to each workspace's ledger: reads go straight to it, every change goes
//! through [`WorkspaceRuntime::nmk_ledger_mut`], which owes the change to the store writer.
use super::*;
use crate::nmk_ledger::Ledger;

impl WorkspaceRuntime {
    /// The ledger of the workspace at rail position `index`, or why it is unusable.
    /// Example: a fresh workspace -> Ok(ledger with NS Main); a broken ledger.json -> Err(reason).
    pub(super) fn nmk_ledger(&self, index: usize) -> Result<&Ledger, String> {
        self.slots[index]
            .data
            .nmk_ledger
            .get()
            .map_err(|error| format!("the NMK ledger cannot be read: {error}"))
    }

    /// The ledger to change; the change is owed to disk and a store write is scheduled (the
    /// writer saves it, never the drain). Example: record a session -> ledger.json at the next
    /// debounced write.
    pub(super) fn nmk_ledger_mut(&mut self, index: usize) -> Result<&mut Ledger, String> {
        self.mark_workspace_store_dirty();
        self.slots[index]
            .data
            .nmk_ledger
            .edit()
            .map_err(|error| format!("the NMK ledger cannot be read: {error}"))
    }
}
