//! Text an agent receives: one digest per turn, a ledger delta for M, and restart summaries.
use super::nmk_block::{BlockedAction, NmkBlock};
use super::nmk_mailbox::{MailEntry, Question};
use super::nmk_model::{
    NmkChange, NmkDecision, NmkDecisionKind, NmkMergeStatus, NmkReviewStatus, NmkState,
};
use super::nmk_scheduler::{resume_blocker, serial, workers_with_open_work};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The one line a granted N's digest ends with until it submits (O-46): the grant is state,
/// not an item, so every batch says it.
const GRANTED_LINE: &str = "This Step was started and is not submitted yet: `\"${GSDV_BIN:-gsdv}\" nmk submit development TEXT`.";

/// Starts the message that hands a K its assignment, e.g. "assignment c4 plan 1 from m1 …".
pub const ASSIGNMENT_HEADER: &str = "assignment ";
/// Line before the assignment in a K's recovery summary, followed by "\n- c4 plan 1 …".
pub const RECOVERY_ASSIGNMENT: &str = "Continue this assignment from your saved progress:";
/// Most characters of a body a digest item quotes instead of pasting it.
const QUOTE_CHARS: usize = 60;

/// The first line of a body a digest item refers to, at most [`QUOTE_CHARS`] characters, so
/// the conversation the user reads stays short; the agent fetches the rest with a command.
/// Example: "把导出改成只要 CSV\n细节…" -> "「把导出改成只要 CSV…」"; "ok" -> "「ok」".
fn quote(text: &str) -> String {
    let first = text.trim().lines().next().unwrap_or_default();
    let mut out: String = first.chars().take(QUOTE_CHARS).collect();
    if first.chars().count() > QUOTE_CHARS || text.trim().lines().nth(1).is_some() {
        out.push('…');
    }
    format!("「{out}」")
}

/// The command that prints the caller's slice of the ledger or one change, e.g. Some("c4") ->
/// "`\"${GSDV_BIN:-gsdv}\" nmk show c4`".
fn show_command(change: Option<&str>) -> String {
    match change {
        Some(change) => format!("`\"${{GSDV_BIN:-gsdv}}\" nmk show {change}`"),
        None => "`\"${GSDV_BIN:-gsdv}\" nmk show`".to_owned(),
    }
}

/// The change of the last assignment a K's session record shows, from gsdv's assignment
/// message or recovery summary; the record may be a JSONL rollout (newlines escaped).
/// Example: "…assignment c3 plan 0 from m1…assignment c7 plan 1 from m1…" -> Some("c7");
/// no assignment -> None.
pub fn last_assignment(record: &str) -> Option<&str> {
    let header = record
        .rmatch_indices(ASSIGNMENT_HEADER)
        .find_map(|(at, word)| assignment_id(&record[at + word.len()..]).map(|id| (at, id)));
    let recovery = record
        .rmatch_indices(RECOVERY_ASSIGNMENT)
        .find_map(|(at, word)| {
            let rest = &record[at + word.len()..];
            let rest = rest
                .strip_prefix("\\n")
                .or_else(|| rest.strip_prefix('\n'))?;
            assignment_id(rest.strip_prefix("- ")?).map(|id| (at, id))
        });
    [header, recovery]
        .into_iter()
        .flatten()
        .max_by_key(|(at, _)| *at)
        .map(|(_, id)| id)
}

/// The change ID that starts "cN plan …". Example: "c23 plan 0 from m1" -> Some("c23");
/// "from your saved progress" -> None.
fn assignment_id(rest: &str) -> Option<&str> {
    let digits = rest
        .strip_prefix('c')?
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    (digits > 0 && rest[1 + digits..].starts_with(" plan ")).then(|| &rest[..1 + digits])
}

