//! Two views of what is addressed to the Ns, both derived from the ledger, never stored:
//!
//! - the N's inbox ([`inbox`]): everything an N handles by itself — M's questions, reports,
//!   deliveries, gsdv's holds, changes waiting for an intent (the workspace N's), documents it
//!   takes over from the workspace N — plus its questions to the user. Its startup backlog, the
//!   prepare pump and `show` read it;
//! - the user's questions ([`questions`]): only [`NmkDecisionKind::User`] (an N's `ask-user`;
//!   an M's or K's `ask-user` and M's `block --user`, relayed to the intent's N), keyed by the
//!   agent that answers it: the N that asks the user (an M or K only in older ledgers).
//!   The reply list, the tree's badges and the rail read them. Each says how long it has
//!   waited and what waits on it (the one wait graph).
use crate::data::AppLanguage;
use crate::nmk_block::{BlockedAction, NmkBlock, WaitTarget};
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::{
    NmkDecision, NmkDecisionKind, NmkHandoff, NmkRequirement, NmkReview, NmkState,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// Rows of the 文档变更 tab at most, newest first; older ones are in the ledger only.
pub const FEED_ROWS: usize = 50;

/// What kind of thing is in an N's inbox, as `show` writes it, e.g. "hold".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InboxKind {
    /// A question or report addressed to the N, or its question to the user.
    Decision,
    /// A delivery for the N to accept or return.
    Review,
    /// gsdv's hold on one of its changes (or changes waiting for an intent at its anchor).
    Hold,
    /// A node handed over to the N, until delivered.
    Handoff,
}

/// A reply-list line with its kind word set apart, so each front end draws the word in its own
/// color, and the marker after it that is never cut. Example: d7 -> before "", word "问题",
/// marker " [详情]", after " 导出要不要 Excel？（推荐：只要 CSV）".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindText {
    /// Text before the word, often empty.
    pub before: String,
    /// The kind word itself, e.g. "问题".
    pub word: String,
    /// A marker after the word that a narrow row keeps whole (the text after it and the row's
    /// right-hand text are cut first), e.g. " [详情]"; empty when there is none.
    pub marker: String,
    /// Text after the word and the marker, e.g. " 导出要不要 Excel？".
    pub after: String,
}

impl KindText {
    /// The whole line. Example: ("", "问题", " [详情]", " 导出…") -> "问题 [详情] 导出…".
    pub fn text(&self) -> String {
        format!("{}{}{}{}", self.before, self.word, self.marker, self.after)
    }

    /// The head a row never cuts: the text before the word, the word and the marker.
    /// Example: ("", "Question", " [detail]", " Store…") -> "Question [detail]".
    pub fn head(&self) -> String {
        format!("{}{}{}", self.before, self.word, self.marker)
    }
}

/// One item in an N's inbox, e.g. decision d3 or gsdv's hold on c84.
#[derive(Clone, Copy)]
pub enum InboxItem<'a> {
    /// A pending decision keyed by its ID, e.g. ("d3", question).
    Decision(&'a str, &'a NmkDecision),
    /// The pending delivery of a change keyed by the change ID, e.g. ("c4", round 1).
    Review(&'a str, &'a NmkReview),
    /// A hold that waits for no change or decision, keyed by its change ID, e.g. ("c84", Land).
    Hold(&'a str, &'a NmkBlock),
    /// A handoff to the N on its way, keyed by that N, e.g. ("n-…-c3d4", note from n-ws).
    Handoff(&'a str, &'a NmkHandoff),
    /// The changes held for an intent at one anchor, as one item in the anchor's N, keyed by the
    /// anchor with its oldest hold, e.g. ("shop-web#p003", c8's hold) for c8 and c11. Only a
    /// spec load that resolves the intent releases it.
    Intent(&'a str, &'a NmkBlock),
}

