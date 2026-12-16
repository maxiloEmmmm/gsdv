//! What awaits the user for each N: the one definition ([`awaiting_user`]) that the reply list,
//! the N's `show` (`awaiting_user`), its startup backlog, the prepare pump, `done`, the hold
//! list above its terminal and the tree's badges all derive from. Each item also says how long
//! it has waited ([`AwaitingItem::since`]) and what waits on it ([`AwaitingItem::blocks`],
//! derived from the one wait graph, never stored).
use crate::data::AppLanguage;
use crate::nmk_block::{BlockedAction, NmkBlock, WaitTarget};
use crate::nmk_draft::Draft;
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::{
    NmkDecision, NmkDecisionKind, NmkHandoff, NmkRequirement, NmkReview, NmkState,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// What kind of thing awaits the user, as `show` writes it, e.g. "hold".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AwaitingKind {
    /// A question, report or request addressed to the N.
    Decision,
    /// A delivery waiting for the user's verdict.
    Review,
    /// A hold the user releases ([Continue] / `done`): `--user` and gsdv's own holds.
    Hold,
    /// The N's own reply waiting for the user's `done`.
    Draft,
    /// A node handed over to the N, waiting for the user's `done` there.
    Handoff,
}

/// A line with its kind word set apart, so each front end draws the word in its kind's color
/// and the text around it as before. Example: Chinese hint for two drafts -> kind Draft, before
/// "", word "待发出", after " 2 项 · 输入 done"; English -> before "2 ", word "pending".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindText {
    /// What the word names, e.g. AwaitingKind::Hold for "已阻塞".
    pub kind: AwaitingKind,
    /// Text before the word, often empty, e.g. "2 " in "2 pending · type done".
    pub before: String,
    /// The kind word itself, e.g. "待验收".
    pub word: String,
    /// Text after the word, e.g. "  c4/1  删除分类".
    pub after: String,
}

impl KindText {
    /// The whole line. Example: ("", "阻塞", "  c84 …") -> "阻塞  c84 …".
    pub fn text(&self) -> String {
        format!("{}{}{}", self.before, self.word, self.after)
    }

    /// Fill a translated `template` whose `{kind}` is the word and `{count}` a number.
    /// Example: (Draft, Chinese, "{count} {kind} · type done", "pending", 2) -> ("", "待发出",
    /// " 2 项 · 输入 done").
    fn fill(
        kind: AwaitingKind,
        language: AppLanguage,
        template: &'static str,
        word: &'static str,
        count: usize,
    ) -> Self {
        let line = crate::i18n::text_with_arg(language, template, "{count}", count.to_string());
        let (before, after) = line.split_once("{kind}").unwrap_or((line.as_str(), ""));
        Self {
            kind,
            before: before.to_owned(),
            word: crate::i18n::text(language, word).to_owned(),
            after: after.to_owned(),
        }
    }
}

/// One item awaiting the user in an N, e.g. decision d3 or the `--user` hold on c84.
#[derive(Clone, Copy)]
pub enum AwaitingItem<'a> {
    /// A pending decision keyed by its ID, e.g. ("d3", question).
    Decision(&'a str, &'a NmkDecision),
    /// The pending delivery of a change keyed by the change ID, e.g. ("c4", round 1).
    Review(&'a str, &'a NmkReview),
    /// A hold that waits for no change or decision, keyed by its change ID, e.g. ("c84", Land).
    Hold(&'a str, &'a NmkBlock),
    /// A draft the user sends with `done`.
    Draft(&'a Draft),
    /// A handoff to the N keyed by that N, e.g. ("n-…-c3d4", note from the task N).
    Handoff(&'a str, &'a NmkHandoff),
    /// The changes held for an intent at one anchor, as one item in the anchor's N, keyed by the
    /// anchor with its oldest hold, e.g. ("shop-web#p003", c8's hold) for c8 and c11. It has no
    /// [Continue] and `done` passes over it: only a spec load that resolves the intent releases it.
    Intent(&'a str, &'a NmkBlock),
}

