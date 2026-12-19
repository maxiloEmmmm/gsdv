//! The progress board: what is moving, what is stuck and on whom, what nobody looks after.
//! A pure function of the ledger, the requirement projection and the runtime's busy/idle facts
//! ([`Live`]); the GUI and TUI 进度 tabs and the overview's block list all render its rows, so
//! every frontend says the same words.
//!
//! 卡住 is an inverted wait forest: each root is a change that waits on no open change (it may
//! wait on a decision or a hold), under it every open change that waits on it, recursively.
use crate::data::AppLanguage;
use crate::nmk_block::{BlockedAction, Blocks, WaitTarget};
use crate::nmk_model::{NmkRequirement, NmkState};
use crate::nmk_progress::ChangeState;
use crate::workspace::nmk::coord;
use std::collections::{BTreeMap, BTreeSet};

/// Runtime facts the board needs: which agents run and whether each is in a turn.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Live {
    /// Running agents (K, M or N) -> in a turn now, e.g. {"k3": true, "k14": false}.
    pub running: BTreeMap<String, bool>,
    /// Ks queued for a free worktree, e.g. {"k7"}.
    pub queued: BTreeSet<String>,
}

/// The board section of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    /// Someone works on it now: a K in a turn on it, gsdv verifying or landing it, or its N
    /// judging it in a turn.
    Moving,
    /// In the wait forest: it waits on something, or something waits on it.
    Stuck,
    /// Open, nobody works on it and it waits on nothing.
    Unattended,
}

/// What one K does for a change of the board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Doing {
    /// In a turn on this change.
    Busy,
    /// In a turn on another change it holds first, e.g. "c29".
    BusyOn(String),
    /// Running, between turns.
    Idle,
    /// Its hold waits for the change of the row above.
    WaitsIt,
    /// Its hold waits for these targets, e.g. "c30、d7".
    Waits(String),
    /// Held without a target (its N or the user continues it).
    Held,
    /// Queued for a free worktree.
    Queued,
    /// Assigned, but its process is not running.
    Off,
}

/// The N a change belongs to (the node of its step) and that N's runtime state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    /// The node's path, e.g. "orbit-web / web / board / 收藏删除按钮".
    pub path: String,
    /// In a turn (Some(true)), running between turns (Some(false)), not running (None).
    pub running: Option<bool>,
}

/// One row of the board, e.g. c24 as a stuck root blocking 10 changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardRow {
    /// The section it is in.
    pub section: Section,
    /// Levels under its root; 0 for a root and for every row outside 卡住.
    pub depth: usize,
    /// The last row under its parent (drawn with 「└」, else 「├」).
    pub last: bool,
    /// Already shown elsewhere in the forest (it waits on several things, or a cycle): drawn
    /// with 「↺」 and not expanded again.
    pub repeat: bool,
    /// The change, e.g. "c24".
    pub change: String,
    /// The title of its step (or other node), e.g. ".69 环境准备".
    pub name: String,
    /// Its Ks with what each does, most active first, e.g. [("k14", Idle)].
    pub workers: Vec<(String, Doing)>,
    /// Its N; None when the change's node is not in the projection.
    pub owner: Option<Owner>,
    /// Its ledger state, e.g. Verifying.
    pub state: ChangeState,
    /// What it still waits for: (ID, name), e.g. [("c30", "aria2 元数据目录"), ("d7", "d7")].
    pub waits: Vec<(String, String)>,
    /// Open changes waiting on it, directly or through others, e.g. ["c14", "c18"].
    pub blocks: Vec<String>,
}

