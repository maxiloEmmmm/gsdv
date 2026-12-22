//! What a front end keeps of an open overview page ([`PageState`]) and what a row opens
//! ([`Link`]).
use super::{NsOverview, Overview, Window, WorkRow};
use crate::nmk_view::NmkAction;

/// The page's own state: tab, window and selection. Example: {tab: "download", window: 2 h,
/// selected: Some("c12")}.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageState {
    /// The NS shown; empty until the page first opens.
    tab: String,
    /// The stretch of time shown.
    pub window: Window,
    /// The selected row, by its key; its strip shows below.
    pub selected: Option<String>,
}

impl PageState {
    /// The page opens: on the tab last chosen, at first on `ns`. Example: first open with
    /// download selected -> download; opened before on Main -> Main.
    pub fn open(&mut self, ns: &str) {
        if self.tab.is_empty() {
            ns.clone_into(&mut self.tab);
        }
    }

    /// The NS shown; the first when the chosen one is gone. Example: tab "main" -> Main.
    pub fn ns<'a>(&self, model: &'a Overview) -> Option<&'a NsOverview> {
        model.ns(&self.tab).or(model.ns.first())
    }

    /// Show tab `ns`; its rows are others, so nothing stays selected. Example: choose("search").
    pub fn choose(&mut self, ns: &str) {
        if self.tab != ns {
            ns.clone_into(&mut self.tab);
            self.selected = None;
        }
    }

    /// The tab `by` places further, stopping at the ends. Example: Main, 1 -> download.
    pub fn turn(&mut self, model: &Overview, by: isize) {
        let shown = self.ns(model).map(|ns| ns.id.as_str());
        let at = model.ns.iter().position(|ns| Some(ns.id.as_str()) == shown);
        let next = at.unwrap_or(0).saturating_add_signed(by);
        if let Some(ns) = model.ns.get(next.min(model.ns.len().saturating_sub(1))) {
            self.choose(&ns.id);
        }
    }

    /// The selected row, when the shown NS still has it. Example: c12 -> its row; a mark that
    /// went away -> None.
    pub fn row<'a>(&self, ns: &'a NsOverview) -> Option<&'a WorkRow> {
        let key = self.selected.as_ref()?;
        ns.rows.iter().find(|row| row.key == *key)
    }
}

/// Something a row opens, e.g. Document("shop#p1/t1/a1b2c3").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// The pending question it waits for, as a click in the 待确认 list.
    Answer(String),
    /// Its step's document.
    Document(String),
    /// Its M's terminal.
    Terminal(String),
}

impl Link {
    /// Its name before translation, e.g. Document(_) -> "Document".
    pub fn name(&self) -> &'static str {
        match self {
            Self::Answer(_) => "Answer",
            Self::Document(_) => "Document",
            Self::Terminal(_) => "Conversation",
        }
    }

    /// What opens it, e.g. Answer("d7") -> Pending("d7").
    pub fn action(&self) -> NmkAction {
        match self {
            Self::Answer(id) => NmkAction::Pending(id.clone()),
            Self::Document(node) => NmkAction::OpenDoc(node.clone()),
            Self::Terminal(m) => NmkAction::OpenAgent(m.clone()),
        }
    }
}

impl WorkRow {
    /// What it opens, the first with Enter. Example: c12 with d7 pending -> [Answer(d7),
    /// Document(…), Terminal(m1)]; m1's mark -> [Terminal(m1)].
    pub fn links(&self) -> Vec<Link> {
        let answer = self.question.clone().map(Link::Answer);
        let document = self.node.clone().map(Link::Document);
        let terminal = self.m.clone().map(Link::Terminal);
        answer.into_iter().chain(document).chain(terminal).collect()
    }
}
