//! Pending NMK replies for the desktop and terminal workspaces.
use crate::data::AppLanguage;
use crate::nmk_block::NmkBlock;
use crate::nmk_model::{NmkDecision, NmkRequirement, NmkReview, NmkState};
use std::collections::{BTreeMap, BTreeSet};
/// An actionable reply in an N's inbox, e.g. a decision or an open review round.
#[derive(Clone, Copy)]
enum ReplyItem<'a> {
    /// A held action of a change, continued by the user, keyed by change ID.
    Block(&'a str, &'a NmkBlock),
    /// A question keyed by decision ID.
    Decision(&'a str, &'a NmkDecision),
    /// The current delivery keyed by change ID.
    Review(&'a str, &'a NmkReview),
    /// Keeps an N with queued amendments visible even without a separate reply.
    Drafts(&'a str),
}

impl<'a> ReplyItem<'a> {
    /// Keep questions first, then held work, and sort numeric IDs, e.g. d9 before d10.
    fn order(&self) -> (u8, usize, &'a str) {
        match self {
            Self::Block(id, _) => (1, id.len(), id),
            Self::Decision(id, _) => (0, id.len(), id),
            Self::Review(id, _) => (2, id.len(), id),
            Self::Drafts(id) => (3, id.len(), id),
        }
    }
}

/// One tab per source N, e.g. two open questions and one review produce a count of three.
pub struct ReplyTab<'a> {
    /// Workflow node that owns the reply.
    pub requirement: &'a NmkRequirement,
    /// The first actionable item in the current ordering.
    first: ReplyItem<'a>,
    /// Total actionable items belonging to this N.
    pub count: usize,
    /// The ledger the items are read from (a block's label reads what is done).
    state: &'a NmkState,
}

/// Read the current actionable entries, e.g. accepting or returning a review removes that round.
fn pending_items(state: &NmkState) -> impl Iterator<Item = (&str, ReplyItem<'_>)> {
    state
        .decisions
        .iter()
        .filter(|(_, decision)| state.decision_pending(decision))
        .map(|(id, decision)| {
            (
                decision.source_n.as_str(),
                ReplyItem::Decision(id, decision),
            )
        })
        .chain(state.changes.iter().filter_map(|(id, change)| {
            let review = change.pending_review()?;
            Some((change.source_n.as_str(), ReplyItem::Review(id, review)))
        }))
        // A hold that waits for changes or decisions goes on by itself: nothing for the user
        // (its K card and tree row still show the wait).
        .chain(
            state
                .blocks()
                .filter(|(_, _, block)| block.waits_for.is_empty())
                .map(|(id, change, block)| (change.source_n.as_str(), ReplyItem::Block(id, block))),
        )
        .chain(
            state
                .drafts
                .iter()
                .flat_map(|(id, rows)| rows.iter().map(|_| (id.as_str(), ReplyItem::Drafts(id)))),
        )
}

/// Return actionable tabs in workflow order. Example: d9 is shown before d10 for the same N.
pub fn pending_tabs<'a>(
    state: &'a NmkState,
    requirements: &'a [NmkRequirement],
) -> Vec<ReplyTab<'a>> {
    let mut pending = BTreeMap::new();
    for (source, item) in pending_items(state) {
        let (first, count) = pending.entry(source).or_insert((item, 0));
        *count += 1;
        if item.order() < first.order() {
            *first = item;
        }
    }
    if pending.is_empty() {
        return Vec::new();
    }
    requirements
        .iter()
        .filter_map(|requirement| {
            let (first, count) = pending.remove(requirement.id.as_str())?;
            Some(ReplyTab {
                requirement,
                first,
                count,
                state,
            })
        })
        .collect()
}

