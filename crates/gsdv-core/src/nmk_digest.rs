//! Text an agent receives: one digest per turn, a ledger delta for M, and restart summaries.
use super::nmk_block::{BlockedAction, NmkBlock};
use super::nmk_mailbox::{MailEntry, Question};
use super::nmk_model::{
    NmkChange, NmkDecision, NmkDecisionKind, NmkMergeStatus, NmkReviewStatus, NmkRole, NmkState,
};
use super::nmk_scheduler::{resume_blocker, serial, workers_with_open_work};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Closing instruction for a manager digest, e.g. appended after the ledger delta.
const MANAGER_TAIL: &str = "gsdv already handled the mechanical routing (smoke/research dispatch, one active change per K with its queue and branch, trial worktree, single-K review, return redispatch, squashing accepted changes into their target branch, parking). Decide what is left: split work, rule on cross-K interfaces, answer questions, escalate to N. Then end the turn. To be woken by one change, run `gsdv nmk await CHANGE` and end the turn; do not wait or poll inside a turn.";
/// Closing instruction for a worker digest.
const WORKER_TAIL: &str = "Act on the current plan only; anything older was already dropped. While a Suite probe is running or queued, keep this turn open and read the same command session until its verdict or cancellation. End the turn when waiting for a person or another change.";
/// Closing instruction for a requirement digest.
const REQUIREMENT_TAIL: &str =
    "Take these up with the user in this conversation; each item says how its outcome is recorded.";

