//! What a hold of a change waits for (`depend`, `block … --wait`): other changes to land and
//! questions to be settled. Whether a target is done is read from the ledger each time.
use super::{Ledger, QState};
use crate::nmk_block::WaitTarget;

impl Ledger {
    /// Whether a wait target is done: a change landed or was cancelled, a question was answered,
    /// confirmed, rejected or withdrawn. Example: Change("c7") landed -> true; Question("d3")
    /// pending -> false; an unknown ID -> true (nothing left to wait for).
    pub fn wait_done(&self, target: &WaitTarget) -> bool {
        match target {
            WaitTarget::Change(id) => self.changes.get(id).is_none_or(|change| !change.is_open()),
            WaitTarget::Question(id) => self
                .questions
                .get(id)
                .is_none_or(|question| question.state != QState::Pending),
        }
    }

    /// The targets `ids` name for a hold on `change`: open changes (`cN`) and pending
    /// questions (`dN`), never the change itself. Example: ("c8", ["c7", "d3"]) -> [Change(c7),
    /// Question(d3)]; ["c8"] -> Err (itself); ["c9"] landed -> Err (nothing to wait for).
    pub fn wait_targets(&self, change: &str, ids: &[String]) -> Result<Vec<WaitTarget>, String> {
        let mut targets = Vec::new();
        for id in ids {
            let target = if id.starts_with('c') && self.changes.contains_key(id) {
                WaitTarget::Change(id.clone())
            } else if id.starts_with('d') && self.questions.contains_key(id) {
                WaitTarget::Question(id.clone())
            } else {
                return Err(format!(
                    "{id} is neither a change nor a question of this workspace"
                ));
            };
            if id == change {
                return Err(format!("{change} cannot wait for itself"));
            }
            if self.wait_done(&target) {
                return Err(format!(
                    "{id} is already done (landed, cancelled or settled): nothing to wait for"
                ));
            }
            if !targets.contains(&target) {
                targets.push(target);
            }
        }
        if targets.is_empty() {
            return Err("name at least one change cN or question dN to wait for".into());
        }
        Ok(targets)
    }
}