/// Every inbox item, as (N, item), in ledger order; changes held for an intent are one item
/// per anchor in the anchor's N. Holds that wait for changes or decisions go on by themselves
/// and are not here; neither is a decision whose N waits for something first (`depend …
/// --decision`) until all of that is done.
/// Example: d3 to n-a, gsdv's hold on n-b's c5, `block --wait c2` on n-c's c6, a handoff to
/// n-d -> [("n-a", d3), ("n-b", c5 hold), ("n-d", handoff)].
pub fn inbox(state: &NmkState) -> impl Iterator<Item = (&str, InboxItem<'_>)> {
    state
        .decisions
        .iter()
        .filter(|(_, decision)| {
            state.decision_pending(decision)
                && crate::nmk_block::left(&decision.waits_for, state).is_empty()
        })
        .map(|(id, decision)| {
            (
                decision.answerer.as_str(),
                InboxItem::Decision(id, decision),
            )
        })
        .chain(state.changes.iter().filter_map(|(id, change)| {
            // A round M reads the diff of is M's, not the N's.
            let review = change
                .pending_review()
                .filter(|review| review.manager_review.is_none())?;
            Some((change.source_n.as_str(), InboxItem::Review(id, review)))
        }))
        .chain(
            state
                .blocks()
                .filter(|(_, _, block)| {
                    block.waits_for.is_empty()
                        && !matches!(block.action, BlockedAction::Route { .. })
                })
                .map(|(id, change, block)| (change.source_n.as_str(), InboxItem::Hold(id, block))),
        )
        .chain(intent_items(state))
        .chain(state.handoffs.iter().flat_map(|(n, list)| {
            list.iter()
                .map(move |handoff| (n.as_str(), InboxItem::Handoff(n, handoff)))
        }))
}

/// One item per intent anchor, in the anchor's N, holding its oldest hold (one owner per
/// anchor, however many changes wait there). Example: c8 and c11 held under shop-web#p003 for
/// n-shop-web-p003 -> [("n-shop-web-p003", Intent("shop-web#p003", c8's hold))].
fn intent_items(state: &NmkState) -> Vec<(&str, InboxItem<'_>)> {
    let mut oldest: BTreeMap<&str, (&str, &NmkBlock)> = BTreeMap::new();
    for (_, _, block) in state.blocks() {
        let BlockedAction::Route { anchor, n } = &block.action else {
            continue;
        };
        let entry = oldest.entry(anchor.as_str()).or_insert((n.as_str(), block));
        if block.since < entry.1.since {
            *entry = (n.as_str(), block);
        }
    }
    oldest
        .into_iter()
        .map(|(anchor, (n, block))| (n, InboxItem::Intent(anchor, block)))
        .collect()
}

/// N `n`'s inbox in reply order (handoffs, decisions, holds, reviews; numeric IDs in order).
/// Example: n-a with d10, d9 and review c4 -> [d9, d10, c4].
pub fn inbox_of<'a>(state: &'a NmkState, n: &str) -> Vec<InboxItem<'a>> {
    let mut items: Vec<InboxItem<'a>> = inbox(state)
        .filter(|(source, _)| *source == n)
        .map(|(_, item)| item)
        .collect();
    items.sort_by_key(InboxItem::order);
    items
}

/// Ns with anything in their inbox: gsdv may start them to handle it. Example: n-a with d3
/// pending, n-c with only `block --wait c2` -> {"n-a"}.
pub fn inbox_owners(state: &NmkState) -> BTreeSet<&str> {
    inbox(state).map(|(source, _)| source).collect()
}

/// The user's questions, as (answerer, decision ID, decision), in ledger order: pending
/// [`NmkDecisionKind::User`] decisions whose N waits for nothing first.
/// Example: n-a asked d7, m1's `block --user` on n-b's c15 relayed as d9 -> [("n-a", "d7", …),
/// ("n-b", "d9", …)].
pub fn questions(state: &NmkState) -> impl Iterator<Item = (&str, &str, &NmkDecision)> {
    inbox(state).filter_map(|(source, item)| match item {
        InboxItem::Decision(id, decision) if decision.kind == NmkDecisionKind::User => {
            Some((source, id, decision))
        }
        _ => None,
    })
}

