//! Durable N decisions queued while awaiting the user's `done`: what each one runs, the order
//! one `done` runs them in ([`in_order`]), and the one line each shows the user
//! ([`Draft::headline`]), which every view (reply list, `show`, the list above the N's
//! terminal, the `done` receipt) takes from here.
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_model::{NmkDecisionKind, NmkRequirement, NmkState, NmkTaskKind};
use crate::nmk_spec::Edit;
use serde::{Deserialize, Serialize};

/// Characters of a quoted question or changed line kept in a headline, e.g. 40.
const QUOTE_CHARS: usize = 40;

/// Unchanged characters kept on each side of a long line's changed part, e.g. 10.
const CONTEXT_CHARS: usize = 10;

/// One queued N decision; the identifier distinguishes later replacements.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Draft {
    /// Generation of this exact draft.
    pub id: u64,
    /// Command to execute after confirmation.
    pub action: Action,
    /// Unix milliseconds when this draft was made (a replacement starts anew); 0 in ledgers
    /// older than this field.
    #[serde(default)]
    pub at: u64,
    /// `--for-user`: the N's one or two sentences telling the user what it does and why
    /// ([`crate::nmk_draft_view`]); None in ledgers older than this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_user: Option<String>,
}

/// An action awaiting the user's confirmation. The first three are drafts in every turn; the
/// others are what an N the user has not come to yet does at once otherwise (spec writes,
/// messages, withdrawals, starts, submits, discards): they wait here until the user's `done`.
///
/// A new kind (e.g. `Depend`, an N's `depend … --decision dX`) is one variant here plus its arms in
/// this file (`key`, `target`, `phase` — messages and verdicts by default — `summary` with
/// one line function, `context`, `details`, `validate`), one arm in
/// `WorkspaceRuntime::nmk_unattended_draft` (what the command becomes) and one in
/// `nmk_run_draft` (how `done` runs it with the command's own function).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Action {
    /// Accept or return one review.
    Review {
        /// Change under review.
        change: String,
        /// Exact pending round.
        round: u64,
        /// Feedback when returning it.
        feedback: Option<String>,
    },
    /// Update requirements against the currently visible plan.
    Amend {
        /// Open change.
        change: String,
        /// Plan it was drafted against, e.g. 2 for `amend c20` while c20 was at plan 2.
        plan: u64,
        /// Deliveries (review rounds) the change had when it was drafted; a later delivery
        /// makes it stale (O-48). Older drafts read 0, so any delivery marks them stale.
        #[serde(default)]
        deliveries: u64,
        /// Amendment text.
        text: String,
    },
    /// Answer an open decision (also the N's own local question).
    Answer {
        /// Decision ID.
        decision: String,
        /// Answer text.
        text: String,
    },
    /// A spec command (`spec edit`, `add-step`, `init`, `add-project`, `add-task`), checked
    /// against the spec branch when drafted; `done` commits it before anything else.
    Spec {
        /// The node named to `nmk_spec_job`: the resolved N's ID, or the repository name of
        /// `spec init`, e.g. "n-root-r001-p001-t001-cccccc".
        target: String,
        /// The edit exactly as the N gave it.
        edit: Edit,
        /// The node it creates, with the ID taken when it was drafted (`done` commits it under
        /// that ID); None for an edit that creates nothing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        created: Option<Created>,
    },
    /// `request NODE TEXT`: ask another N to change its document.
    Request {
        /// The asked node's N ID.
        node: String,
        /// What to change and why.
        text: String,
    },
    /// `notify TEXT [--to …]`: tell the Ns below that documents changed.
    Notify {
        /// What changed.
        text: String,
        /// `--to` nodes as given; empty for every N below.
        to: Vec<String>,
    },
    /// `handoff NODE TEXT`: hand a node over to its N.
    Handoff {
        /// The node's N ID.
        node: String,
        /// The handoff note.
        text: String,
    },
    /// `handoff --withdraw NODE`: withdraw the N's handoffs to a node.
    HandoffWithdraw {
        /// The node's N ID.
        node: String,
    },
    /// `withdraw DECISION REASON`: close the N's own question or request.
    Withdraw {
        /// Decision ID.
        decision: String,
        /// Why it is no longer needed.
        reason: String,
    },
    /// `start-steps [--parts]`: start the task's unfinished steps.
    StartSteps {
        /// Also the steps of the task's References parts.
        parts: bool,
    },
    /// `submit KIND TEXT` without a submit permission.
    Submit {
        /// Development, smoke or research.
        kind: NmkTaskKind,
        /// The submission text.
        text: String,
    },
    /// `discard TARGET`: drop the drafts for a target; `done` runs it first.
    Discard {
        /// The target the N named, e.g. "c84".
        target: String,
    },
    /// `depend ID... --decision DECISION`: keep a decision addressed to the N out of the user's
    /// list until the targets are done (it hides a question from the user, so it acts on the
    /// user's behalf).
    Depend {
        /// The decision addressed to the N, e.g. "d40".
        decision: String,
        /// The changes or decisions it waits for, as the N gave them, e.g. ["d46"].
        waits: Vec<String>,
    },
    /// `cancel CHANGE REASON`: end the N's own change for good (it takes the user's word).
    Cancel {
        /// The change, e.g. "c22".
        change: String,
        /// Why, as the user said it, e.g. "需求取消".
        reason: String,
    },
}

