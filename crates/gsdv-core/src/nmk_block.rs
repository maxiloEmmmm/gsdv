//! Generic block items: gsdv does not interpret why something is held, it only records
//! which action of which change is held, the reason text, and redoes that action once when
//! the change's N continues it (`gsdv nmk continue CHANGE`).
//!
//! Sources: a landing refused by uncommitted edits or another checked-out branch, M's `block`,
//! a K that never connected after its launch. None of them is released by itself, except the
//! last once that K's session registers, and a hold that waits for changes, decisions or a test
//! machine (K's `depend` and `env use`, M's `block --wait`): once every one of them landed, was
//! answered or withdrawn, or the machine is ready for that K (O-53). M's `block` always waits: for targets given
//! as arguments, or with `--user` for the answer to the question gsdv relays to the user
//! through the change's N. The reason is text for people; gsdv never reads IDs out of it.
//!
//! One wait mechanism serves three kinds of items: a K's or M's held work, gsdv's own holds
//! (M attaches waits with `block CHANGE --hold …`; gsdv redoes the action once all are done)
//! and an N's pending decision (`depend … --decision dX`). [`left`] and [`wait_line`] read
//! from the ledger what is done for all of them; [`wait_cycle`] is the one cycle check over
//! the wait graph they form together. While a hold waits, only the wait mechanism continues it.
use crate::nmk_model::NmkState;
use serde::{Deserialize, Serialize};

/// The held action of a change; continuing redoes exactly this once.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockedAction {
    /// Squash the accepted change into the trunk, e.g. c84 refused by an edited src/a.rs.
    Land,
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
    /// The submitted change has no intent, so gsdv gave it to no M (`manager == ""`). One
    /// inbox item per anchor, in the anchor's N; only a spec load that
    /// resolves the intent releases it to that intent's M. Written by the hold path, removed
    /// only by [`crate::nmk_model::NmkState::release_route`]. Stored as
    /// `{"route":{"anchor":"shop-web#p003","n":"n-shop-web-p003"}}`.
    Route {
        /// Graph ID of the node where the intent belongs, e.g. "shop-web#p003".
        anchor: String,
        /// The N of that node, which owns the pending item, e.g. "n-shop-web-p003".
        n: String,
    },
}

/// One block item on a change, in its N's inbox (the N continues it) unless it waits for
/// changes or decisions.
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
    /// Every target this hold was given (`depend`, M's `block --wait`, O-25 / O-53); it never
    /// shrinks while the hold lives. Which are done is read from the ledger (a change landed,
    /// a decision answered or withdrawn); gsdv continues the hold once by itself when all are,
    /// e.g. [Change("c11"), Change("c13")]; empty for holds its N continues.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waits_for: Vec<WaitTarget>,
}

/// What a hold waits for: a change to land, a decision to be settled (O-53), or a test machine
/// to hold a K's candidate (`env use`). The ledger writes `{"change":"c7"}` / `{"decision":"d24"}`
/// / `{"env":{"machine":"lab1","agent":"k5"}}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitTarget {
    /// A change; it leaves the hold's list when it lands, e.g. Change("c7").
    Change(String),
    /// A decision of an N; it leaves the hold's list once it is answered or withdrawn, e.g.
    /// Decision("d24").
    Decision(String),
    /// A K's use of a test machine; it leaves the hold's list once the use is granted or gone
    /// ([`crate::nmk_env::waits`]), e.g. Env {machine: "lab1", agent: "k5"}.
    Env {
        /// Machine name, e.g. "lab1".
        machine: String,
        /// The K whose use it is, e.g. "k5".
        agent: String,
    },
}