/// Every item awaiting the user, as (source N, item), in ledger order; changes held for an
/// intent are one item per anchor in the anchor's N, not holds of their own. Holds that wait for
/// changes or decisions go on by themselves and are not here (their K card and tree row show
/// the wait); neither is a decision whose N waits for something before the user can answer it
/// (`depend … --decision`) until all of that is done. A handoff stays until the user's `done`
/// in its N, delivered or not: a prepared N's drafts and closing message wait for that user.
/// Example: d3 to n-a, a `--user` hold on n-b's c5, `block --wait c2` on n-c's c6, d4 to n-a
/// waiting for d5, a handoff to n-d -> [("n-a", d3), ("n-b", c5 hold), ("n-d", handoff)].
pub fn awaiting_user(state: &NmkState) -> impl Iterator<Item = (&str, AwaitingItem<'_>)> {
    state
        .decisions
        .iter()
        .filter(|(_, decision)| {
            state.decision_pending(decision)
                && crate::nmk_block::left(&decision.waits_for, state).is_empty()
        })
        .map(|(id, decision)| {
            (
                decision.source_n.as_str(),
                AwaitingItem::Decision(id, decision),
            )
        })
        .chain(state.changes.iter().filter_map(|(id, change)| {
            let review = change.pending_review()?;
            Some((change.source_n.as_str(), AwaitingItem::Review(id, review)))
        }))
        .chain(
            state
                .blocks()
                .filter(|(_, _, block)| {
                    block.waits_for.is_empty()
                        && !matches!(block.action, BlockedAction::Route { .. })
                })
                .map(|(id, change, block)| {
                    (change.source_n.as_str(), AwaitingItem::Hold(id, block))
                }),
        )
        .chain(intent_items(state))
        .chain(state.drafts.keys().flat_map(|id| {
            drafts_of(state, id)
                .into_iter()
                .map(|draft| (id.as_str(), AwaitingItem::Draft(draft)))
        }))
        .chain(state.handoffs.iter().flat_map(|(n, list)| {
            list.iter()
                .map(move |handoff| (n.as_str(), AwaitingItem::Handoff(n, handoff)))
        }))
}

/// One item per intent anchor, in the anchor's N, holding its oldest hold (one owner per
/// anchor, however many changes wait there). Example: c8 and c11 held under shop-web#p003 for
/// n-shop-web-p003 -> [("n-shop-web-p003", Intent("shop-web#p003", c8's hold))].
fn intent_items(state: &NmkState) -> Vec<(&str, AwaitingItem<'_>)> {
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
        .map(|(anchor, (n, block))| (n, AwaitingItem::Intent(anchor, block)))
        .collect()
}

/// N `n`'s drafts in the order its next `done` runs them ([`crate::nmk_draft::in_order`]), as
/// every view lists them. Example: n-a with an answer and a spec edit -> [spec edit, answer].
pub fn drafts_of<'a>(state: &'a NmkState, n: &str) -> Vec<&'a Draft> {
    state
        .drafts
        .get(n)
        .map(|rows| crate::nmk_draft::in_order(rows))
        .unwrap_or_default()
}

/// The items awaiting the user in N `n`, in reply order (handoffs, questions, holds, reviews,
/// then drafts in the order `done` runs them; numeric IDs in order). Example: n-a with d10, d9
/// and review c4 -> [d9, d10, c4].
pub fn awaiting_user_of<'a>(state: &'a NmkState, n: &str) -> Vec<AwaitingItem<'a>> {
    let mut items: Vec<AwaitingItem<'a>> = awaiting_user(state)
        .filter(|(source, _)| *source == n)
        .map(|(_, item)| item)
        .collect();
    items.sort_by_key(AwaitingItem::order);
    items
}

