//! Deterministic NMK decisions that no longer need an LLM manager turn.
//!
//! Every function reads the ledger only. The app applies the outcome and
//! copies it into M's next digest instead of waking M.
use super::nmk_block::{BlockedAction, Blocks, NmkBlock};
use super::nmk_model::{NmkChange, NmkReviewStatus, NmkState, NmkYield};

/// Numeric order of a ledger ID, e.g. "c12" -> 12 so c12 sorts after c9.
pub fn serial(id: &str) -> u64 {
    id.trim_start_matches(|c: char| c.is_ascii_alphabetic())
        .parse()
        .unwrap_or(0)
}

/// Worker choice for a new assignment, e.g. the K that last delivered on the same leaf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    /// Reuse this existing worker (it may be parked; dispatch unparks it).
    Existing(String),
    /// No usable worker exists; create a new one.
    New,
}

/// Check whether a worker can take new work now, e.g. k2 with an open (or queued) c3 -> false.
pub fn worker_free(state: &NmkState, worker: &str) -> bool {
    !state.unhealthy.contains_key(worker)
        && !state
            .changes
            .values()
            .any(|change| change.worker_has_open_assignment(worker))
}

/// Whether a worker's current-plan result is being ruled on by M or N (review pending, or
/// every K of the plan reported and M decides: unchecked items, possibly a return to the same
/// K). A result still waiting for sibling Ks is not: those may be queued behind this K's tree.
/// Example: k9 delivered c75 alone with "- [ ] device run" and M has not acted -> true.
pub fn awaiting_verdict(state: &NmkState, worker: &str) -> bool {
    state.changes.values().any(|change| {
        let current = change.current_workers();
        change.open()
            && change.results.contains_key(worker)
            && current.contains(&worker)
            && (change.pending_review().is_some()
                || current.iter().all(|k| change.results.contains_key(*k)))
    })
}

/// Workers holding an unfinished assignment, e.g. ["k3", "k7"].
pub fn workers_with_open_work(state: &NmkState) -> Vec<&str> {
    state
        .workers
        .keys()
        .filter(|id| {
            state
                .changes
                .values()
                .any(|change| change.worker_has_open_assignment(id))
        })
        .map(String::as_str)
        .collect()
}

/// Whether a manager has something to act on: a change of its own neither accepted nor
/// waiting for its N's review (a round it reads the diff of is its own), or an open question
/// from a K. M starts only then (or when an event reaches its mailbox). Example: only accepted
/// changes -> false.
pub fn manager_has_open_work(state: &NmkState, manager: &str) -> bool {
    state.changes.values().any(|change| {
        change.manager == manager
            && change.open()
            && change
                .pending_review()
                .is_none_or(|review| review.manager_review.is_some())
    }) || state
        .manager_questions
        .values()
        .any(|question| question.manager == manager && state.manager_question_pending(question))
}

/// Whether a stored ledger holds work the runtime picks up after a restart: an unaccepted
/// change or an accepted one still waiting to land. Example: a fresh ledger -> false.
pub fn ledger_in_flight(state: &NmkState) -> bool {
    !state.land_queue.is_empty() || state.changes.values().any(NmkChange::open)
}

/// Why gsdv does not resume a worker with open work after a restart or a workspace resume,
/// or None when it does. The M recovery summary states the same verdict.
/// Example: k7 stopped from its menu -> Some("stopped by the user").
pub fn resume_blocker(state: &NmkState, worker: &str) -> Option<String> {
    if state.workers.get(worker).is_some_and(|k| k.parked) {
        return Some("parked".into());
    }
    if let Some(reason) = state.unhealthy.get(worker) {
        return Some(format!("stopped by the repeat breaker ({reason})"));
    }
    if state.agent_config(worker).stopped {
        return Some("stopped by the user".into());
    }
    if !state
        .changes
        .values()
        .any(|change| change.worker_has_open_assignment(worker))
    {
        return Some("no open assignment".into());
    }
    // The same test decides whether the K may give up its worktree (O-47): a held K is never
    // resumed, so it does not take a slot back while it waits.
    if let Some(holds) = worker_holds(state, worker) {
        let waiting: Vec<&str> = holds.iter().map(|block| block.reason.as_str()).collect();
        return Some(format!(
            "held until the user continues: {}",
            waiting.join("; ")
        ));
    }
    // A K that gave its tree up with open work comes back when something arrives for it
    // (O-47); a restart, a pause or another K's release does not bring it back.
    if worker_yielded(state, worker).is_some() {
        return Some("gave up its worktree; it comes back when something arrives for it".into());
    }
    None
}

/// The worktree `worker` gave up while its active change was still open (O-47), or None once
/// the tree is back or the K moved on to other work.
/// Example: k1 whose c21 tree was taken while idle -> Some(c21 · Idle); k1 now active on c22 -> None.
pub fn worker_yielded<'a>(state: &'a NmkState, worker: &str) -> Option<&'a NmkYield> {
    let yielded = state.workers.get(worker)?.yielded.as_ref()?;
    (!state.worktrees.contains_key(worker)
        && state.active_assignment(worker) == Some(yielded.change.as_str()))
    .then_some(yielded)
}

