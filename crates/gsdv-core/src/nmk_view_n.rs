//! Tab N of an NS: its documents to do (repositories, projects, tasks, steps), each with the N that
//! talks about it, then the N of no document. Repositories and projects start open, tasks and
//! `docs/` folders closed; what the user turned is in [`NmkFolds`]. A closed row says what is under
//! it ([`Below`]). What is finished, and what no NS claimed, shows in its place only while the box on
//! the first line is ticked, and so does, at the end, what the user took off ([`super::removed`]). With
//! the box 「仅活跃」 ticked only the rows whose N runs are left, under the documents above them; with
//! 「仅未激活」 only the steps to do that the user has not begun, and one of the two is on at a time.
use super::removed::{Removed, removed};
use super::title::node_title;
use super::{DocKind, NRow, NmkView, NsView};
use crate::data::{AppLanguage, WorkspaceActivity};
use crate::i18n;
use crate::nmk_ledger::{AgentRole, Ledger};
use crate::nmk_model::NmkFolds;
use crate::nmk_progress::ChangeState;
use crate::nmk_read::Live;
use crate::nmk_tree::{Level, Row, visible};
use serde::Serialize;
use std::path::PathBuf;

/// Key of the box 「显示已完成」 (its label names removed and unclaimed rows when there are any), off at
/// first; no spec ID has a space.
pub const DONE_KEY: &str = "done documents";

/// Key of the box 「仅活跃」, off at first; no spec ID has a space.
pub const ACTIVE_KEY: &str = "active only";

/// Key of the box 「仅未激活」, off at first; no spec ID has a space.
pub const IDLE_KEY: &str = "idle only";

/// The color of the words that say where work is, for every front end, e.g. Dev for "开发中".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tint {
    /// The user has not begun it: "未激活".
    Idle,
    /// The user has to add something first, e.g. "缺验收 case".
    Need,
    /// A K works on it: "开发中".
    Dev,
    /// It is verified or being accepted.
    Verify,
    /// It lands.
    Land,
    /// It waits for other work or a K: "联合验收，等 接口".
    Wait,
    /// Held, or its last run failed.
    Stuck,
}

impl Tint {
    /// The one of a change's state; None once it is closed. Example: Developing -> Dev.
    pub fn of(state: &ChangeState) -> Option<Self> {
        Some(match state {
            ChangeState::Inactive => Self::Idle,
            ChangeState::Developing => Self::Dev,
            ChangeState::Verifying | ChangeState::Accepting => Self::Verify,
            ChangeState::Landing => Self::Land,
            ChangeState::Queued | ChangeState::Waiting(_) => Self::Wait,
            ChangeState::Held(_) | ChangeState::Failed(_) => Self::Stuck,
            ChangeState::Landed | ChangeState::Cancelled => return None,
        })
    }
}

/// What tab N lists, picked once per view model.
#[derive(Debug, Clone, Default)]
pub struct NTab {
    /// Which rows of [`NmkView::tree`] it lists with the box off: the NS's unfinished documents,
    /// the documents above them, and their steps to do.
    open: Vec<bool>,
    /// The same with the box on: the finished ones and those no NS claimed too.
    all: Vec<bool>,
    /// Its steps to do that the user has not begun, or stopped.
    idle: Vec<bool>,
    /// Its N of no document, e.g. ["n1"]: created by name, or their document is gone.
    pub others: Vec<String>,
    /// What the user took off it.
    pub removed: Vec<Removed>,
}

/// What is under a closed row, e.g. a task with 7 steps to do, one developing: {steps: 7, state:
/// Some("开发中"), moving: 1}.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Below {
    /// Steps to do, e.g. 7.
    pub steps: usize,
    /// Steps whose change moves (not one stopped with its inactive document), e.g. 2.
    pub moving: usize,
    /// Where the only moving one is, in words, e.g. "开发中"; None for none or several.
    pub state: Option<String>,
    /// The color of that state; Dev for several.
    pub tint: Option<Tint>,
    /// The most urgent of the N below, when its own N is at nothing as urgent: waiting for the
    /// user, then after a failed turn, then at work.
    pub live: Option<Live>,
}

