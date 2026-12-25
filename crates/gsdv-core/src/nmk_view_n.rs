//! Tab N of an NS: its documents to do (repositories, projects, tasks), each with the N that talks
//! about it, folded like the 文档 tree once there are many; then the N of no document. Under a task
//! stand its steps with where each is: a step has no N of its own, its row leads to the task's.
//! Under a repository or project stands its `docs/` folder, closed at first. What is finished shows in its place only while the box on the first line is ticked.
use super::{DocKind, NRow, NmkView, NsView};
use crate::data::AppLanguage;
use crate::i18n;
use crate::nmk_ledger::{AgentRole, Ledger};
use crate::nmk_tree::{Level, Row, visible};
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::PathBuf;

/// Documents a tab lists without folding, e.g. 20: a short list is read at a glance.
const FLAT: usize = 20;

/// Key of the box 「显示已完成」, ticked while it is among the unfolded keys; no spec ID has a space.
pub const DONE_KEY: &str = "done documents";

/// What tab N lists, picked once per view model.
#[derive(Debug, Clone, Default)]
pub struct NTab {
    /// Which rows of [`NmkView::tree`] it lists with the box off: the NS's unfinished documents,
    /// the documents above them, and their steps to do.
    open: Vec<bool>,
    /// The same with the box on: the finished ones too.
    all: Vec<bool>,
    /// Its N of no document, e.g. ["n1"]: created by name, or their document is gone.
    pub others: Vec<String>,
    /// With the box off, on: more documents than a glance takes, so they fold, closed at first.
    pub folds: [bool; 2],
}

/// One line of tab N, ready to paint, e.g. {text: "导出", depth: 2, key: "shop#p1/t1", node: true, n:
/// Some(n3 running)}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NLine {
    /// Its text: a document's title ("✓ 退款" when finished), "n1 · ui", "显示已完成（3）".
    pub text: String,
    /// Indent level, e.g. 2 for a task.
    pub depth: usize,
    /// Some(open) when lines fold under it.
    pub fold: Option<bool>,
    /// The document's or step's spec ID, the N's ID or [`DONE_KEY`]; also its fold key.
    pub key: String,
    /// It stands for a document: a click opens the document's N.
    pub node: bool,
    /// It is marked 「没有 M」 ([`Row::marks_no_m`]).
    pub no_m: bool,
    /// Steps without an M are on or under it: folded, it is marked too.
    pub no_m_below: bool,
    /// The N a click opens; None on a document nobody opened one for, on a step, and on the box.
    pub n: Option<NRow>,
    /// The user began this document (never on a step, whose state says it).
    pub active: bool,
    /// It shows only while the box is ticked.
    pub done: bool,
    /// Whether the box is ticked, on the box's own line.
    pub check: Option<bool>,
    /// It is a `docs/` folder: it folds also in a short list.
    pub folder: bool,
    /// The file of a `docs/` folder it stands for (joinable with the workspace path).
    pub file: Option<PathBuf>,
    /// Set on a step's line.
    pub step: Option<StepLine>,
}

/// What a step's line has beside its title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StepLine {
    /// The task it is in, whose N talks about it, e.g. "shop#p1/t1".
    pub task: String,
    /// Where its open change is, in words, e.g. "Developing"; "Inactive" before the user began it, ""
    /// before a change is opened.
    pub state: String,
}