/// One-line state of a change for M, with its lane once cut (2.13), e.g.
/// "c4 development plan 1 · svc/a · main · k2 result in the trial worktree"; a cancelled one
/// says only that, e.g. "c22 development cancelled by n-…-a1b2c3: 不做了".
pub fn change_line(state: &NmkState, id: &str, change: &NmkChange, landing: bool) -> String {
    if let Some(done) = &change.cancelled {
        return format!(
            "{id} {} cancelled by {}: {}",
            change.kind, done.by, done.reason
        );
    }
    let mut line = format!("{id} {} plan {}", change.kind, change.plan_round());
    if let Some(base) = &change.base {
        let _ = write!(line, " · {base}");
    }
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
        let state = if change.results.contains_key(worker) {
            "result".to_owned()
        } else if change.progress.contains_key(worker) {
            "working (progress saved)".to_owned()
        } else {
            "working".to_owned()
        };
        let merge = match change.merges.get(worker) {
            Some(NmkMergeStatus::Queued) => " checked, joining the trial worktree",
            Some(NmkMergeStatus::Integrated { .. }) if landing => " landing on its target branch",
            Some(NmkMergeStatus::Integrated { .. }) => " in the trial worktree",
            Some(NmkMergeStatus::Landed { .. }) => " landed on its target branch",
            Some(NmkMergeStatus::Empty) => " no diff",
            Some(NmkMergeStatus::Conflict { .. }) => " merge conflict",
            Some(NmkMergeStatus::Waiting { .. }) => " waiting for other deliveries",
            None => "",
        };
        let _ = write!(line, " · {worker} {state}{merge}");
    }
    if let Some(run) = &change.verify {
        let _ = write!(
            line,
            " · {} --cmd run of {} {}",
            run.purpose.name(),
            run.worker,
            match run.state {
                crate::nmk_verify::NmkVerifyState::Queued => "queued",
                crate::nmk_verify::NmkVerifyState::Running => "running",
            }
        );
    }
    for block in &change.blocks {
        let _ = write!(line, " · blocked: {}", block.label(id, state));
    }
    line
}

/// Current lines of every change a manager owns, e.g. m1 -> {c4: "c4 development …"}.
pub fn manager_lines(state: &NmkState, manager: &str) -> BTreeMap<String, String> {
    state
        .changes
        .iter()
        .filter(|(_, change)| change.manager == manager)
        .map(|(id, change)| {
            (
                id.clone(),
                change_line(state, id, change, state.landing(id)),
            )
        })
        .collect()
}