/// Starts the message that hands a K its assignment, e.g. "assignment c4 plan 1 from m1 …".
pub const ASSIGNMENT_HEADER: &str = "assignment ";
/// Line before the assignment in a K's recovery summary, followed by "\n- c4 plan 1 …".
pub const RECOVERY_ASSIGNMENT: &str = "Continue this assignment from your saved progress:";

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
    if let Some(run) = &change.suite {
        let _ = write!(
            line,
            " · {} Suite of {} {}",
            crate::nmk_suite_run::purpose_name(run.purpose),
            run.worker,
            match run.state {
                crate::nmk_suite_run::NmkSuiteState::Queued => "queued",
                crate::nmk_suite_run::NmkSuiteState::Running => "running",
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
/// `granted`: the N's step holds an unused development submit permission (O-46); its tail then
/// asks for the submit, whichever batch this is.
pub fn digest(
    agent: &str,
    role: NmkRole,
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
    text.push_str(match role {
        NmkRole::M => MANAGER_TAIL,
        NmkRole::K => WORKER_TAIL,
        NmkRole::N if granted => {
            "The user requested development for this Step; gsdv keeps a one-time submit permission for it until you use it. Read its specification and run `\"${GSDV_BIN:-gsdv}\" nmk submit development TEXT` with the scope of the work. Present any separate questions or reviews to the user."
        }
        NmkRole::N => REQUIREMENT_TAIL,
    });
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
/// stopped by the user"; first the intent lines it owns, e.g. "你负责的意图：dark-mode". The
/// digest around it adds the closing tail.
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
        .map(|(id, q)| format!("{id} from {} on {}: {}", q.worker, q.change_id, q.question))
        .collect();
    for question in questions {
        let _ = writeln!(text, "- open question {question}");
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
            "Not resumed, their open work is idle until you act (redispatch with --to another K, or the user restarts them): {}.",
            held.join("; ")
        );
    }
    text
}

/// One summary for a worker's active assignment and its queue, e.g. k2 -> "c4 plan 1: …";
/// None when idle. The digest around it adds the closing tail once.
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
    let instructions = change.instructions.get(worker).unwrap_or(&change.text);
    let _ = writeln!(text, "- {id} plan {plan} ({}): {instructions}", change.kind);
    if let Some(progress) = change.progress.get(worker) {
        let _ = writeln!(text, "  saved progress: {progress}");
    }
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

/// The event N receives for a delivery, the same text online and in the catch-up digest so
/// it is delivered once (the hash leaves out the stale-draft note, which changes as the user
/// sends or discards drafts). Example: c4 round 1 from m1 -> "delivery c4 round 1 from m1 …".
pub fn review_entry(
    state: &NmkState,
    change_id: &str,
    round: u64,
    from: &str,
    summary: &str,
) -> MailEntry {
    let text = format!(
        "delivery {change_id} round {round} from {from}\n{summary}{}{}\nShow it to the user. After their verdict run `gsdv nmk accept {change_id} {round}` or `gsdv nmk return {change_id} {round} FEEDBACK`.",
        integration_note(state, change_id),
        answers_note(state, change_id)
    );
    let hash = MailEntry::new(None, text.clone()).hash;
    MailEntry {
        hash,
        ..MailEntry::new(
            None,
            format!("{text}{}", stale_draft_note(state, change_id)),
        )
    }
}

/// The decision answers in the delivered plan's spec basis (O-58): the K received them with its
/// release and worked from them, so the verdict compares the delivery with them as well, and
/// no amend is needed to bring them to the K. Example: c34 plan 0 with d28 -> "\n这次交付按 plan 0
/// 做，plan 依据包含放行时 K 收到的决策答复：d28（n-…-bftc）：YYYY-MM-DD…；…"; none -> "".
fn answers_note(state: &NmkState, change_id: &str) -> String {
    let Some(change) = state.changes.get(change_id) else {
        return String::new();
    };
    let plan = change.plan_round();
    let answers: Vec<String> = change
        .plan_basis_answers(plan)
        .into_iter()
        .map(|(_, answer)| format!("{}（{}）：{}", answer.decision, answer.from, answer.answer))
        .collect();
    if answers.is_empty() {
        return String::new();
    }
    format!(
        "\n这次交付按 plan {plan} 做，plan 依据包含放行时 K 收到的决策答复：{}。验收对照时把它们算进去（`gsdv nmk show {change_id}` 的 `spec.decisions`），不要为 K 已收到的答复再发 amend。",
        answers.join("；")
    )
}

/// Names the source N's amend drafts on this change that a delivery overtook (O-48): the user
/// decides about them before the verdict, and the delivery is judged by its own plan.
/// Example: `amend c20` drafted at plan 2, round 3 arrives -> "\n本变更还挂着你在 plan 2 时起草的
/// amend（摘要：首页按…），…"; no stale draft -> "".
fn stale_draft_note(state: &NmkState, change_id: &str) -> String {
    let Some(change) = state.changes.get(change_id) else {
        return String::new();
    };
    let mut note = String::new();
    for draft in state.drafts.get(&change.source_n).into_iter().flatten() {
        let crate::nmk_draft::Action::Amend {
            change: id, text, ..
        } = &draft.action
        else {
            continue;
        };
        let Some(plan) = draft.action.stale_plan(state).filter(|_| id == change_id) else {
            continue;
        };
        let summary: String = text
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(60)
            .collect();
        let _ = write!(
            note,
            "\n本变更还挂着你在 plan {plan} 时起草的 amend（摘要：{summary}…），先和用户决定发出还是丢弃（`gsdv nmk discard {change_id}`）；直接 done 会把它一起发出（amend 开启新 plan，这一轮交付随之失效）。这次交付按 plan {} 做：对照 `gsdv nmk show {change_id}` 里该 plan 的要求（submit 文本、已发出的 amend、退回意见、该 plan 的规格快照 spec 与放行时 K 收到的决策答复 spec.decisions，K 也只按这些开发），不要拿文档现状里还没发出的改动评判它。",
            change.plan_round()
        );
    }
    note
}

/// Where the user tries a delivery that is in the trial worktree, e.g.
/// "\nTry it in the trial worktree …/integration: …"; empty otherwise.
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
            "\nTry it in the trial worktree {}: {} plus every delivery of that lane awaiting a verdict. Build and run there as in the repository directory. Accept squashes only this change into one commit on {}; return takes it out of the trial worktree and keeps its branch.",
            trial.cwd.display(),
            base,
            base.branch
        ),
        _ => String::new(),
    }
}

/// The event N receives for an open question, shared by the online and catch-up paths. Once
/// everything its N waited for (`depend … --decision`) is done, the outcomes follow the
/// question in a new text, so the N reads it once more with them (its own local question
/// then gets only the outcomes). Example: d3 from k2 -> "decision d3 about c4 from k2;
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
/// \n- d46 已答复（n-ws）：加 catalog\nd40 回到你的待处理项：…").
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
        })
        .collect();
    Some(format!(
        "[等待结束] {id} 等的都已完成：\n{}\n{id} 回到你的待处理项：带着这些结果和用户一起答复它（`gsdv nmk answer {id} TEXT`）；还要等别的就再 `gsdv nmk depend … --decision {id}`。",
        lines.join("\n")
    ))
}

