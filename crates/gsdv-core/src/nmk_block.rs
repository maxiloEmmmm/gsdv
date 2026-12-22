//! Generic block items: gsdv does not interpret why something is held, it only records which
//! action of which change is held, the reason text and what it waits for, and redoes that
//! action once when it is continued (`gsdv nmk continue CHANGE`) or everything it waits for is
//! done. The reason is text for people; gsdv never reads IDs out of it.
use serde::{Deserialize, Serialize};

/// Start of a landing hold's reason when prerequisites are not done; gsdv tries such holds again
/// each time the documents are loaded.
pub const PREREQ_PREFIX: &str = "前置未完成：";

/// The held action of a change; continuing redoes exactly this once, e.g. `Land`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockedAction {
    /// Squash the accepted change into its target, e.g. c84 refused by an edited src/a.rs.
    Land,
    /// Its K's work, whoever the K is now: `result` is refused. Held by its M with `block` or by
    /// its K with `depend`.
    Work,
    /// Building its worktree, which failed: its K has nowhere to work.
    Worktree,
}

/// One block item on a change, e.g. {id: 7313, Land, "uncommitted edits touch src/a.rs"}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkBlock {
    /// Stable identity; kept while the reason is updated, e.g. 7313.
    pub id: u64,
    /// What is held.
    pub action: BlockedAction,
    /// Why, in the words of whoever produced it, e.g. "uncommitted edits touch src/a.rs";
    /// empty for a K's `depend` (its targets say it all).
    pub reason: String,
    /// Unix milliseconds when it was first produced.
    pub since: u64,
    /// Every target this hold was given; it never shrinks while the hold lives. Which are
    /// done is read from the ledger, e.g. [Change("c11"), Question("d24")]; empty for holds
    /// only a `continue` releases.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waits_for: Vec<WaitTarget>,
}

/// What a hold waits for: a change to land or a question to be settled. The ledger writes
/// `{"change":"c7"}` / `{"question":"d24"}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitTarget {
    /// A change; done when it lands, e.g. Change("c7").
    Change(String),
    /// A question for the user; done once it is answered or withdrawn, e.g. Question("d24").
    Question(String),
}

impl WaitTarget {
    /// The ledger ID it names, for replies. Example: Question("d24") -> "d24".
    pub fn id(&self) -> &str {
        match self {
            Self::Change(id) | Self::Question(id) => id,
        }
    }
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
    /// Find by action. Example: [Land] held(Work) -> None.
    fn held(&self, action: &BlockedAction) -> Option<&NmkBlock> {
        self.iter().find(|block| &block.action == action)
    }

    /// Insert or refresh. Example: empty hold(Land, "src/a.rs edited") -> true.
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
            waits_for: Vec::new(),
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