/// The holds on every open assignment of `worker`, or None when it is not held: it has no
/// open assignment, or one of them may go on. The only test for "this K waits" (O-47).
/// Example: k1 whose only open change c21 has `depend c20` -> Some([k1 waits for the fix c20]).
pub fn worker_holds<'a>(state: &'a NmkState, worker: &str) -> Option<Vec<&'a NmkBlock>> {
    let action = BlockedAction::Work {
        agent: worker.to_owned(),
    };
    let mut holds = Vec::new();
    for change in state
        .changes
        .values()
        .filter(|change| change.worker_has_open_assignment(worker))
    {
        holds.push(change.blocks.held(&action)?);
    }
    (!holds.is_empty()).then_some(holds)
}

/// Whether every open assignment of `worker` is held (see [`worker_holds`]).
/// Example: k1 after `depend c20` on its only change -> true; k4 working on c20 -> false.
pub fn worker_held(state: &NmkState, worker: &str) -> bool {
    worker_holds(state, worker).is_some()
}

/// What a held K waits for, for its card: the changes and decisions its hold still waits for,
/// else the first line of the hold's reason (「需要你：…」 for a user hold). Example: [k1 waits
/// for c20] -> "c20"; [k5 waits for c11 and c13, c11 landed] -> "c13"; [k2 waits for d24] -> "d24".
pub fn hold_subject(state: &NmkState, holds: &[&NmkBlock]) -> String {
    holds
        .iter()
        .find(|block| !block.waits_for.is_empty())
        .map(|block| crate::nmk_block::wait_ids(&block.left(state)))
        .or_else(|| holds.first().map(|block| block.reason_line(state)))
        .unwrap_or_default()
}

/// Pick a K for `change_id`: last deliverer on the same leaf, else an idle K, else new.
/// Example: c7 smoke on leaf L where k3 delivered c5 -> Existing("k3").
pub fn pick_worker(state: &NmkState, manager: &str, change_id: &str) -> Pick {
    let Some(change) = state.changes.get(change_id) else {
        return Pick::New;
    };
    let owned = |worker: &str| {
        state
            .workers
            .get(worker)
            .is_some_and(|k| k.manager == manager)
    };
    let mut history: Vec<(&String, &NmkChange)> = state
        .changes
        .iter()
        .filter(|(id, other)| *id != change_id && other.target() == change.target())
        .collect();
    history.sort_by_key(|(id, _)| std::cmp::Reverse(serial(id)));
    for (_, other) in history {
        let mut deliverers: Vec<&str> = other
            .reviews
            .iter()
            .rev()
            .flat_map(|review| review.results.keys())
            .chain(other.results.keys())
            .map(String::as_str)
            .collect();
        deliverers.dedup();
        if let Some(worker) = deliverers
            .into_iter()
            .find(|worker| owned(worker) && worker_free(state, worker))
        {
            return Pick::Existing(worker.to_owned());
        }
    }
    // Prefer a running idle K, then a parked one, so a warm process and worktree get reused.
    let mut idle: Vec<(&String, bool)> = state
        .workers
        .iter()
        .filter(|(id, k)| k.manager == manager && worker_free(state, id))
        .map(|(id, k)| (id, k.parked))
        .collect();
    idle.sort_by_key(|(id, parked)| (*parked, serial(id)));
    idle.first()
        .map_or(Pick::New, |(id, _)| Pick::Existing((*id).clone()))
}

/// What a K's result triggers, e.g. a verified development result -> AutoReview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultRoute {
    /// Publish the round at once: gsdv accepts it, its M reads the diff, or its N decides.
    AutoReview,
    /// M decides (no verification, a conflict, or M awaits the change).
    WakeManager,
    /// The result is held out of the trial worktree; it routes once it gets in.
    Wait,
}

/// Route the result `worker` delivered on `change_id`, e.g. a gated, mergeable result -> AutoReview.
pub fn route_result(state: &NmkState, change_id: &str, worker: &str) -> ResultRoute {
    use super::nmk_model::NmkMergeStatus;
    let Some(change) = state.changes.get(change_id) else {
        return ResultRoute::Wait;
    };
    match change.merges.get(worker) {
        Some(NmkMergeStatus::Waiting { .. }) => ResultRoute::Wait,
        Some(NmkMergeStatus::Conflict { .. }) => ResultRoute::WakeManager,
        _ if change
            .deliveries
            .get(worker)
            .is_some_and(|delivery| delivery.verified.is_some())
            && !state.awaits.contains(change_id) =>
        {
            ResultRoute::AutoReview
        }
        _ => ResultRoute::WakeManager,
    }
}

/// Worker to redispatch after a return, e.g. round 2 delivered by k3 alone -> Some("k3").
/// Multi-K rounds return `None` so M replans the split.
pub fn return_worker(change: &NmkChange) -> Option<String> {
    let review = change.reviews.last()?;
    if !matches!(review.status, NmkReviewStatus::Returned { .. }) {
        return None;
    }
    let mut workers = review.results.keys();
    match (workers.next(), workers.next()) {
        (Some(worker), None) => Some(worker.clone()),
        _ => None,
    }
}

/// Check whether a queued event still matters, e.g. a c4 plan 0 note after plan 1 -> false.
pub fn scope_current(state: &NmkState, change_id: &str, plan: u64) -> bool {
    state
        .changes
        .get(change_id)
        .is_some_and(|change| change.open() && change.plan_round() == plan)
}
