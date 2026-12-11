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
        /// Plan it was drafted against, e.g. 2 for `amend c20` while c20 was at plan 2.
        plan: u64,
        /// Deliveries (review rounds) the change had when it was drafted; a later delivery
        /// makes it stale (O-48). Older drafts read 0, so any delivery marks them stale.
        #[serde(default)]
        deliveries: u64,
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
    /// The label shown in the pending list, marked when it is stale (O-48).
    /// Example: stale `amend c20` from plan 2 -> "已过时（起草于 plan 2）修订 c20：…".
    pub fn shown_label(&self, state: &crate::nmk_model::NmkState) -> String {
        match self.action.stale_plan(state) {
            Some(plan) => format!("已过时（起草于 plan {plan}）{}", self.action.label()),
            None => self.action.label(),
        }
    }
}

/// What a draft decides about; a newer draft for the same key replaces the older one.
/// Example: two returns of c84 round 1 -> one key, the later wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key<'a> {
    /// One review round of a change.
    Review(&'a str, u64),
    /// The requirements of a change.
    Amend(&'a str),
    /// One decision.
    Answer(&'a str),
}

impl Action {
    /// Key used to replace an earlier draft for the same target.
    pub fn key(&self) -> Key<'_> {
        match self {
            Self::Review { change, round, .. } => Key::Review(change, *round),
            Self::Amend { change, .. } => Key::Amend(change),
            Self::Answer { decision, .. } => Key::Answer(decision),
        }
    }

    /// The change or decision ID the user names to discard it, e.g. `discard c84`.
    pub fn target(&self) -> &str {
        match self {
            Self::Review { change, .. } | Self::Amend { change, .. } => change,
            Self::Answer { decision, .. } => decision,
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

    /// The plan an amend was drafted at, once a delivery arrived or the plan moved on since
    /// (O-48); None for a current amend and for other actions.
    /// Example: `amend c20` drafted at plan 2 before c20's round 3 arrived -> Some(2).
    pub fn stale_plan(&self, state: &crate::nmk_model::NmkState) -> Option<u64> {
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
            // A later plan or delivery only makes it stale (O-48): it is the user's text, so
            // it stays until the user sends or discards it; `done` applies it to the then
            // current plan.
            Self::Amend { change, text, .. } => {
                let change = state.changes.get(change).ok_or("Unknown change")?;
                if change.source_n != actor || change.accepted() || text.trim().is_empty() {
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
            }
        }
        Ok(())
    }
}