impl NTab {
    /// What NS `ns` lists. Example: shop#p1/t1 to do with one of its two steps ticked, t2 finished,
    /// n1 of no document -> {open: [shop, p1, t1, its other step], all: also that step and t2,
    /// others: ["n1"], folds: [false, false]}.
    pub(super) fn of(tree: &[Row], ledger: &Ledger, ns: &str) -> Self {
        let listed = |finished: bool| {
            let wanted = |row: &Row| !row.reference && (finished || row.unfinished());
            // A step of the NS shows its task, whoever that belongs to.
            let mut shown = visible(tree, |row| wanted(row) && row.in_ns(ns));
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
        let many = |listed: &[bool]| {
            let documents = tree.iter().zip(listed);
            documents
                .filter(|(row, shown)| **shown && row.level != Level::Step)
                .count()
                > FLAT
        };
        let folds = [many(&open), many(&all)];
        let mut others: Vec<String> = ledger
            .agents
            .iter()
            .filter(|(id, agent)| {
                agent.role == AgentRole::N
                    && agent.ns == ns
                    && !tree.iter().any(|row| row.n.as_ref() == Some(*id))
            })
            .map(|(id, _)| id.clone())
            .collect();
        others.sort_by_key(|id| crate::nmk_read::serial(id));
        Self {
            open,
            all,
            others,
            folds,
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

    /// The lines of `ns`'s tab N with `unfolded` open; a short list folds only its `docs/`
    /// folders. Example: one task
    /// to do, one finished, nothing unfolded -> ["显示已完成（1）" (off), "shop", "导出订单" depth 1,
    /// "导出" depth 2, its step "导出 CSV" depth 3]; [`DONE_KEY`] unfolded -> also "✓ 退款" depth 2.
    pub fn n_lines(
        &self,
        ns: &NsView,
        unfolded: &BTreeSet<String>,
        language: AppLanguage,
    ) -> Vec<NLine> {
        let tab = &ns.n_tab;
        let ticked = unfolded.contains(DONE_KEY);
        let listed = if ticked { &tab.all } else { &tab.open };
        let mut lines = Vec::new();
        let count = |listed: &[bool]| listed.iter().filter(|shown| **shown).count();
        let finished = count(&tab.all) - count(&tab.open);
        if finished > 0 {
            let finished = finished.to_string();
            lines.push(NLine {
                text: i18n::text_with_arg(language, "Show finished ({count})", "{count}", finished),
                depth: 0,
                fold: None,
                key: DONE_KEY.to_owned(),
                node: false,
                no_m: false,
                no_m_below: false,
                n: None,
                active: false,
                folder: false,
                file: None,
                done: false,
                check: Some(ticked),
                step: None,
            });
        }
        let rows = if tab.folds[usize::from(ticked)] {
            self.fold_rows(
                listed,
                |key| unfolded.contains(key),
                |at| self.has_files(at),
            )
        } else {
            let shown = (0..self.tree.len()).filter(|&at| listed[at]);
            shown.map(|at| (at, None)).collect()
        };
        for (at, fold) in rows {
            let row = &self.tree[at];
            let done = !tab.open[at];
            let step = (row.level == Level::Step).then(|| StepLine {
                task: row
                    .parent
                    .map_or_else(String::new, |task| self.tree[task].node.clone()),
                state: match row.flights.last() {
                    Some(flight) => flight.state.text(language),
                    None if done || row.active => String::new(),
                    None => i18n::text(language, "Inactive").to_owned(),
                },
            });
            lines.push(NLine {
                text: if done {
                    format!("✓ {}", row.title)
                } else {
                    row.title.clone()
                },
                depth: row.depth,
                fold,
                key: row.node.clone(),
                active: step.is_none() && row.active && !done,
                node: step.is_none(),
                step,
                no_m: row.marks_no_m(fold),
                no_m_below: row.without_m > 0,
                n: row.n.as_deref().and_then(|id| self.n_row(id)).cloned(),
                done,
                folder: false,
                file: None,
                check: None,
            });
            if fold == Some(false) {
                continue;
            }
            let files = self.folder_lines(at, |key| unfolded.contains(key));
            lines.extend(files.into_iter().map(|line| NLine {
                folder: line.kind == DocKind::Folder,
                text: match line.kind {
                    DocKind::Folder => format!("{}/", line.title),
                    _ => line.title,
                },
                file: match line.kind {
                    DocKind::File(path) => Some(path),
                    _ => None,
                },
                depth: line.depth,
                fold: line.fold,
                key: line.key,
                node: false,
                no_m: false,
                no_m_below: false,
                n: None,
                active: false,
                done,
                check: None,
                step: None,
            }));
        }
        lines.extend(tab.others.iter().filter_map(|id| {
            let n = self.n_row(id)?;
            Some(NLine {
                text: format!("{} · {}", n.id, n.label),
                depth: 0,
                fold: None,
                key: n.id.clone(),
                node: false,
                no_m: false,
                no_m_below: false,
                n: Some(n.clone()),
                active: false,
                folder: false,
                file: None,
                done: false,
                check: None,
                step: None,
            })
        }));
        lines
    }
}