/// How many questions wait for the user in a workspace, for its rail entry, e.g. 2.
pub fn question_count(state: &NmkState) -> usize {
    questions(state).count()
}

/// Whether agent `id` (an N, M or K) has a question for the user, e.g. after its last one is
/// answered -> false.
pub fn has_pending(state: &NmkState, id: &str) -> bool {
    questions(state).any(|(source, _, _)| source == id)
}

/// A user question's reply-list line: 「问题」, the marker 「[详情]」 when it has a detail (a cut
/// row keeps it whole), then the question and the recommended choice. Example: (Chinese, d7
/// "导出要不要 Excel？" recommend "只要 CSV") -> ("", "问题", "", " 导出要不要 Excel？（推荐：只要
/// CSV）"); with a detail -> ("", "问题", " [详情]", " 导出要不要 Excel？（推荐：只要 CSV）").
pub fn question_line(language: AppLanguage, decision: &NmkDecision) -> KindText {
    let question = decision.question.lines().next().unwrap_or_default();
    let marker = if decision.detail.is_some() {
        format!(" {}", crate::i18n::text(language, "[detail]"))
    } else {
        String::new()
    };
    let mut after = String::from(" ");
    after.push_str(question);
    if let Some(choice) = &decision.recommend {
        after.push_str(&crate::i18n::text_with_arg(
            language,
            "(recommended: {choice})",
            "{choice}",
            choice.clone(),
        ));
    }
    KindText {
        before: String::new(),
        word: crate::i18n::text(language, "Question").to_owned(),
        marker,
        after,
    }
}

/// Agent `n`'s questions for the user as the right panel shows them, oldest first: each its
/// question as a heading, its choices as a numbered list with the pick marked (plain text,
/// escaped), then its detail Markdown as written; empty when it has none. Example: (Chinese,
/// d7 with detail "```rust\nfn save()…```") -> "## 导出要不要 Excel？\n\n选项：\n\n1. 只要 CSV
/// **（推荐）**\n2. CSV 和 Excel\n\n```rust\n…".
pub fn questions_markdown(language: AppLanguage, state: &NmkState, n: &str) -> String {
    let mut asked: Vec<(&str, &NmkDecision)> = questions(state)
        .filter(|(source, _, _)| *source == n)
        .map(|(_, id, decision)| (id, decision))
        .collect();
    asked.sort_by_key(|(id, _)| crate::nmk_scheduler::serial(id));
    let mut text = String::new();
    for (_, decision) in asked {
        text.push_str(&format!(
            "## {}\n\n",
            crate::nmk_doc_diff::plain(&decision.question)
        ));
        if !decision.options.is_empty() {
            // One numbered line per choice; the recommended one is marked on its own line.
            let options = crate::i18n::text(language, "Options");
            let mark = crate::i18n::text(language, "(recommended)");
            text.push_str(&format!("{options}：\n\n"));
            for (nth, option) in decision.options.iter().enumerate() {
                let picked = decision.recommend.as_deref() == Some(option.as_str());
                let option = crate::nmk_doc_diff::plain(option);
                let mark = if picked {
                    format!(" **{mark}**")
                } else {
                    String::new()
                };
                text.push_str(&format!("{}. {option}{mark}\n", nth + 1));
            }
            text.push('\n');
        }
        // A recommendation that is not one of the choices gets its own line.
        if let Some(choice) = decision
            .recommend
            .as_ref()
            .filter(|choice| !decision.options.contains(choice))
        {
            let choice = crate::nmk_doc_diff::plain(choice);
            text.push_str(&crate::i18n::text_with_arg(
                language,
                "(recommended: {choice})",
                "{choice}",
                choice,
            ));
            text.push_str("\n\n");
        }
        if let Some(detail) = &decision.detail {
            text.push_str(detail.trim_end());
            text.push_str("\n\n");
        }
    }
    text
}