/// The question of an open decision as its N first reads it; None for the N's own local
/// question (it asked it). Example: d3 from k2 -> Some("decision d3 about c4 from k2; …").
fn decision_question(id: &str, decision: &NmkDecision) -> Option<String> {
    let from = decision.asked_by();
    let text = match decision.kind {
        NmkDecisionKind::LocalQuestion => return None,
        NmkDecisionKind::Question => format!(
            "decision {id} about {} from {from}; reply_to={}\n{}\nAsk the user in this conversation, write the conclusion into the document, then run `gsdv nmk answer {id} TEXT`.",
            decision.change_id,
            decision.recipient(),
            decision.question
        ),
        NmkDecisionKind::Report => format!(
            "report {id} from {from}, found while working on {}; reply_to={}\n{}\nThis is M's report, not the user's instruction: show it to the user and decide together; {} will not carry the fix. Two kinds of follow-up (O-32):\n- 文档同步: only your document is behind (e.g. a contract the code already follows). Change it with `gsdv nmk spec edit`, `gsdv nmk notify` the parts it affects; no step, no development.\n- 开发: code must change. In your own step: untick it if its acceptance no longer holds, correct the rule if it changes, then `gsdv nmk submit development`. Above a step: follow the 开发 note in the report.\nThen run `gsdv nmk answer {id} TEXT` with the decision (what changed, the fix change, or why not).",
            decision.change_id,
            decision.recipient(),
            decision.question,
            decision.change_id
        ),
        // The workspace N has no document: a request to it proposes a node to create.
        NmkDecisionKind::Request if decision.source_n == crate::nmk_model::WORKSPACE_N => format!(
            "proposal {id} from {from}; reply_to={from}\n{}\nShow it to the user and decide together. If agreed: create the project/task/step it needs (your spec commands), `gsdv nmk handoff` it to its N, then `gsdv nmk answer {id} TEXT` with what you created (or why not); the answer goes back to {from}.",
            decision.question
        ),
        NmkDecisionKind::Request => format!(
            "request {id} from {from}: change your document; reply_to={from}\n{}\nShow it to the user and decide together. To do it: change your document with `gsdv nmk spec edit`, `gsdv nmk notify` the parts below, then `gsdv nmk answer {id} TEXT` with what changed (or why not); the answer goes back to {from}.",
            decision.question
        ),
    };
    Some(text)
}

/// The event a requesting N receives when its document change request was answered, the same
/// text online and in its catch-up digest so it arrives once. Example: d21 answered by the
/// project N -> "answer d21 to your request from n-…-cmyr …".
pub fn request_answer_entry(id: &str, decision: &NmkDecision) -> Option<MailEntry> {
    let answer = decision.answer.as_deref()?;
    (decision.kind == NmkDecisionKind::Request).then(|| {
        MailEntry::new(
            None,
            format!(
                "answer {id} to your request from {}\nRequest: {}\nAnswer: {answer}\nRe-read the documents it names before you continue.",
                decision.source_n, decision.question
            ),
        )
    })
}

/// Everything a requirement still owes the user, as the events it would have received
/// online: its development submit permission first (O-46), or the note that it was withdrawn
/// (O-51), then the message of every item awaiting the user there
/// ([`crate::nmk_replies::awaiting_user_of`]: handoffs, questions, holds, reviews; drafts are
/// the user's to send), the answers to its own requests and what became of the submit
/// permissions it granted (`start-steps`; news for the N, not an item the user settles).
/// Example: N offline while c80 went to review -> [delivery c80 round 1 …]; an N whose only
/// item is a `block --user` hold -> [its hold notice].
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
            crate::nmk_replies::awaiting_user_of(state, requirement)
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
    // What became of the submit permissions it granted, each once; delivered ones are dropped.
    entries.extend(
        state
            .grant_results
            .get(requirement)
            .into_iter()
            .flatten()
            .map(MailEntry::grant_result),
    );
    entries
}