impl Below {
    /// Its steps in progress: the state of the only one, else their number behind `arrow`. Example:
    /// one developing -> "开发中"; two -> "↻2"; none -> "".
    pub fn progress(&self, arrow: &str) -> String {
        match &self.state {
            Some(state) => state.clone(),
            None if self.moving > 0 => format!("{arrow}{}", self.moving),
            None => String::new(),
        }
    }
}

/// How a row stands to the agent in the center.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    /// The agent is this row's.
    Here,
    /// The agent's row is under this one, which is closed.
    Below,
}

/// One line of tab N, ready to paint, e.g. {text: "导出", depth: 2, key: "shop#p1/t1", node: true, n:
/// Some(n3 running)}.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct NLine {
    /// Its text: a document's title ("✓ 退款" when finished), "n1 · ui", "显示已完成（3）".
    pub text: String,
    /// Indent level, e.g. 2 for a task.
    pub depth: usize,
    /// Some(open) when lines fold under it; in [`NmkView::n_lines_all`] how it starts.
    pub fold: Option<bool>,
    /// The document's or step's spec ID, the N's ID or [`DONE_KEY`]; also its fold key.
    pub key: String,
    /// It stands for a document: a click opens the document's N.
    pub node: bool,
    /// That document is a step.
    pub step: bool,
    /// It is marked 「没有 M」 ([`Row::marks_no_m`]).
    pub no_m: bool,
    /// Steps without an M are on or under it: folded, it is marked too.
    pub no_m_below: bool,
    /// The N a click opens; None on a document nobody opened one for and on the box.
    pub n: Option<NRow>,
    /// The user began this document (never on a step, whose state says it).
    pub active: bool,
    /// It is finished, or no NS claimed it: it shows only while the box is ticked.
    pub done: bool,
    /// The user took it off the list: it shows only while the box is ticked, too.
    #[serde(skip)]
    pub removed: bool,
    /// Whether the box is ticked, on the box's own line.
    pub check: Option<bool>,
    /// How many rows the box is about, which its text says too, e.g. 3.
    #[serde(skip)]
    pub count: usize,
    /// It is a `docs/` folder.
    pub folder: bool,
    /// The file of a `docs/` folder it stands for (joinable with the workspace path).
    pub file: Option<PathBuf>,
    /// Set on a step's line: where its open change is, in words, e.g. "Developing"; "Inactive" before
    /// the user began it, "" before a change is opened. On any row: "Removed" when it was taken off,
    /// "Unclaimed" when no NS has it.
    pub state: Option<String>,
    /// The color of `state`; None leaves it as quiet as the rest.
    pub tint: Option<Tint>,
    /// It is a step to do that the user has not begun, or stopped.
    pub idle: bool,
    /// What is under it, on a closed row; in [`NmkView::n_lines_all`] on each that folds.
    pub below: Option<Below>,
    /// The title over its agent without the ID, e.g. "step · 导出 CSV"; "" on a line without one.
    pub title: String,
    /// The center shows its agent, or one under it while it is closed.
    #[serde(skip)]
    pub shown: Option<Shown>,
}

impl NLine {
    /// The process its glyph shows: that of a more urgent N under it while closed, else its own N's;
    /// None shows none. Example: a closed task without an N, one of a step's waiting -> waiting.
    pub fn live(&self) -> Option<Live> {
        let below = self.below.as_ref().and_then(|below| below.live);
        below.or(self.n.as_ref().map(|n| n.live))
    }
}

/// How the lines are folded.
#[derive(Clone, Copy)]
pub(super) enum Folds<'a> {
    /// As the user turned them: rows under a closed one are left out.
    Turned(&'a NmkFolds),
    /// Every line, each marked with how it starts, for a front end that folds by itself.
    All,
}

impl Folds<'_> {
    /// Whether the lines under row `key`, which starts `start`, are listed. Example: (All, a task) ->
    /// true.
    pub(super) fn lists(self, key: &str, start: bool) -> bool {
        match self {
            Self::Turned(folds) => folds.n_open(key, start),
            Self::All => true,
        }
    }

    /// The fold mark of that row. Example: (All, a task) -> false, closed.
    pub(super) fn mark(self, key: &str, start: bool) -> bool {
        match self {
            Self::Turned(folds) => folds.n_open(key, start),
            Self::All => start,
        }
    }
}