/// A user question's hover line: ID, the question, its choices and pick, how long it has waited
/// and what waits on it. Example: "d7 · 导出要不要 Excel？ · 选项：只要 CSV / CSV 和 Excel（推荐：
/// 只要 CSV） · 已等 3 分钟 · d7 → 挡住 c2".
fn question_tip(
    language: AppLanguage,
    id: &str,
    decision: &NmkDecision,
    state: &NmkState,
    now: u64,
) -> String {
    let mut line = format!("{id} · {}", decision.question);
    if !decision.options.is_empty() {
        let options = crate::i18n::text(language, "Options");
        line.push_str(&format!(" · {options}：{}", decision.options.join(" / ")));
    }
    // The pick shows in full here even when the row cuts it.
    if let Some(choice) = &decision.recommend {
        line.push_str(&crate::i18n::text_with_arg(
            language,
            "(recommended: {choice})",
            "{choice}",
            choice.clone(),
        ));
    }
    if decision.at > 0 {
        line.push_str(" · ");
        line.push_str(&waited_text(language, decision.at, now));
    }
    let blocks = crate::nmk_block::waiting_on(state, &WaitTarget::Decision(id.to_owned()));
    if !blocks.is_empty() {
        line.push_str(" · ");
        line.push_str(&blocks_text(language, id, &blocks, usize::MAX));
    }
    line
}

impl<'a> InboxItem<'a> {
    /// Handoffs first (the note the rest builds on), then decisions, holds, reviews; numeric
    /// IDs in order, e.g. d9 before d10. Example: Hold on c84 -> (2, 3, "c84").
    fn order(&self) -> (u8, usize, String) {
        let rank = match self {
            Self::Handoff(..) => 0,
            Self::Decision(..) => 1,
            Self::Hold(..) | Self::Intent(..) => 2,
            Self::Review(..) => 3,
        };
        let key = match self {
            Self::Hold(change, _) => (*change).to_owned(),
            Self::Intent(anchor, _) => (*anchor).to_owned(),
            Self::Handoff(..) => String::new(),
            _ => self.id(),
        };
        (rank, key.len(), key)
    }

    /// Its kind. Example: Hold(..) -> InboxKind::Hold.
    pub fn kind(&self) -> InboxKind {
        match self {
            Self::Decision(..) => InboxKind::Decision,
            Self::Review(..) => InboxKind::Review,
            Self::Hold(..) | Self::Intent(..) => InboxKind::Hold,
            Self::Handoff(..) => InboxKind::Handoff,
        }
    }

    /// Its ID: the decision ID, the reviewed change, the hold's or handoff's number.
    /// Example: Decision("d3") -> "d3"; Review("c4") -> "c4"; hold 7313 -> "7313".
    pub fn id(&self) -> String {
        match self {
            Self::Decision(id, _) => (*id).to_owned(),
            Self::Review(change, _) => (*change).to_owned(),
            Self::Hold(_, block) | Self::Intent(_, block) => block.id.to_string(),
            Self::Handoff(_, handoff) => handoff.id.to_string(),
        }
    }

    /// When it started to wait, in Unix milliseconds; None for a record older than these
    /// times. Example: hold since 1765400613000 -> Some(that).
    pub fn since(&self) -> Option<u64> {
        let at = match self {
            Self::Decision(_, decision) => decision.at,
            Self::Review(_, review) => review.at,
            Self::Hold(_, block) | Self::Intent(_, block) => block.since,
            Self::Handoff(_, handoff) => handoff.at,
        };
        (at > 0).then_some(at)
    }

