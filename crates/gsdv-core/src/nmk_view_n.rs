//! Tab N of an NS: its documents (repositories, projects, tasks), each with the N that talks about
//! it, folded like the 文档 tree once there are many; the finished ones behind 「已完成 N 个」; then the
//! N of no document. Under a task stand its unfinished steps with where each is: a step has no N of
//! its own, its row leads to the task's.
use super::{NRow, NmkView, NsView};
use crate::data::AppLanguage;
use crate::i18n;
use crate::nmk_ledger::{AgentRole, Ledger};
use crate::nmk_tree::{Level, Row, visible};
use serde::Serialize;
use std::collections::BTreeSet;

/// Documents a tab lists without folding, e.g. 20: a short list is read at a glance.
const FLAT: usize = 20;

/// Fold key of the 「已完成 N 个」 line, beside the spec IDs of the documents; no spec ID has a space.
pub const DONE_KEY: &str = "done documents";

/// What tab N lists, picked once per view model.
#[derive(Debug, Clone, Default)]
pub struct NTab {
    /// Which rows of [`NmkView::tree`] it shows: the NS's unfinished documents, those with an N, and
    /// the documents above them.
    shown: Vec<bool>,
    /// Which rows of [`NmkView::tree`] are its steps to do, each under a task shown.
    steps: Vec<bool>,
    /// The NS's finished documents without an N, as rows of the tree.
    pub done: Vec<usize>,
    /// Its N of no document, e.g. ["n1"]: created by name, or their document is gone.
    pub others: Vec<String>,
    /// More documents than a glance takes: they fold, closed at first.
    pub folds: bool,
}

/// One line of tab N, ready to paint, e.g. {text: "导出", depth: 2, key: "shop#p1/t1", node: true, n:
/// Some(n3 running)}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NLine {
    /// Its text: a document's title, "n1 · ui", "已完成 3 个".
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
    /// The N a click opens; None on a document nobody opened one for, on a step, and on 「已完成 N 个」.
    pub n: Option<NRow>,
    /// Set on a step's line.
    pub step: Option<StepLine>,
}

/// What a step's line has beside its title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StepLine {
    /// The task it is in, whose N talks about it, e.g. "shop#p1/t1".
    pub task: String,
    /// Where its open change is, in words, e.g. "Developing"; "" before one is opened.
    pub state: String,
}

impl NTab {
    /// What NS `ns` lists. Example: shop#p1/t1 to do, t2 finished, t3 finished with n3, n1 of no
    /// document -> {shown: [shop, p1, t1, t3], done: [t2], others: ["n1"], folds: false}.
    pub(super) fn of(tree: &[Row], ledger: &Ledger, ns: &str) -> Self {
        let document = |row: &Row| row.level != Level::Step && !row.reference;
        // An unfinished step of the NS shows its task, whoever that belongs to.
        let mut shown = visible(tree, |row| {
            !row.reference && row.in_ns(ns) && (row.unfinished() || row.n.is_some())
        });
        // A repository's only project shows through its repository; its own N, once there, stays.
        for (shown, row) in shown.iter_mut().zip(tree) {
            *shown &= document(row) && (!row.merged || row.n.is_some());
        }
        let done = (0..tree.len())
            .filter(|&at| {
                let row = &tree[at];
                !shown[at] && !row.merged && document(row) && row.in_ns(ns)
            })
            .collect();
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
        let folds = shown.iter().filter(|shown| **shown).count() > FLAT;
        let steps = tree
            .iter()
            .map(|row| {
                row.level == Level::Step
                    && !row.reference
                    && row.unfinished()
                    && row.parent.is_some_and(|task| shown[task])
            })
            .collect();
        Self {
            shown,
            steps,
            done,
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

    /// The lines of `ns`'s tab N with `unfolded` open; a short list has no folds but 「已完成」.
    /// Example: one task to do, one finished, nothing unfolded -> ["shop", "导出订单" depth 1, "导出"
    /// depth 2, its step "导出 CSV" depth 3, "已完成 1 个" (closed)]; [`DONE_KEY`] unfolded -> also "导出订单 / 退款".
    pub fn n_lines(
        &self,
        ns: &NsView,
        unfolded: &BTreeSet<String>,
        language: AppLanguage,
    ) -> Vec<NLine> {
        let tab = &ns.n_tab;
        let document = |at: usize, text: String, depth: usize, fold: Option<bool>| {
            let row = &self.tree[at];
            let step = tab.steps[at].then(|| StepLine {
                task: row
                    .parent
                    .map_or_else(String::new, |task| self.tree[task].node.clone()),
                state: row
                    .flights
                    .last()
                    .map_or_else(String::new, |flight| flight.state.text(language).to_owned()),
            });
            NLine {
                text,
                depth,
                fold,
                key: row.node.clone(),
                node: step.is_none(),
                step,
                no_m: row.marks_no_m(fold),
                no_m_below: row.without_m > 0,
                n: row.n.as_deref().and_then(|id| self.n_row(id)).cloned(),
            }
        };
        let title = |at: usize| self.tree[at].title.clone();
        let listed: Vec<bool> = tab
            .shown
            .iter()
            .zip(&tab.steps)
            .map(|(document, step)| *document || *step)
            .collect();
        let mut lines: Vec<NLine> = if tab.folds {
            self.fold_rows(&listed, unfolded)
                .into_iter()
                .map(|(at, fold)| document(at, title(at), self.tree[at].depth, fold))
                .collect()
        } else {
            (0..self.tree.len())
                .filter(|&at| listed[at])
                .map(|at| document(at, title(at), self.tree[at].depth, None))
                .collect()
        };
        if !tab.done.is_empty() {
            let open = unfolded.contains(DONE_KEY);
            let count = tab.done.len().to_string();
            lines.push(NLine {
                text: i18n::text_with_arg(language, "{count} finished", "{count}", count),
                depth: 0,
                fold: Some(open),
                key: DONE_KEY.to_owned(),
                node: false,
                no_m: false,
                no_m_below: false,
                n: None,
                step: None,
            });
            // Out of their place in the tree, they name what they are in.
            lines.extend(tab.done.iter().filter(|_| open).map(|&at| {
                let text = match self.tree[at].parent {
                    Some(parent) => format!("{} / {}", title(parent), title(at)),
                    None => title(at),
                };
                document(at, text, 1, None)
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
                step: None,
            })
        }));
        lines
    }
}
