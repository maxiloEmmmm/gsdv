//! The terminal state of a cancelled change: not landed, not deleted, its history, branch and
//! commits kept ([`crate::nmk_ledger::Change::cancelled`]).
use serde::{Deserialize, Serialize};

/// The terminal state of a cancelled change, e.g. {reason: "需求取消", at: 1765…, by: "c-main"}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkCancel {
    /// Why, in the user's words, e.g. "需求取消".
    pub reason: String,
    /// Unix milliseconds when it was cancelled.
    pub at: u64,
    /// The agent that cancelled it, e.g. "c-main" or "n1".
    pub by: String,
}