impl WaitTarget {
    /// The ledger ID it names, for cards and messages; a machine for an env wait.
    /// Example: Decision("d24") -> "d24"; Env {lab1, k5} -> "lab1".
    pub fn id(&self) -> &str {
        match self {
            Self::Change(id) | Self::Decision(id) => id,
            Self::Env { machine, .. } => machine,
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
    /// Find by action. Example: [Land] held(Work k3) -> None.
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

/// Read a change's block items, dropping only those of an action that no longer exists (an
/// older ledger's held Suite run); any other item that does not parse fails the load as before.
/// Example: [{"action":"suite",…}, {"action":"land",…}] -> [Land].
pub fn known_blocks<'de, D>(deserializer: D) -> Result<Vec<NmkBlock>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let items: Vec<serde_json::Value> = Deserialize::deserialize(deserializer)?;
    items
        .into_iter()
        .filter(|item| item.get("action").and_then(|a| a.as_str()) != Some("suite"))
        .map(|item| serde_json::from_value(item).map_err(serde::de::Error::custom))
        .collect()
}

/// The targets not done yet, read from the ledger (a change not landed, a decision neither
/// answered nor withdrawn). Example: [c11, c13] with c11 landed -> [c13]; [] -> [].
pub fn left(targets: &[WaitTarget], state: &NmkState) -> Vec<WaitTarget> {
    targets
        .iter()
        .filter(|target| !state.wait_done(target))
        .cloned()
        .collect()
}

/// What an item waiting for `targets` shows, with 「（还剩 Y）」 while some are done and others
/// not. Example: [c11, c13] with c11 landed -> "等 c11、c13 合入（还剩 c13）"; [d46] -> "等 d46 答复".
pub fn wait_line(targets: &[WaitTarget], state: &NmkState) -> String {
    let mut text = wait_reason(targets);
    let left = left(targets, state);
    if !left.is_empty() && left.len() < targets.len() {
        text.push_str(&format!("（还剩 {}）", wait_ids(&left)));
    }
    text
}

/// What an open target waits for in turn, one hop of the wait graph shared by every item kind:
/// a decision -> its N's open waits; a change -> the open waits of every hold on it (held work
/// and gsdv's own holds: the change cannot land while they hold). Example: Decision("d1")
/// waiting for d2 -> [Decision("d2")]; Change("c7") with k7's `depend d1` -> [Decision("d1")].
fn next_hops(state: &NmkState, node: &WaitTarget) -> Vec<WaitTarget> {
    match node {
        WaitTarget::Decision(id) => state
            .decisions
            .get(id)
            .map(|decision| left(&decision.waits_for, state))
            .unwrap_or_default(),
        WaitTarget::Change(id) => state
            .changes
            .get(id)
            .map(|change| change.blocks.iter().flat_map(|b| b.left(state)).collect())
            .unwrap_or_default(),
        // A machine is made ready by its maintainer's deploy, not by a ledger item.
        WaitTarget::Env { .. } => Vec::new(),
    }
}

/// Everything that waits on `target`, directly or through what waits on it, walking the wait
/// graph of [`next_hops`] backwards: pending decisions whose N waits for it (as the decision)
/// and holds waiting for it (as their change, which cannot land while held). Nearest first,
/// numeric IDs in order within one distance; `target` itself is left out. Example: d42 with
/// `block c2 --hold land --wait d42`, k11 on c11 `depend c2` and k13 on c13 `depend c2` ->
/// [c2, c11, c13]; a target nothing waits for -> [].
pub fn waiting_on(state: &NmkState, target: &WaitTarget) -> Vec<WaitTarget> {
    // Reverse edges: an open wait target -> the items waiting for it.
    let mut waiters: std::collections::BTreeMap<String, Vec<WaitTarget>> =
        std::collections::BTreeMap::new();
    for (id, decision) in &state.decisions {
        if !state.decision_pending(decision) {
            continue;
        }
        for wait in left(&decision.waits_for, state) {
            waiters
                .entry(wait.id().to_owned())
                .or_default()
                .push(WaitTarget::Decision(id.clone()));
        }
    }
    for (id, change) in &state.changes {
        for wait in change.blocks.iter().flat_map(|block| block.left(state)) {
            waiters
                .entry(wait.id().to_owned())
                .or_default()
                .push(WaitTarget::Change(id.clone()));
        }
    }
    let mut seen = std::collections::BTreeSet::from([target.id().to_owned()]);
    let mut found = Vec::new();
    let mut layer = vec![target.clone()];
    while !layer.is_empty() {
        let mut next: Vec<WaitTarget> = layer
            .iter()
            .flat_map(|node| waiters.get(node.id()).cloned().unwrap_or_default())
            .filter(|waiter| seen.insert(waiter.id().to_owned()))
            .collect();
        next.sort_by_key(|waiter| (waiter.id().len(), waiter.id().to_owned()));
        found.extend(next.iter().cloned());
        layer = next;
    }
    found
}

/// The cycle that waiting for `targets` would close for `item` (a decision, or a change for a
/// hold on it), found by walking the whole wait graph across kinds ([`next_hops`]); None when
/// no target leads back to `item`. The path starts and ends with `item`.
/// Example: item Decision("d2"), targets [c7], c7's k7 waits for d1, d1 waits for d2 ->
/// Some([d2, c7, d1, d2]); item Decision("d3"), same graph -> None.
pub fn wait_cycle(
    state: &NmkState,
    item: &WaitTarget,
    targets: &[WaitTarget],
) -> Option<Vec<WaitTarget>> {
    // Breadth first from the new targets; `from` maps a reached node to the one before it.
    let mut from: std::collections::BTreeMap<String, Option<WaitTarget>> =
        std::collections::BTreeMap::new();
    let mut queue: std::collections::VecDeque<WaitTarget> = std::collections::VecDeque::new();
    for target in targets {
        if from.insert(target.id().to_owned(), None).is_none() {
            queue.push_back(target.clone());
        }
    }
    while let Some(node) = queue.pop_front() {
        if &node == item {
            let mut path = vec![node.clone()];
            let mut at = from.get(node.id()).cloned().flatten();
            while let Some(previous) = at {
                at = from.get(previous.id()).cloned().flatten();
                path.push(previous);
            }
            path.push(item.clone());
            path.reverse();
            return Some(path);
        }
        for hop in next_hops(state, &node) {
            if !from.contains_key(hop.id()) {
                from.insert(hop.id().to_owned(), Some(node.clone()));
                queue.push_back(hop);
            }
        }
    }
    None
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
/// "等 c32、d28 合入或答复"; [Env lab1] -> "等 lab1 就绪".
pub fn wait_reason(targets: &[WaitTarget]) -> String {
    let mut kinds = Vec::new();
    for (word, kind) in [("合入", 0), ("答复", 1), ("就绪", 2)] {
        let present = targets.iter().any(|target| {
            matches!(
                (target, kind),
                (WaitTarget::Change(_), 0)
                    | (WaitTarget::Decision(_), 1)
                    | (WaitTarget::Env { .. }, 2)
            )
        });
        if present {
            kinds.push(word);
        }
    }
    let what = match kinds.as_slice() {
        [one] => (*one).to_owned(),
        [first @ .., last] => format!("{}或{last}", first.join("、")),
        [] => String::new(),
    };
    format!("等 {} {what}", wait_ids(targets))
}

impl NmkBlock {
    /// The targets not done yet, read from the ledger (a change not landed, a decision neither
    /// answered nor withdrawn). Example: [c11, c13] with c11 landed -> [c13]; no waits -> [].
    pub fn left(&self, state: &NmkState) -> Vec<WaitTarget> {
        left(&self.waits_for, state)
    }

    /// gsdv's own hold (Land, Ready) whose waits are all done: gsdv redoes its action (the
    /// release did, or the next resume after a restart does) and the hold no longer stops it;
    /// held again, it is back in its N's inbox. Example: Land waiting for [c2], c2 landed -> true;
    /// c2 still open, or no waits -> false.
    pub fn spent(&self, state: &NmkState) -> bool {
        !self.waits_for.is_empty() && self.left(state).is_empty()
    }

    /// Some target is still open: only the wait mechanism continues this hold (single owner),
    /// no other event of gsdv redoes it. Example: Land waiting for [c1], c1 open -> true;
    /// c1 landed, or no waits -> false.
    pub fn waiting(&self, state: &NmkState) -> bool {
        !self.left(state).is_empty()
    }

    /// One-line label for inboxes, trees and cards. Examples: Land -> "c84 合入被挡：
    /// uncommitted edits touch src/a.rs"; k5 waiting for [c11, c13] after c11 landed -> "c15 k5
    /// 等 c11、c13 合入（还剩 c13）：外壳已完成"; k5 `env use lab1` -> "c12 k5 等 lab1 就绪";
    /// c8 without an intent under shop-web#p003 -> "c8 等意图（shop-web#p003）".
    pub fn label(&self, change: &str, state: &NmkState) -> String {
        // Waiting for an intent has no reason text: the anchor says where it is written.
        if let BlockedAction::Route { anchor, .. } = &self.action {
            return format!("{change} 等意图（{anchor}）");
        }
        // A wait already says what holds it.
        if !self.waits_for.is_empty() {
            let what = match &self.action {
                BlockedAction::Work { agent } => agent.clone(),
                BlockedAction::Land => "合入".to_owned(),
                BlockedAction::Ready { agent } => format!("{agent} 就绪"),
                BlockedAction::Route { .. } => unreachable!("an intent wait is labelled above"),
            };
            return format!("{change} {what} {}", self.reason_line(state));
        }
        let what = match &self.action {
            BlockedAction::Land => format!("{change} 合入被挡"),
            BlockedAction::Work { agent } => format!("{change} {agent} 的工作被挡"),
            BlockedAction::Ready { agent } => format!("{change} {agent} 未就绪"),
            BlockedAction::Route { .. } => unreachable!("an intent wait is labelled above"),
        };
        format!("{what}：{}", self.reason_line(state))
    }

    /// First line of the reason, led by what holds it (O-60), so a list cut short keeps the
    /// IDs: 「等 X」 for a waiting one with 「（还剩 Y）」 while some targets are done and others
    /// not. Examples: [c11, c13] with c11 landed, "外壳已完成" -> "等 c11、c13 合入（还剩 c13）：
    /// 外壳已完成"; `depend d28` (no reason) -> "等 d28 答复"; a Land hold -> its reason as is.
    pub fn reason_line(&self, state: &NmkState) -> String {
        let line = self.reason.lines().next().unwrap_or_default();
        if self.waits_for.is_empty() {
            return line.to_owned();
        }
        let mut text = wait_line(&self.waits_for, state);
        if !line.is_empty() {
            text.push('：');
            text.push_str(line);
        }
        text
    }
}