    /// The change it is about, if any. Example: a hold on c84 -> Some("c84"); a request -> None.
    pub fn change(&self) -> Option<&'a str> {
        let change = match self {
            Self::Decision(_, decision) => decision.change_id.as_str(),
            Self::Review(change, _) | Self::Hold(change, _) => change,
            Self::Handoff(..) | Self::Intent(..) => "",
        };
        (!change.is_empty()).then_some(change)
    }

    /// One line in its original words, as `show` lists it; `nodes` name the N a handoff is
    /// for. Example: d1 -> "d1  <first line of the question>"; a hold -> "c84 合入被挡：…"; a
    /// review -> "c4/1  <summary>"; a handoff -> "交接 导出按钮：<note>"; an intent item ->
    /// "shop-web#p003 没有意图：c8、c11 在等".
    pub fn description(&self, state: &NmkState, nodes: &[NmkRequirement]) -> String {
        let first = |text: &str| text.trim().lines().next().unwrap_or_default().to_owned();
        match self {
            Self::Decision(id, decision) => format!("{id}  {}", first(&decision.question)),
            Self::Review(id, review) => {
                format!("{id}/{}  {}", review.round, first(&review.summary))
            }
            Self::Hold(id, block) => block.label(id, state),
            Self::Intent(anchor, _) => crate::nmk_digest::intent_line(state, anchor),
            Self::Handoff(_, handoff) => {
                let _ = nodes;
                format!("接手 {}", first(&handoff.text))
            }
        }
    }

    /// The message the N reads about it, the same text online and in its startup backlog so
    /// it arrives once (same hash); None for the N's own question to the user (it asked it).
    /// Example: Review("c4") -> Some("delivery c4 round 1 from m1 …").
    pub fn message(&self, state: &NmkState) -> Option<MailEntry> {
        match self {
            Self::Decision(id, decision) => crate::nmk_digest::decision_entry(id, decision, state),
            Self::Review(id, review) => {
                let manager = state.changes.get(*id).map_or("", |c| c.manager.as_str());
                Some(crate::nmk_digest::review_entry(
                    state,
                    id,
                    review.round,
                    manager,
                    &review.summary,
                ))
            }
            Self::Hold(id, block) => Some(crate::nmk_digest::hold_entry(id, block, state)),
            Self::Intent(anchor, _) => Some(crate::nmk_digest::intent_entry(anchor, state)),
            Self::Handoff(_, handoff) => Some(crate::nmk_digest::handoff_entry(handoff)),
        }
    }
}

/// Label sets of the reply area's tabs (待确认 · 进度 · 文档变更), longest first: full names,
/// then the feed's short name, then compact names for a narrow column.
const HEADER_TIERS: [[&str; 3]; 3] = [
    ["Awaiting reply", "Progress", "Document changes"],
    ["Awaiting reply", "Progress", "Docs"],
    ["Replies", "Prog", "Docs"],
];

/// The reply area's three tab labels (questions, progress, document feed) with their counts,
/// from the longest set `fits` accepts; a label is never cut, so a column too narrow for every
/// set gets the compact one. Returns the set's tier (0 = full names) and the labels.
/// Example: (English, 3 questions, 2 unread, fits 22 cells) -> (2, ["Replies 3", "Prog",
/// "Docs 2"]); (Chinese, 3, 0, fits 22 cells) -> (1, ["待确认 3", "进度", "文档"]).
pub fn header_tabs(
    language: AppLanguage,
    questions: usize,
    unread: usize,
    fits: impl Fn(usize, &[String; 3]) -> bool,
) -> (usize, [String; 3]) {
    // A count follows its label when there is one, e.g. "Docs" + 2 -> "Docs 2".
    let label = |source, count: usize| {
        let text = crate::i18n::text(language, source);
        if count > 0 {
            format!("{text} {count}")
        } else {
            text.to_owned()
        }
    };
    let tier = |[replies, progress, docs]: [&'static str; 3]| {
        [
            label(replies, questions),
            label(progress, 0),
            label(docs, unread),
        ]
    };
    let last = HEADER_TIERS.len() - 1;
    HEADER_TIERS[..last]
        .iter()
        .enumerate()
        .map(|(at, sources)| (at, tier(*sources)))
        .find(|(at, labels)| fits(*at, labels))
        .unwrap_or_else(|| (last, tier(HEADER_TIERS[last])))
}

/// A span of whole minutes, compact: under a minute, minutes, hours below two days, then days.
/// Example: (Chinese, 1200) -> "20 小时"; (English, 0) -> "<1 min"; (English, 3000) -> "2 d".
pub fn span_text(language: AppLanguage, minutes: u64) -> String {
    let (source, count) = match minutes {
        0 => ("<1 min", 1),
        1..60 => ("{n} min", minutes),
        60..2880 => ("{n} h", minutes / 60),
        _ => ("{n} d", minutes / 1440),
    };
    crate::i18n::text_with_arg(language, source, "{n}", count.to_string())
}

