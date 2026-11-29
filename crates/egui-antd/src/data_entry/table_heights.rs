use std::hash::Hash;

use egui::Ui;
use egui_kit::helper::virtual_list::VirtualList;

/// Geometry retained by the table owner between frames for variable-height rows.
/// Example: keep one instance per scrolling table and pass it to `TableVariableRows`.
pub struct TableRowHeights<Key> {
    /// Measured record heights and stable-key positions for the current display order.
    pub(super) list: VirtualList<Key>,
    /// Last page, source revision, and projected row count.
    pub(super) projection: Option<u64>,
    /// Host revision for the previous full, unsorted, unfiltered flat source, suitable for direct key lookup.
    pub(super) source_revision: Option<u64>,
    /// Visible column widths and padding used to measure the previous frame.
    pub(super) widths: Vec<f32>,
    /// Top record and distance into its group, including any expanded detail.
    pub(super) anchor: Option<(Key, f32)>,
}

impl<Key: Eq + Hash + Clone> TableRowHeights<Key> {
    /// Start a new viewport with an estimated row height. Example: `new(55.0)`.
    pub fn new(estimated_height: f32) -> Self {
        Self {
            list: VirtualList::new(estimated_height),
            projection: None,
            source_revision: None,
            widths: Vec::new(),
            anchor: None,
        }
    }

    /// Update a known offscreen record after loading its content. Example: image loaded → 120 points.
    pub fn set_height(&mut self, key: &Key, height: f32) -> bool {
        self.list
            .index_of(key)
            .is_some_and(|index| self.list.measure(index, height))
    }

    /// Remeasure after a font or density change. Example: new font metrics → discard known heights.
    pub fn invalidate_measurements(&mut self) {
        self.list.invalidate_measurements();
    }
}

/// Variable-height options for the existing scrolling table, including pinned or grouped columns.
pub struct TableVariableRows<'a, Row, Key> {
    /// Cache owned by the application and dedicated to this viewport.
    pub heights: &'a mut TableRowHeights<Key>,
    /// Change when a record key, order, or sort/filter input changes in place.
    /// Pagination, sorting controls, column widths, and tree disclosure are detected automatically.
    pub revision: u64,
    /// Compute the full record height including vertical padding and divider.
    /// Widths are usable content widths by original data-column index, or zero for hidden columns.
    /// Only mounted rows are measured. Example: wrapped text height + 33 points of padding and rule.
    pub measure: &'a dyn Fn(&Ui, &Row, &[f32]) -> f32,
}

/// Measure wrapped Ant typography with the same font and line height as the cell painter.
/// Example: `table_text_height(ui, TextKind::Body, notes, widths[1]) + 33.0`.
pub fn table_text_height(ui: &Ui, kind: crate::TextKind, text: &str, width: f32) -> f32 {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width.max(1.0);
    job.append(text, 0.0, crate::display::typography_format(ui, kind));
    ui.painter().layout_job(job).size().y
}
