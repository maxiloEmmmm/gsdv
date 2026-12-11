//! Generic block items: gsdv does not interpret why something is held, it only records
//! which action of which change is held, the reason text, and redoes that action once when
//! the user continues (a click on [Continue] or `done` in the change's N).
//!
//! Sources: a landing refused by uncommitted edits or another checked-out branch, a Suite
//! run without valid evidence, M's `block`, a K that never connected after its launch. None
//! of them is released by itself, except the last once that K's session registers, and a hold
//! that names what it waits for (`depend`, or M's `block` whose reason names one change or one
//! decision): once that change lands, or that decision is answered or withdrawn (O-53).
use serde::{Deserialize, Deserializer, Serialize};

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
    /// What this hold waits for (`depend`, O-25 / O-53): when that change lands, or that
    /// decision is answered or withdrawn, gsdv continues the hold once by itself, e.g.
    /// Some(Change("c7")), Some(Decision("d24")); None for holds only the user releases.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "wait_target"
    )]
    pub waits_for: Option<WaitTarget>,
}

/// What a hold waits for: a change to land or a decision to be settled (O-53). The ledger
/// writes `{"change":"c7"}` / `{"decision":"d24"}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitTarget {
    /// A change; the hold is continued when it lands, e.g. Change("c7").
    Change(String),
    /// A decision of an N; the hold is continued with its answer once the user sent it, or
    /// with the reason once it is withdrawn, e.g. Decision("d24").
    Decision(String),
}

impl WaitTarget {
    /// The ledger ID it names, for cards and messages. Example: Decision("d24") -> "d24".
    pub fn id(&self) -> &str {
        match self {
            Self::Change(id) | Self::Decision(id) => id,
        }
    }
}

/// Read `waits_for`: the tagged form, or a plain change ID from ledgers before O-53.
/// Example: `"c7"` -> Some(Change("c7")); `{"decision":"d24"}` -> Some(Decision("d24")).
fn wait_target<'de, D: Deserializer<'de>>(reader: D) -> Result<Option<WaitTarget>, D::Error> {
    /// Both shapes `waits_for` was written in.
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        /// Before O-53 a hold could only wait for a change, e.g. "c7".
        Change(String),
        /// The tagged form.
        Target(WaitTarget),
    }
    Ok(
        Option::<Stored>::deserialize(reader)?.map(|stored| match stored {
            Stored::Change(id) => WaitTarget::Change(id),
            Stored::Target(target) => target,
        }),
    )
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

/// The one change or decision a free-text hold names as what it waits for, e.g. "等 c13 合入：
/// deploy 配套" on c11 -> Some(Change("c13")), "等 d24 的时区结论" -> Some(Decision("d24")).
/// Words are split on anything but ASCII letters and digits, so "c13，" and "(d24)" count; the
/// held change itself and IDs `waitable` rejects (unknown, already landed or settled) are
/// skipped. Two or more candidates name no single one -> None (the user releases it).
pub fn named_wait(
    reason: &str,
    held: &str,
    waitable: impl Fn(&str) -> Option<WaitTarget>,
) -> Option<WaitTarget> {
    let mut named: Vec<WaitTarget> = reason
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|word| *word != held)
        .filter_map(waitable)
        .collect();
    named.sort_unstable_by(|a, b| a.id().cmp(b.id()));
    named.dedup();
    match named.len() {
        1 => named.pop(),
        _ => None,
    }
}

/// The reason a `depend` hold records: what it waits for first, so a narrow list cut short
/// still names it (O-60). Example: Decision("d28") -> "等 d28 答复"; Change("c32") -> "等 c32 合入".
pub fn wait_reason(target: &WaitTarget) -> String {
    match target {
        WaitTarget::Change(id) => format!("等 {id} 合入"),
        WaitTarget::Decision(id) => format!("等 {id} 答复"),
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
        format!("{what}：{}", self.reason_line())
    }

    /// First line of the reason, led by 「等 X」 when the hold waits for a change or decision
    /// and its words do not already start with it (M's free text), so a list cut short keeps
    /// the ID (O-60). Example: waits_for d28 with "c34 needs the due format" -> "等 d28：c34
    /// needs the due format"; "等 d28 答复" stays as it is.
    pub fn reason_line(&self) -> String {
        let line = self.reason.lines().next().unwrap_or_default();
        match &self.waits_for {
            Some(target) if !line.starts_with(&format!("等 {}", target.id())) => {
                format!("等 {}：{line}", target.id())
            }
            _ => line.to_owned(),
        }
    }
}
