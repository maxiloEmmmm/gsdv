//! Cancelling a change (`gsdv nmk cancel CHANGE REASON`): the change's source N ends it with
//! the user's confirmation. It enters the terminal `cancelled` state: not landed, not deleted,
//! its history, branch and commits kept. [`apply`] is the one writer of
//! [`crate::nmk_model::NmkChange::cancelled`] and drops every ledger item tied to the change;
//! the runtime (`workspace::nmk::cancel`) does what follows from it (K, worktrees, waits, M).
use crate::nmk_model::{NmkReviewStatus, NmkRole, NmkState};
use serde::{Deserialize, Serialize};

/// The terminal state of a cancelled change, e.g. {reason: "需求取消", at: 1765…, by: "n-…-a1b2c3"}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkCancel {
    /// Why, in the N's words (the user's), e.g. "需求取消".
    pub reason: String,
    /// Unix milliseconds when it was cancelled.
    pub at: u64,
    /// The N that cancelled it (its source N), e.g. "n-…-a1b2c3".
    pub by: String,
}

/// What [`apply`] dropped from the ledger, for the runtime's follow-up and M's note.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dropped {
    /// Ks that were working on it (their active assignment), e.g. ["k3"].
    pub working: Vec<String>,
    /// Its pending decisions, now withdrawn, e.g. ["d5", "d6"].
    pub withdrawn: Vec<String>,
    /// The delivery round that was waiting for the user's verdict, e.g. Some(1).
    pub review: Option<u64>,
    /// It was in the land queue.
    pub landing: bool,
    /// Its `--cmd` run (gate or landing) was queued or running.
    pub verify: bool,
    /// Holds on it that were dropped, as labels, e.g. ["c22 k3 需要你：接上设备"].
    pub holds: Vec<String>,
    /// M was awaiting its next result.
    pub awaited: bool,
}

/// The reason text decisions of a cancelled change are withdrawn with, e.g. "c22 已取消".
pub fn withdrawal_reason(change_id: &str) -> String {
    format!("{change_id} 已取消")
}

/// Whether `actor` may cancel `change_id` now with `reason`: only its source N (the step's N,
/// single owner), a non-empty reason, a change neither landed nor already cancelled.
/// Example: ("n-…-a1b2c3", "c22", "不做了") with c22 open from that N -> Ok; ("m1", …) ->
/// Err("…only its source N…"); c3 landed -> Err("c3 has already landed …").
pub fn check(state: &NmkState, actor: &str, change_id: &str, reason: &str) -> Result<(), String> {
    let change = state
        .changes
        .get(change_id)
        .ok_or_else(|| format!("Unknown change {change_id}"))?;
    if NmkRole::of(actor) != Some(NmkRole::N) || change.source_n != actor {
        return Err(format!(
            "Only {change_id}'s source N ({}) cancels it. M: ask that N (`escalate {change_id} …`) when it may need dropping; K: ask M. Never fake a cancellation with block or by deleting branches or worktrees.",
            change.source_n
        ));
    }
    check_open(state, change_id, reason)
}

/// Whether `change_id` can still be cancelled with `reason`, whoever asks: gsdv itself cancels
/// the changes of a node an N deleted (`spec drop`). Example: c9 open, "用户：store 不做了" ->
/// Ok; c3 landed -> Err("c3 has already landed …").
pub fn check_open(state: &NmkState, change_id: &str, reason: &str) -> Result<(), String> {
    let change = state
        .changes
        .get(change_id)
        .ok_or_else(|| format!("Unknown change {change_id}"))?;
    if reason.trim().is_empty() {
        return Err("cancel needs a REASON (what the user said)".into());
    }
    if change.landed_at.is_some() {
        return Err(format!(
            "{change_id} has already landed on its target branch and cannot be cancelled; submit a new change to undo it"
        ));
    }
    if let Some(done) = &change.cancelled {
        return Err(format!(
            "{change_id} was already cancelled by {}: {}",
            done.by, done.reason
        ));
    }
    Ok(())
}

/// Put `change_id` into the terminal cancelled state (after [`check`]) and drop every ledger
/// item tied to it: its holds, its `--cmd` run, the delivery awaiting a verdict (superseded),
/// its land queue entry, M's await, the active marker of each K working on it, and its pending
/// decisions (withdrawn with 「cN 已取消」). Its assignments end by themselves: an assignment
/// of a cancelled change is not open. Branches, commits and history stay.
/// Example: c22 with k3 active, d5 pending, a `--user` hold -> working [k3], withdrawn [d5],
/// holds ["c22 k3 需要你：…"]; `show c22` then has `cancelled`.
pub fn apply(state: &mut NmkState, change_id: &str, reason: &str, by: &str, now: u64) -> Dropped {
    let mut dropped = Dropped {
        working: state
            .workers
            .iter()
            .filter(|(id, worker)| {
                state.active_assignment(id) == Some(change_id)
                    || worker
                        .active
                        .as_ref()
                        .is_some_and(|active| active.change == change_id)
            })
            .map(|(id, _)| id.clone())
            .collect(),
        ..Dropped::default()
    };
    let Some(change) = state.changes.get(change_id) else {
        return dropped;
    };
    dropped.holds = change
        .blocks
        .iter()
        .map(|block| block.label(change_id, state))
        .collect();
    dropped.withdrawn = state
        .decisions
        .iter()
        .filter(|(_, decision)| decision.change_id == change_id && decision.pending())
        .map(|(id, _)| id.clone())
        .collect();
    let withdrawal = withdrawal_reason(change_id);
    for id in &dropped.withdrawn {
        if let Some(decision) = state.decisions.get_mut(id) {
            decision.withdrawal_reason = Some(withdrawal.clone());
        }
    }
    for worker in &dropped.working {
        if let Some(k) = state.workers.get_mut(worker) {
            k.active = None;
        }
    }
    dropped.landing = state.landing(change_id);
    state.land_queue.retain(|id| id != change_id);
    dropped.awaited = state.awaits.remove(change_id);
    let change = state.changes.get_mut(change_id).expect("checked change");
    change.blocks.clear();
    dropped.verify = change.verify.take().is_some();
    if let Some(review) = change.reviews.last_mut()
        && review.status == NmkReviewStatus::Pending
    {
        review.status = NmkReviewStatus::Superseded;
        dropped.review = Some(review.round);
    }
    change.cancelled = Some(NmkCancel {
        reason: reason.trim().to_owned(),
        at: now,
        by: by.to_owned(),
    });
    dropped
}