/// The board at this moment: rows of 在动, then the 卡住 forest (roots blocking the most
/// first, each followed by its waiters, depth first), then 没人管; questions for the user are
/// the frontends' own rows. Example: k3 busy on c30, c2 `depend c30`, c24 with idle k14 and
/// c14, c18 waiting on it, c40 with nobody ->
/// [c24 (Stuck, 0), c14 (1), c18 (1, last), c30 (Stuck, 0), c2 (1, last), c40 (Unattended)].
pub fn board(state: &NmkState, requirements: &[NmkRequirement], live: &Live) -> Vec<BoardRow> {
    let mut open: Vec<&str> = state
        .changes
        .iter()
        .filter(|(id, change)| {
            change.cancelled.is_none()
                && change.landed_at.is_none()
                && coord::open_change(state, id, change)
        })
        .map(|(id, _)| id.as_str())
        .collect();
    open.sort_by_key(|id| crate::nmk_scheduler::serial(id));
    let set: BTreeSet<&str> = open.iter().copied().collect();
    // Open changes each one waits on, and the reverse.
    let mut on: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut waiters: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for &id in &open {
        let mut targets: Vec<&str> = state.changes[id]
            .blocks
            .iter()
            .flat_map(|block| &block.waits_for)
            .filter(|target| !state.wait_done(target))
            .filter_map(|target| match target {
                WaitTarget::Change(other) if other != id => set.get(other.as_str()).copied(),
                _ => None,
            })
            .collect();
        targets.sort_by_key(|other| crate::nmk_scheduler::serial(other));
        targets.dedup();
        for &other in &targets {
            waiters.entry(other).or_default().push(id);
        }
        on.insert(id, targets);
    }
    let below = |id: &str| descendants(&waiters, id);
    let stuck = |id: &str| {
        let shown = crate::nmk_progress::change_state(state, id, &state.changes[id]).0;
        !on[id].is_empty()
            || waiters.contains_key(id)
            || matches!(
                shown,
                ChangeState::Waiting(_) | ChangeState::Held(_) | ChangeState::NoIntent
            )
    };
    let make = |id: &str, section: Section, parent: Option<&str>| {
        row(state, requirements, live, id, section, parent, below(id))
    };
    // The forest: roots wait on no open change; the most blocking first.
    let mut roots: Vec<&str> = open
        .iter()
        .copied()
        .filter(|id| stuck(id) && on[id].is_empty())
        .collect();
    roots.sort_by_key(|id| std::cmp::Reverse(below(id).len()));
    let mut shown: BTreeSet<&str> = BTreeSet::new();
    let mut forest = Vec::new();
    // A cycle has no root: its first change not reached yet stands for one.
    let rest: Vec<&str> = open.iter().copied().filter(|id| stuck(id)).collect();
    for root in roots.into_iter().chain(rest) {
        if shown.contains(root) {
            continue;
        }
        let mut stack = vec![(root, 0usize, true, None::<&str>)];
        while let Some((id, depth, last, parent)) = stack.pop() {
            let mut line = make(id, Section::Stuck, parent);
            line.depth = depth;
            line.last = last;
            line.repeat = !shown.insert(id);
            let repeat = line.repeat;
            forest.push(line);
            if repeat {
                continue;
            }
            let kids = waiters.get(id).cloned().unwrap_or_default();
            // Reversed so the first waiter pops first.
            for (at, &kid) in kids.iter().enumerate().rev() {
                stack.push((kid, depth + 1, at + 1 == kids.len(), Some(id)));
            }
        }
    }
    let mut moving = Vec::new();
    let mut unattended = Vec::new();
    for &id in open.iter().filter(|id| !shown.contains(*id)) {
        let mut line = make(id, Section::Unattended, None);
        if line.moving() {
            line.section = Section::Moving;
            moving.push(line);
        } else {
            unattended.push(line);
        }
    }
    moving.into_iter().chain(forest).chain(unattended).collect()
}

/// Every open change waiting on `id`, directly or through others, nearest first; a cycle stops.
/// Example: c14 and c18 wait on c24, c9 on c14 -> descendants of c24 = [c14, c18, c9].
fn descendants(waiters: &BTreeMap<&str, Vec<&str>>, id: &str) -> Vec<String> {
    let mut seen = BTreeSet::from([id]);
    let mut found = Vec::new();
    let mut layer = vec![id];
    while !layer.is_empty() {
        let next: Vec<&str> = layer
            .iter()
            .flat_map(|at| waiters.get(at).cloned().unwrap_or_default())
            .filter(|kid| seen.insert(kid))
            .collect();
        found.extend(next.iter().map(|kid| (*kid).to_owned()));
        layer = next;
    }
    found
}

