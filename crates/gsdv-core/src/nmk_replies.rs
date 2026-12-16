//! What awaits the user for each N: the one definition ([`awaiting_user`]) that the reply list,
//! the N's `show` (`awaiting_user`), its startup backlog, the prepare pump, `done`, the hold
//! list above its terminal and the tree's badges all derive from.
use crate::data::AppLanguage;
use crate::nmk_block::NmkBlock;
use crate::nmk_draft::Draft;
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::{NmkDecision, NmkRequirement, NmkReview, NmkState};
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
}

/// Every item awaiting the user, as (source N, item), in ledger order. Holds that wait for
/// changes or decisions go on by themselves and are not here (their K card and tree row show
/// the wait); neither is a decision whose N waits for something before the user can answer it
/// (`depend … --decision`) until all of that is done. Example: d3 to n-a, a `--user` hold on
/// n-b's c5, `block --wait c2` on n-c's c6, d4 to n-a waiting for d5 -> [("n-a", d3), ("n-b",
/// c5 hold)].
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
                .filter(|(_, _, block)| block.waits_for.is_empty())
                .map(|(id, change, block)| {
                    (change.source_n.as_str(), AwaitingItem::Hold(id, block))
                }),
        )
        .chain(state.drafts.keys().flat_map(|id| {
            drafts_of(state, id)
                .into_iter()
                .map(|draft| (id.as_str(), AwaitingItem::Draft(draft)))
        }))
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

/// The items awaiting the user in N `n`, in reply order (questions, holds, reviews, then drafts
/// in the order `done` runs them; numeric IDs in order). Example: n-a with d10, d9 and review
/// c4 -> [d9, d10, c4].
pub fn awaiting_user_of<'a>(state: &'a NmkState, n: &str) -> Vec<AwaitingItem<'a>> {
    let mut items: Vec<AwaitingItem<'a>> = awaiting_user(state)
        .filter(|(source, _)| *source == n)
        .map(|(_, item)| item)
        .collect();
    items.sort_by_key(AwaitingItem::order);
    items
}

impl<'a> AwaitingItem<'a> {
    /// Questions first, then holds, reviews and drafts; numeric IDs in order, e.g. d9 before
    /// d10; drafts all sort alike, so a stable sort keeps their `done` order.
    /// Example: Hold on c84 -> (1, 3, "c84"); any draft -> (3, 0, "").
    fn order(&self) -> (u8, usize, String) {
        let rank = match self {
            Self::Decision(..) => 0,
            Self::Hold(..) => 1,
            Self::Review(..) => 2,
            Self::Draft(_) => 3,
        };
        // A hold sorts by its change, so holds read in change order.
        let key = match self {
            Self::Hold(change, _) => (*change).to_owned(),
            Self::Draft(_) => String::new(),
            _ => self.id(),
        };
        (rank, key.len(), key)
    }

    /// Its kind. Example: Hold(..) -> AwaitingKind::Hold.
    pub fn kind(&self) -> AwaitingKind {
        match self {
            Self::Decision(..) => AwaitingKind::Decision,
            Self::Review(..) => AwaitingKind::Review,
            Self::Hold(..) => AwaitingKind::Hold,
            Self::Draft(_) => AwaitingKind::Draft,
        }
    }

