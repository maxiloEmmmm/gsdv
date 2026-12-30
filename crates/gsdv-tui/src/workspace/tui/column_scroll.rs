//! Which rows of a navigation column show, for the Dir page and the Workflow page alike.
use super::*;
use crate::render::styled_overlay_text;
use std::ops::Range;

/// Rows one wheel notch moves a column.
const WHEEL_ROWS: usize = 3;

/// The vertical position of one column, e.g. 40 steps on 30 rows, the 35th selected -> {top: 5}.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ColumnScroll {
    /// First row shown.
    top: usize,
    /// Largest `top` at the last drawing.
    last_top: usize,
    /// Selected row and number of rows shown at the last drawing; when either changes the selected
    /// row is brought into view.
    seen: Option<(usize, usize)>,
}

impl ColumnScroll {
    /// The rows to draw of `count` with room for `visible`. The wheel may move the selected row
    /// away; a new selection, a refresh that moves it or a resize brings it back. Example: (40, 30,
    /// Some(34)) -> 5..35; the same after a wheel to the top -> 0..30.
    pub(super) fn rows(
        &mut self,
        count: usize,
        visible: usize,
        selected: Option<usize>,
    ) -> Range<usize> {
        self.last_top = count.saturating_sub(visible);
        let seen = selected.map(|row| (row, visible));
        if let Some(row) = selected
            && seen != self.seen
        {
            self.top = self
                .top
                .clamp((row + 1).saturating_sub(visible.max(1)), row);
        }
        self.seen = seen;
        self.top = self.top.min(self.last_top);
        self.top..count.min(self.top + visible)
    }

    /// One notch of the wheel. Example: down at the end -> stays.
    pub(super) fn wheel(&mut self, down: bool) {
        self.top = if down {
            (self.top + WHEEL_ROWS).min(self.last_top)
        } else {
            self.top.saturating_sub(WHEEL_ROWS)
        };
    }
}

/// Mark on the separator beside a column that it goes on above or below. Example: rows 5..35 of 40
/// from screen row 1 -> `▴` on row 1, `▾` on row 30.
pub(super) fn draw_scroll_marks(
    frame: &mut [RenderLine],
    separator_x: u16,
    top: u16,
    rows: &Range<usize>,
    count: usize,
) {
    let mut mark = |y: u16, sign: &str| {
        styled_overlay_text(
            frame,
            y,
            separator_x,
            sign,
            (147, 197, 253),
            (11, 16, 22),
            true,
        );
    };
    if rows.start > 0 {
        mark(top, "▴");
    }
    if rows.end < count {
        mark(top + (rows.len() as u16).saturating_sub(1), "▾");
    }
}
