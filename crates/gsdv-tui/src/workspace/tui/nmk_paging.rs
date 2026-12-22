//! Keyboard movement in the left column's two scrolling lists (the shown tab's rows, the 待确认 /
//! 文档变更 list) over every row, scrolled out ones too: PageUp / PageDown by the list's height,
//! Home / End to its ends.
use super::nmk_side::{Hit, Side};
use super::*;

/// One scrolling list as last painted: what each of its lines does when clicked, and its height.
#[derive(Default)]
pub(super) struct Rows {
    /// Every line in order, None for a line without a click, e.g. [None, Some(Pending("d1"))].
    pub lines: Vec<Option<Hit>>,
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

impl Side {
    /// PageUp / PageDown / Home / End in the list the cursor is in (the tab's rows without
    /// one). Example: the cursor on d1 of 40 pending items, PageDown -> d11, scrolled into view.
    pub(super) fn page(&mut self, code: KeyCode) {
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
