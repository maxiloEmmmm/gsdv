//! The line between the left part of the NMK view and its center: dragged with the mouse, thick
//! under the pointer like the lines between Agent panes. The width is the one the desktop keeps too
//! (`NmkPlace::side_width`, in points of 8 to a column).
use super::nmk_side::{BG, DIM, HEAD, put};
use super::*;

/// Narrowest left part the user can drag to, in columns.
const SIDE_MIN: u16 = 30;
/// Columns the center keeps beside the line, also with a panel docked on its other side.
pub(super) const CENTER_MIN: u16 = 30;
/// Points of one column.
const COLUMN: u16 = 8;

/// The line as last drawn and what the pointer does with it.
#[derive(Default)]
pub(super) struct Edge {
    /// The whole view, e.g. columns 28 to 160.
    area: TuiRect,
    /// The line, one column wide.
    line: TuiRect,
    /// The button went down on it and is still held.
    dragging: bool,
    /// The pointer is over it.
    hovered: bool,
}

/// Columns of the left part: what the user dragged it to as far as there is room, else a share of
/// the view. Example: (140, None) -> 63; (140, Some(320)) -> 40; (75, Some(480)) -> 44.
fn side_columns(width: u16, dragged: Option<u16>) -> u16 {
    match dragged {
        Some(points) => (points / COLUMN)
            .min(width.saturating_sub(CENTER_MIN + 1))
            .max(SIDE_MIN),
        None => (width * 45 / 100).clamp(SIDE_MIN, 66),
    }
    .min(width)
}

/// Columns the view keeps beside a docked panel: the list as wide as the user dragged it (else at
/// its narrowest), the line and the center; the list gives way first when that is more than `most`.
/// Example: (180, Some(320)) -> 71; (65, Some(320)) -> 65; (50, _) -> 61.
pub(super) fn view_min(most: u16, dragged: Option<u16>) -> u16 {
    let side = dragged.map_or(SIDE_MIN, |points| (points / COLUMN).max(SIDE_MIN));
    (side + 1 + CENTER_MIN)
        .min(most)
        .max(SIDE_MIN + 1 + CENTER_MIN)
}

impl Edge {
    /// Place the line for `area` and draw it; returns the left part. Example: 140 columns, never
    /// dragged -> the left 63.
    pub(super) fn draw(
        &mut self,
        frame: &mut [RenderLine],
        area: TuiRect,
        dragged: Option<u16>,
    ) -> TuiRect {
        let side = TuiRect::new(
            area.x,
            area.y,
            side_columns(area.width, dragged),
            area.height,
        );
        self.area = area;
        self.line = TuiRect::new(side.right(), area.y, 1, area.height);
        let (glyph, color) = if self.dragging || self.hovered {
            ("┃", HEAD)
        } else {
            ("│", DIM)
        };
        for y in area.y..area.bottom() {
            put(
                frame,
                TuiRect::new(side.right(), y, 1, 1),
                glyph,
                color,
                BG,
                false,
            );
        }
        side
    }

    /// Take what concerns the line: (consumed, to be drawn again, the new width in points).
    /// Example: held and moved to column 68 of a view that begins at 28 -> (true, true, Some(320)).
    pub(super) fn mouse(&mut self, event: &MouseEvent) -> (bool, bool, Option<u16>) {
        let over = self.line.contains(event.column, event.row);
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) if over => {
                self.dragging = true;
                (true, true, None)
            }
            MouseEventKind::Drag(MouseButton::Left) if self.dragging => {
                let wanted = event.column.saturating_sub(self.area.x);
                let columns = side_columns(self.area.width, Some(wanted.saturating_mul(COLUMN)));
                (true, true, Some(columns * COLUMN))
            }
            MouseEventKind::Up(MouseButton::Left) if self.dragging => {
                self.dragging = false;
                self.hovered = over;
                (true, true, None)
            }
            MouseEventKind::Moved => {
                // A release outside the terminal window never arrives.
                self.dragging = false;
                let changed = self.hovered != over;
                self.hovered = over;
                (false, changed, None)
            }
            _ => (false, false, None),
        }
    }
}
