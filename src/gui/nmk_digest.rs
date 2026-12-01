//! Text an agent receives: one digest per turn, a ledger delta for M, and restart summaries.
use super::nmk_mailbox::MailEntry;
use super::nmk_model::{NmkChange, NmkMergeStatus, NmkReviewStatus, NmkState};
use super::nmk_scheduler::serial;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Closing instruction for a manager digest, e.g. appended after the ledger delta.
const MANAGER_TAIL: &str = "gsdv already handled the mechanical routing (smoke/research dispatch, single-K review, return redispatch, parking, resource queue). Decide what is left: split work, rule on cross-K interfaces, answer questions, escalate to N. Then end the turn. To be woken by one change, run `gsdv nmk await CHANGE` and end the turn; do not wait or poll inside a turn.";
/// Closing instruction for a worker digest.
const WORKER_TAIL: &str = "Act on the current plan only; anything older was already dropped. Report with `gsdv nmk progress|result|ask|ask-n` and end the turn when waiting.";
/// Closing instruction for a requirement digest.
const REQUIREMENT_TAIL: &str = "Present these to the user in this conversation and record their verdicts with `gsdv nmk accept|return|answer`.";

/// One-line state of a change for M, e.g. "c4 development plan 1 · k2 result ✓ merged".
pub(crate) fn change_line(id: &str, change: &NmkChange) -> String {
    let mut line = format!("{id} {} plan {}", change.kind, change.plan_round());
    if let Some(review) = change.reviews.last() {
        let status = match &review.status {
            NmkReviewStatus::Pending => "review pending",
            NmkReviewStatus::Accepted => "accepted",
            NmkReviewStatus::Superseded => "review superseded",
            NmkReviewStatus::Returned { .. } => "returned",
        };
        let _ = write!(line, " · round {} {status}", review.round);
    }
    for worker in change.current_workers() {
        let state = if let Some(evidence) = change.evidence.get(worker) {
            let checked = evidence.matches("[x]").count();
            format!("result ✓{checked}")
        } else if change.results.contains_key(worker) {
            "result".to_owned()
        } else if change.progress.contains_key(worker) {
            "working (progress saved)".to_owned()
        } else {
            "working".to_owned()
        };
        let merge = match change.merges.get(worker) {
            Some(NmkMergeStatus::Queued) => " merge queued",
            Some(NmkMergeStatus::Merged { .. }) => " merged",
            Some(NmkMergeStatus::Empty) => " no diff",
            Some(NmkMergeStatus::Conflict { .. }) => " merge conflict",
            None => "",
        };
        let _ = write!(line, " · {worker} {state}{merge}");
    }
    line
}

/// Current lines of every change a manager owns, e.g. m1 -> {c4: "c4 development …"}.
pub(crate) fn manager_lines(state: &NmkState, manager: &str) -> BTreeMap<String, String> {
    state
        .changes
        .iter()
        .filter(|(_, change)| change.manager == manager)
        .map(|(id, change)| (id.clone(), change_line(id, change)))
        .collect()
}

/// Lines that differ from the previous digest, in change order, e.g. c4 got a result -> its new line.
pub(crate) fn delta(
    previous: &BTreeMap<String, String>,
    current: &BTreeMap<String, String>,
) -> Vec<String> {
    let mut lines: Vec<(&String, &String)> = current
        .iter()
        .filter(|(id, line)| previous.get(*id) != Some(*line))
        .collect();
    lines.sort_by_key(|(id, _)| serial(id));
    lines.into_iter().map(|(_, line)| line.clone()).collect()
}

/// Merge a batch into one turn, e.g. three K results -> "[NMK digest for m1 · 3 events]".
pub(crate) fn digest(
    agent: &str,
    role: &str,
    entries: &[MailEntry],
    ledger: &[String],
    notes: &[String],
) -> String {
    let mut text = format!("[NMK digest for {agent} · {} events]\n", entries.len());
    for (number, entry) in entries.iter().enumerate() {
        let _ = writeln!(text, "{}. {}", number + 1, entry.text.trim_end());
    }
    if !ledger.is_empty() {
        text.push_str("Ledger delta:\n");
        for line in ledger {
            let _ = writeln!(text, "- {line}");
        }
    }
    if !notes.is_empty() {
        text.push_str("CC (no action needed unless it changes your plan):\n");
        for line in notes {
            let _ = writeln!(text, "- {line}");
        }
    }
    text.push_str(match role {
        "m" => MANAGER_TAIL,
        "k" => WORKER_TAIL,
        _ => REQUIREMENT_TAIL,
    });
    text
}

/// One summary replacing a manager's restart backlog: open (unaccepted) changes and open
/// questions only, e.g. "c4 … · k2 working". The digest around it adds the closing tail.
pub(crate) fn manager_recovery(state: &NmkState, manager: &str) -> String {
    let lines = manager_lines(state, manager);
    let mut open: Vec<(&String, &String)> = lines
        .iter()
        .filter(|(id, _)| state.changes.get(*id).is_some_and(|c| !c.accepted()))
        .collect();
    open.sort_by_key(|(id, _)| serial(id));
    let mut text = format!(
        "[NMK recovery for {manager}]\ngsdv restarted. Older queued messages were dropped; this summary replaces them. Workers with open assignments are being resumed by gsdv.\n"
    );
    if open.is_empty() {
        text.push_str("No open changes.\n");
    }
    for (_, line) in open {
        let _ = writeln!(text, "- {line}");
    }
    let questions: Vec<_> = state
        .manager_questions
        .iter()
        .filter(|(_, q)| q.manager == manager && state.manager_question_pending(q))
        .map(|(id, q)| format!("{id} from {} on {}: {}", q.worker, q.change_id, q.question))
        .collect();
    for question in questions {
        let _ = writeln!(text, "- open question {question}");
    }
    text
}

/// One summary for a worker's open assignments, e.g. k2 -> "c4 plan 1: …"; None when idle.
/// The digest around it adds the closing tail once.
pub(crate) fn worker_recovery(state: &NmkState, worker: &str) -> Option<String> {
    let mut open: Vec<(&String, &NmkChange)> = state
        .changes
        .iter()
        .filter(|(_, change)| change.worker_has_open_assignment(worker))
        .collect();
    if open.is_empty() {
        return None;
    }
    open.sort_by_key(|(id, _)| serial(id));
    let mut text = format!(
        "[NMK recovery for {worker}]\ngsdv restarted. Older queued messages were dropped. Continue these assignments from your saved progress:\n"
    );
    for (id, change) in open {
        let plan = change.plan_round();
        let instructions = change.instructions.get(worker).unwrap_or(&change.text);
        let _ = writeln!(text, "- {id} plan {plan} ({}): {instructions}", change.kind);
        if let Some(progress) = change.progress.get(worker) {
            let _ = writeln!(text, "  saved progress: {progress}");
        }
    }
    if let Some(tree) = state.worktrees.get(worker) {
        // Work started before the restart may have run in the shared checkout.
        let _ = writeln!(
            text,
            "Your private worktree: {}. Work only there; gsdv commits and merges it on `result`.",
            tree.path.display()
        );
    }
    Some(text)
}
