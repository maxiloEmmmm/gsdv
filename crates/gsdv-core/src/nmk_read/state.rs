//! Where a change is, read from the ledger alone: the one derivation every read command and
//! view uses for [`ChangeState`], and when the change got there.
use crate::nmk_block::{PREREQ_PREFIX, WaitTarget};
use crate::nmk_ledger::{Change, Ledger, short_step};
use crate::nmk_progress::{ChangeState, NmkStateSince};

/// Where change `id` is and since when (Unix ms) when the ledger knows: a hold's `since`, a
/// pending review's `at`, `landed_at`, the cancel's `at`, the opening time while nobody took
/// it, else the stamp in `state_since` when it names this state. Example: k13 declared, no
/// delivery -> (Developing, None); `block c9 --wait d7` since T -> (Waiting("d7"), Some(T));
/// opened at T without a K -> (Queued, Some(T)).
pub fn change_state(ledger: &Ledger, id: &str, change: &Change) -> (ChangeState, Option<u64>) {
    let known = |at: u64| (at > 0).then_some(at);
    let (shown, entered) = derive(ledger, id, change);
    let since = entered.and_then(known).or_else(|| {
        change
            .state_since
            .as_ref()
            .filter(|mark| mark.state == shown.key())
            .and_then(|mark| known(mark.at))
    });
    (shown, since)
}

/// The stamps to write: each open change whose [`Change::state_since`] names another state than
/// it is in, with the ledger's own time of that state, else `now`. Example: c4 stamped
/// "developing", its gate queued at `now` -> [(c4, {verifying, now})]; asked again once written
/// -> [].
pub fn stamps(ledger: &Ledger, now: u64) -> Vec<(String, NmkStateSince)> {
    ledger
        .changes
        .iter()
        .filter(|(_, change)| change.is_open())
        .filter_map(|(id, change)| {
            let (state, entered) = derive(ledger, id, change);
            let key = state.key();
            let stamped = change.state_since.as_ref().is_some_and(|m| m.state == key);
            (!stamped).then(|| {
                let mark = NmkStateSince {
                    state: key.to_owned(),
                    at: entered.unwrap_or(now),
                };
                (id.clone(), mark)
            })
        })
        .collect()
}

/// Whether an open change's next move is its M's (or its K's, which the M sees to): it waits for
/// nothing and is not in gsdv's hands (verifying, accepting, landing). A round handed to the M
/// to read its diff is the M's, and so is an accepted one it has to say go for. Example: c35 without a K -> true; c34 waiting for d7, or its
/// tests running, or its landing held for a prerequisite -> false.
pub fn needs_m(ledger: &Ledger, id: &str, change: &Change) -> bool {
    if !change.is_open() {
        return false;
    }
    match change_state(ledger, id, change).0 {
        ChangeState::Queued | ChangeState::Developing | ChangeState::Failed(_) => true,
        ChangeState::Held(reason) => !reason.starts_with(PREREQ_PREFIX),
        ChangeState::Accepting => {
            change.judged()
                || change
                    .pending_review()
                    .is_some_and(|review| review.manager_review.is_some())
        }
        _ => false,
    }
}

/// The state and the ledger's own time of it, before the stamp fallback. Example: last
/// run failed on case r4p2 -> (Failed("r4p2"), None).
fn derive(ledger: &Ledger, id: &str, change: &Change) -> (ChangeState, Option<u64>) {
    if let Some(cancel) = &change.cancelled {
        return (ChangeState::Cancelled, Some(cancel.at));
    }
    if let Some(at) = change.landed_at {
        return (ChangeState::Landed, Some(at));
    }
    if !ledger.active(&change.node) {
        return (ChangeState::Inactive, change.paused_at);
    }
    for block in &change.blocks {
        let left: Vec<&str> = block
            .waits_for
            .iter()
            .filter(|target| !ledger.wait_done(target))
            .map(WaitTarget::id)
            .collect();
        if !left.is_empty() {
            return (ChangeState::Waiting(left.join("、")), Some(block.since));
        }
        if block.waits_for.is_empty() && change.judged() {
            return (ChangeState::Accepting, Some(block.since));
        }
        if block.waits_for.is_empty() {
            let reason = block.reason.lines().next().unwrap_or_default().to_owned();
            return (ChangeState::Held(reason), Some(block.since));
        }
    }
    if let Some(wait) = &change.joint_wait {
        let left: Vec<String> = wait.left.iter().map(|step| short_step(step)).collect();
        return (ChangeState::Waiting(left.join("、")), Some(wait.since));
    }
    if ledger.landing(id) {
        return (ChangeState::Landing, None);
    }
    if change.verify.is_some() {
        return (ChangeState::Verifying, None);
    }
    if let Some(review) = change.pending_review() {
        return (ChangeState::Accepting, Some(review.at));
    }
    // A delivery without a round yet waits for the trial worktree.
    if change.current().is_some() {
        return (ChangeState::Verifying, None);
    }
    if let Some(summary) = change.verify_failures.back() {
        return (ChangeState::Failed(failed_case(summary)), None);
    }
    if ledger.change_k(id).is_some() {
        return (ChangeState::Developing, None);
    }
    (ChangeState::Queued, Some(change.at))
}

/// The first failed case of a run's summary, or its first line (80 chars) when it names none.
/// Example: "case r4p2 没有通过：…" -> "r4p2"; "候选不再能合入：…" -> that line.
fn failed_case(summary: &str) -> String {
    let first = summary.lines().next().unwrap_or_default();
    first
        .strip_prefix("case ")
        .and_then(|rest| rest.split_whitespace().next())
        .map_or_else(|| first.chars().take(80).collect(), str::to_owned)
}