/// How long something has waited, compact like [`span_text`]. Example: (Chinese, 10 h ago) ->
/// "已等 10 小时"; (English, 3 min ago) -> "waited 3 min"; a time after `now` reads as under a
/// minute.
pub fn waited_text(language: AppLanguage, since: u64, now: u64) -> String {
    let age = span_text(language, now.saturating_sub(since) / 60_000);
    crate::i18n::text_with_arg(language, "waited {age}", "{age}", age)
}

/// How long ago something happened, compact like [`span_text`]. Example: (Chinese, 3 min
/// ago) -> "3 分钟前"; (English, 2 h ago) -> "2 h ago".
pub fn ago_text(language: AppLanguage, since: u64, now: u64) -> String {
    let age = span_text(language, now.saturating_sub(since) / 60_000);
    crate::i18n::text_with_arg(language, "{age} ago", "{age}", age)
}

/// The blocks line of item `name`: at most `shown` IDs, then how many there are in all; with
/// none shown only the count. Example: (Chinese, "d42", [c2, c11, c13, c12], 2) -> "d42 → 挡住
/// c2、c11 等 4 项"; (Chinese, same, 0) -> "d42 → 挡住 4 项"; (English, "d42", [c2, c11], MAX) ->
/// "d42 → blocks c2, c11".
pub fn blocks_text(
    language: AppLanguage,
    name: &str,
    blocks: &[WaitTarget],
    shown: usize,
) -> String {
    let (verb, separator) = match language {
        AppLanguage::English => ("blocks", ", "),
        AppLanguage::Chinese => ("挡住", "、"),
        AppLanguage::Japanese => ("ブロック", "、"),
    };
    let ids: Vec<&str> = blocks.iter().take(shown).map(WaitTarget::id).collect();
    let count = blocks.len().to_string();
    if ids.is_empty() {
        let items = crate::i18n::text_with_arg(language, "{count} items", "{count}", count);
        return format!("{name} → {verb} {items}");
    }
    let mut text = format!("{name} → {verb} {}", ids.join(separator));
    if blocks.len() > ids.len() {
        let all = crate::i18n::text_with_arg(language, " and {count} in all", "{count}", count);
        text.push_str(&all);
    }
    text
}

/// One tab per agent with questions for the user (an N; an M or K in older ledgers), e.g. two
/// open questions produce a count of two.
pub struct ReplyTab<'a> {
    /// The agent that answers its questions, whose conversation the row opens: the N that asks
    /// the user, also for an M's or K's relayed question, e.g. "n-i-export"; "k1" for a K's own
    /// question in an older ledger.
    pub answerer: &'a str,
    /// Workflow node of an N that asks; None for an M or K.
    pub requirement: Option<&'a NmkRequirement>,
    /// Labels from its repository down to it, e.g. ["a", "p", "t", "s"]; empty for the
    /// workspace N, an intent's N, an M or a K, whose title is its tree caption.
    ancestry: Vec<&'a str>,
    /// Its oldest question: (decision ID, decision).
    first: (&'a str, &'a NmkDecision),
    /// Questions of this agent.
    pub count: usize,
    /// When the oldest of them was asked (Unix ms), None when no question knows its time.
    oldest: Option<u64>,
    /// The ledger the questions are read from (what waits on them).
    state: &'a NmkState,
}