impl<'a> AwaitingItem<'a> {
    /// Handoffs first (the note the rest builds on), then questions, holds, reviews and
    /// drafts; numeric IDs in order, e.g. d9 before d10; drafts and handoffs each sort alike,
    /// so a stable sort keeps their `done` and arrival order.
    /// Example: Hold on c84 -> (2, 3, "c84"); any draft -> (4, 0, "").
    fn order(&self) -> (u8, usize, String) {
        let rank = match self {
            Self::Handoff(..) => 0,
            Self::Decision(..) => 1,
            Self::Hold(..) | Self::Intent(..) => 2,
            Self::Review(..) => 3,
            Self::Draft(_) => 4,
        };
        // A hold sorts by its change, so holds read in change order.
        let key = match self {
            Self::Hold(change, _) => (*change).to_owned(),
            Self::Intent(anchor, _) => (*anchor).to_owned(),
            Self::Draft(_) | Self::Handoff(..) => String::new(),
            _ => self.id(),
        };
        (rank, key.len(), key)
    }

    /// Its kind. Example: Hold(..) -> AwaitingKind::Hold.
    pub fn kind(&self) -> AwaitingKind {
        match self {
            Self::Decision(..) => AwaitingKind::Decision,
            Self::Review(..) => AwaitingKind::Review,
            Self::Hold(..) | Self::Intent(..) => AwaitingKind::Hold,
            Self::Draft(_) => AwaitingKind::Draft,
            Self::Handoff(..) => AwaitingKind::Handoff,
        }
    }

    /// Its ID: the decision ID, the reviewed change, the hold's, draft's or handoff's number.
    /// Example: Decision("d3") -> "d3"; Review("c4") -> "c4"; hold 7313 -> "7313".
    pub fn id(&self) -> String {
        match self {
            Self::Decision(id, _) => (*id).to_owned(),
            Self::Review(change, _) => (*change).to_owned(),
            Self::Hold(_, block) | Self::Intent(_, block) => block.id.to_string(),
            Self::Draft(draft) => draft.id.to_string(),
            Self::Handoff(_, handoff) => handoff.id.to_string(),
        }
    }

    /// When it started to wait, in Unix milliseconds, from the ledger record that created it
    /// (a decision asked, a delivery, a hold produced, a draft made, a handoff sent); None for
    /// a record older than these times. Example: hold since 1765400613000 -> Some(that).
    pub fn since(&self) -> Option<u64> {
        let at = match self {
            Self::Decision(_, decision) => decision.at,
            Self::Review(_, review) => review.at,
            Self::Hold(_, block) | Self::Intent(_, block) => block.since,
            Self::Draft(draft) => draft.at,
            Self::Handoff(_, handoff) => handoff.at,
        };
        (at > 0).then_some(at)
    }

    /// What waits on it, nearest first, from the one wait graph
    /// ([`crate::nmk_block::waiting_on`]): a decision blocks what waits for its answer; a review
    /// or a hold on a change blocks what waits for that change to land; a drafted answer or
    /// verdict blocks what its decision or change blocks. Example: d42 with c2's landing held
    /// `--wait d42` and k11 on c11 `depend c2` -> [c2, c11]; a handoff -> [].
    pub fn blocks(&self, state: &NmkState) -> Vec<WaitTarget> {
        let target = match self {
            Self::Decision(id, _) => WaitTarget::Decision((*id).to_owned()),
            Self::Review(change, _) | Self::Hold(change, _) => {
                WaitTarget::Change((*change).to_owned())
            }
            Self::Draft(draft) => match &draft.action {
                crate::nmk_draft::Action::Answer { decision, .. } => {
                    WaitTarget::Decision(decision.clone())
                }
                crate::nmk_draft::Action::Review { change, .. } => {
                    WaitTarget::Change(change.clone())
                }
                _ => return Vec::new(),
            },
            // The held changes are its own body; nothing else waits on it.
            Self::Handoff(..) | Self::Intent(..) => return Vec::new(),
        };
        crate::nmk_block::waiting_on(state, &target)
    }

