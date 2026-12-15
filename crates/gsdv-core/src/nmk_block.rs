//! Generic block items: gsdv does not interpret why something is held, it only records
//! which action of which change is held, the reason text, and redoes that action once when
//! the user continues (a click on [Continue] or `done` in the change's N).
//!
//! Sources: a landing refused by uncommitted edits or another checked-out branch, a Suite
//! run without valid evidence, M's `block`, a K that never connected after its launch. None
//! of them is released by itself, except the last once that K's session registers, and a hold
//! that waits for changes or decisions (K's `depend`, M's `block --wait`): once every one of
//! them landed, or was answered or withdrawn (O-53). M's `block` is one or the other: it
//! waits for targets given as arguments, or it is `--user` and its reason is what the user
//! must do. The reason is text for people; gsdv never reads IDs out of it.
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

/// One block item on a change, shown in its N's pending list with [Continue] unless it waits
/// for changes or decisions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkBlock {
    /// Stable identity for clicks and `done`; kept while the reason is updated, e.g. 7313.
    pub id: u64,
    /// What is held.
    pub action: BlockedAction,
    /// Why, in the words of whoever produced it, e.g. "uncommitted edits touch src/a.rs";
    /// empty for a K's `depend` (its targets say it all).
    pub reason: String,
    /// Unix milliseconds when it was first produced.
    pub since: u64,
    /// What this hold still waits for (`depend`, M's `block --wait`, O-25 / O-53): each change
    /// is removed when it lands, each decision when it is answered or withdrawn, and gsdv
    /// continues the hold once by itself when the last one is gone, e.g. [Change("c11"),
    /// Change("c13")] -> [Change("c13")] after c11 landed; empty for holds the user releases.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waits_for: Vec<WaitTarget>,
    /// Every target this hold was given, done or not, for its label (「还剩」) and for the
    /// answers its release note carries, e.g. [Change("c11"), Change("c13")] all along.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waited_for: Vec<WaitTarget>,
    /// M's `block --user`: the reason is what the user must do and only the user releases
    /// it ([Continue] / `done`), e.g. true for "接上测试设备"; a user hold waits for nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub user: bool,
}

/// What a hold waits for: a change to land or a decision to be settled (O-53). The ledger
/// writes `{"change":"c7"}` / `{"decision":"d24"}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitTarget {
    /// A change; it leaves the hold's list when it lands, e.g. Change("c7").
    Change(String),
    /// A decision of an N; it leaves the hold's list once the user sent its answer, or once
    /// it is withdrawn, e.g. Decision("d24").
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
            waits_for: Vec::new(),
            waited_for: Vec::new(),
            user: false,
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

/// The IDs of `targets` joined for labels. Example: [c11, c13] -> "c11、c13".
pub fn wait_ids(targets: &[WaitTarget]) -> String {
    targets
        .iter()
        .map(WaitTarget::id)
        .collect::<Vec<_>>()
        .join("、")
}

/// What a hold on `targets` waits for, in words. Example: [Decision("d28")] -> "等 d28 答复";
/// [Change("c11"), Change("c13")] -> "等 c11、c13 合入"; [Change("c32"), Decision("d28")] ->
/// "等 c32、d28 合入或答复".
pub fn wait_reason(targets: &[WaitTarget]) -> String {
    let changes = targets
        .iter()
        .filter(|target| matches!(target, WaitTarget::Change(_)))
        .count();
    let what = match changes {
        0 => "答复",
        all if all == targets.len() => "合入",
        _ => "合入或答复",
    };
    format!("等 {} {what}", wait_ids(targets))
}

impl NmkBlock {
    /// Every target the hold was given (`waited_for`, or its open list when that is missing).
    /// Example: given [c11, c13], c11 landed -> [c11, c13].
    pub fn waited(&self) -> &[WaitTarget] {
        if self.waited_for.is_empty() {
            &self.waits_for
        } else {
            &self.waited_for
        }
    }

    /// One-line label for pending lists, trees and cards. Examples: Land -> "c84 合入被挡：
    /// uncommitted edits touch src/a.rs"; k5 waiting for [c11, c13] after c11 landed -> "c15 k5
    /// 等 c11、c13 合入（还剩 c13）：外壳已完成"; k5 held with `--user` -> "c15 k5 需要你：接上测试设备".
    pub fn label(&self, change: &str) -> String {
        let what = match &self.action {
            // A wait or the user's action already says what holds it.
            BlockedAction::Work { agent } if self.user || !self.waited().is_empty() => {
                return format!("{change} {agent} {}", self.reason_line());
            }
            BlockedAction::Land => format!("{change} 合入被挡"),
            BlockedAction::Suite => format!("{change} Suite 被挡"),
            BlockedAction::Work { agent } => format!("{change} {agent} 的工作被挡"),
            BlockedAction::Ready { agent } => format!("{change} {agent} 未就绪"),
        };
        format!("{what}：{}", self.reason_line())
    }

    /// First line of the reason, led by what holds it (O-60), so a list cut short keeps the
    /// IDs: 「需要你」 for a user hold, 「等 X」 for a waiting one with 「（还剩 Y）」 once some
    /// target is done. Examples: [c11, c13] with [c13] left, "外壳已完成" -> "等 c11、c13 合入
    /// （还剩 c13）：外壳已完成"; `depend d28` (no reason) -> "等 d28 答复"; user "接上测试设备" ->
    /// "需要你：接上测试设备"; a Land hold -> its reason as is.
    pub fn reason_line(&self) -> String {
        let line = self.reason.lines().next().unwrap_or_default();
        if self.user {
            return format!("需要你：{line}");
        }
        let waited = self.waited();
        if waited.is_empty() {
            return line.to_owned();
        }
        let mut text = wait_reason(waited);
        if !self.waits_for.is_empty() && self.waits_for.len() < waited.len() {
            text.push_str(&format!("（还剩 {}）", wait_ids(&self.waits_for)));
        }
        if !line.is_empty() {
            text.push('：');
            text.push_str(line);
        }
        text
    }
}