/// The event N receives for a hold that waits for no change or decision (an item in its
/// pending list), the same text online and in the catch-up digest so it is delivered once. A
/// `--user` hold's reason is what the user must do; any other hold is tried once more.
/// Example: k5 held with `--user` on c15 -> "c15 k5 需要你：接上测试设备\nIt is in your pending
/// list: only the user can clear it …"; a refused landing -> "c84 合入被挡：…\nIt is in your
/// pending list. Tell the user; …".
pub fn hold_entry(change_id: &str, block: &NmkBlock, state: &NmkState) -> MailEntry {
    let who = match &block.action {
        BlockedAction::Work { agent } | BlockedAction::Ready { agent } => agent.as_str(),
        BlockedAction::Land | BlockedAction::Suite => "it",
        // Never a pending item of its own: the anchor's one item says it (`intent_entry`).
        BlockedAction::Route { anchor, .. } => return intent_entry(anchor, state),
    };
    let how = if block.user {
        format!(
            "It is in your pending list: only the user can clear it, the reason is what they must do. Tell the user exactly that; once it is done they click [Continue] there or type done here, and gsdv releases {who}."
        )
    } else {
        "It is in your pending list. Tell the user; once they dealt with it they click [Continue] there or type done here, and gsdv tries it once more.".to_owned()
    };
    MailEntry::new(None, format!("{}\n{how}", block.label(change_id, state)))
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

/// The event the anchor's N receives for the changes held for an intent there (its one
/// pending item), the same text online and in its catch-up digest so a list is delivered once;
/// a new change in the list makes a new text, read once more. Example: "shop-web#p003" with c8
/// and c11 -> "shop-web#p003 没有意图：c8、c11 在等\n和用户商定意图 ID …".
pub fn intent_entry(anchor: &str, state: &NmkState) -> MailEntry {
    MailEntry::new(
        None,
        format!(
            "{}\n这些变更没有意图，gsdv 没有交给任何 M。和用户商定一个意图 ID（只用小写字母、数字和 . _ -；同一条线的工作用同一个），起草 `spec edit` 在 {anchor} 的正文加一行 `意图：<id>`（写在某个 step 自己的正文里只放行那个 step）。用户 done、规格加载后 gsdv 把它们交给该意图的 M（没有就新建一个），这一项自动消失。它没有 [继续]，done 也不放行它：只有写好的意图能放行。",
            intent_line(state, anchor)
        ),
    )
}

/// The event an N receives for a handoff, the same text online and in the catch-up digest so
/// it is delivered once; the handoff stays in the user's list until their `done` in this N.
/// Example: from n-ws "背景…" -> "[交接 from n-ws] 背景…"; from the task N that added the step
/// (O-65) -> "[交接 from n-…-gy4g] … The N above you created your node…".
pub fn handoff_entry(handoff: &crate::nmk_model::NmkHandoff) -> MailEntry {
    let by_workspace_n = handoff.from == crate::nmk_model::WORKSPACE_N;
    let what = match (by_workspace_n, handoff.created) {
        (true, true) => {
            "The workspace N created your node and hands it over. Read your document, then continue with the user from this note."
        }
        (true, false) => {
            "The workspace N hands your existing node over with this note (usually a change it may not make itself). Read your document, check whether the note still applies, then take it up with the user."
        }
        // Only a creator other than the workspace N may hand a node over (O-65).
        (false, _) => {
            "The N above you created your node and hands it over; from now on it is yours. Read your document, then continue with the user from this note. This is a handoff, not a decision: there is nothing to answer."
        }
    };
    MailEntry::new(
        None,
        format!(
            "[交接 from {}] {}\n{what} It stays in the user's pending list until they type done here.",
            handoff.from,
            handoff.text.trim()
        ),
    )
}

/// Remove the grant results of `agent` that already reached it: they are news for the N,
/// not items awaiting the user, so delivery settles them.
/// Example: n-…-t001 got "[已提交] Lima（…）已提交为 c22…" -> that result leaves the ledger.
pub fn drop_delivered_grant_results(state: &mut NmkState, agent: &str) {
    let Some(list) = state.grant_results.get(agent) else {
        return;
    };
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