/// How urgently an agent wants to be seen on a closed row above it: waiting for the user 3, after a
/// failed turn 2, at work 1, else 0.
fn urgency(live: Option<Live>) -> u8 {
    match live.filter(|live| live.running).map(|live| live.activity) {
        Some(WorkspaceActivity::Waiting) => 3,
        Some(WorkspaceActivity::Error) => 2,
        Some(WorkspaceActivity::Busy) => 1,
        _ => 0,
    }
}

/// Whether a row of this level starts open in tab N, e.g. a project -> true, a task -> false.
pub(crate) fn starts_open(level: Level) -> bool {
    matches!(level, Level::Repo | Level::Project)
}

impl NTab {
    /// What NS `ns` lists. Example: shop#p1/t1 to do with one of its two steps ticked, t2 finished,
    /// n1 of no document -> {open: [shop, p1, t1, its other step], all: also that step and t2,
    /// others: ["n1"]}.
    pub(super) fn of(tree: &[Row], ledger: &Ledger, ns: &str) -> Self {
        let listed = |finished: bool| {
            let wanted = |row: &Row| {
                !row.reference && (finished || row.unfinished()) && !row.unlisted_from(ns)
            };
            // A step of the NS shows its task, whoever that belongs to.
            let here = |row: &Row| row.in_ns(ns) || finished && row.unclaimed();
            let mut shown = visible(tree, |row| wanted(row) && here(row));
            for (at, row) in tree.iter().enumerate() {
                shown[at] = match row.level {
                    // Its task stands before it.
                    Level::Step => wanted(row) && row.parent.is_some_and(|task| shown[task]),
                    // A repository's only project shows through its repository; its own N stays.
                    _ => shown[at] && !row.reference && (!row.merged || row.n.is_some()),
                };
            }
            shown
        };
        let (open, all) = (listed(false), listed(true));
        let waits = |(row, open): (&Row, &bool)| *open && row.level == Level::Step && !row.active;
        let idle = tree.iter().zip(&open).map(waits).collect();
        let mut others: Vec<String> = ledger
            .agents
            .iter()
            .filter(|(id, agent)| {
                agent.role == AgentRole::N
                    && agent.ns == ns
                    && ledger.unlisted_by(id, ns).is_none()
                    && !tree.iter().any(|row| row.n.as_ref() == Some(*id))
            })
            .map(|(id, _)| id.clone())
            .collect();
        others.sort_by_key(|id| crate::nmk_read::serial(id));
        Self {
            open,
            all,
            idle,
            others,
            removed: removed(tree, ledger, ns),
        }
    }
}

impl NmkView {
    /// An N of any NS as the views show it, e.g. "n3" -> {n3, "导出", running}.
    pub fn n_row(&self, id: &str) -> Option<&NRow> {
        self.ns.iter().flat_map(|ns| &ns.n).find(|n| n.id == id)
    }

    /// What the user has to see to on N `id` of any NS ([`NsView::notes`]), e.g. "n3" -> ["没连上…"].
    pub fn n_notes(&self, id: &str) -> impl Iterator<Item = &String> {
        self.ns
            .iter()
            .filter_map(move |ns| ns.notes.get(id))
            .flatten()
    }

    /// The lines of `ns`'s tab N as the user folded it. Example: one task to do, one finished,
    /// nothing turned -> ["显示已完成（1）" (off), "shop" (open), "导出订单" depth 1 (open), "导出"
    /// depth 2 (closed, 1 step below)]; the task turned -> also its step "导出 CSV" depth 3;
    /// [`DONE_KEY`] turned -> also "✓ 退款" depth 2, and "shop / 旧版" (removed) last if it was taken
    /// off.
    pub fn n_lines(&self, ns: &NsView, folds: &NmkFolds, language: AppLanguage) -> Vec<NLine> {
        self.n_lines_folded(ns, Folds::Turned(folds), language)
    }

    /// Every line of `ns`'s tab N, the finished ones too, each marked with how it starts, for a
    /// front end that folds them itself.
    pub fn n_lines_all(&self, ns: &NsView, language: AppLanguage) -> Vec<NLine> {
        self.n_lines_folded(ns, Folds::All, language)
    }