/// The tabs of the agents with questions for the user: Ns in workflow order, then Ms, then Ks,
/// each by number. Example: d9 is shown before d10 for the same N; questions of n-ws, k10, m1
/// and k2 -> [n-ws, m1, k2, k10].
pub fn pending_tabs<'a>(
    state: &'a NmkState,
    requirements: &'a [NmkRequirement],
) -> Vec<ReplyTab<'a>> {
    type Row<'r> = ((&'r str, &'r NmkDecision), usize, Option<u64>);
    let mut pending: BTreeMap<&str, Row<'a>> = BTreeMap::new();
    for (source, id, decision) in questions(state) {
        let (first, count, oldest) = pending.entry(source).or_insert(((id, decision), 0, None));
        *count += 1;
        if crate::nmk_scheduler::serial(id) < crate::nmk_scheduler::serial(first.0) {
            *first = (id, decision);
        }
        let since = (decision.at > 0).then_some(decision.at);
        *oldest = match (*oldest, since) {
            (Some(old), Some(since)) => Some(old.min(since)),
            (old, since) => old.or(since),
        };
    }
    if pending.is_empty() {
        return Vec::new();
    }
    let by_id: BTreeMap<&str, &NmkRequirement> = requirements
        .iter()
        .map(|requirement| (requirement.id.as_str(), requirement))
        .collect();
    let mut tabs: Vec<ReplyTab<'a>> = requirements
        .iter()
        .filter_map(|requirement| {
            let (first, count, oldest) = pending.remove(requirement.id.as_str())?;
            Some(ReplyTab {
                answerer: requirement.id.as_str(),
                requirement: Some(requirement),
                ancestry: ancestry(requirement, &by_id),
                first,
                count,
                oldest,
                state,
            })
        })
        .collect();
    // Ms and Ks have no workflow node: after the Ns, Ms before Ks, k2 before k10. An N the
    // tree does not show has no row, as before.
    use crate::nmk_model::NmkRole;
    let mut agents: Vec<(&'a str, Row<'a>)> = pending
        .into_iter()
        .filter(|(asker, _)| matches!(NmkRole::of(asker), Some(NmkRole::M | NmkRole::K)))
        .collect();
    agents.sort_by_key(|(asker, _)| {
        (
            NmkRole::of(asker) == Some(NmkRole::K),
            crate::nmk_scheduler::serial(asker),
        )
    });
    tabs.extend(
        agents
            .into_iter()
            .map(|(answerer, (first, count, oldest))| ReplyTab {
                answerer,
                requirement: None,
                ancestry: Vec::new(),
                first,
                count,
                oldest,
                state,
            }),
    );
    tabs
}

/// The labels from a node's repository down to it, walking `parent` links; the workspace N is
/// above every repository and has none. Example: step "s" under task "t", project "p", repo
/// "a" -> ["a", "p", "t", "s"]; a label "x / y" stays one segment; the workspace N -> [].
fn ancestry<'a>(
    requirement: &'a NmkRequirement,
    by_id: &BTreeMap<&str, &'a NmkRequirement>,
) -> Vec<&'a str> {
    let mut labels = Vec::new();
    let mut node = Some(requirement);
    while let Some(current) = node.filter(|current| {
        !matches!(
            current.kind,
            crate::data::WorkflowAgentTargetKind::Workspace
                | crate::data::WorkflowAgentTargetKind::Intent
        )
    }) {
        labels.push(current.label.as_str());
        node = current
            .parent
            .as_deref()
            .and_then(|id| by_id.get(id).copied());
    }
    labels.reverse();
    labels
}

/// The first line of a reply tab, e.g. "webapp / … / 读取设置" for a step whose name
/// another pending N in `webapp-fork` shares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortTitle {
    /// Shortest unambiguous title among the current tabs.
    pub text: String,
    /// The whole readable path, e.g. for a hover tip.
    pub full: String,
    /// True when `text` leaves out some segments of `full`.
    pub abbreviated: bool,
}

