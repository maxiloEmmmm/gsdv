use egui::{Align, Layout, Rect, Stroke, Ui, UiBuilder, vec2};

use crate::Theme;

/// Placement of a row summary around a table's body.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TableSummaryPlacement {
    /// Keep the summary under the header.
    Top,
    /// Keep the summary after the body and above pagination.
    #[default]
    Bottom,
}

/// Records on the current page in filtered, sorted order.
#[derive(Clone, Copy)]
pub struct TableSummaryRows<'a, Row> {
    /// Source records.
    pub(super) rows: &'a [Row],
    /// Source indexes after filtering and sorting, when applicable.
    pub(super) order: Option<&'a [usize]>,
    /// First record on the page.
    pub(super) start: usize,
    /// Number of records on the page.
    pub(super) len: usize,
}

impl<'a, Row> TableSummaryRows<'a, Row> {
    /// Read records without collecting the page. Example: `rows.iter().map(|row| row.cost).sum::<u32>()`.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &'a Row> + '_ {
        (self.start..self.start + self.len)
            .map(|position| &self.rows[self.order.map_or(position, |order| order[position])])
    }
}

/// Content placed into one summary cell.
pub struct TableSummaryCell<'a, Row> {
    /// First data column. Utility columns are accounted for automatically.
    pub column: usize,
    /// Number of adjacent data columns occupied by the cell.
    pub span: usize,
    /// UI drawn within the summary cell using the full current page.
    pub draw: &'a dyn Fn(&mut Ui, &TableSummaryRows<'_, Row>),
}

/// One summary band shared by regular and virtual tables.
pub struct TableSummary<'a, Row> {
    /// Place the summary above or below the body.
    pub placement: TableSummaryPlacement,
    /// Exact summary row height, including its rule. A nonpositive value uses the data row height.
    pub row_height: f32,
    /// Summary rows in display order, each with its column positions and renderers.
    pub rows: &'a [&'a [TableSummaryCell<'a, Row>]],
}

impl<Row> TableSummary<'_, Row> {
    /// Use the body row height when the summary has no explicit height. Example: zero inherits 55 points.
    pub(super) fn height(&self, fallback: f32) -> f32 {
        if self.row_height.is_finite() && self.row_height > 0.0 {
            self.row_height
        } else {
            fallback
        }
    }
}

/// Paint a summary background and border. Example: a fixed footer uses the table surface.
pub(super) fn paint_band(ui: &Ui, rect: Rect, top: bool) {
    let theme = Theme::current(ui);
    let painter = ui.painter();
    painter.rect_filled(rect, 0, theme.surface);
    let y = if top {
        rect.top() + 0.5
    } else {
        rect.bottom() - 0.5
    };
    painter.hline(rect.x_range(), y, Stroke::new(1.0, theme.hover_fill));
}

/// Call a summary renderer inside its clipped span. Example: a two-column total wraps within those columns.
pub(super) fn draw_cell<Row>(
    ui: &mut Ui,
    id: egui::Id,
    rect: Rect,
    clip: Rect,
    cell: &TableSummaryCell<'_, Row>,
    page: &TableSummaryRows<'_, Row>,
) {
    let clip = rect.intersect(clip).intersect(ui.clip_rect());
    if !clip.is_positive() {
        return;
    }
    let inset = rect.shrink2(vec2(16.0_f32.min(rect.width() * 0.4), 0.0));
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(inset)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.set_clip_rect(clip);
    (cell.draw)(&mut child, page);
}
