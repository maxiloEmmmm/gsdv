//! Waits on items that cannot say "I am waiting for something else" by themselves: an N's
//! pending decision (`depend ID... --decision dX`) and gsdv's own holds on a change (`block
//! CHANGE --hold suite|land|ready[:K] --wait ID...`). Both share the targets and the done
//! rule of held work (`depend`, `block --wait`): while one target is open the item is not
//! awaiting the user; when the last one is done the decision comes back to the user's list
//! with the outcomes, and gsdv redoes its held action once.
use super::*;
use crate::nmk_block::{BlockedAction, NmkBlock};
use crate::nmk_model::{NmkRole, NmkState};
use std::collections::BTreeSet;

/// How an N keeps a decision out of the user's list, for refusals of `depend --decision`.
const DECISION_HOW: &str = "Usage: `gsdv nmk depend ID... --decision dX` where dX is a pending decision addressed to you and each ID an open change cN or a pending decision dN it can only be answered after (e.g. a request you forwarded). gsdv brings dX back to the user's list, with the outcomes, once all of them landed or were answered or withdrawn.";

/// How M attaches waits to gsdv's own hold, for refusals of `block --hold`.
const HOLD_HOW: &str = "Usage: `gsdv nmk block CHANGE --hold suite|land|ready[:K] --wait ID...` on a hold gsdv made on your change (a held Suite run, a held landing, a K that did not connect), each ID an open change cN or a pending decision dN it can only clear after. gsdv redoes the held action once when all are done; held again it goes to the user with the new reason.";

/// The targets `ids` name for an item `own` (a change or a decision ID), each an open change or
/// a pending decision, repeats dropped; anything else is refused with `how`, naming the bad ID.
/// Example: (c12, ["c2", "d3"]) -> Ok([Change("c2"), Decision("d3")]); (c12, ["c12"]) ->
/// Err("--wait c12: an item cannot wait for itself …"); (["c1"]) with c1 landed -> Err("--wait
/// c1: c1 has already landed …"); (["k12"]) -> Err("--wait k12: k12 is a K, not a change …").
pub(super) fn wait_targets(
    state: &NmkState,
    own: &str,
    ids: &[String],
    how: &str,
) -> Result<Vec<WaitTarget>, String> {
    let mut targets = Vec::new();
    for id in ids {
        if id == own {
            return Err(format!(
                "--wait {id}: an item cannot wait for itself. {how}"
            ));
        }
        let target = match state.wait_target(id) {
            Some(target) => target,
            None if state.workers.contains_key(id) => {
                let works = match state.active_assignment(id) {
                    Some(change) => format!("its open change is {change} (--wait {change})"),
                    None => "it has no open change".to_owned(),
                };
                return Err(format!(
                    "--wait {id}: {id} is a K, not a change; {works}. {how}"
                ));
            }
            None => {
                return Err(format!(
                    "--wait {id}: {}; nothing is left to wait for. {how}",
                    state.wait_refusal(id)
                ));
            }
        };
        if !targets.contains(&target) {
            targets.push(target);
        }
    }
    Ok(targets)
}

/// Whether decision `from` waits for decision `to`, directly or through the open waits of
/// other decisions (attaching `to` -> `from` then would hold both forever).
/// Example: d5 waits for d6, d6 waits for d7 -> waits_on(d5, d7) = true; waits_on(d7, d5) = false.
fn waits_on(state: &NmkState, from: &str, to: &str) -> bool {
    let mut seen = BTreeSet::new();
    let mut stack = vec![from.to_owned()];
    while let Some(id) = stack.pop() {
        if id == to {
            return true;
        }
        if !seen.insert(id.clone()) {
            continue;
        }
        let Some(decision) = state.decisions.get(&id) else {
            continue;
        };
        for target in crate::nmk_block::left(&decision.waits_for, state) {
            if let WaitTarget::Decision(next) = target {
                stack.push(next);
            }
        }
    }
    false
}

/// The gsdv hold on `change` that `hold` names: "suite", "land", "ready" (the change's only
/// K that did not connect) or "ready:K". Example: ("ready", [Ready k3]) -> Ok(Ready k3);
/// ("work", _) -> Err("--hold work: …").
fn held_action<'a>(
    state: &'a NmkState,
    blocks: &'a [NmkBlock],
    change: &str,
    hold: &str,
) -> Result<&'a NmkBlock, String> {
    let find = |action: BlockedAction| blocks.iter().find(|block| block.action == action);
    let ready: Vec<&NmkBlock> = blocks
        .iter()
        .filter(|block| matches!(block.action, BlockedAction::Ready { .. }))
        .collect();
    let found = match hold.split_once(':') {
        None if hold == "suite" => find(BlockedAction::Suite),
        None if hold == "land" => find(BlockedAction::Land),
        None if hold == "ready" => match ready.as_slice() {
            [one] => Some(*one),
            [] => None,
            many => {
                let agents: Vec<String> = many
                    .iter()
                    .filter_map(|block| match &block.action {
                        BlockedAction::Ready { agent } => Some(format!("ready:{agent}")),
                        _ => None,
                    })
                    .collect();
                return Err(format!(
                    "--hold ready: {change} has several Ks not ready; name one: {}. {HOLD_HOW}",
                    agents.join(", ")
                ));
            }
        },
        Some(("ready", agent)) => find(BlockedAction::Ready {
            agent: agent.to_owned(),
        }),
        _ => {
            return Err(format!(
                "--hold {hold}: gsdv holds only suite, land or ready[:K]; your own or a K's work is held with `block CHANGE REASON (--wait ID... | --user)` or `depend`. {HOLD_HOW}"
            ));
        }
    };
    found.ok_or_else(|| {
        let held: Vec<String> = blocks
            .iter()
            .filter(|block| !matches!(block.action, BlockedAction::Work { .. }))
            .map(|block| block.label(change, state))
            .collect();
        format!(
            "--hold {hold}: gsdv holds no such action on {change} (gsdv's holds there: {}). {HOLD_HOW}",
            if held.is_empty() {
                "none".to_owned()
            } else {
                held.join("; ")
            }
        )
    })
}

