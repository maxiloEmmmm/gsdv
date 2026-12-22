//! What a hold of a change waits for (`depend`, `block … --wait`): other changes to land and
//! questions to be settled. Whether a target is done is read from the ledger each time. Waits
//! that would close a circle are refused: none of its changes could ever land.
use super::{Ledger, QState};
use crate::nmk_block::WaitTarget;
use std::collections::{BTreeMap, VecDeque};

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
    /// Question(d3)]; ["c8"] -> Err (itself); ["c9"] landed -> Err (nothing to wait for); ["c7"]
    /// while c7 waits for c8 -> Err naming c8 → c7 → c8. `prerequisites` gives the open changes
    /// a change cannot land before by its step's 前置.
    pub fn wait_targets(
        &self,
        change: &str,
        ids: &[String],
        prerequisites: impl Fn(&str) -> Vec<String>,
    ) -> Result<Vec<WaitTarget>, String> {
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
        if let Some(cycle) = self.wait_cycle(change, &targets, prerequisites) {
            return Err(format!(
                "{} would wait in a circle: none of them could ever land. Drop one of these waits (the M's `block C REASON --wait …` replaces what C waits for)",
                cycle.join(" → ")
            ));
        }
        Ok(targets)
    }

    /// The circle that `change` waiting for `targets` would close, starting and ending with
    /// `change`: a change waits for what its holds name and for its `prerequisites`. None when
    /// nothing leads back. Example: ("c8", [c7]), c7 held for c6, c6's step after c8's ->
    /// Some([c8, c7, c6, c8]).
    fn wait_cycle(
        &self,
        change: &str,
        targets: &[WaitTarget],
        prerequisites: impl Fn(&str) -> Vec<String>,
    ) -> Option<Vec<String>> {
        let changes = |waits: &[WaitTarget]| -> Vec<String> {
            waits
                .iter()
                .filter(|target| !self.wait_done(target))
                .filter(|target| matches!(target, WaitTarget::Change(_)))
                .map(|target| target.id().to_owned())
                .collect()
        };
        // Breadth first; `from` maps a reached change to the one that waits for it.
        let mut from: BTreeMap<String, String> = BTreeMap::new();
        let mut queue = VecDeque::from([(change.to_owned(), changes(targets))]);
        while let Some((waiting, waits)) = queue.pop_front() {
            for id in waits {
                if from.contains_key(&id) {
                    continue;
                }
                from.insert(id.clone(), waiting.clone());
                if id == change {
                    let mut path = vec![id];
                    let mut at = waiting;
                    while at != change {
                        path.push(at.clone());
                        at = from[&at].clone();
                    }
                    path.push(at);
                    path.reverse();
                    return Some(path);
                }
                let holds = self.changes.get(&id).into_iter().flat_map(|c| &c.blocks);
                let mut next: Vec<String> =
                    holds.flat_map(|block| changes(&block.waits_for)).collect();
                next.extend(prerequisites(&id));
                queue.push_back((id, next));
            }
        }
        None
    }
}