/// The node a spec draft creates, fixed when it was drafted, so later drafts of the same N can
/// name it before `done` commits it. Example: add-task "retry" -> {id: "c3d4", file:
/// Some("gsdv-spec/ps/a1b2.p/c3d4.task-retry.md")}; add-step -> {id: "e5f6a7", file: None}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Created {
    /// The node's own ID (project, task or step part), e.g. "c3d4".
    pub id: String,
    /// The repository-relative file it creates; None for a step (it goes into its task file).
    pub file: Option<String>,
}

/// The nodes N `n`'s queued spec drafts will create, in run order, each shaped as the
/// workflow load will project it (same N ID rule, `child_n_id`): a later draft of the same N
/// may name them (add-step into a new task, handoff of a new step). A draft whose parent is
/// neither loaded nor planned before it creates nothing here. `spec init` is not planned (its
/// repository node gets an ID only from the load).
/// Example: n-ws drafted add-task "retry" (c3d4) in project p of repo r, then add-step "导出"
/// (e5f6a7) into it -> [task "n-…-p-c3d4", step "n-…-p-c3d4-e5f6a7"].
pub fn planned(state: &NmkState, n: &str, loaded: &[NmkRequirement]) -> Vec<NmkRequirement> {
    use crate::nmk_model::child_n_id;
    use WorkflowAgentTargetKind::{Project, Step, Task};
    let mut out: Vec<NmkRequirement> = Vec::new();
    let Some(rows) = state.drafts.get(n) else {
        return out;
    };
    for draft in in_order(rows) {
        let Action::Spec {
            target,
            edit,
            created: Some(created),
        } = &draft.action
        else {
            continue;
        };
        let Some(parent) = loaded
            .iter()
            .chain(out.iter())
            .find(|node| node.id == *target)
            .cloned()
        else {
            continue;
        };
        let (kind, label, spec_id) = match edit {
            Edit::AddStep { title, .. } => (
                Step,
                title.trim().to_owned(),
                format!("{}/{}", parent.spec_id, created.id),
            ),
            Edit::AddTask { name, .. } => (
                Task,
                name.trim().to_owned(),
                format!("{}/{}", parent.spec_id, created.id),
            ),
            Edit::AddProject { name, .. } => (
                Project,
                name.trim().to_owned(),
                format!("{}#{}", parent.spec_id, created.id),
            ),
            Edit::Init { .. } | Edit::Replace { .. } => continue,
        };
        // A step lives in its task's file; a project or task in the file it creates.
        let repo_document = created
            .file
            .as_ref()
            .map_or_else(|| parent.repo_document.clone(), std::path::PathBuf::from);
        // The same checkout as the parent's document: its path minus the repository part.
        let document = match &created.file {
            Some(file) => {
                let mut root = parent.document.clone();
                for _ in parent.repo_document.components() {
                    root.pop();
                }
                root.join(file)
            }
            None => parent.document.clone(),
        };
        out.push(NmkRequirement {
            id: child_n_id(&parent.id, &created.id),
            path: format!("{} / {label}", parent.path),
            label,
            kind,
            parent: Some(parent.id.clone()),
            document,
            repo: parent.repo.clone(),
            repo_document,
            spec_id,
            step_path: None,
            has_children: kind != Step,
            completed: false,
        });
    }
    out
}

/// The planned node `text` names: its N ID, its graph ID (`仓库名#pppp/tttt/ssssss`) or, for a
/// step, its bare step ID. Example: "e5f6a7" -> the step an add-step draft creates; "x" -> None.
pub fn planned_named<'a>(planned: &'a [NmkRequirement], text: &str) -> Option<&'a NmkRequirement> {
    let text = text.trim();
    planned.iter().find(|node| {
        node.id == text
            || node.spec_id == text
            || (node.kind == WorkflowAgentTargetKind::Step
                && node.spec_id.rsplit('/').next() == Some(text))
    })
}