impl WorkspaceRuntime {
    /// N `actor` keeps decision `decision_id`, addressed to it, out of the user's list until
    /// every one of `ids` is done (`depend ID... --decision dX`); a repeat replaces the waits.
    /// Example: n-a forwarded d40 to n-ws as d46, `depend d46 --decision d40` -> d40 leaves
    /// n-a's reply list, {"waiting": "d40 等 d46 答复", …}; d46 answered -> d40 is back.
    pub(super) fn nmk_depend_decision(
        &mut self,
        index: usize,
        actor: &str,
        decision_id: &str,
        ids: &[String],
    ) -> Reply {
        let state = &self.slots[index].data.nmk;
        if NmkRole::of(actor) != Some(NmkRole::N) {
            return Err(format!(
                "depend --decision is for the N a decision is addressed to; a K uses `depend FIX --change CHANGE --plan PLAN`. {DECISION_HOW}"
            ));
        }
        let decision = state
            .decisions
            .get(decision_id)
            .ok_or_else(|| format!("--decision {decision_id}: unknown decision. {DECISION_HOW}"))?;
        if decision.source_n != actor {
            return Err(format!(
                "--decision {decision_id}: it is addressed to {}, not to you; only that N may make it wait. {DECISION_HOW}",
                decision.source_n
            ));
        }
        if !state.decision_pending(decision) {
            return Err(format!(
                "--decision {decision_id}: {}; it no longer awaits the user. {DECISION_HOW}",
                state.wait_refusal(decision_id)
            ));
        }
        let targets = wait_targets(state, decision_id, ids, DECISION_HOW)?;
        if let Some(cycle) = targets.iter().find_map(|target| match target {
            WaitTarget::Decision(other) if waits_on(state, other, decision_id) => Some(other),
            _ => None,
        }) {
            return Err(format!(
                "--wait {cycle}: {cycle} already waits for {decision_id}; each waiting for the other would hold both forever. {DECISION_HOW}"
            ));
        }
        if let Some(decision) = self.slots[index].data.nmk.decisions.get_mut(decision_id) {
            decision.waits_for = targets.clone();
        }
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        // It may no longer be a reason to start the N to prepare.
        self.nmk_prepare_soon(index);
        let waiting = format!(
            "{decision_id} {}",
            crate::nmk_block::wait_line(&targets, &self.slots[index].data.nmk)
        );
        Ok(
            json!({"decision_id": decision_id, "waits_for": targets, "waiting": waiting,
            "next": format!("{decision_id} is not in the user's pending list now and starts no N. It comes back there, and to you with the outcomes, once {}. Tell the user it waits for that.", wait_event(&targets))}),
        )
    }

    /// M `actor` makes gsdv's own hold on its change (`hold`: suite, land, ready[:K]) wait for
    /// `ids` (`block CHANGE --hold … --wait ID...`): it leaves the change's N pending list until
    /// all are done, then gsdv redoes the held action once; a repeat replaces the waits.
    /// Example: m1 `block c12 --hold suite --wait c2` -> {"held": "suite", "waits_for":
    /// [{"change": "c2"}], …}; c2 lands -> c12's Suite runs again by itself.
    pub(super) fn nmk_block_hold(
        &mut self,
        index: usize,
        actor: &str,
        change_id: &str,
        hold: &str,
        ids: &[String],
    ) -> Reply {
        let state = &self.slots[index].data.nmk;
        let change = state
            .changes
            .get(change_id)
            .ok_or_else(|| format!("Unknown change {change_id}"))?;
        if change.manager != actor {
            return Err(format!(
                "Only the owning manager ({}) may make gsdv's hold on {change_id} wait",
                change.manager
            ));
        }
        let block = held_action(state, &change.blocks, change_id, hold)?;
        let (action, reason) = (block.action.clone(), block.reason.clone());
        let targets = wait_targets(state, change_id, ids, HOLD_HOW)?;
        self.nmk_hold_waiting(
            index,
            change_id,
            action.clone(),
            &reason,
            super::super::block::HoldWait::Set(targets.clone(), false),
        );
        let state = &self.slots[index].data.nmk;
        let label = state
            .changes
            .get(change_id)
            .and_then(|change| change.blocks.held(&action))
            .map(|block| block.label(change_id, state))
            .unwrap_or_default();
        Ok(
            json!({"change_id": change_id, "held": hold, "waits_for": targets, "label": label,
            "next": format!("It is not in the change's N pending list now. gsdv redoes the held action once {}; held again, it goes back to the user with the new reason.", wait_event(&targets))}),
        )
    }
}
