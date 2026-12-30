//! The ledger lets go of finished work once the store writer has it in files of its own
//! ([`crate::nmk_ledger::Finished`]). Which records those are is decided on the ledger; here only a
//! change whose landing runs at this moment is left for later: what it landed is not known yet.
use super::lane::LaneJob;
use super::*;
use crate::nmk_ledger::DoneWritten;

impl WorkspaceRuntime {
    /// Take what `done` names out of its ledger, where nothing about it changed since it was written.
    /// The rest stays and is written with the next change of the ledger. Example: c30 and d81 written
    /// -> both without their long parts, the smaller ledger owed to disk; the workspace closed
    /// meanwhile -> nothing, its next start does it.
    pub fn nmk_let_go_done(&mut self, done: &DoneWritten) {
        let path = Some(done.write.path.as_path());
        let mut slots = self.slots.iter();
        let Some(index) = slots.position(|slot| slot.data.nmk_ledger.path() == path) else {
            return;
        };
        let landing = self.slots[index]
            .nmk
            .as_ref()
            .map(|view| &view.line.merging);
        let lands = |id: &String| {
            let job = LaneJob::Land(id.clone());
            landing.is_some_and(|lanes| lanes.values().any(|one| *one == job))
        };
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let ids: Vec<String> = done
            .ids
            .iter()
            .filter(|id| ledger.may_let_go(id, &done.write.ledger) && !lands(id))
            .cloned()
            .collect();
        if ids.is_empty() {
            return;
        }
        if let Ok(ledger) = self.nmk_ledger_mut(index) {
            ledger.let_go(&ids);
        }
    }
}