    /// The lines with `folds`: the box, the documents with their `docs/` folders, the other N, with
    /// the box ticked what was taken off. A front end that folds by itself (the web page) has no menu
    /// on its rows to put one back, so it gets none of those.
    fn n_lines_folded(&self, ns: &NsView, folds: Folds<'_>, language: AppLanguage) -> Vec<NLine> {
        let tab = &ns.n_tab;
        let (ticked, idle) = (folds.mark(ACTIVE_KEY, false), folds.mark(IDLE_KEY, false));
        let steps = tab.idle.iter().filter(|step| **step).count();
        let mut lines = Vec::new();
        if idle || steps > 0 {
            lines.push(NLine {
                text: i18n::text_with_arg(
                    language,
                    "Inactive only ({count})",
                    "{count}",
                    steps.to_string(),
                ),
                key: IDLE_KEY.to_owned(),
                check: Some(idle),
                count: steps,
                ..NLine::default()
            });
        }
        if ticked || !ns.n.is_empty() {
            let runs = |id: &String| self.n_row(id).is_some_and(|n| n.live.running);
            let rows = self
                .tree
                .iter()
                .zip(&tab.all)
                .filter(|(_, listed)| **listed);
            let ids = rows
                .filter_map(|(row, _)| row.n.as_ref())
                .chain(&tab.others);
            let count = ids.filter(|id| runs(id)).count();
            lines.push(NLine {
                text: i18n::text_with_arg(
                    language,
                    "Running N only ({count})",
                    "{count}",
                    count.to_string(),
                ),
                key: ACTIVE_KEY.to_owned(),
                check: Some(ticked),
                count,
                ..NLine::default()
            });
        }
        if ticked {
            lines.extend(self.active_lines(tab, folds, language));
            return lines;
        }
        if idle {
            let shown = self.with_above(&tab.all, &tab.idle);
            // Only these count under a closed row, too.
            let only = NTab {
                open: shown.clone(),
                all: shown,
                ..NTab::default()
            };
            lines.extend(self.tree_lines(&only, &only.open, false, folds, language));
            return lines;
        }
        let listed = match folds.lists(DONE_KEY, false) {
            true => &tab.all,
            false => &tab.open,
        };
        let count = |listed: &[bool]| listed.iter().filter(|shown| **shown).count();
        let finished = count(&tab.all) - count(&tab.open);
        let removed = match folds {
            Folds::Turned(_) => tab.removed.len(),
            Folds::All => 0,
        };
        let hidden = finished + removed;
        if hidden > 0 {
            let mut shut = self
                .tree
                .iter()
                .enumerate()
                .filter(|(at, _)| !tab.open[*at]);
            let unclaimed = shut.any(|(at, row)| tab.all[at] && row.unclaimed());
            let label = match (removed > 0, unclaimed) {
                (false, false) => "Show finished ({count})",
                (true, false) => "Show finished and removed ({count})",
                (false, true) => "Show finished and unclaimed ({count})",
                (true, true) => "Show finished, removed and unclaimed ({count})",
            };
            lines.push(NLine {
                text: i18n::text_with_arg(language, label, "{count}", hidden.to_string()),
                key: DONE_KEY.to_owned(),
                check: Some(folds.mark(DONE_KEY, false)),
                count: hidden,
                ..NLine::default()
            });
        }
        lines.extend(self.tree_lines(tab, listed, true, folds, language));
        lines.extend(tab.others.iter().filter_map(|id| self.agent_line(id)));
        if removed > 0 && folds.lists(DONE_KEY, false) {
            lines.extend(self.removed_lines(tab, folds, language));
        }
        lines
    }