/// Lines that differ from the previous digest, in change order, e.g. c4 got a result -> its new line.
pub fn delta(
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
/// Only what differs per batch: how to handle each kind of item is in the role's skill, so
/// there is no closing instruction. `granted`: the N's step was started (`start-steps` or the
/// tree) and has not submitted yet (O-46); the digest then ends with [`GRANTED_LINE`],
/// whichever batch this is. Example: n-a, one decision, not granted -> "[NMK digest for n-a
/// · 1 events]\n1. decision d3 …\n".
pub fn digest(
    agent: &str,
    entries: &[MailEntry],
    ledger: &[String],
    notes: &[String],
    granted: bool,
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
    if granted {
        text.push_str(GRANTED_LINE);
    }
    text
}

/// Opening of every recovery summary, e.g. after a gsdv restart or a workspace resume.
const RECOVERY_INTRO: &str = "Your session was restarted (gsdv restart, workspace resume or settings change). Older queued messages were dropped; this summary replaces them.";

/// The resumed-pause line for an agent the pause stopped, e.g. m1 after its own `halt`.
fn resume_line(state: &NmkState, agent: &str) -> Option<String> {
    state
        .resume_note
        .as_ref()
        .filter(|note| note.pending.contains(agent))
        .map(|note| note.text())
}

/// One summary replacing a manager's restart backlog: open (unaccepted) changes, open
/// questions and what gsdv does with each K that holds open work, e.g. "k7 not resumed:
/// stopped by the user"; first the intent lines it owns, e.g. "你负责的意图：dark-mode".
pub fn manager_recovery(state: &NmkState, manager: &str) -> String {
    let lines = manager_lines(state, manager);
    let mut open: Vec<(&String, &String)> = lines
        .iter()
        .filter(|(id, _)| state.changes.get(*id).is_some_and(NmkChange::open))
        .collect();
    open.sort_by_key(|(id, _)| serial(id));
    let mut text = format!("[NMK recovery for {manager}]\n{RECOVERY_INTRO}\n");
    // The intent lines gsdv routes to this M; other Ms own the rest.
    let intents: Vec<&str> = state
        .intents
        .iter()
        .filter(|(_, owner)| *owner == manager)
        .map(|(intent, _)| intent.as_str())
        .collect();
    if !intents.is_empty() {
        let _ = writeln!(
            text,
            "你负责的意图：{}（gsdv 按意图把变更交给你；别的 M 的变更与 K 不归你）",
            intents.join("、")
        );
    }
    if let Some(line) = resume_line(state, manager) {
        let _ = writeln!(text, "{line}");
    }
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
        .map(|(id, q)| {
            format!(
                "{id} from {} on {}: {}",
                q.worker,
                q.change_id,
                quote(&q.question)
            )
        })
        .collect();
    if !questions.is_empty() {
        // Each question once in a line; its full text is in `show` (`pending_questions`).
        let _ = writeln!(
            text,
            "Open questions (run {} for their full text before answering):",
            show_command(None)
        );
    }
    for question in questions {
        let _ = writeln!(text, "- {question}");
    }
    // The same verdict gsdv applies when it resumes workers, so this list matches reality.
    let mut resumed = Vec::new();
    let mut held = Vec::new();
    for worker in workers_with_open_work(state) {
        if state
            .workers
            .get(worker)
            .is_none_or(|k| k.manager != manager)
        {
            continue;
        }
        match resume_blocker(state, worker) {
            None => resumed.push(worker),
            Some(reason) => held.push(format!("{worker} ({reason})")),
        }
    }
    if let Some(pause) = &state.environment_pause {
        let _ = writeln!(
            text,
            "The workspace is paused (reported by {}: {}). Nothing runs until the user resumes it; do not halt again.",
            pause.reported_by,
            pause.reason.lines().next().unwrap_or_default()
        );
    }
    if !resumed.is_empty() {
        let _ = writeln!(
            text,
            "{} these workers with their open assignments (each gets its own recovery summary; a K may first wait for a worktree slot): {}.",
            if state.environment_pause.is_some() {
                "When the user resumes the workspace, gsdv resumes"
            } else {
                "gsdv resumes"
            },
            resumed.join(", ")
        );
    }
    if !held.is_empty() {
        let _ = writeln!(
            text,
            "Not resumed, their open work is idle until you act (dispatch the change again and gsdv moves it off a stopped K, or the user restarts them): {}.",
            held.join("; ")
        );
    }
    text
}

/// One summary for a worker's active assignment and its queue: one line per item and the
/// command that reads the rest (assignment text, saved progress, spec commands, decision
/// answers are all in `show CHANGE`); None when idle. Example: k2 on c4 plan 1 -> "…\n- c4
/// plan 1 (development): run `"${GSDV_BIN:-gsdv}" nmk show c4` first …".
pub fn worker_recovery(state: &NmkState, worker: &str) -> Option<String> {
    let id = state.active_assignment(worker)?;
    let change = &state.changes[id];
    let mut text = format!("[NMK recovery for {worker}]\n{RECOVERY_INTRO}\n");
    if let Some(line) = resume_line(state, worker) {
        let _ = writeln!(text, "{line}");
    }
    // `last_assignment` reads this line back from an old session's record (O-49).
    let _ = writeln!(text, "{RECOVERY_ASSIGNMENT}");
    let plan = change.plan_round();
    let saved = if change.progress.contains_key(worker) {
        "your saved progress, "
    } else {
        ""
    };
    let _ = writeln!(
        text,
        "- {id} plan {plan} ({}): run {} first; it has your assignment text, {saved}the spec commands and the decision answers.",
        change.kind,
        show_command(Some(id))
    );
    let queued = state.queued_assignments(worker);
    if !queued.is_empty() {
        let _ = writeln!(
            text,
            "Queued for you after it (gsdv hands them over one at a time once {id} is delivered): {}.",
            queued.join(", ")
        );
    }
    if let Some(tree) = state.worktrees.get(worker) {
        // Work started before the restart may have run in the shared checkout.
        let _ = writeln!(
            text,
            "Your private worktree: {}. On branch {}; it holds only {id}. Work and commit only there; on `result` gsdv checks the branch and puts it in the trial worktree.",
            tree.path.display(),
            state
                .changes
                .get(id)
                .and_then(|c| c.branches.get(worker))
                .map_or("", String::as_str)
        );
    }
    Some(text)
}

/// The event N receives for a delivery that gsdv did not accept by itself (smoke, research, a
/// conflict, a delivery without verification), the same text online and in the catch-up
/// digest so it is delivered once. Example: c4 round 1 from m1 -> "delivery c4 round 1 from m1 …".
pub fn review_entry(
    state: &NmkState,
    change_id: &str,
    round: u64,
    from: &str,
    summary: &str,
) -> MailEntry {
    let head = format!(
        "delivery {change_id} round {round} from {from}\n{summary}{}",
        integration_note(state, change_id)
    );
    let (shown, identity) = answers_note(state, change_id);
    MailEntry {
        hash: xxhash_rust::xxh3::xxh3_64(format!("{head}{identity}").as_bytes()),
        ..MailEntry::new(None, format!("{head}{shown}"))
    }
}

/// The decision answers in the delivered plan's spec basis (O-58): the K received them with its
/// release and worked from them, so the verdict compares the delivery with them as well. Returns
/// (shown, identity): shown names only their IDs, the answers are in `show CHANGE`
/// (`spec.decisions`); identity is the full form delivery texts carried before, which keeps
/// identifying the entry so one an older gsdv delivered is not delivered again.
/// Example: c34 plan 0 with d28 -> ("\nplan 0 的依据含 K 放行时收到的答复 d28（n-…-bftc）（全文：
/// `gsdv nmk show c34` 的 spec.decisions）", "\nplan 0 的依据含 K 放行时收到的答复：d28（n-…-bftc）：
/// …"); none -> ("", "").
fn answers_note(state: &NmkState, change_id: &str) -> (String, String) {
    let Some(change) = state.changes.get(change_id) else {
        return Default::default();
    };
    let plan = change.plan_round();
    let answers = change.plan_basis_answers(plan);
    if answers.is_empty() {
        return Default::default();
    }
    let ids: Vec<String> = answers
        .iter()
        .map(|(_, answer)| format!("{}（{}）", answer.decision, answer.from))
        .collect();
    let full: Vec<String> = answers
        .iter()
        .map(|(_, answer)| format!("{}（{}）：{}", answer.decision, answer.from, answer.answer))
        .collect();
    (
        format!(
            "\nplan {plan} 的依据含 K 放行时收到的答复 {}（全文：{} 的 spec.decisions）",
            ids.join("、"),
            show_command(Some(change_id))
        ),
        format!(
            "\nplan {plan} 的依据含 K 放行时收到的答复：{}",
            full.join("；")
        ),
    )
}

/// Where a delivery that is in the trial worktree can be tried, e.g.
/// "\nTrial worktree …/integration: svc/a · main plus the lane's deliveries awaiting a verdict";
/// empty otherwise.
fn integration_note(state: &NmkState, change_id: &str) -> String {
    let integrated = state.changes.get(change_id).is_some_and(|change| {
        change
            .merges
            .values()
            .any(|status| matches!(status, NmkMergeStatus::Integrated { .. }))
    });
    let base = state
        .changes
        .get(change_id)
        .and_then(|change| change.base.as_ref());
    let trial = base
        .and_then(|base| state.lane(base))
        .and_then(|lane| lane.trial.as_ref())
        .filter(|_| integrated);
    match (base, trial) {
        (Some(base), Some(trial)) => format!(
            "\nTrial worktree {}: {base} plus the lane's deliveries awaiting a verdict",
            trial.cwd.display()
        ),
        _ => String::new(),
    }
}

/// The event N receives for an open question, shared by the online and catch-up paths. Once
/// everything its N waited for (`depend … --decision`) is done, the outcomes follow the
/// question in a new text, so the N reads it once more with them (its own question to the
/// user then gets only the outcomes). Example: d3 from k2 -> "decision d3 about c4 from k2;
/// reply_to=k2 …"; a request d22 to n-ws -> "proposal d22 from n-…-daux; reply_to=n-…-daux …";
/// d40 after d46 was answered -> "report d40 …\n\n[等待结束] d40 等的都已完成：\n- d46 已答复…".
pub fn decision_entry(id: &str, decision: &NmkDecision, state: &NmkState) -> Option<MailEntry> {
    let asked = decision_question(id, decision);
    let text = match (asked, wait_outcomes(id, decision, state)) {
        (Some(asked), Some(outcomes)) => format!("{asked}\n\n{outcomes}"),
        (asked, outcomes) => asked.or(outcomes)?,
    };
    Some(MailEntry::new(None, text).about(Question::Asked(id.to_owned())))
}

/// The outcomes of everything a decision's N waited for, once all are done: each change landed
/// (or gone), each decision answered or withdrawn. None without waits or while one is open.
/// Example: d40 waited for d46 answered by n-ws "加 catalog" -> Some("[等待结束] d40 等的都已完成：
/// \n- d46 已答复（n-ws）：加 catalog").
fn wait_outcomes(id: &str, decision: &NmkDecision, state: &NmkState) -> Option<String> {
    use crate::nmk_block::WaitTarget;
    if decision.waits_for.is_empty()
        || !crate::nmk_block::left(&decision.waits_for, state).is_empty()
    {
        return None;
    }
    let lines: Vec<String> = decision
        .waits_for
        .iter()
        .map(|target| match target {
            WaitTarget::Change(change) => match state.changes.get(change) {
                Some(entry) if entry.landed_at.is_some() => format!("- {change} 已合入目标分支"),
                Some(entry) if entry.cancelled.is_some() => {
                    let reason = entry.cancelled.as_ref().map(|done| done.reason.as_str());
                    format!("- {change} 已取消：{}", reason.unwrap_or_default())
                }
                _ => format!("- {change} 已不在台账"),
            },
            WaitTarget::Decision(other) => match state.decisions.get(other) {
                Some(settled) => match (&settled.answer, &settled.withdrawal_reason) {
                    (Some(answer), _) => {
                        format!("- {other} 已答复（{}）：{answer}", settled.source_n)
                    }
                    (None, Some(reason)) => format!("- {other} 已撤回：{reason}"),
                    (None, None) => format!("- {other} 已结束"),
                },
                None => format!("- {other} 已不在台账"),
            },
            WaitTarget::Env { machine, .. } => format!("- {machine} 已就绪"),
        })
        .collect();
    Some(format!(
        "[等待结束] {id} 等的都已完成：\n{}",
        lines.join("\n")
    ))
}

/// The question of an open decision as its N first reads it; None for the N's own question to
/// the user (it asked it). Example: d3 from m1 -> Some("decision d3 about c4 from m1; …").
fn decision_question(id: &str, decision: &NmkDecision) -> Option<String> {
    let from = decision.asked_by();
    let text = match decision.kind {
        NmkDecisionKind::User if decision.manager.is_empty() => return None,
        NmkDecisionKind::User => format!(
            "question {id} for the user from {from} about {}: {}\nIt is in the user's list; their answer (`answer {id}`) releases {}.",
            decision.change_id, decision.question, decision.change_id
        ),
        NmkDecisionKind::Question => format!(
            "decision {id} about {} from {from}; reply_to={}\n{}",
            decision.change_id,
            decision.recipient(),
            decision.question
        ),
        NmkDecisionKind::Report => format!(
            "report {id} from {from}, found while working on {}; reply_to={}\n{}\n{} will not carry the fix.",
            decision.change_id,
            decision.recipient(),
            decision.question,
            decision.change_id
        ),
        // The workspace N has no document: a request to it proposes a node to create.
        NmkDecisionKind::Request if decision.source_n == crate::nmk_model::WORKSPACE_N => format!(
            "proposal {id} from {from}; reply_to={from}\n{}",
            decision.question
        ),
        NmkDecisionKind::Request => format!(
            "request {id} from {from}: change your document; reply_to={from}\n{}",
            decision.question
        ),
    };
    Some(text)
}

/// The event a requesting N receives when its document change request was answered, the same
/// text online and in its catch-up digest so it arrives once. Its own request is only quoted
/// (the N wrote it); the answer is in full. Example: d21 answered by the project N -> "answer
/// d21 to your request from n-…-cmyr 「把导出改成只要 CSV…」\n<answer>".
pub fn request_answer_entry(id: &str, decision: &NmkDecision) -> Option<MailEntry> {
    let answer = decision.answer.as_deref()?;
    (decision.kind == NmkDecisionKind::Request).then(|| {
        // Identified by the text it had when it echoed the whole request, so an answer an
        // older gsdv delivered is not delivered again.
        let identity = format!(
            "answer {id} to your request from {}\nRequest: {}\nAnswer: {answer}",
            decision.source_n, decision.question
        );
        MailEntry {
            hash: xxhash_rust::xxh3::xxh3_64(identity.as_bytes()),
            ..MailEntry::new(
                None,
                format!(
                    "answer {id} to your request from {} {}\n{answer}",
                    decision.source_n,
                    quote(&decision.question)
                ),
            )
        }
    })
}

/// Everything in a requirement's inbox, as the events it would have received online: its
/// development request first (O-46), or the note that it was withdrawn (O-51), then the message
/// of every inbox item ([`crate::nmk_replies::inbox_of`]: handoffs, decisions, holds,
/// reviews), the answers to its own requests, what became of the submit requests it sent
/// (`start-steps`) and its one-time news (e.g. the upgrade note).
/// Example: N offline while c80 went to review -> [delivery c80 round 1 …].
pub fn requirement_backlog(state: &NmkState, requirement: &str) -> Vec<MailEntry> {
    let grant = state
        .submit_grant(requirement)
        .map(|grant| MailEntry::development_request(requirement, grant))
        .or_else(|| {
            state
                .submit_revocation(requirement)
                .map(|revoked| MailEntry::submit_revoked(requirement, revoked))
        });
    let mut entries: Vec<MailEntry> = grant
        .into_iter()
        .chain(
            crate::nmk_replies::inbox_of(state, requirement)
                .iter()
                .filter_map(|item| item.message(state)),
        )
        .collect();
    // Answers to this N's own document change requests (delivered once, by content hash).
    entries.extend(
        state
            .decisions
            .iter()
            .filter(|(_, decision)| decision.manager == requirement)
            .filter_map(|(id, decision)| request_answer_entry(id, decision))
            .filter(|entry| !state.was_delivered(requirement, entry.hash)),
    );
    // What became of the submit requests it sent, each once; delivered ones are dropped.
    entries.extend(
        state
            .grant_results
            .get(requirement)
            .into_iter()
            .flatten()
            .map(MailEntry::grant_result),
    );
    entries.extend(
        state
            .news
            .get(requirement)
            .into_iter()
            .flatten()
            .map(|text| news_entry(text)),
    );
    entries
}

/// The event of one news note, e.g. "升级说明：…" -> that text, delivered once.
pub fn news_entry(text: &str) -> MailEntry {
    MailEntry::new(None, text.to_owned())
}

/// The event N receives for gsdv's hold on one of its changes that waits for no change or
/// decision (an inbox item), the same text online and in the catch-up digest so it is
/// delivered once: its label only. Example: a refused landing -> "c84 合入被挡：…".
pub fn hold_entry(change_id: &str, block: &NmkBlock, state: &NmkState) -> MailEntry {
    if let BlockedAction::Route { anchor, .. } = &block.action {
        // Never an item of its own: the anchor's one item says it (`intent_entry`).
        return intent_entry(anchor, state);
    }
    MailEntry::new(None, block.label(change_id, state))
}

/// The changes held for an intent at `anchor`, in change order, e.g. "shop-web#p003" ->
/// ["c8", "c11"].
pub fn intent_waiting<'a>(state: &'a NmkState, anchor: &str) -> Vec<&'a str> {
    let mut ids: Vec<&str> = state
        .blocks()
        .filter(|(_, _, block)| {
            matches!(&block.action, BlockedAction::Route { anchor: at, .. } if at == anchor)
        })
        .map(|(id, _, _)| id)
        .collect();
    ids.sort_by_key(|id| serial(id));
    ids
}