/// What a draft decides about; a newer draft for the same key replaces the older one.
/// Example: two returns of c84 round 1 -> one key, the later wins; an answer and a withdraw
/// of d3 -> one key (both settle d3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key<'a> {
    /// One review round of a change.
    Review(&'a str, u64),
    /// The requirements of a change.
    Amend(&'a str),
    /// How one decision is settled (answer or withdraw).
    Decision(&'a str),
    /// The handoff to one node (send or withdraw).
    Handoff(&'a str),
    /// Starting the task's steps.
    StartSteps,
    /// The submission of one kind.
    Submit(NmkTaskKind),
    /// Dropping one target's drafts.
    Discard(&'a str),
    /// The waits attached to one decision (a later `depend --decision` replaces them).
    Wait(&'a str),
    /// Cancelling one change (a later `cancel` of it replaces the reason).
    Cancel(&'a str),
}

/// An N's drafts in the order one `done` runs them: discards, spec writes, plan changes
/// (amend), then messages and verdicts; drafting order within each group.
/// Example: [answer d3, amend c4, spec edit, discard c9] -> [discard c9, spec edit, amend c4,
/// answer d3].
pub fn in_order(rows: &[Draft]) -> Vec<&Draft> {
    let mut ordered: Vec<&Draft> = rows.iter().collect();
    ordered.sort_by_key(|draft| draft.action.phase());
    ordered
}

impl Draft {
    /// The one line every view shows for it (`show`, the `[NMK done]` receipt, the reply
    /// list), marked when it is stale (O-48): the action, its receiver and the N's words for
    /// the user; a draft without them (older ledgers) falls back to the action and its content
    /// first, what it answers last.
    /// Example: answer d21 with for_user "超时定 30 秒" -> "回答 d21 → m1：超时定 30 秒"; without
    /// -> "回答 d21：30 秒（m1 问：超时取多少？）".
    pub fn headline(&self, state: &NmkState, nodes: &[NmkRequirement]) -> String {
        if let Some(for_user) = &self.for_user {
            return format!("{}：{for_user}", self.title(state, nodes));
        }
        match self.action.context(state, nodes) {
            Some(context) => format!("{}（{context}）", self.summary(state, nodes)),
            None => self.summary(state, nodes),
        }
    }

    /// The action and its content without what it answers, stale mark included, for a view
    /// that shows [`Action::context`] on a line of its own.
    /// Example: answer d21 -> "回答 d21：30 秒"; stale `amend c20` -> "已过时（起草于 plan 2）修订 c20：…".
    pub fn summary(&self, state: &NmkState, nodes: &[NmkRequirement]) -> String {
        match self.action.stale_plan(state) {
            Some(plan) => format!(
                "已过时（起草于 plan {plan}）{}",
                self.action.summary(state, nodes)
            ),
            None => self.action.summary(state, nodes),
        }
    }
}

/// The first non-empty line of a text, trimmed. Example: "\n  a\nb" -> "a".
pub(crate) fn first_line(text: &str) -> &str {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
}

/// A text cut to `max` characters with "…". Example: ("abcdef", 3) -> "abc…".
pub(crate) fn clip(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

/// How a node or agent is named to the user: a node's label (the workspace N as 「工作区
/// <目录>」; a node a queued draft will create by its planned label), any other agent by its
/// ID. Example: "n-…-cccccc" -> "Charlie"; a task an add-task draft creates -> "retry"; "m1" ->
/// "m1".
pub(crate) fn name(state: &NmkState, nodes: &[NmkRequirement], id: &str) -> String {
    match nodes.iter().find(|node| node.id == id) {
        Some(node) if node.kind == WorkflowAgentTargetKind::Workspace => {
            format!("工作区 {}", node.label)
        }
        Some(node) => node.label.clone(),
        None => state
            .drafts
            .keys()
            .flat_map(|n| planned(state, n, nodes))
            .find(|node| node.id == id)
            .map_or_else(|| id.to_owned(), |node| node.label),
    }
}

/// An accept or return: change, round and the feedback; what the change is goes to
/// [`Action::context`].
/// Example: ("c84", 1, None) -> "通过 c84 第 1 轮"; with feedback "缺截图" -> "退回 c84 第 1 轮：缺截图".
fn review_line(change: &str, round: u64, feedback: Option<&str>) -> String {
    match feedback {
        None => format!("通过 {change} 第 {round} 轮"),
        Some(text) => format!("退回 {change} 第 {round} 轮：{}", first_line(text)),
    }
}

/// What a change is, from its text. Example: c84 "删除分类\n…" -> Some("删除分类"); unknown -> None.
pub(crate) fn change_context(state: &NmkState, change: &str) -> Option<String> {
    let found = state.changes.get(change)?;
    Some(clip(first_line(&found.text), QUOTE_CHARS))
}

/// An amend. Example: ("c15", "case 标题加「实测」\n…") -> "修订 c15：case 标题加「实测」".
fn amend_line(change: &str, text: &str) -> String {
    format!("修订 {change}：{}", first_line(text))
}

/// An answer and its first line; who asked what goes to [`Action::context`].
/// Example: ("d21", "30 秒") -> "回答 d21：30 秒".
fn answer_line(decision: &str, text: &str) -> String {
    format!("回答 {decision}：{}", first_line(text))
}

/// Who asked what in a decision. Example: d21 asked by m1 -> Some("m1 问：超时取多少？"); a
/// request from step Bravo -> Some("Bravo 请求：契约加一行"); the N's own question ->
/// Some("你登记的待确认：…"); unknown -> None.
pub(crate) fn decision_context(
    state: &NmkState,
    nodes: &[NmkRequirement],
    decision: &str,
) -> Option<String> {
    let found = state.decisions.get(decision)?;
    let asked = clip(first_line(&found.question), QUOTE_CHARS);
    let who = name(state, nodes, found.asked_by());
    Some(match found.kind {
        NmkDecisionKind::Question => format!("{who} 问：{asked}"),
        NmkDecisionKind::LocalQuestion => format!("你登记的待确认：{asked}"),
        NmkDecisionKind::Report => format!("{who} 报告：{asked}"),
        NmkDecisionKind::Request => format!("{who} 请求：{asked}"),
    })
}

/// A spec write: the node and what changes, read from the edit itself.
/// Example: one case title changed in step 独立入口 -> "改规格 独立入口：「#### 独立入口 case」→
/// 「#### 实测 独立入口 case」"; add-step -> "改规格 Flow：新增 step「导出」".
fn spec_line(state: &NmkState, nodes: &[NmkRequirement], target: &str, edit: &Edit) -> String {
    format!(
        "改规格 {}：{}",
        name(state, nodes, target),
        spec_change(edit)
    )
}

/// What a spec write changes, read from the edit itself.
/// Example: add-step "导出" -> "新增 step「导出」"; one line changed -> "「B」→「B2」".
pub(crate) fn spec_change(edit: &Edit) -> String {
    match edit {
        Edit::Replace { old, new } => fragment_summary(old, new),
        Edit::AddStep { title, .. } => format!("新增 step「{}」", title.trim()),
        Edit::Init { .. } => "写入首份仓库规格".to_owned(),
        Edit::AddProject { name, .. } => format!("新增 project「{}」", name.trim()),
        Edit::AddTask { name, .. } => format!("新增 task「{}」", name.trim()),
    }
}

/// What replacing `old` by `new` changes, from a line diff: the first changed lines (of a
/// changed pair of long lines only the part that differs, see [`changed_pair`]), and the count
/// when there is more than one line or place.
/// Example: ("A\nB\n", "A\nB2\n") -> "「B」→「B2」"; three case titles changed -> "3 处改动（删 3
/// 行、加 3 行），首处「#### a case」→「#### 实测 a case」"; ("A\n", "A\nC\n") -> "加「C」";
/// ("", "正文\n") -> "写入正文（1 行）".
fn fragment_summary(old: &str, new: &str) -> String {
    use similar::{ChangeTag, TextDiff};
    if old.trim().is_empty() {
        return format!("写入正文（{} 行）", new.lines().count());
    }
    let diff = TextDiff::from_lines(old, new);
    let (mut places, mut removed, mut added) = (0usize, 0usize, 0usize);
    let (mut before, mut after) = (None, None);
    let mut changing = false;
    for change in diff.iter_all_changes() {
        let line = change.value().trim();
        match change.tag() {
            ChangeTag::Equal => changing = false,
            tag => {
                if !changing {
                    places += 1;
                    changing = true;
                }
                // Only the first place is quoted.
                let slot = if tag == ChangeTag::Delete {
                    removed += 1;
                    &mut before
                } else {
                    added += 1;
                    &mut after
                };
                if places == 1 && slot.is_none() {
                    *slot = Some(line);
                }
            }
        }
    }
    let first = match (before, after) {
        (Some(old), Some(new)) => {
            let (old, new) = changed_pair(old, new);
            format!("「{old}」→「{new}」")
        }
        (Some(old), None) => format!("删「{}」", clip(old, QUOTE_CHARS)),
        (None, Some(new)) => format!("加「{}」", clip(new, QUOTE_CHARS)),
        (None, None) => return "没有改动".to_owned(),
    };
    if places == 1 && removed <= 1 && added <= 1 {
        first
    } else {
        format!("{places} 处改动（删 {removed} 行、加 {added} 行），首处{first}")
    }
}

/// A changed line pair as a headline quotes it: both whole when each fits in [`QUOTE_CHARS`];
/// otherwise only what differs (the middle left after their common prefix and suffix, counted
/// in chars) with up to [`CONTEXT_CHARS`] of unchanged text on each side and "…" where it was
/// cut. Example: ("India 的行为。", "India 的行为（改）。") -> both whole; a 60-char line "… GET
/// /count 第一次返回 1，之后每次加一。" whose 1 became 0 -> ("…第一次返回 1，之后每次加一。", "…第一次
/// 返回 0，之后每次加一。").
fn changed_pair(old: &str, new: &str) -> (String, String) {
    if old.chars().count() <= QUOTE_CHARS && new.chars().count() <= QUOTE_CHARS {
        return (old.to_owned(), new.to_owned());
    }
    let (old, new): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    // The common suffix stops where the shorter line's prefix ends.
    let room = old.len().min(new.len()) - prefix;
    let suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(room)
        .take_while(|(a, b)| a == b)
        .count();
    // Context is cut between words, not inside an ASCII word, and has no space at the cut.
    let word = |c: char| c.is_ascii_alphanumeric();
    let quote = |line: &[char]| {
        let mut start = prefix.saturating_sub(CONTEXT_CHARS);
        while start > 0 && start < prefix && word(line[start - 1]) && word(line[start]) {
            start += 1;
        }
        while start > 0 && start < prefix && line[start].is_whitespace() {
            start += 1;
        }
        let changed_end = line.len() - suffix;
        let mut text = String::new();
        if start > 0 {
            text.push('…');
        }
        text.extend(&line[start..changed_end.min(prefix + QUOTE_CHARS)]);
        if changed_end - prefix > QUOTE_CHARS {
            // A long changed part ends the quote: the context after it would not be adjacent.
            text.push('…');
            return text;
        }
        let mut end = (changed_end + CONTEXT_CHARS).min(line.len());
        while end < line.len() && end > changed_end && word(line[end - 1]) && word(line[end]) {
            end -= 1;
        }
        while end < line.len() && end > changed_end && line[end - 1].is_whitespace() {
            end -= 1;
        }
        text.extend(&line[changed_end..end]);
        if end < line.len() {
            text.push('…');
        }
        text
    };
    (quote(&old), quote(&new))
}

/// A request. Example: ("n-…-t001", "契约加一行") -> "请求 Flow 修改：契约加一行".
fn request_line(state: &NmkState, nodes: &[NmkRequirement], node: &str, text: &str) -> String {
    format!(
        "请求 {} 修改：{}",
        name(state, nodes, node),
        first_line(text)
    )
}

/// A notify. Example: ("接口改了", []) -> "通知下层：接口改了"; with --to ["ea1429"] ->
/// "通知 ea1429：接口改了".
fn notify_line(text: &str, to: &[String]) -> String {
    match to {
        [] => format!("通知下层：{}", first_line(text)),
        to => format!("通知 {}：{}", to.join("、"), first_line(text)),
    }
}

/// A handoff. Example: ("n-…-c3d4", "背景…") -> "交接 retry：背景…".
fn handoff_line(state: &NmkState, nodes: &[NmkRequirement], node: &str, text: &str) -> String {
    format!("交接 {}：{}", name(state, nodes, node), first_line(text))
}

/// A handoff withdrawal. Example: "n-…-c3d4" -> "撤回给 retry 的交接".
fn handoff_withdraw_line(state: &NmkState, nodes: &[NmkRequirement], node: &str) -> String {
    format!("撤回给 {} 的交接", name(state, nodes, node))
}

/// A withdrawal and why; the question goes to [`Action::context`].
/// Example: ("d12", "已不需要") -> "撤回 d12：已不需要".
fn withdraw_line(decision: &str, reason: &str) -> String {
    format!("撤回 {decision}：{}", first_line(reason))
}

/// The question of a decision. Example: d12 "契约加一行" -> Some("契约加一行"); unknown -> None.
pub(crate) fn question_context(state: &NmkState, decision: &str) -> Option<String> {
    let found = state.decisions.get(decision)?;
    Some(clip(first_line(&found.question), QUOTE_CHARS))
}

/// A start of the task's steps. Example: true -> "开始本 task 与各部分的全部未完成 step".
pub(crate) fn start_steps_line(parts: bool) -> String {
    if parts {
        "开始本 task 与各部分的全部未完成 step".to_owned()
    } else {
        "开始本 task 的全部未完成 step".to_owned()
    }
}

/// A submit. Example: (Development, "实现删除\n…") -> "提交 development：实现删除".
fn submit_line(kind: NmkTaskKind, text: &str) -> String {
    format!("提交 {kind}：{}", first_line(text))
}

/// A wait attached to a decision, worded by gsdv from the ledger (which ID is a change).
/// Example: ("d40", ["d46"]) -> "挂等待 d40：等 d46 答复"; ("d3", ["c1"]) -> "挂等待 d3：等 c1 合入".
pub(crate) fn depend_line(state: &NmkState, decision: &str, waits: &[String]) -> String {
    use crate::nmk_block::WaitTarget;
    let targets: Vec<WaitTarget> = waits
        .iter()
        .map(|id| {
            if state.changes.contains_key(id) {
                WaitTarget::Change(id.clone())
            } else {
                WaitTarget::Decision(id.clone())
            }
        })
        .collect();
    format!(
        "挂等待 {decision}：{}",
        crate::nmk_block::wait_reason(&targets)
    )
}

/// A cancel. Example: ("c22", "需求取消\n…") -> "取消 c22：需求取消".
pub(crate) fn cancel_line(change: &str, reason: &str) -> String {
    format!("取消 {change}：{}", first_line(reason))
}

/// A discard. Example: "c84" -> "放弃 c84 的待发出项".
pub(crate) fn discard_line(target: &str) -> String {
    format!("放弃 {target} 的待发出项")
}

impl Action {
    /// Key used to replace an earlier draft for the same target; None for drafts that each
    /// stand alone (spec writes, requests, notifies).
    pub fn key(&self) -> Option<Key<'_>> {
        Some(match self {
            Self::Review { change, round, .. } => Key::Review(change, *round),
            Self::Amend { change, .. } => Key::Amend(change),
            Self::Answer { decision, .. } | Self::Withdraw { decision, .. } => {
                Key::Decision(decision)
            }
            Self::Handoff { node, .. } | Self::HandoffWithdraw { node } => Key::Handoff(node),
            Self::StartSteps { .. } => Key::StartSteps,
            Self::Submit { kind, .. } => Key::Submit(*kind),
            Self::Discard { target } => Key::Discard(target),
            Self::Depend { decision, .. } => Key::Wait(decision),
            Self::Cancel { change, .. } => Key::Cancel(change),
            Self::Spec { .. } | Self::Request { .. } | Self::Notify { .. } => return None,
        })
    }

    /// The name the N gives to `discard` it: the change, decision or node it is about, or
    /// the command word. Example: `amend c84` -> "c84"; a notify -> "notify".
    pub fn target(&self) -> &str {
        match self {
            Self::Review { change, .. }
            | Self::Amend { change, .. }
            | Self::Cancel { change, .. } => change,
            Self::Answer { decision, .. }
            | Self::Withdraw { decision, .. }
            | Self::Depend { decision, .. } => decision,
            Self::Spec { target, .. } | Self::Discard { target } => target,
            Self::Request { node, .. }
            | Self::Handoff { node, .. }
            | Self::HandoffWithdraw { node } => node,
            Self::Notify { .. } => "notify",
            Self::StartSteps { .. } => "start-steps",
            Self::Submit { .. } => "submit",
        }
    }

    /// When one `done` runs it: 0 discards, 1 spec writes (so the plan an amend opens and
    /// the messages that follow see the new spec), 2 plan changes (amend, cancel), 3 messages
    /// and verdicts. Example: Spec -> 1; Amend -> 2; Cancel -> 2; Answer -> 3.
    pub fn phase(&self) -> u8 {
        match self {
            Self::Discard { .. } => 0,
            Self::Spec { .. } => 1,
            Self::Amend { .. } | Self::Cancel { .. } => 2,
            _ => 3,
        }
    }

    /// The action and its content, one function per kind (see [`Draft::headline`]); what it
    /// answers or settles is [`Action::context`].
    /// Example: `return c84 1 缺截图` -> "退回 c84 第 1 轮：缺截图".
    pub fn summary(&self, state: &NmkState, nodes: &[NmkRequirement]) -> String {
        match self {
            Self::Review {
                change,
                round,
                feedback,
            } => review_line(change, *round, feedback.as_deref()),
            Self::Amend { change, text, .. } => amend_line(change, text),
            Self::Answer { decision, text } => answer_line(decision, text),
            Self::Spec { target, edit, .. } => spec_line(state, nodes, target, edit),
            Self::Request { node, text } => request_line(state, nodes, node, text),
            Self::Notify { text, to } => notify_line(text, to),
            Self::Handoff { node, text } => handoff_line(state, nodes, node, text),
            Self::HandoffWithdraw { node } => handoff_withdraw_line(state, nodes, node),
            Self::Withdraw { decision, reason } => withdraw_line(decision, reason),
            Self::StartSteps { parts } => start_steps_line(*parts),
            Self::Submit { kind, text } => submit_line(*kind, text),
            Self::Discard { target } => discard_line(target),
            Self::Depend { decision, waits } => depend_line(state, decision, waits),
            Self::Cancel { change, reason } => cancel_line(change, reason),
        }
    }

    /// Whether this draft is about change `change`: a review, amend or cancel of it, an answer,
    /// withdrawal or wait of one of its decisions, or a wait for it. A cancel drops these.
    /// Example: amend c22 -> true for "c22"; answer d5 asked on c22 -> true; `depend c22
    /// --decision d9` -> true; a notify -> false.
    pub fn about_change(&self, change: &str, state: &NmkState) -> bool {
        let of_change = |decision: &str| {
            state
                .decisions
                .get(decision)
                .is_some_and(|found| found.change_id == change)
        };
        match self {
            Self::Review { change: id, .. }
            | Self::Amend { change: id, .. }
            | Self::Cancel { change: id, .. } => id == change,
            Self::Answer { decision, .. } | Self::Withdraw { decision, .. } => of_change(decision),
            Self::Depend { decision, waits } => {
                of_change(decision) || waits.iter().any(|id| id == change)
            }
            _ => false,
        }
    }

    /// What the action answers or settles, shown after its summary: who asked what for an
    /// answer, what the change is for a review, the question for a withdrawal; None otherwise.
    /// Example: answer d21 -> Some("m1 问：超时取多少？"); return c84 -> Some("删除分类").
    pub fn context(&self, state: &NmkState, nodes: &[NmkRequirement]) -> Option<String> {
        match self {
            Self::Answer { decision, .. } => decision_context(state, nodes, decision),
            Self::Review { change, .. } => change_context(state, change),
            Self::Withdraw { decision, .. } => question_context(state, decision),
            _ => None,
        }
    }

    /// The whole text behind the headline, for the user to read before `done`: the full
    /// question and answer, feedback, notes, or a spec edit's removed (`-`) and added (`+`)
    /// lines; empty when the headline says it all.
    /// Example: answer d3 -> "问：…\n答：…"; a spec edit of one line -> "- B\n+ B2".
    pub fn details(&self, state: &NmkState) -> String {
        match self {
            Self::Answer { decision, text } => match state.decisions.get(decision) {
                Some(found) => format!("问：{}\n答：{text}", found.question),
                None => text.clone(),
            },
            Self::Review {
                feedback: Some(text),
                ..
            }
            | Self::Amend { text, .. }
            | Self::Request { text, .. }
            | Self::Notify { text, .. }
            | Self::Handoff { text, .. }
            | Self::Submit { text, .. }
            | Self::Withdraw { reason: text, .. }
            | Self::Cancel { reason: text, .. } => text.clone(),
            Self::Spec { edit, .. } => match edit {
                Edit::Replace { old, new } => {
                    use similar::{ChangeTag, TextDiff};
                    TextDiff::from_lines(old, new)
                        .iter_all_changes()
                        .filter_map(|change| match change.tag() {
                            ChangeTag::Equal => None,
                            ChangeTag::Delete => Some(format!("- {}", change.value().trim_end())),
                            ChangeTag::Insert => Some(format!("+ {}", change.value().trim_end())),
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                }
                Edit::AddStep { body, .. }
                | Edit::Init { body }
                | Edit::AddProject { body, .. }
                | Edit::AddTask { body, .. } => body.clone(),
            },
            Self::Review { feedback: None, .. }
            | Self::HandoffWithdraw { .. }
            | Self::StartSteps { .. }
            | Self::Discard { .. }
            | Self::Depend { .. } => String::new(),
        }
    }

    /// The plan an amend was drafted at, once a delivery arrived or the plan moved on since
    /// (O-48); None for a current amend and for other actions.
    /// Example: `amend c20` drafted at plan 2 before c20's round 3 arrived -> Some(2).
    pub fn stale_plan(&self, state: &NmkState) -> Option<u64> {
        let Self::Amend {
            change,
            plan,
            deliveries,
            ..
        } = self
        else {
            return None;
        };
        let current = state.changes.get(change)?;
        (current.plan_round() != *plan || current.reviews.len() as u64 != *deliveries)
            .then_some(*plan)
    }

    /// Refuse a stale or unauthorized decision before storing or executing it. The commands
    /// an unattended N drafts are checked by the ledger here only as far as it can tell
    /// (non-empty text, a withdrawable decision); `done` runs them with every check of the
    /// command itself. Example: `answer d3` after d3 was answered -> Err.
    pub fn validate(&self, state: &NmkState, actor: &str) -> Result<(), String> {
        match self {
            Self::Review {
                change,
                round,
                feedback,
            } => {
                let change = state.changes.get(change).ok_or("Unknown change")?;
                if change.source_n != actor {
                    return Err("Only the originating requirement may review this change".into());
                }
                if change
                    .pending_review()
                    .is_none_or(|review| review.round != *round)
                {
                    return Err("This review round is no longer pending".into());
                }
                if feedback.as_ref().is_some_and(|text| text.trim().is_empty()) {
                    return Err("Return feedback is required".into());
                }
            }
            // A later plan or delivery only makes it stale (O-48): it is the user's text, so
            // it stays until the user sends or discards it; `done` applies it to the then
            // current plan.
            Self::Amend { change, text, .. } => {
                let change = state.changes.get(change).ok_or("Unknown change")?;
                if change.source_n != actor || !change.open() || text.trim().is_empty() {
                    return Err("Amend requires your open change".into());
                }
            }
            Self::Answer { decision, text } => {
                let decision = state.decisions.get(decision).ok_or("Unknown decision")?;
                if decision.source_n != actor
                    || !state.decision_pending(decision)
                    || text.trim().is_empty()
                {
                    return Err("Answer requires your pending decision".into());
                }
                // O-72: an answer drafted before the change it promises has its ID (the step's
                // submit still queued) would reach M and K naming a change that is not there.
                let missing: Vec<&str> = change_refs(text)
                    .into_iter()
                    .filter(|id| !state.changes.contains_key(*id))
                    .collect();
                if !missing.is_empty() {
                    return Err(format!(
                        "the answer names {}, which does not exist yet: a change gets its ID when its step is submitted (`gsdv nmk show` lists the changes). Draft the answer once the submit has its ID, or leave the ID out",
                        missing.join(", ")
                    ));
                }
            }
            Self::Withdraw { decision, reason } => {
                state.may_withdraw(actor, decision)?;
                let found = state.decisions.get(decision).ok_or("Unknown decision")?;
                if !found.pending() || reason.trim().is_empty() {
                    return Err("withdraw needs your pending decision and a reason".into());
                }
            }
            // Who may attach and whether it is still open; `done` checks the targets (open,
            // not itself, no cycle) with the command itself.
            Self::Depend { decision, waits } => {
                let found = state.decisions.get(decision).ok_or("Unknown decision")?;
                if found.source_n != actor || !state.decision_pending(found) || waits.is_empty() {
                    return Err(
                        "depend --decision needs a pending decision addressed to you and the IDs it waits for"
                            .into(),
                    );
                }
            }
            Self::Request { text, .. }
            | Self::Notify { text, .. }
            | Self::Handoff { text, .. }
            | Self::Submit { text, .. } => {
                if text.trim().is_empty() {
                    return Err("A nonempty message is required".into());
                }
            }
            Self::Cancel { change, reason } => {
                crate::nmk_cancel::check(state, actor, change, reason)?;
            }
            Self::Spec { .. }
            | Self::HandoffWithdraw { .. }
            | Self::StartSteps { .. }
            | Self::Discard { .. } => {}
        }
        Ok(())
    }
}

/// Change IDs a text names: `c` and a serial without leading zero, standing alone (not inside
/// a word, a path or a `#c001` case anchor), each once in order.
/// Example: "见 c43（配套），c43 合入后放行；case #c001" -> ["c43"].
fn change_refs(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut found: Vec<&str> = Vec::new();
    for (at, _) in text.match_indices('c') {
        let before = at.checked_sub(1).map(|i| bytes[i]);
        if before.is_some_and(|b| b.is_ascii_alphanumeric() || b"#/_-.".contains(&b)) {
            continue;
        }
        let digits = bytes[at + 1..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        let end = at + 1 + digits;
        let after = bytes.get(end);
        if digits == 0
            || bytes[at + 1] == b'0'
            || after.is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
        {
            continue;
        }
        let id = &text[at..end];
        if !found.contains(&id) {
            found.push(id);
        }
    }
    found
}