    /// The lines of the `listed` documents as `folds` has them, with their `docs/` folders when
    /// `files`. Example: shop open, its task closed -> ["shop", "docs/", "导出" (closed)].
    fn tree_lines(
        &self,
        tab: &NTab,
        listed: &[bool],
        files: bool,
        folds: Folds<'_>,
        language: AppLanguage,
    ) -> Vec<NLine> {
        let mut lines = Vec::new();
        let start = |at: usize| starts_open(self.tree[at].level);
        let rows = self.fold_rows(
            listed,
            |at| folds.lists(&self.tree[at].node, start(at)),
            |at| files && self.has_files(at),
        );
        for (at, fold) in rows {
            let fold = fold.map(|_| folds.mark(&self.tree[at].node, start(at)));
            let line = self.document_line(tab, at, (fold, folds), language);
            let done = line.done;
            lines.push(line);
            if !files || fold.is_none() || !folds.lists(&self.tree[at].node, start(at)) {
                continue;
            }
            let files = self.folder_lines(at, |key| folds.lists(key, false));
            lines.extend(files.into_iter().map(|line| {
                let folder = line.kind == DocKind::Folder;
                NLine {
                    fold: line.fold.map(|_| folds.mark(&line.key, false)),
                    folder,
                    text: match folder {
                        true => format!("{}/", line.title),
                        false => line.title,
                    },
                    file: match line.kind {
                        DocKind::File(path) => Some(path),
                        _ => None,
                    },
                    depth: line.depth,
                    key: line.key,
                    done,
                    ..NLine::default()
                }
            }));
        }
        lines
    }

    /// The `wanted` rows and those above them that `listed` has. Example: step a1 alone -> [shop, 导出,
    /// a1]; a repository's only project shows through its repository.
    fn with_above(&self, listed: &[bool], wanted: &[bool]) -> Vec<bool> {
        let mut shown = vec![false; self.tree.len()];
        for at in (0..self.tree.len()).filter(|at| listed[*at] && wanted[*at]) {
            let mut up = Some(at);
            while let Some(at) = up {
                shown[at] = listed[at];
                up = self.tree[at].parent;
            }
        }
        shown
    }

    /// The lines with 「仅活跃」 ticked: each row whose N runs or is in the center, finished or not, under
    /// the documents above it, all open and none to fold. Example: only the N of task 「导出」 runs ->
    /// ["shop", "导出" ●], its steps and the other tasks left out.
    fn active_lines(&self, tab: &NTab, folds: Folds<'_>, language: AppLanguage) -> Vec<NLine> {
        let center = self.center.agent();
        let wanted =
            |id: &str| center == Some(id) || self.n_row(id).is_some_and(|n| n.live.running);
        let runs = |row: &Row| row.n.as_deref().is_some_and(wanted);
        let runs: Vec<bool> = self.tree.iter().map(runs).collect();
        let listed = self.with_above(&tab.all, &runs);
        let rows = listed.iter().enumerate().filter(|(_, listed)| **listed);
        let documents = rows.map(|(at, _)| self.document_line(tab, at, (None, folds), language));
        let others = tab.others.iter().filter(|id| wanted(id));
        documents
            .chain(others.filter_map(|id| self.agent_line(id)))
            .collect()
    }

    /// The line of N `id`, which has no document. Example: "n1" -> "n1 · ui"; gone -> None.
    pub(super) fn agent_line(&self, id: &str) -> Option<NLine> {
        let n = self.n_row(id)?;
        Some(NLine {
            text: format!("{} · {}", n.id, n.label),
            key: n.id.clone(),
            n: Some(n.clone()),
            title: format!("N · {}", n.label),
            shown: (self.center.agent() == Some(id)).then_some(Shown::Here),
            ..NLine::default()
        })
    }