/// The first line of a reply tab, e.g. "zettos-task / … / 解析配置" for a step whose name
/// another pending N in `thumb-assets` shares.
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
/// like editor tabs, over all current tabs (not just a visible page). Example: "a / p / t / s"
/// and "b / p / t / s" -> "a / … / s" and "b / … / s"; a lone "a / p / t / x" -> "x"; the
/// workspace N -> its label.
pub fn short_titles(tabs: &[ReplyTab<'_>]) -> Vec<ShortTitle> {
    let paths: Vec<Vec<&str>> = tabs
        .iter()
        .map(|tab| title_segments(tab.requirement))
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

/// Path segments a title is made of, e.g. "a / p / t" -> ["a", "p", "t"]; the workspace N is
/// its label alone (its path is the scope word "workspace").
fn title_segments(requirement: &NmkRequirement) -> Vec<&str> {
    if requirement.kind == crate::data::WorkflowAgentTargetKind::Workspace
        && !requirement.label.is_empty()
    {
        return vec![requirement.label.as_str()];
    }
    requirement.path.split(" / ").collect()
}

/// Check a selected N before forwarding input, e.g. the final answer removes keyboard ownership.
pub fn has_pending(state: &NmkState, id: &str) -> bool {
    pending_items(state).any(|(source, _)| source == id)
}

/// Ns with an item awaiting the user that needs the N's analysis: a pending decision, a
/// delivery to review or a block item the user releases. Drafts (the N's own replies waiting
/// for `done`) and holds that wait for changes or decisions (they go on by themselves) do not
/// count. Example: n-a with d3 pending, n-b with only a draft, n-c with only `block --wait c2`
/// -> {"n-a"}; n-c with a `block --user` -> {"n-a", "n-c"}.
pub fn awaiting_analysis(state: &NmkState) -> BTreeSet<&str> {
    pending_items(state)
        .filter(|(_, item)| !matches!(item, ReplyItem::Drafts(_)))
        .map(|(source, _)| source)
        .collect()
}

impl ReplyTab<'_> {
    /// The block item shown first, for a [Continue] on the row, e.g. Some(("c84", 7313)).
    pub fn block(&self) -> Option<(&str, u64)> {
        match self.first {
            ReplyItem::Block(change, block) => Some((change, block.id)),
            _ => None,
        }
    }

    /// Describe the current item in its original words, e.g. d1 and its question.
    pub fn description(&self, language: AppLanguage) -> String {
        match &self.first {
            ReplyItem::Drafts(_) => String::new(),
            ReplyItem::Block(id, block) => {
                let label = match language {
                    AppLanguage::English => "Blocked",
                    AppLanguage::Chinese => "阻塞",
                    AppLanguage::Japanese => "ブロック",
                };
                format!("{label}  {}", block.label(id, self.state))
            }
            ReplyItem::Decision(id, decision) => {
                let first_line = decision.question.lines().next().unwrap_or_default();
                format!("{id}  {first_line}")
            }
            ReplyItem::Review(id, review) => {
                let label = crate::i18n::text(language, "Review");
                let first_line = review.summary.lines().next().unwrap_or_default();
                format!("{label}  {id}/{}  {first_line}", review.round)
            }
        }
    }
}

/// Block items an N continues, e.g. "n-…-marjie" -> [("c84", landing item)].
pub fn blocks_for<'a>(state: &'a NmkState, id: &str) -> Vec<(&'a str, &'a NmkBlock)> {
    state
        .blocks()
        .filter(|(_, change, _)| change.source_n == id)
        .map(|(change, _, block)| (change, block))
        .collect()
}

/// What the heading of an N's block list says, by what its items wait for: `done` and
/// [Continue] retry an item that waits for nothing, while one that waits for a decision or a
/// change (`waits_for`) continues by itself when that is done (orbit round 7 leftover).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlocksHeading {
    /// No item waits: Continue or `done` retries them.
    Retry,
    /// Every item waits for a decision or a change: they continue by themselves.
    Waiting,
    /// Some wait, some do not.
    Mixed,
}

impl BlocksHeading {
    /// The heading for these items. Example: [c37 等 c36, c39 等 d37] -> Waiting.
    pub fn of(blocks: &[(&str, &NmkBlock)]) -> Self {
        let waiting = blocks
            .iter()
            .filter(|(_, block)| !block.waits_for.is_empty())
            .count();
        match waiting {
            0 => Self::Retry,
            all if all == blocks.len() => Self::Waiting,
            _ => Self::Mixed,
        }
    }

    /// The i18n source text for `count` items, with `{count}` for the number; one item reads
    /// in the singular (O-72: 「1 items wait…」). A mixed list has at least two items.
    /// Example: (Waiting, 2) -> "Blocked · {count} items wait and continue by themselves when
    /// what they wait for is done"; (Waiting, 1) -> "Blocked · {count} item waits and continues
    /// by itself when what it waits for is done".
    pub fn source(self, count: usize) -> &'static str {
        match (self, count == 1) {
            (Self::Retry, false) => "Blocked · Continue or type done to retry {count} items",
            (Self::Retry, true) => "Blocked · Continue or type done to retry {count} item",
            (Self::Waiting, false) => {
                "Blocked · {count} items wait and continue by themselves when what they wait for is done"
            }
            (Self::Waiting, true) => {
                "Blocked · {count} item waits and continues by itself when what it waits for is done"
            }
            (Self::Mixed, _) => {
                "Blocked · {count} items: Continue or type done retries those not waiting; waiting ones continue by themselves"
            }
        }
    }

    /// The heading in `language` for these items.
    /// Example: (Chinese, two waiting items) -> "已阻塞 · 2 项在等待，等的事完成时自动放行".
    pub fn text(blocks: &[(&str, &NmkBlock)], language: AppLanguage) -> String {
        crate::i18n::text_with_arg(
            language,
            Self::of(blocks).source(blocks.len()),
            "{count}",
            blocks.len().to_string(),
        )
    }
}

/// The heading of an N's pending (draft) list for `count` items, singular for one (O-72).
/// Example: (English, 1) -> "Pending · type done to send 1 item"; (Chinese, 3) -> "待发出 · 输入
/// done 发出 3 项".
pub fn pending_heading(count: usize, language: AppLanguage) -> String {
    let source = if count == 1 {
        "Pending · type done to send {count} item"
    } else {
        "Pending · type done to send {count} items"
    };
    crate::i18n::text_with_arg(language, source, "{count}", count.to_string())
}

/// Block items of a workspace, for its rail entry, e.g. two held landings -> 2.
pub fn block_count(state: &NmkState) -> usize {
    state.blocks().count()
}
