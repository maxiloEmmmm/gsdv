//! The runtime's access to each workspace's ledger: reads go straight to it, every change goes
//! through [`WorkspaceRuntime::nmk_ledger_mut`], which owes the change to the store writer.
use super::*;
use crate::nmk_ledger::Ledger;
use crate::nmk_model::NmkRequirement;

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

    /// The ledger to change together with the loaded documents it is changed by, e.g. for
    /// [`Ledger::ask_which_m`]; the change is owed to disk as [`Self::nmk_ledger_mut`] does.
    pub(super) fn nmk_ledger_and_docs(
        &mut self,
        index: usize,
    ) -> Result<(&mut Ledger, &[NmkRequirement]), String> {
        self.mark_workspace_store_dirty();
        let slot = &mut self.slots[index];
        let docs = slot.nmk.as_ref().map(|view| view.requirements.as_slice());
        let ledger = slot.data.nmk_ledger.edit();
        ledger
            .map(|ledger| (ledger, docs.unwrap_or_default()))
            .map_err(|error| format!("the NMK ledger cannot be read: {error}"))
    }
}
