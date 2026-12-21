//! Where a change is, read from the ledger alone: the one derivation every read command and
//! view uses for [`ChangeState`], and when the change got there.
use crate::nmk_block::WaitTarget;
use crate::nmk_ledger::{Change, Ledger, MergeStatus, QState, ReviewStatus};
use crate::nmk_progress::ChangeState;

/// Whether a hold's target is done: a change once it landed, a question once it left the
/// pending list (answered, confirmed, rejected, withdrawn); an ID the ledger no longer has
/// holds nothing. Example: Change("c7") landed -> true; Question("d24") pending -> false.
pub fn wait_done(ledger: &Ledger, target: &WaitTarget) -> bool {
    match target {
        WaitTarget::Change(id) => ledger
            .changes
            .get(id)
            .is_none_or(|change| change.landed_at.is_some()),
        WaitTarget::Question(id) => ledger
            .questions
            .get(id)
            .is_none_or(|question| question.state != QState::Pending),
    }
}

/// The targets of `change`'s holds that are not done yet, in hold order without repeats.
/// Example: `block c9 --wait c7 --wait d24` with c7 landed -> ["d24"].
pub fn open_waits<'a>(ledger: &Ledger, change: &'a Change) -> Vec<&'a str> {
    let mut left: Vec<&str> = Vec::new();
    for target in change.blocks.iter().flat_map(|block| &block.waits_for) {
        if !wait_done(ledger, target) && !left.contains(&target.id()) {
            left.push(target.id());
        }
    }
    left
}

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

/// The state and the ledger's own time of it, before the stamp fallback. Example: last `--cmd`
/// run failed on case r4p2 -> (Failed("r4p2"), None).
fn derive(ledger: &Ledger, id: &str, change: &Change) -> (ChangeState, Option<u64>) {
    if let Some(cancel) = &change.cancelled {
        return (ChangeState::Cancelled, Some(cancel.at));
    }
    if let Some(at) = change.landed_at {
        return (ChangeState::Landed, Some(at));
    }
    for block in &change.blocks {
        let left: Vec<&str> = block
            .waits_for
            .iter()
            .filter(|target| !wait_done(ledger, target))
            .map(WaitTarget::id)
            .collect();
        if !left.is_empty() {
            return (ChangeState::Waiting(left.join("、")), Some(block.since));
        }
        if block.waits_for.is_empty() {
            let reason = block.reason.lines().next().unwrap_or_default().to_owned();
            return (ChangeState::Held(reason), Some(block.since));
        }
    }
    if ledger.land_queue.iter().any(|queued| queued == id) {
        return (ChangeState::Landing, None);
    }
    if change.verify.is_some() {
        return (ChangeState::Verifying, None);
    }
    if let Some(review) = change
        .reviews
        .iter()
        .rev()
        .find(|review| review.status == ReviewStatus::Pending)
    {
        return (ChangeState::Accepting, Some(review.at));
    }
    let merging = change.merges.values().any(|merge| {
        matches!(
            merge,
            MergeStatus::Queued | MergeStatus::Integrated { .. } | MergeStatus::Waiting { .. }
        )
    });
    if merging {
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

/// The failed case of a `--cmd` run summary, or its first line (80 chars) when it names none.
/// Example: "case r4p2 的 --cmd 没有通过：…" -> "r4p2"; "候选不再能合入：…" -> that line.
fn failed_case(summary: &str) -> String {
    let first = summary.lines().next().unwrap_or_default();
    first
        .strip_prefix("case ")
        .and_then(|rest| rest.split_whitespace().next())
        .map_or_else(|| first.chars().take(80).collect(), str::to_owned)
}
