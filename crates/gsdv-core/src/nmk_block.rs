//! Generic block items: gsdv does not interpret why something is held, it only records
//! which action of which change is held, the reason text, and redoes that action once when
//! the user continues (a click on [Continue] or `done` in the change's N).
//!
//! Sources: a landing refused by uncommitted edits or another checked-out branch, a Suite
//! run without valid evidence, M's `block`, a K that never connected after its launch. None
//! of them is released by itself, except the last once that K's session registers, and a hold
//! that names the change it waits for (`depend`, or M's `block` whose reason names one change)
//! once that change lands.
use serde::{Deserialize, Serialize};

/// The held action of a change; continuing redoes exactly this once.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockedAction {
    /// Squash the accepted change into the trunk, e.g. c84 refused by an edited src/a.rs.
    Land,
    /// The change's queued Suite run (gate or landing), e.g. the runner was unavailable.
    Suite,
    /// An agent's work on the change, held by its M with `block`, e.g. k3 on c84.
    Work {
        /// The held K, or the M itself, e.g. "k3".
        agent: String,
    },
    /// The K holding the change started but never connected (no `nmk connect` within the
    /// connect check), e.g. k3 waiting on a provider dialog; continuing restarts it once.
    Ready {
        /// The K that did not connect, e.g. "k3".
        agent: String,
    },
}

/// One block item on a change, shown in its N's pending list with [Continue].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkBlock {
    /// Stable identity for clicks and `done`; kept while the reason is updated, e.g. 7313.
    pub id: u64,
    /// What is held.
    pub action: BlockedAction,
    /// Why, in the words of whoever produced it, e.g. "uncommitted edits touch src/a.rs".
    pub reason: String,
    /// Unix milliseconds when it was first produced.
    pub since: u64,
    /// The change this hold waits for (`depend FIX`, O-25): when it lands gsdv continues the
    /// hold once by itself, e.g. Some("c7"); None for holds only the user releases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waits_for: Option<String>,
}

/// Keep at most one item per action, e.g. a second refusal of c84's landing updates the first.
pub trait Blocks {
    /// The item holding `action`, e.g. Land -> the landing item.
    fn held(&self, action: &BlockedAction) -> Option<&NmkBlock>;
    /// Add or update the item for `action`; true when it is new.
    /// Example: Land "src/a.rs" then Land "src/b.rs" -> true, then false with the new reason.
    fn hold(&mut self, action: BlockedAction, reason: &str, now: u64) -> bool;
    /// Remove the item for `action`; true when one was there.
    fn release(&mut self, action: &BlockedAction) -> bool;
}

impl Blocks for Vec<NmkBlock> {
    /// Find by action. Example: [Land] held(Suite) -> None.
    fn held(&self, action: &BlockedAction) -> Option<&NmkBlock> {
        self.iter().find(|block| &block.action == action)
    }

    /// Insert or refresh. Example: empty hold(Suite, "runner down") -> true.
    fn hold(&mut self, action: BlockedAction, reason: &str, now: u64) -> bool {
        if let Some(block) = self.iter_mut().find(|block| block.action == action) {
            block.reason = reason.to_owned();
            return false;
        }
        self.push(NmkBlock {
            // 52 bits stay exact in the web frontend's JSON numbers.
            id: rand::random::<u64>() >> 12,
            action,
            reason: reason.to_owned(),
            since: now,
            waits_for: None,
        });
        true
    }

    /// Drop by action. Example: [Land] release(Land) -> true, [] release(Land) -> false.
    fn release(&mut self, action: &BlockedAction) -> bool {
        let before = self.len();
        self.retain(|block| &block.action != action);
        before != self.len()
    }
}

/// The one change a free-text hold names as what it waits for, e.g. "等 c13 合入：deploy 配套"
/// on c11 -> Some("c13"). Words are split on anything but ASCII letters and digits, so "c13，"
/// and "(c13)" count; the held change itself and changes `waitable` rejects (unknown or already
/// landed) are skipped. Two or more candidates name no single change -> None (the user
/// releases it, as before).
pub fn named_change(reason: &str, held: &str, waitable: impl Fn(&str) -> bool) -> Option<String> {
    let mut named: Vec<&str> = reason
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|word| *word != held && waitable(word))
        .collect();
    named.sort_unstable();
    named.dedup();
    match named.as_slice() {
        [one] => Some((*one).to_owned()),
        _ => None,
    }
}

impl NmkBlock {
    /// One-line label for pending lists, e.g. "c84 合入被挡：uncommitted edits touch src/a.rs".
    pub fn label(&self, change: &str) -> String {
        let what = match &self.action {
            BlockedAction::Land => format!("{change} 合入被挡"),
            BlockedAction::Suite => format!("{change} Suite 被挡"),
            BlockedAction::Work { agent } => format!("{change} {agent} 的工作被挡"),
            BlockedAction::Ready { agent } => format!("{change} {agent} 未就绪"),
        };
        let reason = self.reason.lines().next().unwrap_or_default();
        format!("{what}：{reason}")
    }
}