    /// Its ID: the decision ID, the reviewed change, the hold's or the draft's number.
    /// Example: Decision("d3") -> "d3"; Review("c4") -> "c4"; hold 7313 -> "7313".
    pub fn id(&self) -> String {
        match self {
            Self::Decision(id, _) => (*id).to_owned(),
            Self::Review(change, _) => (*change).to_owned(),
            Self::Hold(_, block) => block.id.to_string(),
            Self::Draft(draft) => draft.id.to_string(),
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
    /// `nodes` name the Ns a draft is about. Example: d1 -> "d1  <first line of the question>";
    /// a hold -> "Blocked  c84 合入被挡：…"; a draft -> "回答 d3：…（m1 问：…）".
    pub fn description(
        &self,
        language: AppLanguage,
        state: &NmkState,
        nodes: &[NmkRequirement],
    ) -> String {
        match self {
            // A stale amend is marked 「已过时」 (O-48).
            Self::Draft(draft) => draft.headline(state, nodes),
            Self::Hold(id, block) => {
                let label = match language {
                    AppLanguage::English => "Blocked",
                    AppLanguage::Chinese => "阻塞",
                    AppLanguage::Japanese => "ブロック",
                };
                format!("{label}  {}", block.label(id, state))
            }
            Self::Decision(id, decision) => {
                let first_line = decision.question.lines().next().unwrap_or_default();
                format!("{id}  {first_line}")
            }
            Self::Review(id, review) => {
                let label = crate::i18n::text(language, "Review");
                let first_line = review.summary.lines().next().unwrap_or_default();
                format!("{label}  {id}/{}  {first_line}", review.round)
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
            Self::Draft(_) => None,
        }
    }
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
    let mut pending: BTreeMap<&str, (AwaitingItem<'a>, usize)> = BTreeMap::new();
    for (source, item) in awaiting_user(state) {
        let (first, count) = pending.entry(source).or_insert((item, 0));
        *count += 1;
        if item.order() < first.order() {
            *first = item;
        }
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
            let (first, count) = pending.remove(requirement.id.as_str())?;
            Some(ReplyTab {
                requirement,
                ancestry: ancestry(requirement, &by_id),
                first,
                count,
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
/// N's own replies waiting for `done`). Example: n-a with d3 pending, n-b with only a draft,
/// n-c with only `block --wait c2` -> {"n-a"}; n-c with a `block --user` -> {"n-a", "n-c"}.
pub fn awaiting_analysis(state: &NmkState) -> BTreeSet<&str> {
    awaiting_user(state)
        .filter(|(_, item)| item.kind() != AwaitingKind::Draft)
        .map(|(source, _)| source)
        .collect()
}

impl ReplyTab<'_> {
    /// The hold shown first, for a [Continue] on the row, e.g. Some(("c84", 7313)).
    pub fn block(&self) -> Option<(&str, u64)> {
        self.first.hold()
    }

    /// Describe the current item in its original words, e.g. d1 and its question.
    pub fn description(&self, language: AppLanguage) -> String {
        self.first
            .description(language, self.state, self.requirements)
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
/// item"; (Chinese, 2) -> "已阻塞 · 点继续或输入 done 重试 2 项".
pub fn holds_heading(count: usize, language: AppLanguage) -> String {
    let source = if count == 1 {
        "Blocked · Continue or type done to retry {count} item"
    } else {
        "Blocked · Continue or type done to retry {count} items"
    };
    crate::i18n::text_with_arg(language, source, "{count}", count.to_string())
}

/// The heading of an N's pending (draft) list for `count` items, singular for one (O-72); the
/// list below it is in the order `done` runs them.
/// Example: (English, 1) -> "Pending · type done to send 1 item"; (Chinese, 3) -> "待发出 · 输入
/// done 按此顺序执行 3 项".
pub fn pending_heading(count: usize, language: AppLanguage) -> String {
    let source = if count == 1 {
        "Pending · type done to send {count} item"
    } else {
        "Pending · type done to send {count} items in this order"
    };
    crate::i18n::text_with_arg(language, source, "{count}", count.to_string())
}

/// The short note on an N pane's title row while the N has `count` drafts, visible even when
/// the list above its terminal is cut. Example: (Chinese, 2) -> "待发出 2 项 · 输入 done".
pub fn pending_hint(count: usize, language: AppLanguage) -> String {
    crate::i18n::text_with_arg(
        language,
        "{count} pending · type done",
        "{count}",
        count.to_string(),
    )
}

/// Block items of a workspace, for its rail entry, e.g. two held landings -> 2.
pub fn block_count(state: &NmkState) -> usize {
    state.blocks().count()
}
