use std::ops::Range;

use egui::{Align2, Id, Rect, Sense, Ui, WidgetInfo, accesskit::Role};

use super::columns::column_visible;

/// A title spanning consecutive data columns, with optional nested titles.
pub struct TableHeaderGroup<'a> {
    /// Display name above the leaf headers.
    pub title: &'a str,
    /// Zero-based data columns in this group. Example: `1..4` covers columns 1, 2 and 3.
    pub columns: Range<usize>,
    /// Subgroups with disjoint ranges contained by this group's range.
    pub children: &'a [TableHeaderGroup<'a>],
}

/// Validated header bands indexed by data column.
pub(super) struct HeaderLayout<'a> {
    /// Number of bands including the leaf headers.
    pub(super) rows: usize,
    /// Starting band per data column. Shorter branches occupy all bands below this.
    pub(super) leaf_rows: Vec<usize>,
    /// Titles and bands for the visible group ancestors.
    pub(super) groups: Vec<HeaderBand<'a>>,
}

/// One projected span above the leaf headers.
pub(super) struct HeaderBand<'a> {
    /// Accessible title shown across the interval.
    pub(super) title: &'a str,
    /// Zero-based interval of data columns.
    pub(super) columns: Range<usize>,
    /// Zero-based vertical band.
    pub(super) row: usize,
}

impl<'a> HeaderLayout<'a> {
    /// Resolve disjoint group spans and implied leaf heights. Example: ungrouped columns start at row 0.
    pub(super) fn new(
        groups: &'a [TableHeaderGroup<'a>],
        columns: usize,
        visible: &[bool],
    ) -> Self {
        let mut layout = Self {
            rows: 1,
            leaf_rows: vec![0; columns],
            groups: Vec::new(),
        };
        layout.add_groups(groups, 0..columns, 0, visible);
        layout
    }

    /// Add the first valid group covering each column at this level.
    fn add_groups(
        &mut self,
        groups: &'a [TableHeaderGroup<'a>],
        parent: Range<usize>,
        row: usize,
        visible: &[bool],
    ) {
        // Invalid or overlapping spans could otherwise draw twice over the same
        // leaf controls. Ignore them so those columns remain individually usable.
        for group in groups {
            let span = group.columns.clone();
            if span.is_empty()
                || span.start < parent.start
                || span.end > parent.end
                || !span.clone().any(|column| column_visible(visible, column))
                || self.leaf_rows[span.clone()]
                    .iter()
                    .any(|depth| *depth != row)
            {
                continue;
            }
            self.leaf_rows[span.clone()].fill(row + 1);
            self.rows = self.rows.max(row + 2);
            self.groups.push(HeaderBand {
                title: group.title,
                columns: span.clone(),
                row,
            });
            self.add_groups(group.children, span, row + 1, visible);
        }
    }
}

/// Center a group title in both directions. Example: "Address" stays above both leaf columns.
pub(super) fn group_title(ui: &mut Ui, id: Id, cell: Rect, clip: Rect, title: &str) {
    let clip = cell.intersect(clip).intersect(ui.clip_rect());
    if !clip.is_positive() {
        return;
    }
    let mut text = egui::text::LayoutJob::default();
    text.append(
        title,
        0.0,
        crate::display::typography_format(ui, crate::TextKind::Strong),
    );
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(text));
    let text_rect = Align2::CENTER_CENTER.align_size_within_rect(galley.size(), cell);
    let response = ui.interact(text_rect.intersect(clip), id, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::ColumnHeader, ui.is_enabled(), title));
    ui.painter()
        .with_clip_rect(clip)
        .galley(text_rect.min, galley, egui::Color32::PLACEHOLDER);
}
