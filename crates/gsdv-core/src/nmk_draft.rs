//! Durable N decisions queued while awaiting confirmation.
use serde::{Deserialize, Serialize};

/// One queued N decision; the identifier distinguishes later replacements.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Draft {
    /// Generation of this exact draft.
    pub id: u64,
    /// Command to execute after confirmation.
    pub action: Action,
}

/// An action awaiting the user's confirmation.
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
        /// Plan being revised.
        plan: u64,
        /// Amendment text.
        text: String,
    },
    /// Answer an open decision.
    Answer {
        /// Decision ID.
        decision: String,
        /// Answer text.
        text: String,
    },
}

impl Draft {
    /// Identify this draft generation from its rendered row.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The exact pending text for reply surfaces, e.g. a return with feedback.
    pub fn label(&self) -> String {
        self.action.label()
    }
}

/// What a draft decides about; a newer draft with the same key replaces the older one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftKey<'a> {
    /// A verdict on one review round, e.g. ("c84", 2).
    Review(&'a str, u64),
    /// Revised requirements of an open change, e.g. "c84".
    Amend(&'a str),
    /// The answer to a decision, e.g. "d3".
    Answer(&'a str),
}

impl<'a> DraftKey<'a> {
    /// The change or decision ID the user names in `discard`, e.g. Review("c84", 2) -> "c84".
    pub fn target(self) -> &'a str {
        match self {
            Self::Review(id, _) | Self::Amend(id) | Self::Answer(id) => id,
        }
    }
}

impl Action {
    /// Key used to replace an earlier draft for the same target, e.g. Amend c84 -> Amend("c84").
    pub fn key(&self) -> DraftKey<'_> {
        match self {
            Self::Review { change, round, .. } => DraftKey::Review(change, *round),
            Self::Amend { change, .. } => DraftKey::Amend(change),
            Self::Answer { decision, .. } => DraftKey::Answer(decision),
        }
    }

    /// Display the exact decision, e.g. `退回 c84 第 1 轮：修正冲突`.
    pub fn label(&self) -> String {
        match self {
            Self::Review {
                change,
                round,
                feedback: None,
            } => format!("通过 {change} 第 {round} 轮"),
            Self::Review {
                change,
                round,
                feedback: Some(text),
            } => format!("退回 {change} 第 {round} 轮：{text}"),
            Self::Amend { change, text, .. } => format!("修订 {change}：{text}"),
            Self::Answer { decision, text } => format!("回答 {decision}：{text}"),
        }
    }

    /// Refuse a stale or unauthorized decision before storing or executing it.
    pub fn validate(&self, state: &crate::nmk_model::NmkState, actor: &str) -> Result<(), String> {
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
            Self::Amend { change, plan, text } => {
                let change = state.changes.get(change).ok_or("Unknown change")?;
                if change.source_n != actor
                    || change.accepted()
                    || change.plan_round() != *plan
                    || text.trim().is_empty()
                {
                    return Err("Amend requires your open change and its current plan".into());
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
            }
        }
        Ok(())
    }
}
