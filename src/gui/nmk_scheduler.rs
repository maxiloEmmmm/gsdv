//! Deterministic NMK decisions that no longer need an LLM manager turn.
//!
//! Every function reads the ledger only. The app applies the outcome and
//! copies it into M's next digest instead of waking M.
use super::nmk_model::{NmkChange, NmkReviewStatus, NmkState};

/// Numeric order of a ledger ID, e.g. "c12" -> 12 so c12 sorts after c9.
pub(crate) fn serial(id: &str) -> u64 {
    id.trim_start_matches(|c: char| c.is_ascii_alphabetic())
        .parse()
        .unwrap_or(0)
}

/// Worker choice for a new assignment, e.g. the K that last delivered on the same leaf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Pick {
    /// Reuse this existing worker (it may be parked; dispatch unparks it).
    Existing(String),
    /// No usable worker exists; create a new one.
    New,
}

/// Check whether a worker can take new work now, e.g. k2 with an open c3 assignment -> false.
pub(crate) fn worker_free(state: &NmkState, worker: &str) -> bool {
    !state.unhealthy.contains_key(worker)
        && !state
            .changes
            .values()
            .any(|change| change.worker_has_open_assignment(worker))
        && !state
            .resources
            .values()
            .any(|queue| queue.iter().any(|entry| entry.worker == worker))
}

/// Pick a K for `change_id`: last deliverer on the same leaf, else an idle K, else new.
/// Example: c7 smoke on leaf L where k3 delivered c5 -> Existing("k3").
pub(crate) fn pick_worker(state: &NmkState, manager: &str, change_id: &str) -> Pick {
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

/// A checklist counts as evidence when it has checked items and none unchecked.
/// Example: "- [x] smoke\n- [x] build" -> true, "- [x] a\n- [ ] b" -> false.
pub(crate) fn evidence_complete(text: &str) -> bool {
    let mut checked = 0;
    for line in text.lines().map(str::trim_start) {
        let item = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .unwrap_or("");
        if item.starts_with("[ ]") {
            return false;
        }
        if item.starts_with("[x]") || item.starts_with("[X]") {
            checked += 1;
        }
    }
    checked > 0
}

/// What a new worker result triggers, e.g. a lone K with full evidence -> AutoReview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ResultRoute {
    /// Send straight to the source N for acceptance.
    AutoReview,
    /// All current-plan workers reported (or M awaits it); M summarizes.
    WakeManager,
    /// Other workers on this plan are still running; only the ledger changes.
    Wait,
}

/// Route a result on `change_id`, e.g. 1 of 2 workers reported -> Wait.
pub(crate) fn route_result(state: &NmkState, change_id: &str) -> ResultRoute {
    let Some(change) = state.changes.get(change_id) else {
        return ResultRoute::Wait;
    };
    let current = change.current_workers();
    let reported = current
        .iter()
        .filter(|worker| change.results.contains_key(**worker))
        .count();
    if reported < current.len() {
        return if state.awaits.contains(change_id) {
            ResultRoute::WakeManager
        } else {
            ResultRoute::Wait
        };
    }
    let mergeable = current.iter().all(|worker| {
        change.merges.get(*worker).is_none_or(|status| {
            !matches!(status, super::nmk_model::NmkMergeStatus::Conflict { .. })
        })
    });
    if current.len() == 1
        && mergeable
        && change
            .evidence
            .get(current[0])
            .is_some_and(|text| evidence_complete(text))
        && !state.awaits.contains(change_id)
    {
        ResultRoute::AutoReview
    } else {
        ResultRoute::WakeManager
    }
}

/// Worker to redispatch after a return, e.g. round 2 delivered by k3 alone -> Some("k3").
/// Multi-K rounds return `None` so M replans the split.
pub(crate) fn return_worker(change: &NmkChange) -> Option<String> {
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
pub(crate) fn scope_current(state: &NmkState, change_id: &str, plan: u64) -> bool {
    state
        .changes
        .get(change_id)
        .is_some_and(|change| !change.accepted() && change.plan_round() == plan)
}
