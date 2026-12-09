//! Pending NMK replies for the desktop and terminal workspaces.
use crate::data::AppLanguage;
use crate::nmk_block::NmkBlock;
use crate::nmk_model::{NmkDecision, NmkRequirement, NmkReview, NmkState};
use std::collections::BTreeMap;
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
        .chain(
            state
                .blocks()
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
            })
        })
        .collect()
}

/// Check a selected N before forwarding input, e.g. the final answer removes keyboard ownership.
pub fn has_pending(state: &NmkState, id: &str) -> bool {
    pending_items(state).any(|(source, _)| source == id)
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
                format!("{label}  {}", block.label(id))
            }
            ReplyItem::Decision(id, decision) => {
                let first_line = decision.question.lines().next().unwrap_or_default();
                format!("{id}  {first_line}")
            }
            ReplyItem::Review(id, review) => {
                let label = match language {
                    AppLanguage::English => "Review",
                    AppLanguage::Chinese => "待验收",
                    AppLanguage::Japanese => "検収待ち",
                };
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

/// Block items of a workspace, for its rail entry, e.g. two held landings -> 2.
pub fn block_count(state: &NmkState) -> usize {
    state.blocks().count()
}