    /// The ID the user knows it by in a blocks line: the decision, the change of a review or
    /// hold, a draft's target. Example: Hold on c84 -> "c84"; an answer drafted for d3 -> "d3".
    fn name(&self) -> String {
        match self {
            Self::Review(change, _) | Self::Hold(change, _) => (*change).to_owned(),
            Self::Intent(anchor, _) => (*anchor).to_owned(),
            Self::Draft(draft) => draft.action.target().to_owned(),
            _ => self.id(),
        }
    }

    /// The change it is about, if any. Example: a hold on c84 -> Some("c84"); a request -> None.
    pub fn change(&self) -> Option<&'a str> {
        let change = match self {
            Self::Decision(_, decision) => decision.change_id.as_str(),
            Self::Review(change, _) | Self::Hold(change, _) => change,
            Self::Draft(draft) => match &draft.action {
                crate::nmk_draft::Action::Review { change, .. }
                | crate::nmk_draft::Action::Amend { change, .. } => change.as_str(),
                _ => "",
            },
            Self::Handoff(..) | Self::Intent(..) => "",
        };
        (!change.is_empty()).then_some(change)
    }

    /// The hold as (change, block ID), for its [Continue]. Example: Some(("c84", 7313)).
    pub fn hold(&self) -> Option<(&'a str, u64)> {
        match self {
            Self::Hold(change, block) => Some((change, block.id)),
            _ => None,
        }
    }

    /// One line in its original words, as the reply list, the hold list and `show` say it;
    /// `nodes` name the Ns a draft or handoff is about. Example: d1 -> "d1  <first line of the
    /// question>"; a hold -> "Blocked  c84 合入被挡：…"; a draft -> "回答 d3：…（m1 问：…）"; a
    /// handoff of step 导出按钮 -> "交接 导出按钮：<first line of the note>"; an intent item ->
    /// "阻塞  shop-web#p003 没有意图：c8、c11 在等".
    pub fn description(
        &self,
        language: AppLanguage,
        state: &NmkState,
        nodes: &[NmkRequirement],
    ) -> String {
        let body = self.body(state, nodes);
        match self {
            // Questions and drafts say what they are without a kind word.
            Self::Decision(..) | Self::Draft(_) => body,
            _ => format!("{}{body}", self.word(language)),
        }
    }

    /// The reply list's line: the kind word first, then the description without it.
    /// Example: d1 -> ("问题", " d1  <question>"); a hold -> ("阻塞", "  c84 合入被挡：…"); a
    /// draft -> ("待发出", " 回答 d3：…").
    pub fn reply_line(
        &self,
        language: AppLanguage,
        state: &NmkState,
        nodes: &[NmkRequirement],
    ) -> KindText {
        let body = self.body(state, nodes);
        KindText {
            kind: self.kind(),
            before: String::new(),
            word: self.word(language).to_owned(),
            after: match self {
                Self::Decision(..) | Self::Draft(_) => format!(" {body}"),
                _ => body,
            },
        }
    }

    /// The word naming its kind: a decision by what it is (question, report, request), a
    /// review, a hold, a draft, a handoff. Example: (Chinese) a `request` -> "请求"; a hold ->
    /// "阻塞"; a draft -> "待发出"; (English) a review -> "Review".
    pub fn word(&self, language: AppLanguage) -> &'static str {
        let source = match self {
            Self::Decision(_, decision) => match decision.kind {
                NmkDecisionKind::Question | NmkDecisionKind::LocalQuestion => "Question",
                NmkDecisionKind::Report => "Report",
                NmkDecisionKind::Request => "Request",
            },
            Self::Review(..) => "Review",
            Self::Draft(_) => "Pending",
            // A hold row says 「阻塞」, its list heading 「已阻塞」 ("Blocked" in i18n).
            Self::Hold(..) | Self::Intent(..) => {
                return match language {
                    AppLanguage::English => "Blocked",
                    AppLanguage::Chinese => "阻塞",
                    AppLanguage::Japanese => "ブロック",
                };
            }
            Self::Handoff(..) => {
                return match language {
                    AppLanguage::English => "Handoff",
                    AppLanguage::Chinese => "交接",
                    AppLanguage::Japanese => "引き継ぎ",
                };
            }
        };
        crate::i18n::text(language, source)
    }

    /// The description after its kind word; the whole description for a decision or draft.
    /// Example: d1 -> "d1  <question>"; a hold -> "  c84 合入被挡：…"; a review -> "  c4/1  …";
    /// a handoff -> " 导出按钮：<note>".
    fn body(&self, state: &NmkState, nodes: &[NmkRequirement]) -> String {
        match self {
            // A stale amend is marked 「已过时」 (O-48).
            Self::Draft(draft) => draft.headline(state, nodes),
            Self::Hold(id, block) => format!("  {}", block.label(id, state)),
            Self::Intent(anchor, _) => {
                format!("  {}", crate::nmk_digest::intent_line(state, anchor))
            }
            Self::Decision(id, decision) => {
                let first_line = decision.question.lines().next().unwrap_or_default();
                format!("{id}  {first_line}")
            }
            Self::Review(id, review) => {
                let first_line = review.summary.lines().next().unwrap_or_default();
                format!("  {id}/{}  {first_line}", review.round)
            }
            Self::Handoff(n, handoff) => {
                let node = nodes
                    .iter()
                    .find(|node| node.id == *n)
                    .map_or(*n, |node| node.label.as_str());
                let first_line = handoff.text.trim().lines().next().unwrap_or_default();
                format!(" {node}：{first_line}")
            }
        }
    }

    /// The message the N reads about it, the same text online and in its startup backlog so
    /// it arrives once (same hash); None for a draft (the user sends it) and for the N's own
    /// question (it asked it). Example: Review("c4") -> Some("delivery c4 round 1 from m1 …").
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
            Self::Draft(_) => None,
            Self::Handoff(_, handoff) => Some(crate::nmk_digest::handoff_entry(handoff)),
        }
    }

    /// Its hover line: the description, how long it has waited and the whole blocks list.
    /// Example: d42 asked 3 minutes ago, blocking c2 and c11 -> "d42  <question> · 已等 3 分钟 ·
    /// d42 → 挡住 c2、c11".
    fn tip(&self, language: AppLanguage, now: u64, tab: &ReplyTab<'_>) -> String {
        let mut line = self.description(language, tab.state, tab.requirements);
        if let Some(since) = self.since() {
            line.push_str(" · ");
            line.push_str(&waited_text(language, since, now));
        }
        let blocks = self.blocks(tab.state);
        if !blocks.is_empty() {
            line.push_str(" · ");
            line.push_str(&blocks_text(language, &self.name(), &blocks, usize::MAX));
        }
        line
    }
}