/// Name each tab by its node and only the ancestors that tell it apart from same-named tabs,
/// like editor tabs, over all current tabs (not just a visible page). Segments are node labels
/// from the requirement tree, so a label holding " / " stays whole. Example: a/p/t/s and
/// b/p/t/s -> "a / … / s" and "b / … / s"; a lone a/p/t/x -> "x"; the workspace N of a
/// directory "gsdv" -> "Workspace gsdv" (the tree's title), apart from a repo "gsdv".
pub fn short_titles(tabs: &[ReplyTab<'_>], language: AppLanguage) -> Vec<ShortTitle> {
    let workspace: Vec<String> = tabs
        .iter()
        .map(|tab| match tab.requirement {
            Some(requirement)
                if requirement.kind == crate::data::WorkflowAgentTargetKind::Intent =>
            {
                crate::nmk_canvas::intent_caption(&requirement.label)
            }
            Some(requirement) => crate::nmk_canvas::workspace_title(language, &requirement.label),
            // An M or K: its tree caption, e.g. "K1 ui".
            None => crate::nmk_canvas::agent_title(tab.state, tab.answerer),
        })
        .collect();
    let paths: Vec<Vec<&str>> = tabs
        .iter()
        .zip(&workspace)
        .map(|(tab, title)| {
            if tab.ancestry.is_empty() {
                vec![title.as_str()]
            } else {
                tab.ancestry.clone()
            }
        })
        .collect();
    paths
        .iter()
        .enumerate()
        .map(|(index, segments)| {
            let last = segments.len() - 1;
            // Same-named tabs not yet told apart, compared by ancestor distance from the node.
            let mut rivals: Vec<&Vec<&str>> = paths
                .iter()
                .enumerate()
                .filter(|(other, path)| *other != index && path.last() == segments.last())
                .map(|(_, path)| path)
                .collect();
            let mut keep = vec![last];
            for distance in 1..=last {
                if rivals.is_empty() {
                    break;
                }
                let mine = segments[last - distance];
                let before = rivals.len();
                // A shallower rival has no segment here, so it differs too.
                rivals.retain(|path| {
                    path.len() > distance && path[path.len() - 1 - distance] == mine
                });
                if rivals.len() < before {
                    keep.push(last - distance);
                }
            }
            keep.reverse();
            let mut text = String::new();
            for (position, &segment) in keep.iter().enumerate() {
                if position > 0 {
                    text.push_str(" / ");
                    // Skipped ancestors between two kept segments read as "…".
                    if segment > keep[position - 1] + 1 {
                        text.push_str("… / ");
                    }
                }
                text.push_str(segments[segment]);
            }
            ShortTitle {
                text,
                full: segments.join(" / "),
                abbreviated: keep.len() < segments.len(),
            }
        })
        .collect()
}

impl ReplyTab<'_> {
    /// The oldest question's reply-list line ([`question_line`]).
    /// Example: d7 -> ("问题", " 导出要不要 Excel？（推荐：只要 CSV）").
    pub fn line(&self, language: AppLanguage) -> KindText {
        question_line(language, self.first.1)
    }

    /// How long its oldest question has waited at `now` (Unix ms). Example: a question from 10
    /// hours ago -> Some("已等 10 小时").
    pub fn waited(&self, language: AppLanguage, now: u64) -> Option<String> {
        self.oldest.map(|since| waited_text(language, since, now))
    }

    /// The row's blocks segment: the first question something waits on, with `shown` of those
    /// IDs ([`blocks_text`]); None when nothing waits on any. Example: d42 blocking c2, c11,
    /// c13 and c12, 2 -> Some("d42 → 挡住 c2、c11 等 4 项").
    pub fn blocks(&self, language: AppLanguage, shown: usize) -> Option<String> {
        questions(self.state)
            .filter(|(source, _, _)| *source == self.answerer)
            .find_map(|(_, id, _)| {
                let target = WaitTarget::Decision(id.to_owned());
                let blocks = crate::nmk_block::waiting_on(self.state, &target);
                (!blocks.is_empty()).then(|| blocks_text(language, id, &blocks, shown))
            })
    }

    /// The row's hover text: every question of the N with its ID, choices, age and what waits
    /// on it. Example: ["d42 · <question> · 选项：A / B · 已等 3 分钟 · d42 → 挡住 c2"].
    pub fn tip(&self, language: AppLanguage, now: u64) -> Vec<String> {
        questions(self.state)
            .filter(|(source, _, _)| *source == self.answerer)
            .map(|(_, id, decision)| question_tip(language, id, decision, self.state, now))
            .collect()
    }
}
