//! The ledger side of the user's 「全部新会话」: every K leaves the ledger. [`remove_workers`]
//! takes each K off every change (its assignment, its holds, its gate run) and withdraws the
//! user questions it asked; what records its delivered work stays (results, deliveries, merges
//! and its branch, which the next K of the change takes over). The runtime
//! (`workspace::nmk::fresh`) stops the agents, removes the trees and restarts M.
use crate::nmk_block::BlockedAction;
use crate::nmk_model::NmkState;
use crate::nmk_verify::Purpose;

/// What [`remove_workers`] dropped, for the journal row and the runtime's follow-up.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Removed {
    /// The Ks that left the ledger, e.g. ["k1", "k2"].
    pub workers: Vec<String>,
    /// Holds of those Ks that were dropped, as change/K, e.g. ["c3/k2"].
    pub holds: Vec<String>,
    /// User questions those Ks asked, now withdrawn, e.g. ["d4"].
    pub withdrawn: Vec<String>,
}

/// The reason a removed K's own user questions are withdrawn with, e.g. "k2 已移除（全部新会话）".
pub fn withdrawal_reason(worker: &str) -> String {
    format!("{worker} 已移除（全部新会话）")
}

/// Remove every K from the ledger. Per change: off `workers`, `instructions`, `dispatchers`,
/// `dispatch_rounds` and `dispatch_seq`; its Work / Ready holds and its gate `--cmd` run are
/// dropped (a landing run goes on, it needs no K); `branches`, `results`, `deliveries` and
/// `merges` stay, so the change's next K takes over the same branch. The user questions a K
/// asked are withdrawn; per-K records (dedupe hashes, breaker marks, last command) go.
/// Example: k1 on c1 (held: wait c2), k2 on c2 -> workers [k1, k2], holds ["c1/k1"], no K in
/// the ledger, c1 still records branch nmk/c1 under k1.
pub fn remove_workers(state: &mut NmkState) -> Removed {
    let workers: Vec<String> = state.workers.keys().cloned().collect();
    let gone = |agent: &str| workers.iter().any(|worker| worker == agent);
    let mut holds = Vec::new();
    for (id, change) in &mut state.changes {
        for worker in &workers {
            change.workers.remove(worker);
            change.instructions.remove(worker);
            change.dispatchers.remove(worker);
            change.dispatch_rounds.remove(worker);
            change.dispatch_seq.remove(worker);
        }
        change.blocks.retain(|block| match &block.action {
            BlockedAction::Work { agent } | BlockedAction::Ready { agent } if gone(agent) => {
                holds.push(format!("{id}/{agent}"));
                false
            }
            _ => true,
        });
        // A gate of a removed K no longer counts; its late result is dropped.
        if change
            .verify
            .as_ref()
            .is_some_and(|run| run.purpose == Purpose::Gate && gone(&run.worker))
        {
            change.verify = None;
        }
    }
    let mut withdrawn = Vec::new();
    for (id, decision) in &mut state.decisions {
        // A K's question: relayed to its N (worker set), or one it answered itself (older ledgers).
        let asker = decision.asked_by().to_owned();
        if decision.pending() && decision.manager.is_empty() && gone(&asker) {
            decision.withdrawal_reason = Some(withdrawal_reason(&asker));
            withdrawn.push(id.clone());
        }
    }
    for worker in &workers {
        state.delivered.remove(worker);
        state.unhealthy.remove(worker);
        state.breaker_restarted.remove(worker);
        state.last_commands.remove(worker);
    }
    state.workers.clear();
    Removed {
        workers,
        holds,
        withdrawn,
    }
}