    /// The line of the document or step at row `at` of the tree, folded as `fold` says. Example: a
    /// closed task with 7 steps to do -> {text: "导出", fold: Some(false), below: {steps: 7}}.
    pub(super) fn document_line(
        &self,
        tab: &NTab,
        at: usize,
        (fold, folds): (Option<bool>, Folds<'_>),
        language: AppLanguage,
    ) -> NLine {
        let row = &self.tree[at];
        let done = !tab.open[at];
        let unclaimed = done && row.unclaimed();
        let step = row.level == Level::Step;
        let state = (step || unclaimed).then(|| match row.flights.last() {
            Some(flight) => flight.state.text(language),
            None if unclaimed => i18n::text(language, "Unclaimed").to_owned(),
            None if done || row.active => String::new(),
            None if row.no_case => i18n::text(language, "No acceptance case").to_owned(),
            None if row.no_joint_case => {
                i18n::text(language, "No joint acceptance case").to_owned()
            }
            None => i18n::text(language, "Inactive").to_owned(),
        });
        let tint = match row.flights.last() {
            _ if state.is_none() || unclaimed && row.flights.is_empty() => None,
            Some(flight) => Tint::of(&flight.state),
            None if done => None,
            None if !row.active => Some(Tint::Idle),
            None if row.no_case || row.no_joint_case => Some(Tint::Need),
            None => row.joint.as_ref().map(|_| Tint::Wait),
        };
        let state = state.map(|state| with_joint(row, state, language));
        let n = row.n.as_deref().and_then(|id| self.n_row(id)).cloned();
        // A front end that folds by itself needs it on every row it can close.
        let closed = fold == Some(false) || fold.is_some() && matches!(folds, Folds::All);
        let below = closed.then(|| {
            let own = n.as_ref().map(|n| n.live);
            self.below(tab, at, own, language)
        });
        let center = self.center.agent();
        let shown = match center {
            None => None,
            Some(id) if row.n.as_deref() == Some(id) => Some(Shown::Here),
            Some(id) => (fold == Some(false)
                && self.under(at).any(|(_, row)| row.n.as_deref() == Some(id)))
            .then_some(Shown::Below),
        };
        NLine {
            text: match done && !row.unfinished() {
                true => format!("✓ {}", row.title),
                false => row.title.clone(),
            },
            depth: row.depth,
            fold,
            key: row.node.clone(),
            active: state.is_none() && row.active && !done,
            node: true,
            step,
            state,
            tint,
            idle: tab.idle.get(at).copied().unwrap_or_default(),
            no_m: row.marks_no_m(fold) && !unclaimed,
            no_m_below: row.without_m > 0 && !unclaimed,
            n,
            done,
            below,
            title: node_title(row, language),
            shown,
            ..NLine::default()
        }
    }

    /// The documents and steps under row `at` of the tree, with their rows. Example: a task -> its
    /// steps.
    fn under(&self, at: usize) -> impl Iterator<Item = (usize, &Row)> {
        let depth = self.tree[at].depth;
        let rows = self.tree.iter().enumerate().skip(at + 1);
        rows.take_while(move |(_, row)| row.depth > depth)
            .filter(|(_, row)| !row.reference)
    }

    /// What is to do under row `at`, whose own N is `own`. Example: a task with 3 steps to do, one
    /// developing, the N of another waiting -> {steps: 3, moving: 1, state: "开发中", live: waiting}.
    fn below(&self, tab: &NTab, at: usize, own: Option<Live>, language: AppLanguage) -> Below {
        let mut below = Below::default();
        let mut most = own;
        for (_, row) in self.under(at).filter(|(at, _)| tab.open[*at]) {
            let live = row.n.as_deref().and_then(|id| self.n_row(id));
            let live = live.map(|n| n.live);
            if urgency(live) > urgency(most) {
                (most, below.live) = (live, live);
            }
            if row.level != Level::Step {
                continue;
            }
            below.steps += 1;
            let last = row.flights.last().map(|flight| &flight.state);
            if let Some(state) = last.filter(|state| **state != ChangeState::Inactive) {
                below.moving += 1;
                below.state = (below.moving == 1).then(|| state.text(language));
                below.tint = match below.moving {
                    1 => Tint::of(state),
                    _ => Some(Tint::Dev),
                };
            }
        }
        below
    }
}

/// The state on the line of a step, with the joint acceptance it does. While its K only waits for the
/// other steps, that says it all. Example: "开发中" of a1 waiting for 「接口」 -> "开发中 · 联合验收，等
/// 接口"; its K waiting -> "联合验收，等 接口"; a step without one -> its state.
fn with_joint(row: &Row, state: String, language: AppLanguage) -> String {
    let Some(joint) = &row.joint else {
        return state;
    };
    let text = joint.text(language);
    let ids = joint
        .left
        .iter()
        .map(|(id, _)| crate::nmk_ledger::short_step(id));
    let ids = ids.collect::<Vec<_>>().join("、");
    let waits = row.flights.last().is_some_and(|flight| {
        matches!(&flight.state, crate::nmk_progress::ChangeState::Waiting(on) if *on == ids)
    });
    match waits || state.is_empty() {
        true => text,
        false => format!("{state} · {text}"),
    }
}
