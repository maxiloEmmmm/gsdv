//! Joint acceptance: of the steps a feature is split into, the one that puts all parts together and
//! tries them for real, and the steps it waits for. A main dialogue or any N says so
//! (`gsdv nmk joint`); this file is the one writer of [`Ledger::joint`]. Whether a part is done is
//! read from the documents and the changes each time, so a part taken up again holds the step again.
use super::{Ledger, at_or_below};
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_model::NmkRequirement;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

/// What the K of a change that has to be tried with the others is waiting for, kept from its
/// refused `result` (or its `depend`) until all are done, e.g. {since: T, left: ["api#p1/t1/b2"]}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JointWait {
    /// Unix milliseconds when it began to wait.
    pub since: u64,
    /// The steps not done when gsdv looked last, by graph ID; never empty.
    pub left: Vec<String>,
}

/// A step as people name it in one word: its repository and its own ID. Example:
/// "shop#p1/t1/a1b2c3" -> "shop#a1b2c3".
pub fn short_step(node: &str) -> String {
    match (node.split_once('#'), node.rsplit_once('/')) {
        (Some((repo, _)), Some((_, step))) => format!("{repo}#{step}"),
        _ => node.to_owned(),
    }
}

impl Ledger {
    /// Say that `step` does the joint acceptance and waits for `parts` (none: it no longer does).
    /// `before` gives the steps a step waits for by its 前置. Refused, with nothing changed, for a
    /// step that landed, a part that is no step, and a circle. Example: ("web#p/t/a1",
    /// ["api#p/t/b2"]) -> a1 waits for b2; then ("api#p/t/b2", ["web#p/t/a1"]) -> Err naming
    /// web#a1 → api#b2 → web#a1.
    pub fn set_joint(
        &mut self,
        step: &str,
        parts: Vec<String>,
        docs: &[NmkRequirement],
        before: impl Fn(&str) -> Vec<String>,
    ) -> Result<(), String> {
        if parts.is_empty() {
            self.joint.remove(step);
            return Ok(());
        }
        let step_of = |id: &str| {
            docs.iter()
                .find(|doc| doc.spec_id == id && doc.kind == WorkflowAgentTargetKind::Step)
                .ok_or_else(|| format!("{id} 不是 step：联合验收由一个 step 负责，等的也是 step"))
        };
        if step_of(step)?.completed && !self.under_way(step) {
            return Err(format!(
                "{step} 已经做完合入了：要它再联合验收，先改它的文档、让它重新开工"
            ));
        }
        let mut waits: Vec<String> = Vec::new();
        for part in parts {
            step_of(&part)?;
            if part == step {
                return Err(format!("{step} 不能等它自己"));
            }
            if !waits.contains(&part) {
                waits.push(part);
            }
        }
        if let Some(circle) = self.joint_circle(step, &waits, before) {
            return Err(format!(
                "{} 互相等成一圈，谁都交付不了：去掉其中一个",
                circle.join(" → ")
            ));
        }
        self.joint.insert(step.to_owned(), waits);
        Ok(())
    }

    /// The circle `step` waiting for `parts` would close, from it back to it, else None. Example:
    /// b2 waits for a1; a1 to wait for b2 -> Some(["web#a1", "api#b2", "web#a1"]).
    fn joint_circle(
        &self,
        step: &str,
        parts: &[String],
        before: impl Fn(&str) -> Vec<String>,
    ) -> Option<Vec<String>> {
        // Breadth first; `from` maps a reached step to the one that waits for it.
        let mut from: BTreeMap<String, String> = BTreeMap::new();
        let mut first = parts.to_vec();
        first.extend(before(step));
        let mut queue = VecDeque::from([(step.to_owned(), first)]);
        while let Some((waiting, waits)) = queue.pop_front() {
            for id in waits {
                if from.contains_key(&id) {
                    continue;
                }
                from.insert(id.clone(), waiting.clone());
                if id == step {
                    let mut path = vec![short_step(step)];
                    let mut at = waiting;
                    while at != step {
                        path.push(short_step(&at));
                        at = from[&at].clone();
                    }
                    path.push(short_step(step));
                    path.reverse();
                    return Some(path);
                }
                let mut next = self.joint.get(&id).cloned().unwrap_or_default();
                next.extend(before(&id));
                queue.push_back((id, next));
            }
        }
        None
    }

    /// Whether a change on `node` is not finished: open, or landed with its check-off still owed.
    fn under_way(&self, node: &str) -> bool {
        self.changes
            .values()
            .any(|change| change.node == node && (change.is_open() || change.tick_pending))
    }

    /// The steps `step` still waits for: not ticked, or worked on again; one the documents do not
    /// have (its repository is not read) counts too. Example: a1 waits for b2 (ticked) and c3 -> ["c3"];
    /// b2 with c40 open on it -> ["b2", "c3"]; a step without joint acceptance -> [].
    pub fn joint_left(&self, step: &str, docs: &[NmkRequirement]) -> Vec<String> {
        let parts = self.joint.get(step).into_iter().flatten();
        parts
            .filter(|part| {
                let doc = docs.iter().find(|doc| doc.spec_id == **part);
                !doc.is_some_and(|doc| doc.completed) || self.under_way(part)
            })
            .cloned()
            .collect()
    }

    /// `node` is gone from the documents: nothing under it does the joint acceptance or is waited for
    /// any more. Returns each step that waited for one and what it waits for now. Example: b2 dropped,
    /// a1 waited for b2 and c3 -> [("web#p/t/a1", ["…/c3"])]; for b2 alone -> [("web#p/t/a1", [])],
    /// a1 is a step like any other.
    pub fn forget_joint(&mut self, node: &str) -> Vec<(String, Vec<String>)> {
        self.joint.retain(|step, _| !at_or_below(step, node));
        let mut changed = Vec::new();
        for (step, parts) in &mut self.joint {
            let before = parts.len();
            parts.retain(|part| !at_or_below(part, node));
            if parts.len() != before {
                changed.push((step.clone(), parts.clone()));
            }
        }
        self.joint.retain(|_, parts| !parts.is_empty());
        changed
    }
}