/// One row for change `id` under `parent` (the change it waits on in the forest), with its Ks,
/// N, state, waits and `blocks`. Example: c14 under c24, k13 `depend c24` ->
/// {change: "c14", workers: [("k13", WaitsIt)], waits: [("c24", "环境准备")], …}.
fn row(
    state: &NmkState,
    requirements: &[NmkRequirement],
    live: &Live,
    id: &str,
    section: Section,
    parent: Option<&str>,
    blocks: Vec<String>,
) -> BoardRow {
    let change = &state.changes[id];
    let node = requirements.iter().find(|node| node.id == change.target());
    let mut workers: Vec<(String, Doing)> = change
        .current_workers()
        .into_iter()
        .filter(|worker| change.worker_has_open_assignment(worker))
        .map(|worker| (worker.to_owned(), doing(state, live, id, worker, parent)))
        .collect();
    workers.sort_by_key(|(worker, doing)| (doing.rank(), crate::nmk_scheduler::serial(worker)));
    let mut waits: Vec<(String, String)> = Vec::new();
    for target in change.blocks.iter().flat_map(|block| block.left(state)) {
        let id = target.id().to_owned();
        if waits.iter().all(|(known, _)| *known != id) {
            let name = name_of(state, requirements, &id);
            waits.push((id, name));
        }
    }
    BoardRow {
        section,
        depth: 0,
        last: true,
        repeat: false,
        change: id.to_owned(),
        name: name_of(state, requirements, id),
        workers,
        owner: node.map(|node| Owner {
            path: node.path.clone(),
            running: live.running.get(&node.id).copied(),
        }),
        state: crate::nmk_progress::change_state(state, id, change).0,
        waits,
        blocks,
    }
}

/// What K `worker` does for change `id`: its hold on it first (waiting on `parent`, on other
/// targets, or held), else its runtime state. Example: k3 in a turn with c30 its active
/// assignment -> Busy; k1 held by `depend c30` under c30 -> WaitsIt; k5 not running -> Off.
fn doing(state: &NmkState, live: &Live, id: &str, worker: &str, parent: Option<&str>) -> Doing {
    let action = BlockedAction::Work {
        agent: worker.to_owned(),
    };
    if let Some(hold) = state.changes[id].blocks.held(&action) {
        let left = hold.left(state);
        if hold.waits_for.is_empty() {
            return Doing::Held;
        }
        if parent.is_some_and(|parent| left.iter().any(|target| target.id() == parent)) {
            return Doing::WaitsIt;
        }
        if !left.is_empty() {
            return Doing::Waits(crate::nmk_block::wait_ids(&left));
        }
    }
    match live.running.get(worker) {
        Some(true) => match state.active_assignment(worker) {
            Some(active) if active != id => Doing::BusyOn(active.to_owned()),
            _ => Doing::Busy,
        },
        Some(false) => Doing::Idle,
        None if live.queued.contains(worker) => Doing::Queued,
        None => Doing::Off,
    }
}

/// The name a change or decision reads with: a change's step title, else its ID.
/// Example: "c30" on step "aria2 元数据目录" -> "aria2 元数据目录"; "d7" -> "d7".
pub fn name_of(state: &NmkState, requirements: &[NmkRequirement], id: &str) -> String {
    state
        .changes
        .get(id)
        .and_then(|change| requirements.iter().find(|node| node.id == change.target()))
        .map_or_else(|| id.to_owned(), |node| node.label.clone())
}

/// A wait in words with the target's name and live state, for a K card. Example: k1 `depend
/// c30`, k3 in a turn on c30 -> "等 aria2 元数据目录 c30（k3 正在做）"; [d24] -> "等 d24".
pub fn wait_text(
    state: &NmkState,
    requirements: &[NmkRequirement],
    live: &Live,
    targets: &[WaitTarget],
    language: AppLanguage,
) -> String {
    let parts: Vec<String> = targets
        .iter()
        .map(|target| match target {
            WaitTarget::Decision(id) => id.clone(),
            WaitTarget::Change(id) if !state.changes.contains_key(id) => id.clone(),
            WaitTarget::Change(id) => {
                let line = row(
                    state,
                    requirements,
                    live,
                    id,
                    Section::Stuck,
                    None,
                    Vec::new(),
                );
                format!("{}（{}）", line.head(), line.who(language))
            }
        })
        .collect();
    crate::i18n::text_with_arg(
        language,
        "Waiting for {detail}",
        "{detail}",
        parts.join("、"),
    )
}

