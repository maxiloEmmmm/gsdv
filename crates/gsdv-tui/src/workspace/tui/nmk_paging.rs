//! The keyboard's way through the left part. Up and Down go from the NS line through the rows of
//! the shown tab and of the lower list, scrolled out ones too; Left and Right choose the NS on
//! its line, fold in a tree, and go between the tab column and the rows; PageUp / PageDown move
//! by a list's height, Home / End to its ends.
use super::nmk_side::{Hit, Side, TABS, Tab};
use super::*;
use gsdv_core::nmk_view::NsView;

/// One scrolling list as last painted: what each of its lines does when clicked, and its height.
#[derive(Default)]
pub(super) struct Rows {
    /// Every line in order, None for a line without a click, e.g. [None, Some(Pending("d1"))].
    pub lines: Vec<Option<Hit>>,
    /// What each line folds and whether that is open, e.g. [None, Some(("shop#p1", false))].
    pub folds: Vec<Option<(String, bool)>>,
    /// Painted height in lines, e.g. 14.
    pub height: usize,
}

impl Rows {
    /// The clickable line `code` moves to from the cursor's line `at` (None: from the first
    /// shown line `scroll`), and the scroll that goes with it. Example: 40 clickable lines, 10
    /// high: (PageDown, Some(3), 0) -> (Some(13), 0); (End, …) -> (Some(39), MAX, clamped when
    /// painted); no clickable line, (PageDown, None, 0) -> (None, 10).
    fn page(&self, code: KeyCode, at: Option<usize>, scroll: usize) -> (Option<usize>, usize) {
        let from = at.unwrap_or(scroll);
        let (target, scrolled) = match code {
            KeyCode::PageUp => (
                from.saturating_sub(self.height),
                scroll.saturating_sub(self.height),
            ),
            KeyCode::PageDown => (from + self.height, scroll + self.height),
            KeyCode::Home => (0, 0),
            _ => (self.lines.len(), usize::MAX),
        };
        let nearest = (0..self.lines.len())
            .filter(|&line| self.lines[line].is_some())
            .min_by_key(|line| line.abs_diff(target));
        // With a cursor the paint scrolls to it; the ends also show the lines around it.
        let scroll = match code {
            KeyCode::PageUp | KeyCode::PageDown if nearest.is_some() => scroll,
            _ => scrolled,
        };
        (nearest, scroll)
    }
}

/// The first row of a list that can be clicked. Example: [None, Some(Agent("n1"))] ->
/// Some(Agent("n1")).
fn first(rows: &Rows) -> Option<Hit> {
    rows.lines.iter().flatten().next().cloned()
}

impl Side {
    /// NS `id`'s tabs show, scrolled to their top. Example: "search" -> the rows of Search.
    pub(super) fn show_ns(&mut self, id: &str) {
        self.ns = id.to_owned();
        self.tab_scroll = 0;
    }

    /// Tab `tab` shows, scrolled to its top or to the open agent's row. Example: Tab::M -> the M of the shown NS.
    pub(super) fn show_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.tab_scroll = 0;
        self.revealed = None;
    }

    /// Up / Down: one row on; in the tab column the next tab, which shows at once, and past its
    /// ends the NS line or the lower list. Example: Down on NS Main -> the first row of its tab.
    pub(super) fn step(&mut self, down: bool) {
        self.follow = true;
        let to = |at: Option<usize>, last: usize| match at {
            Some(at) if down => (at + 1).min(last),
            Some(at) => at.saturating_sub(1),
            None => 0,
        };
        if let Some(Hit::Tab(tab)) = self.cursor {
            let at = TABS.iter().position(|shown| *shown == tab);
            let next = TABS[to(at, TABS.len() - 1)];
            self.cursor = if next != tab {
                self.show_tab(next);
                Some(Hit::Tab(next))
            } else if down {
                first(&self.list_rows).or(self.cursor.take())
            } else {
                Some(Hit::Ns(self.ns.clone()))
            };
            return;
        }
        let at = self
            .cursor
            .as_ref()
            .and_then(|cursor| self.order.iter().position(|hit| hit == cursor));
        let next = to(at, self.order.len().saturating_sub(1));
        self.cursor = self.order.get(next).cloned();
    }

    /// Left / Right on the cursor's part; the result is the row to fold or unfold. Example: Right
    /// on NS Main -> the tabs of the next NS show (the caller shows its agent); Right on a
    /// closed task -> Some("shop#p1/t1"); Left on a row with nothing left to fold -> the tab column;
    /// Right there -> the first row.
    pub(super) fn sideways(&mut self, right: bool, all: &[NsView]) -> Option<String> {
        self.follow = true;
        let rows = &self.tab_rows;
        let mut lines = rows.lines.iter();
        let at = lines.position(|line| line.is_some() && *line == self.cursor);
        let fold = at.and_then(|at| rows.folds[at].clone());
        match (&self.cursor, fold) {
            (Some(Hit::Ns(_)), _) => {
                let at = all.iter().position(|ns| ns.id == self.ns).unwrap_or(0);
                self.choose_ns(if right { at + 1 } else { at.saturating_sub(1) }, all);
            }
            (Some(Hit::Tab(_)), _) if right => {
                self.cursor = first(&self.tab_rows).or(self.cursor.take());
            }
            (_, Some((node, open))) if right != open => {
                // Known before the next paint: a second Left right behind goes on, it does not unfold.
                if let Some(at) = at {
                    self.tab_rows.folds[at] = Some((node.clone(), right));
                }
                return Some(node);
            }
            (cursor, _) if !right && self.tab_rows.lines.contains(cursor) => {
                self.cursor = Some(Hit::Tab(self.tab));
            }
            _ => {}
        }
        None
    }

    /// The cursor goes to NS number `at` (the last one beyond the end) and its tabs show.
    /// Example: (9, [Main, Search]) -> Search.
    fn choose_ns(&mut self, at: usize, all: &[NsView]) {
        if let Some(ns) = all.get(at.min(all.len().saturating_sub(1))) {
            self.show_ns(&ns.id);
            self.cursor = Some(Hit::Ns(ns.id.clone()));
        }
    }

    /// PageUp / PageDown / Home / End in the list the cursor is in (the tab's rows without
    /// one); on the NS line Home / End choose the first and the last NS. Example: the cursor on d1
    /// of 40 pending items, PageDown -> d11, scrolled into view.
    pub(super) fn page(&mut self, code: KeyCode, all: &[NsView]) {
        if matches!(self.cursor, Some(Hit::Ns(_))) && matches!(code, KeyCode::Home | KeyCode::End) {
            return self.choose_ns(if code == KeyCode::Home { 0 } else { usize::MAX }, all);
        }
        let find = |rows: &Rows, cursor: &Option<Hit>| {
            let cursor = cursor.as_ref()?;
            rows.lines
                .iter()
                .position(|line| line.as_ref() == Some(cursor))
        };
        let in_tab = find(&self.tab_rows, &self.cursor);
        let in_list = find(&self.list_rows, &self.cursor);
        let (rows, scroll, at) = match (in_tab, in_list) {
            (None, Some(at)) => (&self.list_rows, &mut self.list_scroll, Some(at)),
            (at, _) => (&self.tab_rows, &mut self.tab_scroll, at),
        };
        let (line, scrolled) = rows.page(code, at, *scroll);
        *scroll = scrolled;
        if let Some(line) = line {
            self.cursor = rows.lines[line].clone();
            self.follow = true;
        }
    }
}