/// How long something has waited, compact: under a minute, minutes, hours below two days,
/// then days. Example: (Chinese, 10 h ago) -> "已等 10 小时"; (English, 3 min ago) -> "waited
/// 3 min"; a time after `now` reads as under a minute.
pub fn waited_text(language: AppLanguage, since: u64, now: u64) -> String {
    let minutes = now.saturating_sub(since) / 60_000;
    let (source, count) = match minutes {
        0 => ("<1 min", 1),
        1..60 => ("{n} min", minutes),
        60..2880 => ("{n} h", minutes / 60),
        _ => ("{n} d", minutes / 1440),
    };
    let age = crate::i18n::text_with_arg(language, source, "{n}", count.to_string());
    crate::i18n::text_with_arg(language, "waited {age}", "{age}", age)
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

/// One tab per source N, e.g. two open questions and one review produce a count of three.
pub struct ReplyTab<'a> {
    /// Workflow node that owns the reply.
    pub requirement: &'a NmkRequirement,
    /// Labels from its repository down to it, e.g. ["a", "p", "t", "s"]; empty for the
    /// workspace N, whose title is its tree title.
    ancestry: Vec<&'a str>,
    /// The first actionable item in the current ordering.
    first: AwaitingItem<'a>,
    /// Total actionable items belonging to this N.
    pub count: usize,
    /// When the oldest of them started to wait (Unix ms), None when no item knows its time.
    oldest: Option<u64>,
    /// The ledger the items are read from (a block's label reads what is done).
    state: &'a NmkState,
    /// The workflow's nodes, naming the Ns a draft is about.
    requirements: &'a [NmkRequirement],
}