/// Name first, ID after; the ID alone when it has no other name.
/// Example: "c30" on step "aria2 元数据目录" -> "aria2 元数据目录 c30"; "d7" -> "d7".
pub fn named(state: &NmkState, requirements: &[NmkRequirement], id: &str) -> String {
    let name = name_of(state, requirements, id);
    if name == id {
        name
    } else {
        format!("{name} {id}")
    }
}

impl Doing {
    /// Sort rank, most active first. Example: Busy -> 0; Off -> 6.
    fn rank(&self) -> u8 {
        match self {
            Self::Busy => 0,
            Self::BusyOn(_) => 1,
            Self::Idle => 2,
            Self::WaitsIt | Self::Waits(_) => 3,
            Self::Held => 4,
            Self::Queued => 5,
            Self::Off => 6,
        }
    }

    /// The K's state in the user's words. Example: (Chinese, Busy) -> "正在做";
    /// (Chinese, Waits("c30")) -> "在等 c30".
    pub fn text(&self, language: AppLanguage) -> String {
        let plain = |source: &'static str| crate::i18n::text(language, source).to_owned();
        let with = |source: &'static str, detail: &str| {
            crate::i18n::text_with_arg(language, source, "{detail}", detail)
        };
        match self {
            Self::Busy => plain("working"),
            Self::BusyOn(other) => with("working on {detail}", other),
            Self::Idle => plain("idle"),
            Self::WaitsIt => plain("waiting on it"),
            Self::Waits(what) => with("waiting for {detail}", what),
            Self::Held => plain("held"),
            Self::Queued => plain("waiting for a worktree"),
            Self::Off => plain("not running"),
        }
    }
}

impl Section {
    /// The section heading. Example: (Chinese, Stuck) -> "卡住".
    pub fn title(self, language: AppLanguage) -> &'static str {
        let source = match self {
            Self::Moving => "Moving",
            Self::Stuck => "Stuck",
            Self::Unattended => "Unattended",
        };
        crate::i18n::text(language, source)
    }
}

impl Owner {
    /// The N's runtime state as a [`Doing`]. Example: Some(false) -> Idle; None -> Off.
    pub fn doing(&self) -> Doing {
        match self.running {
            Some(true) => Doing::Busy,
            Some(false) => Doing::Idle,
            None => Doing::Off,
        }
    }

    /// The N with its state. Example: (Chinese, idle) -> "orbit-web / … / 导出 闲着".
    pub fn text(&self, language: AppLanguage) -> String {
        format!("{} {}", self.path, self.doing().text(language))
    }
}

impl BoardRow {
    /// Whether someone works on it now: a K in a turn on it, gsdv verifying or landing it, or
    /// its N judging it in a turn. Example: k3 busy on it -> true; only an idle K -> false.
    pub fn moving(&self) -> bool {
        self.workers.iter().any(|(_, doing)| *doing == Doing::Busy)
            || matches!(self.state, ChangeState::Verifying | ChangeState::Landing)
            || (self.state == ChangeState::Accepting
                && self
                    .owner
                    .as_ref()
                    .is_some_and(|owner| owner.running == Some(true)))
    }

    /// The tree prefix: two spaces per level above, then 「├ 」 or 「└ 」. Example: depth 1,
    /// last -> "└ "; depth 0 -> "".
    pub fn indent(&self) -> String {
        if self.depth == 0 {
            return String::new();
        }
        let glyph = if self.last { "└ " } else { "├ " };
        format!("{}{glyph}", "  ".repeat(self.depth - 1))
    }

    /// Name first, ID after, 「↺」 when shown elsewhere. Example: ".69 环境准备 c24";
    /// a repeat -> "环境准备 c24 ↺".
    pub fn head(&self) -> String {
        let repeat = if self.repeat { " ↺" } else { "" };
        if self.name == self.change {
            return format!("{}{repeat}", self.change);
        }
        format!("{} {}{repeat}", self.name, self.change)
    }

