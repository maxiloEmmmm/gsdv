//! One-time ledger migration of round 7: an open change an ancestor N submitted for a step
//! with the removed `--node` belongs to that step's N, and so do its unanswered questions.
use super::data::WorkflowAgentTargetKind;
use super::nmk_model::{NmkRequirement, NmkState};
use serde::Serialize;

/// One change moved to its step's N, e.g. c70: Migration project N -> step N.
#[derive(Debug, Serialize)]
pub(crate) struct Moved {
    /// Change moved, e.g. "c70".
    pub change: String,
    /// N that submitted it for the step, e.g. a project N.
    pub from: String,
    /// The step's N that now receives its deliveries and questions.
    pub to: String,
    /// Unanswered questions of the change that moved with it, e.g. ["d12"].
    pub decisions: Vec<String>,
}

/// Move every open change whose `node` is a step other than its source N to that step's N,
/// once per store. None when already done or the workflow is not loaded yet.
/// Example: c70 {source_n: project N, node: step N, pending review} -> source_n = step N.
pub(crate) fn move_to_steps(
    state: &mut NmkState,
    requirements: &[NmkRequirement],
) -> Option<Vec<Moved>> {
    // An empty projection is a failed or pending workflow load; try again with the next one.
    if state.steps_own_changes || requirements.is_empty() {
        return None;
    }
    state.steps_own_changes = true;
    let mut moved = Vec::new();
    for (id, change) in &mut state.changes {
        if change.accepted() {
            continue;
        }
        let Some(step) = change
            .node
            .as_deref()
            .filter(|node| *node != change.source_n)
            .and_then(|node| requirements.iter().find(|n| n.id == node))
            .filter(|n| n.kind == WorkflowAgentTargetKind::Step)
        else {
            continue;
        };
        let from = std::mem::replace(&mut change.source_n, step.id.clone());
        change.node = None;
        moved.push(Moved {
            change: id.clone(),
            from,
            to: step.id.clone(),
            decisions: Vec::new(),
        });
    }
    for (id, decision) in &mut state.decisions {
        let Some(entry) = moved
            .iter_mut()
            .find(|m| m.change == decision.change_id && m.from == decision.source_n)
        else {
            continue;
        };
        // Answered or withdrawn questions keep their history as it was.
        if decision.pending() {
            decision.source_n = entry.to.clone();
            entry.decisions.push(id.clone());
        }
    }
    Some(moved)
}