/// Return actionable tabs in workflow order. Example: d9 is shown before d10 for the same N.
pub fn pending_tabs<'a>(
    state: &'a NmkState,
    requirements: &'a [NmkRequirement],
) -> Vec<ReplyTab<'a>> {
    let mut pending: BTreeMap<&str, (AwaitingItem<'a>, usize, Option<u64>)> = BTreeMap::new();
    for (source, item) in awaiting_user(state) {
        let (first, count, oldest) = pending.entry(source).or_insert((item, 0, None));
        *count += 1;
        if item.order() < first.order() {
            *first = item;
        }
        *oldest = match (*oldest, item.since()) {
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
    requirements
        .iter()
        .filter_map(|requirement| {
            let (first, count, oldest) = pending.remove(requirement.id.as_str())?;
            Some(ReplyTab {
                requirement,
                ancestry: ancestry(requirement, &by_id),
                first,
                count,
                oldest,
                state,
                requirements,
            })
        })
        .collect()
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
    while let Some(current) =
        node.filter(|current| current.kind != crate::data::WorkflowAgentTargetKind::Workspace)
    {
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
        .map(|tab| crate::nmk_canvas::workspace_title(language, &tab.requirement.label))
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

/// Check a selected N before forwarding input, e.g. the final answer removes keyboard ownership.
pub fn has_pending(state: &NmkState, id: &str) -> bool {
    awaiting_user(state).any(|(source, _)| source == id)
}

/// Ns with an item awaiting the user that needs the N's analysis: every item but drafts (the
/// N's own replies waiting for `done`), so a handed-over N is started to prepare. Example: n-a
/// with d3 pending, n-b with only a draft, n-c with only `block --wait c2` -> {"n-a"}; n-c with
/// a `block --user` -> {"n-a", "n-c"}; n-d with a handoff -> n-d too.
pub fn awaiting_analysis(state: &NmkState) -> BTreeSet<&str> {
    awaiting_user(state)
        .filter(|(_, item)| item.kind() != AwaitingKind::Draft)
        .map(|(source, _)| source)
        .collect()
}

impl ReplyTab<'_> {
    /// The kind of the item shown first, e.g. a handoff -> AwaitingKind::Handoff.
    pub fn first_kind(&self) -> AwaitingKind {
        self.first.kind()
    }

    /// The hold shown first, for a [Continue] on the row, e.g. Some(("c84", 7313)).
    pub fn block(&self) -> Option<(&str, u64)> {
        self.first.hold()
    }

    /// Describe the current item in its original words, e.g. d1 and its question.
    pub fn description(&self, language: AppLanguage) -> String {
        self.first
            .description(language, self.state, self.requirements)
    }

    /// The current item's reply-list line, kind word first ([`AwaitingItem::reply_line`]).
    /// Example: d1 -> ("问题", " d1  <question>").
    pub fn line(&self, language: AppLanguage) -> KindText {
        self.first
            .reply_line(language, self.state, self.requirements)
    }

    /// How long its oldest item has waited at `now` (Unix ms). Example: a question from 10
    /// hours ago and a review from 3 minutes ago -> Some("已等 10 小时").
    pub fn waited(&self, language: AppLanguage, now: u64) -> Option<String> {
        self.oldest.map(|since| waited_text(language, since, now))
    }

    /// The row's blocks segment: the first item in reply order that something waits on, with
    /// `shown` of those IDs ([`blocks_text`]); None when nothing waits on any item. Example: d42
    /// blocking c2, c11, c13 and c12, 2 -> Some("d42 → 挡住 c2、c11 等 4 项").
    pub fn blocks(&self, language: AppLanguage, shown: usize) -> Option<String> {
        awaiting_user_of(self.state, &self.requirement.id)
            .iter()
            .find_map(|item| {
                let blocks = item.blocks(self.state);
                (!blocks.is_empty()).then(|| blocks_text(language, &item.name(), &blocks, shown))
            })
    }

    /// The row's hover text: every item of the N in reply order, each with how long it has
    /// waited and everything that waits on it. Example: ["d42  <question> · 已等 3 分钟 · d42 →
    /// 挡住 c2、c11、c13、c12", "Review  c4/1  … · 已等 1 小时"].
    pub fn tip(&self, language: AppLanguage, now: u64) -> Vec<String> {
        awaiting_user_of(self.state, &self.requirement.id)
            .iter()
            .map(|item| item.tip(language, now, self))
            .collect()
    }
}

/// The holds an N lists above its terminal, each with [Continue]: exactly the hold items of
/// [`awaiting_user_of`]. Example: n-a with a `--user` hold on c5 and `block --wait c2` on c6
/// -> [("c5", hold)].
pub fn holds_of<'a>(state: &'a NmkState, n: &str) -> Vec<(&'a str, &'a NmkBlock)> {
    awaiting_user_of(state, n)
        .into_iter()
        .filter_map(|item| match item {
            AwaitingItem::Hold(change, block) => Some((change, block)),
            _ => None,
        })
        .collect()
}

/// The heading of an N's hold list for `count` items, singular for one (O-72): [Continue] or
/// `done` retries them. Example: (English, 1) -> "Blocked · Continue or type done to retry 1
/// item"; (Chinese, 2) -> "已阻塞 · 点继续或输入 done 重试 2 项", word "已阻塞".
pub fn holds_heading(count: usize, language: AppLanguage) -> KindText {
    let template = if count == 1 {
        "{kind} · Continue or type done to retry {count} item"
    } else {
        "{kind} · Continue or type done to retry {count} items"
    };
    KindText::fill(AwaitingKind::Hold, language, template, "Blocked", count)
}

/// The heading of an N's pending (draft) list for `count` items, singular for one (O-72); the
/// list below it is in the order `done` runs them.
/// Example: (English, 1) -> "Pending · type done to send 1 item"; (Chinese, 3) -> "待发出 · 输入
/// done 按此顺序执行 3 项", word "待发出".
pub fn pending_heading(count: usize, language: AppLanguage) -> KindText {
    let template = if count == 1 {
        "{kind} · type done to send {count} item"
    } else {
        "{kind} · type done to send {count} items in this order"
    };
    KindText::fill(AwaitingKind::Draft, language, template, "Pending", count)
}

/// The short note on an N pane's title row while the N has `count` drafts, visible even when
/// the list above its terminal is cut. Example: (Chinese, 2) -> "待发出 2 项 · 输入 done";
/// (English, 2) -> "2 pending · type done", word "pending".
pub fn pending_hint(count: usize, language: AppLanguage) -> KindText {
    KindText::fill(
        AwaitingKind::Draft,
        language,
        "{count} {kind} · type done",
        "pending",
        count,
    )
}

/// Block items of a workspace, for its rail entry, e.g. two held landings -> 2.
pub fn block_count(state: &NmkState) -> usize {
    state.blocks().count()
}