    /// Who is on it, with the state past delivery: its most active K (and how many more), else
    /// 「没人在做」; a change past delivery with no K shows only its state. Examples:
    /// "k3 正在做（验证中）", "k14 闲着，另 1 个", "没人在做", "验收中 · N 闲着".
    pub fn who(&self, language: AppLanguage) -> String {
        // A K's own word already says the change waits or is held.
        let shows_wait = self
            .workers
            .iter()
            .any(|(_, doing)| matches!(doing, Doing::WaitsIt | Doing::Waits(_)));
        let shows_held = self.workers.iter().any(|(_, doing)| *doing == Doing::Held);
        let state = match &self.state {
            ChangeState::Developing => None,
            ChangeState::Waiting(_) if shows_wait => None,
            ChangeState::Held(_) if shows_held => None,
            other => Some(other.text(language)),
        };
        let Some((worker, doing)) = self.workers.first() else {
            return match (&self.state, state) {
                (ChangeState::Accepting, Some(state)) => {
                    let n = self
                        .owner
                        .as_ref()
                        .map_or(Doing::Off, Owner::doing)
                        .text(language);
                    format!("{state} · N {n}")
                }
                (
                    ChangeState::Verifying
                    | ChangeState::Landing
                    | ChangeState::Waiting(_)
                    | ChangeState::Held(_)
                    | ChangeState::NoIntent,
                    Some(state),
                ) => state,
                (_, state) => {
                    let nobody = crate::i18n::text(language, "nobody on it").to_owned();
                    match state {
                        Some(state) => format!("{nobody}（{state}）"),
                        None => nobody,
                    }
                }
            };
        };
        let mut text = format!("{worker} {}", doing.text(language));
        if self.workers.len() > 1 {
            let more = (self.workers.len() - 1).to_string();
            text.push_str(&crate::i18n::text_with_arg(
                language,
                ", {count} more",
                "{count}",
                more,
            ));
        }
        if let Some(state) = state {
            text.push_str(&format!("（{state}）"));
        }
        text
    }

    /// 「挡住 N 个」 for a root that blocks others; None otherwise. Example: 10 -> "挡住 10 个".
    pub fn blocking(&self, language: AppLanguage) -> Option<String> {
        (self.depth == 0 && !self.repeat && !self.blocks.is_empty()).then(|| {
            let count = self.blocks.len().to_string();
            crate::i18n::text_with_arg(language, "blocks {count}", "{count}", count)
        })
    }

    /// The whole row. Example: ".69 环境准备 c24 · k14 闲着 · 挡住 10 个";
    /// "  └ 应用目录加下载应用 c18 · k18 等它".
    pub fn line(&self, language: AppLanguage) -> String {
        let mut text = format!("{}{} · {}", self.indent(), self.head(), self.who(language));
        if let Some(blocking) = self.blocking(language) {
            text.push_str(" · ");
            text.push_str(&blocking);
        }
        text
    }

    /// The N column. Example: Some(path, idle) -> "orbit-web / … 闲着"; None -> "无".
    pub fn owner_text(&self, language: AppLanguage) -> String {
        self.owner.as_ref().map_or_else(
            || crate::i18n::text(language, "none").to_owned(),
            |owner| owner.text(language),
        )
    }

    /// The hover / tooltip: every K, the N, what it waits for and what waits on it, with names.
    /// Example: "环境准备 c24\nK：k14 闲着\nN：…/环境准备 闲着\n挡住：c14、c18".
    pub fn tip(&self, language: AppLanguage) -> String {
        let label = |source: &'static str, detail: String| {
            crate::i18n::text_with_arg(language, source, "{detail}", detail)
        };
        let none = || crate::i18n::text(language, "none").to_owned();
        let workers = if self.workers.is_empty() {
            none()
        } else {
            self.workers
                .iter()
                .map(|(worker, doing)| format!("{worker} {}", doing.text(language)))
                .collect::<Vec<_>>()
                .join("；")
        };
        let mut lines = vec![
            self.head(),
            self.state.text(language),
            label("K: {detail}", workers),
            label("N: {detail}", self.owner_text(language)),
        ];
        if !self.waits.is_empty() {
            let waits: Vec<String> = self
                .waits
                .iter()
                .map(|(id, name)| match name == id {
                    true => id.clone(),
                    false => format!("{name} {id}"),
                })
                .collect();
            lines.push(label("Waits for: {detail}", waits.join("、")));
        }
        if !self.blocks.is_empty() {
            lines.push(label("Blocks: {detail}", self.blocks.join("、")));
        }
        lines.join("\n")
    }
}