/// The one line of an anchor's pending item, e.g. "shop-web#p003 没有意图：c8、c11 在等".
pub fn intent_line(state: &NmkState, anchor: &str) -> String {
    format!(
        "{anchor} 没有意图：{} 在等",
        intent_waiting(state, anchor).join("、")
    )
}

/// The event the anchor's N receives for the changes held for an intent there (its one inbox
/// item), the same text online and in its catch-up digest so a list is delivered once; a new
/// change in the list makes a new text, read once more. Example: "shop-web#p003" with c8 and
/// c11 -> "shop-web#p003 没有意图：c8、c11 在等".
pub fn intent_entry(anchor: &str, state: &NmkState) -> MailEntry {
    MailEntry::new(None, intent_line(state, anchor))
}

/// The event an N receives for a handoff, the same text online and in the catch-up digest so
/// it is delivered once; delivered, the handoff is gone.
/// Example: from n-ws "背景…" -> "[交接 from n-ws] 背景…"; from the task N that added the step
/// (O-65) -> "[交接 from n-…-gy4g] … The N above you created your node…".
pub fn handoff_entry(handoff: &crate::nmk_model::NmkHandoff) -> MailEntry {
    let by_workspace_n = handoff.from == crate::nmk_model::WORKSPACE_N;
    let what = match (by_workspace_n, handoff.created) {
        (true, true) => "The workspace N created your node and hands it over.",
        (true, false) => {
            "The workspace N hands your existing node over (usually a change it may not make itself); check the note still applies."
        }
        // Only a creator other than the workspace N may hand a node over (O-65).
        (false, _) => {
            "The N above you created your node; it is yours now. This is a handoff, not a decision."
        }
    };
    MailEntry::new(
        None,
        format!(
            "[交接 from {}] {}\n{what}",
            handoff.from,
            handoff.text.trim()
        ),
    )
}

/// Remove what reached `agent` and is settled by delivery: the grant results it was owed, its
/// news and the handoffs to it (they are news for the N, not items anyone settles).
/// Example: n-…-t001 got "[已提交] Lima（…）已提交为 c22…" -> that result leaves the ledger; n-a
/// got its upgrade note -> its news is empty.
pub fn drop_delivered_news(state: &mut NmkState, agent: &str) {
    if let Some(list) = state.grant_results.get(agent) {
        let kept: Vec<_> = list
            .iter()
            .filter(|result| !state.was_delivered(agent, MailEntry::grant_result(result).hash))
            .cloned()
            .collect();
        if kept.is_empty() {
            state.grant_results.remove(agent);
        } else {
            state.grant_results.insert(agent.to_owned(), kept);
        }
    }
    if let Some(list) = state.news.get(agent) {
        let kept: Vec<String> = list
            .iter()
            .filter(|text| !state.was_delivered(agent, news_entry(text).hash))
            .cloned()
            .collect();
        if kept.is_empty() {
            state.news.remove(agent);
        } else {
            state.news.insert(agent.to_owned(), kept);
        }
    }
    if let Some(list) = state.handoffs.get(agent) {
        let kept: Vec<_> = list
            .iter()
            .filter(|handoff| !state.was_delivered(agent, handoff_entry(handoff).hash))
            .cloned()
            .collect();
        if kept.is_empty() {
            state.handoffs.remove(agent);
        } else {
            state.handoffs.insert(agent.to_owned(), kept);
        }
    }
}
