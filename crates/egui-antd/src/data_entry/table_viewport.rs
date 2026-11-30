use std::{
    collections::{BTreeSet, HashMap},
    hash::Hash,
    ops::Range,
};

use egui::{
    Align, Color32, Direction, Layout, Pos2, Rect, ScrollArea, Shape, Stroke, Ui, UiBuilder, Vec2,
    pos2, scroll_area::ScrollBarVisibility, vec2,
};

use crate::{PaginationOptions, PaginationState, Theme, pagination_with};

use super::{
    Table, TableColumnDisplay, TableExpansion, TableExpansionBehavior, TableHeaderGroup,
    TablePaginationPlacement, TableRowHeights, TableSelection, TableSelectionAction,
    TableSelectionMode, TableState, TableSummary, TableSummaryPlacement, TableSummaryRows,
    TableTree, TableVariableRows,
    columns::{column_visible, visible_columns},
    data_text,
    expand::expansion_ui,
    header::{HeaderLayout, group_title},
    row_id, scrollbar, summary,
    tree::{VirtualTreeRow, VirtualTreeRuns},
};

/// Position a table column independently of the horizontal scroll.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TableColumnPin {
    /// Keep the column attached to the left edge.
    Start,
    /// Scroll with the center columns.
    #[default]
    Scroll,
    /// Keep the column attached to the right edge.
    End,
}

/// Number of rows and columns covered by a cell.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TableSpan {
    /// Rows covered starting at the current row. Zero hides the cell.
    pub rows: usize,
    /// Columns covered starting at the current column. Zero hides the cell.
    pub columns: usize,
}

impl Default for TableSpan {
    /// Return one ordinary cell. Example: both dimensions equal one.
    fn default() -> Self {
        Self {
            rows: 1,
            columns: 1,
        }
    }
}

/// Viewport, sticky columns, and spans for a table whose rows have a known height.
pub struct TableViewport<'a, Row> {
    /// Body viewport height in points.
    pub height: f32,
    /// Exact height of each row, including its divider.
    pub row_height: f32,
    /// Per-data-column pin positions, from left to right. Omitted positions scroll.
    pub pins: &'a [TableColumnPin],
    /// Add a leading column showing each record's position across all pages.
    pub row_numbers: bool,
    /// Cell geometry by record, sorted row and data column. Spans end at page and pin boundaries.
    pub span: Option<fn(&Row, usize, usize) -> TableSpan>,
    /// Maximum vertical span. This bounds how many earlier rows are checked when scrolling.
    pub max_row_span: usize,
    /// One-shot request to bring a zero-based sorted row to the top and select its page.
    pub scroll_to_row: Option<usize>,
}

/// Align a record within the scrolling body, excluding the header and summary.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TableScrollAlignment {
    /// Scroll only far enough to reveal the target.
    #[default]
    Nearest,
    /// Align the top of the row with the top of the viewport.
    Start,
    /// Align both vertical centers.
    Center,
    /// Align the bottom of the row with the bottom of the viewport.
    End,
}

/// One-shot vertical position request within a rendered table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TableScrollTo<Key> {
    /// Find a row by its zero-based position after applying active sorters and filters.
    Index(usize, TableScrollAlignment),
    /// Reveal a stable row key and navigate to its page when needed.
    Key(Key, TableScrollAlignment),
    /// Set a vertical offset in points within the current page.
    Top(f32),
    /// Place a stable key the given number of points below the viewport top.
    KeyOffset(Key, f32),
}

/// Optional grouped headings, details, totals and navigation for a virtual table.
pub struct TableViewportFeatures<'a, Row, Key> {
    /// Render the header bands and their controls. Default: true.
    pub show_header: bool,
    /// Override the height of each header band independently of the rows.
    pub header_height: Option<f32>,
    /// Use the specified horizontal cell inset. Example: compact tables use eight points.
    pub cell_padding: Option<f32>,
    /// Draw the grid lines and the outer border.
    pub bordered: bool,
    /// Apply the Ant hover fill when the pointer crosses a row. Default: true.
    pub row_hoverable: bool,
    /// Preserve the supplied column order and pin each column only after it reaches its sticky edge.
    pub preserve_pin_gaps: bool,
    /// Reset vertical scrolling after pagination, sorting, or filtering changes. Default: true.
    pub scroll_to_first_row_on_change: bool,
    /// Place pagination above or below the viewport. The default uses the automatic bottom pager.
    pub pagination: Option<TablePaginationPlacement>,
    /// Enable the page-size selector and retain its size. The table state owns the current page.
    pub pagination_state: Option<&'a mut PaginationState>,
    /// Insert disclosure and selection tracks before specific data columns.
    pub utility_columns: TableUtilityColumns,
    /// Groups spanning the data columns above any leaf headings.
    pub headers: &'a [TableHeaderGroup<'a>],
    /// Number of columns spanned by each leaf heading. Zero suppresses a covered heading.
    pub header_spans: &'a [usize],
    /// Visibility options indexed by the original data columns.
    pub column_display: &'a [TableColumnDisplay<'a>],
    /// Optional actions offered next to the select-page checkbox.
    pub selection_actions: &'a [TableSelectionAction<'a, Key>],
    /// Sticky total rows before or after the scrolling body.
    pub summary: Option<&'a TableSummary<'a, Row>>,
    /// Configured detail rows and the caller's expanded keys.
    pub expansion: Option<TableViewportExpansion<'a, Row, Key>>,
    /// Disclosure semantics when detail rows are enabled.
    pub expansion_behavior: TableExpansionBehavior,
    /// Borrowed index for direct key lookup and sparse detail geometry.
    pub index: Option<&'a TableRowIndex<'a, Row, Key>>,
    /// Measure visible records using caller-owned keyed geometry. Example: a wrapping address column.
    pub variable_rows: Option<TableVariableRows<'a, Row, Key>>,
    /// One-shot request consumed by the caller. It takes precedence over `scroll_to_row`.
    pub scroll_to: Option<TableScrollTo<Key>>,
}

impl<Row, Key> Default for TableViewportFeatures<'_, Row, Key> {
    /// Start with a flat table. Example: add only `scroll_to` for a one-shot navigation request.
    fn default() -> Self {
        Self {
            show_header: true,
            header_height: None,
            cell_padding: None,
            bordered: false,
            row_hoverable: true,
            preserve_pin_gaps: false,
            scroll_to_first_row_on_change: true,
            pagination: None,
            pagination_state: None,
            utility_columns: TableUtilityColumns::default(),
            headers: &[],
            header_spans: &[],
            column_display: &[],
            selection_actions: &[],
            summary: None,
            expansion: None,
            expansion_behavior: TableExpansionBehavior::default(),
            index: None,
            variable_rows: None,
            scroll_to: None,
        }
    }
}

/// Optional positions of utility columns within the supplied data columns.
#[derive(Clone, Copy, Debug, Default)]
pub struct TableUtilityColumns {
    /// Data index before which the disclosure column appears. None keeps it pinned at the start.
    pub expand_before: Option<usize>,
    /// Data index before which the selection column appears. None keeps it pinned at the start.
    pub select_before: Option<usize>,
}

/// Bounds for the current table viewport after layout.
pub struct TableViewportOutput {
    /// Sorted zero-based indexes whose records or expanded details intersect the body viewport.
    pub visible_rows: Range<usize>,
    /// Horizontal and vertical scroll offsets in points.
    pub scroll_offset: Vec2,
}

/// Scratch indexes available to any table in one egui context.
#[derive(Clone, Default)]
struct ViewportOrderBuffer {
    /// Previous capacity, cleared before every projection.
    indexes: Vec<usize>,
}

/// Host-owned expansion state for a table that virtualizes its rows.
pub struct TableViewportExpansion<'a, Row, Key> {
    /// Keys whose details are open, including keys on other pages.
    pub expanded: &'a mut BTreeSet<Key>,
    /// Detail renderer and disclosure column options shared with the paginated table.
    pub options: TableExpansion<'a, Row>,
    /// Exact detail height, including its divider. Invalid values use 55 points.
    pub detail_height: f32,
}

/// Index the caller's borrowed rows once for sparse virtual expansion.
///
/// Recreate the index with a changed row slice or after modifying a key through
/// interior mutability. Keep the row-key callback stable for the borrowed data.
pub struct TableRowIndex<'a, Row, Key> {
    /// Row slice whose positions the index describes.
    rows: &'a [Row],
    /// Key callback used to build the map.
    row_key: fn(&Row) -> Key,
    /// Original row positions by their stable key.
    positions: HashMap<Key, usize>,
}

impl<Row, Key> TableRowIndex<'_, Row, Key> {
    /// Check whether a table still uses the indexed data. Example: replacing the slice falls back to a scan.
    fn matches(&self, rows: &[Row], row_key: fn(&Row) -> Key) -> bool {
        std::ptr::eq(self.rows, rows) && std::ptr::fn_addr_eq(self.row_key, row_key)
    }
}

impl<'a, Row, Key: Eq + Hash> TableRowIndex<'a, Row, Key> {
    /// Index stable, unique keys in the borrowed data. Example: build once before rendering a table with a large row slice.
    pub fn new(rows: &'a [Row], row_key: fn(&Row) -> Key) -> Self {
        let mut positions = HashMap::with_capacity(rows.len());
        for (position, row) in rows.iter().enumerate() {
            positions.entry(row_key(row)).or_insert(position);
        }
        Self {
            rows,
            row_key,
            positions,
        }
    }
}

/// A data or utility column with a measured position in the unscrolled layout.
struct Track {
    /// Horizontal position before scrolling.
    x: f32,
    /// Width in points.
    width: f32,
    /// Horizontal placement when scrolling.
    pin: TableColumnPin,
    /// Offset from the pinned edge, ignoring intervening scrolling tracks.
    sticky_offset: f32,
    /// What to draw in this track.
    kind: TrackKind,
}

/// Content rendered in one table track.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TrackKind {
    /// Toggle one detail row.
    Expand,
    /// Select one record.
    Select,
    /// Show a record's ordinal.
    Number,
    /// Call the column's cell renderer.
    Data(usize),
}

/// Track geometry shared by the sticky header and scrolling body.
struct Tracks {
    /// Columns in visual order.
    items: Vec<Track>,
    /// Full horizontal content extent.
    width: f32,
    /// Width occupied by leading pinned tracks.
    start: f32,
    /// Width occupied by trailing pinned tracks.
    end: f32,
    /// Whether to use sticky thresholds in the supplied column order.
    preserve_gaps: bool,
    /// Custom horizontal padding applied to header and body cells.
    cell_padding: Option<f32>,
    /// Paint vertical dividers and an outer stroke.
    bordered: bool,
}

/// Row indexes of one page in either input or computed sort order.
struct TablePage<'a> {
    /// Positions included in this page.
    range: Range<usize>,
    /// Computed record order when sorting or filtering is active.
    order: Option<&'a [usize]>,
}

/// Borrowed geometry and selection state for the expanded tree page.
struct ViewportTree<'a, 'tree, Row, Key> {
    /// Nested row configuration owned by the caller.
    options: &'a mut TableTree<'tree, Row, Key>,
    /// Live projection of the expanded records on the current page.
    rows: ViewportTreeRows<'a, Row>,
    /// Enables linked checkboxes and supplies the derived mixed keys.
    mixed: Option<&'a BTreeSet<Key>>,
}

/// Virtual tree geometry in input or sorted and filtered order.
enum ViewportTreeRows<'a, Row> {
    /// Contiguous sibling slices when input order is visible.
    Runs(VirtualTreeRuns<'a, Row>),
    /// Individual entries when filtering or sorting changes sibling order.
    Ordered(&'a [VirtualTreeRow<'a, Row>]),
}

impl<'a, Row, Key: Copy + Ord> ViewportTree<'a, '_, Row, Key> {
    /// Return the number of rows after expanding descendants on the current page.
    fn len(&self) -> usize {
        match &self.rows {
            ViewportTreeRows::Runs(runs) => runs.len,
            ViewportTreeRows::Ordered(rows) => rows.len(),
        }
    }

    /// Resolve live row and parent references without evaluating disclosure.
    fn row(&self, index: usize) -> (&'a Row, Option<usize>) {
        match &self.rows {
            ViewportTreeRows::Runs(runs) => {
                let (row, parent, _) = runs.get(index);
                (row, parent)
            }
            ViewportTreeRows::Ordered(rows) => (rows[index].row, rows[index].parent),
        }
    }

    /// Resolve the controls drawn in the tree column of a mounted record.
    fn disclosure(&self, index: usize, key: Key) -> (usize, bool, bool) {
        match &self.rows {
            ViewportTreeRows::Runs(runs) => {
                let (row, _, depth) = runs.get(index);
                let expandable = !(self.options.children)(row).is_empty();
                (
                    depth,
                    expandable,
                    expandable && self.options.expanded.contains(&key),
                )
            }
            ViewportTreeRows::Ordered(rows) => {
                let row = &rows[index];
                (row.depth, row.expandable, row.open)
            }
        }
    }
}

impl TablePage<'_> {
    /// Return the number of records on this page. Example: 150..200 has 50 records.
    fn len(&self) -> usize {
        self.range.len()
    }

    /// Resolve a page-relative offset to an input row index.
    fn get(&self, index: usize) -> usize {
        let position = self.range.start + index;
        self.order.map_or(position, |order| order[position])
    }

    /// Iterate the rows in display order. Example: an unsorted page allocates no index vector.
    fn indexes(&self) -> impl ExactSizeIterator<Item = usize> + Clone + '_ {
        (0..self.len()).map(|index| self.get(index))
    }
}

/// Table row positions with a sparse index of open detail rows.
struct RowPositions<'a, Key> {
    /// Optional measured base positions, excluding sparse expanded details.
    variable: Option<&'a mut TableRowHeights<Key>>,
    /// Number of records on this page.
    len: usize,
    /// Height of a record, including its divider.
    height: f32,
    /// Height of each detail, including its divider.
    detail_height: f32,
    /// Page-relative indexes of records with visible details, in ascending order.
    open: Vec<usize>,
}

impl<Key: Eq + Hash + Clone> RowPositions<'_, Key> {
    /// Resolve base row height without including a detail. Example: wrapping reserves two text lines.
    fn row_height(&self, index: usize) -> f32 {
        self.variable
            .as_ref()
            .map_or(self.height, |cache| cache.list.row_height(index))
    }

    /// Restore the previous top record even after its sorted position or earlier heights changed.
    /// Example: prepending a row leaves the same record at the same viewport pixel.
    fn anchored_offset(&self) -> Option<f32> {
        let cache = self.variable.as_ref()?;
        let (key, inset) = cache.anchor.as_ref()?;
        let index = cache.list.index_of(key)?;
        let group = self.top(index + 1) - self.top(index);
        Some(self.top(index) + inset.min((group - 0.5).max(0.0)))
    }
    /// Map an index to its vertical content position. Example: one earlier open row adds one detail height.
    fn top(&self, index: usize) -> f32 {
        let details = self.open.partition_point(|open| *open < index);
        self.variable.as_ref().map_or_else(
            || index as f32 * self.height,
            |cache| cache.list.row_top(index),
        ) + details as f32 * self.detail_height
    }

    /// Resolve an aligned row to a vertical viewport offset. Example: a fully visible row leaves Nearest unchanged.
    fn aligned(&self, index: usize, height: f32, current: f32, align: TableScrollAlignment) -> f32 {
        let top = self.top(index);
        let bottom = top + self.row_height(index);
        match align {
            TableScrollAlignment::Start => top,
            TableScrollAlignment::End => bottom - height,
            TableScrollAlignment::Center => (top + bottom - height) * 0.5,
            TableScrollAlignment::Nearest if top < current => top,
            TableScrollAlignment::Nearest if bottom > current + height => top.min(bottom - height),
            TableScrollAlignment::Nearest => current,
        }
    }

    /// Return the first row with a group bottom below the pointer. Example: a point in a detail maps to its record.
    fn row_at(&self, position: f32) -> usize {
        if self.open.is_empty() {
            if let Some(cache) = &self.variable {
                return cache.list.visible_range(position, 0.0).start;
            }
            return ((position / self.height).floor() as usize).min(self.len);
        }
        let mut start = 0;
        let mut end = self.len;
        while start < end {
            let middle = start + (end - start) / 2;
            if self.top(middle + 1) > position {
                end = middle;
            } else {
                start = middle + 1;
            }
        }
        start
    }

    /// Find mounted record groups. Example: a viewport ending on the next row's top excludes that row.
    fn visible(&self, start: f32, end: f32) -> Range<usize> {
        if self.open.is_empty() {
            if let Some(cache) = &self.variable {
                return cache.list.visible_range(start, end - start);
            }
            let first = ((start / self.height).floor() as usize).min(self.len);
            let last = ((end / self.height).ceil() as usize).min(self.len);
            return first..last.max(first);
        }
        let first = self.row_at(start);
        let last_group = self.row_at(end);
        let last = usize::from(last_group < self.len && self.top(last_group) < end) + last_group;
        first..last.max(first)
    }

    /// End the visible part of a merged cell before an inserted detail. Example: a detail below the first row caps the cell there.
    fn span_bottom(&self, index: usize, rows: usize) -> f32 {
        let end = index + rows - 1;
        let next_open = self
            .open
            .get(self.open.partition_point(|open| *open < index));
        let last = next_open.copied().map_or(end, |open| open.min(end));
        self.top(last) + self.row_height(last)
    }
}

impl Tracks {
    /// Measure utility and caller-defined columns. Example: a row number occupies forty-eight points.
    fn new<Row, Key>(
        table: &Table<'_, Row, Key>,
        options: &TableViewport<'_, Row>,
        expand_width: Option<f32>,
        visible: &[bool],
        select_width: f32,
        preserve_gaps: bool,
        utility: TableUtilityColumns,
    ) -> Self {
        let column_count = table.columns.len();
        let position = |before: Option<usize>| {
            (
                before.unwrap_or(0).min(column_count),
                if before.is_some() {
                    TableColumnPin::Scroll
                } else {
                    TableColumnPin::Start
                },
            )
        };
        let (expand_before, expand_pin) = position(utility.expand_before);
        let (select_before, select_pin) = position(utility.select_before);
        let utilities = [
            expand_width.map(|width| (expand_before, (TrackKind::Expand, width, expand_pin))),
            table
                .selectable
                .then_some((select_before, (TrackKind::Select, select_width, select_pin))),
            options
                .row_numbers
                .then_some((0, (TrackKind::Number, 48.0, TableColumnPin::Start))),
        ];
        let source = (0..=column_count).flat_map(|index| {
            let with_utility = utilities
                .into_iter()
                .flatten()
                .filter(move |(before, _)| *before == index)
                .map(|(_, track)| track);
            let data = table
                .columns
                .get(index)
                .filter(|_| column_visible(visible, index))
                .map(|column| {
                    (
                        TrackKind::Data(index),
                        column.width.map_or(150.0, |width| positive(width, 150.0)),
                        options.pins.get(index).copied().unwrap_or_default(),
                    )
                });
            with_utility.chain(data)
        });
        let mut tracks = Self {
            items: Vec::with_capacity(table.columns.len() + utilities.iter().flatten().count()),
            width: 0.0,
            start: 0.0,
            end: 0.0,
            preserve_gaps,
            cell_padding: None,
            bordered: false,
        };
        if preserve_gaps {
            for (kind, width, pin) in source {
                tracks.push(kind, width, pin);
            }
        } else {
            for pin in [
                TableColumnPin::Start,
                TableColumnPin::Scroll,
                TableColumnPin::End,
            ] {
                for (kind, width, placement) in source.clone() {
                    if placement == pin {
                        tracks.push(kind, width, pin);
                    }
                }
            }
        }
        let mut end = 0.0;
        for track in tracks.items.iter_mut().rev() {
            if track.pin == TableColumnPin::End {
                track.sticky_offset = end;
                end += track.width;
            }
        }
        tracks
    }

    /// Register a track in layout order. Example: the second left pin starts after the first pin's width.
    fn push(&mut self, kind: TrackKind, width: f32, pin: TableColumnPin) {
        self.items.push(Track {
            kind,
            width,
            pin,
            x: self.width,
            sticky_offset: self.start,
        });
        self.width += width;
        match pin {
            TableColumnPin::Start => self.start += width,
            TableColumnPin::End => self.end += width,
            TableColumnPin::Scroll => {}
        }
    }

    /// Calculate the visible area of a pinned or scrolling band. Example: body cells clip behind frozen columns.
    fn band(&self, clip: Rect, pin: TableColumnPin) -> Rect {
        let start = (clip.left() + self.start).min(clip.right());
        let end = (clip.right() - self.end).max(start);
        match pin {
            TableColumnPin::Start => Rect::from_min_max(clip.min, pos2(start, clip.bottom())),
            TableColumnPin::Scroll => {
                Rect::from_min_max(pos2(start, clip.top()), pos2(end, clip.bottom()))
            }
            TableColumnPin::End => Rect::from_min_max(pos2(end, clip.top()), clip.max),
        }
    }

    /// Find the band between currently stuck columns. Example: a pin separated by a gap occupies no edge space until it sticks.
    fn scrolling_band(&self, viewport: Rect, offset: f32) -> Rect {
        if !self.preserve_gaps {
            return self.band(viewport, TableColumnPin::Scroll);
        }
        let mut left = viewport.left();
        let mut right = viewport.right();
        for track in &self.items {
            let natural = viewport.left() - offset + track.x;
            match track.pin {
                TableColumnPin::Start if natural <= viewport.left() + track.sticky_offset => {
                    left = left.max(viewport.left() + track.sticky_offset + track.width);
                }
                TableColumnPin::End
                    if natural + track.width >= viewport.right() - track.sticky_offset =>
                {
                    right = right.min(viewport.right() - track.sticky_offset - track.width);
                }
                _ => {}
            }
        }
        left = left.min(viewport.right());
        Rect::from_min_max(
            pos2(left, viewport.top()),
            pos2(right.max(left), viewport.bottom()),
        )
    }

    /// Clip a track at the active sticky edges. Example: a scrolling cell cannot receive pointer hits underneath a pin.
    fn track_band(&self, clip: Rect, scrolling: Rect, pin: TableColumnPin) -> Rect {
        if !self.preserve_gaps {
            return self.band(clip, pin);
        }
        match pin {
            TableColumnPin::Start => clip.intersect(Rect::from_min_max(
                clip.min,
                pos2(scrolling.right(), clip.bottom()),
            )),
            TableColumnPin::Scroll => clip.intersect(scrolling),
            TableColumnPin::End => clip.intersect(Rect::from_min_max(
                pos2(scrolling.left(), clip.top()),
                clip.max,
            )),
        }
    }

    /// Project one track into the viewport. Example: a leading track remains anchored at the left.
    fn x(&self, track: &Track, origin: f32, clip: Rect) -> f32 {
        if self.preserve_gaps {
            let natural = origin + track.x;
            return match track.pin {
                TableColumnPin::Start => natural.max(clip.left() + track.sticky_offset),
                TableColumnPin::Scroll => natural,
                TableColumnPin::End => {
                    natural.min(clip.right() - track.sticky_offset - track.width)
                }
            };
        }
        match track.pin {
            TableColumnPin::Start => clip.left() + track.x,
            TableColumnPin::Scroll => origin + track.x,
            TableColumnPin::End => clip.right() - (self.width - track.x),
        }
    }
}

impl<'a, Row, Key: Copy + Ord + Hash> Table<'a, Row, Key> {
    /// Build one key index for the current immutable row data. Example: store alongside the table's row slice.
    pub fn index_rows(&self) -> TableRowIndex<'a, Row, Key> {
        TableRowIndex::new(self.rows, self.row_key)
    }

    /// Draw a table with a bounded scrolling body and a sticky header. Example: only visible rows render in a 400-point viewport.
    pub fn show_with_viewport(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        options: &TableViewport<'_, Row>,
    ) -> TableViewportOutput {
        self.show_with_viewport_selection(ui, state, options, &TableSelection::default())
    }

    /// Draw a virtual table with selection options. Example: lock rows by record or use single selection.
    pub fn show_with_viewport_selection(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        options: &TableViewport<'_, Row>,
        selection: &TableSelection<Row>,
    ) -> TableViewportOutput {
        self.show_viewport_features(
            ui,
            state,
            options,
            selection,
            TableViewportFeatures::default(),
        )
    }

    /// Render page totals beside the viewport. Example: a bottom summary remains visible during vertical scrolling.
    pub fn show_viewport_with_summary(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        options: &TableViewport<'_, Row>,
        selection: &TableSelection<Row>,
        summary: &TableSummary<'_, Row>,
    ) -> TableViewportOutput {
        self.show_viewport_features(
            ui,
            state,
            options,
            selection,
            TableViewportFeatures {
                summary: Some(summary),
                ..TableViewportFeatures::default()
            },
        )
    }

    /// Render details within the virtual viewport. Example: opening record 42 adds one 55-point detail panel.
    ///
    /// The detail panel stays anchored to the viewport's horizontal edges. A merged cell spanning
    /// an opened record ends above the first expanded detail to keep both regions independently interactive.
    pub fn show_expandable_with_viewport(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        options: &TableViewport<'_, Row>,
        selection: &TableSelection<Row>,
        expansion: TableViewportExpansion<'_, Row, Key>,
    ) -> TableViewportOutput {
        self.show_expandable_viewport_with_behavior(
            ui,
            state,
            options,
            selection,
            expansion,
            TableExpansionBehavior::default(),
            None,
        )
    }

    /// Render sparse expansion using a borrowed row index. Example: two expanded keys need two index lookups.
    ///
    /// The borrowed index must describe this table's row keys. If its row slice or key
    /// callback differs, the table resolves expansion against its live rows.
    pub fn show_indexed_expandable_with_viewport(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        options: &TableViewport<'_, Row>,
        selection: &TableSelection<Row>,
        expansion: TableViewportExpansion<'_, Row, Key>,
        index: &TableRowIndex<'_, Row, Key>,
    ) -> TableViewportOutput {
        self.show_expandable_viewport_with_behavior(
            ui,
            state,
            options,
            selection,
            expansion,
            TableExpansionBehavior::default(),
            Some(index),
        )
    }

    /// Configure virtual row disclosure and optionally reuse a borrowed index.
    ///
    /// Example: hide the disclosure column and enable the full row as a keyboard and pointer target.
    #[allow(clippy::too_many_arguments)]
    pub fn show_expandable_viewport_with_behavior(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        options: &TableViewport<'_, Row>,
        selection: &TableSelection<Row>,
        expansion: TableViewportExpansion<'_, Row, Key>,
        behavior: TableExpansionBehavior,
        index: Option<&TableRowIndex<'_, Row, Key>>,
    ) -> TableViewportOutput {
        self.show_viewport_features(
            ui,
            state,
            options,
            selection,
            TableViewportFeatures {
                expansion: Some(expansion),
                expansion_behavior: behavior,
                index,
                ..TableViewportFeatures::default()
            },
        )
    }

    /// Render virtual rows with any combination of grouped headings, details, totals and navigation.
    ///
    /// Example: pass `TableScrollTo::Key(key, TableScrollAlignment::Nearest)` for one frame
    /// to reveal a record while keeping the current offset when it is fully visible.
    pub fn show_viewport_features(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        options: &TableViewport<'_, Row>,
        selection: &TableSelection<Row>,
        features: TableViewportFeatures<'_, Row, Key>,
    ) -> TableViewportOutput {
        self.show_viewport_impl(ui, state, options, selection, features, None)
    }

    /// Virtualize expanded branches with sticky columns and optional linked checkboxes.
    ///
    /// Example: a thousand expanded children only draw cells whose rows intersect the viewport.
    /// Pagination and `scroll_to_row` address root records. The output range addresses
    /// the flattened rows on the displayed page.
    pub fn show_tree_with_viewport(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        options: &TableViewport<'_, Row>,
        selection: &TableSelection<Row>,
        tree: TableTree<'_, Row, Key>,
        linked: bool,
    ) -> TableViewportOutput {
        self.show_tree_with_viewport_features(
            ui,
            state,
            options,
            selection,
            tree,
            linked,
            TableViewportFeatures::default(),
        )
    }

    /// Render a virtual tree with grouped headers, pinned totals, responsive columns and page actions.
    ///
    /// The summary receives the sorted, filtered root records on the current page.
    /// Tree disclosure takes precedence over expanded detail rows.
    /// Index and key scroll requests address root records, including roots on other pages.
    /// Example: use a fixed top summary for root totals that stays visible while children scroll.
    #[allow(clippy::too_many_arguments)]
    pub fn show_tree_with_viewport_features(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        options: &TableViewport<'_, Row>,
        selection: &TableSelection<Row>,
        tree: TableTree<'_, Row, Key>,
        linked: bool,
        mut features: TableViewportFeatures<'_, Row, Key>,
    ) -> TableViewportOutput {
        features.expansion = None;
        self.show_viewport_impl(
            ui,
            state,
            options,
            selection,
            features,
            Some((tree, linked)),
        )
    }

    /// Render either the root page or its expanded tree rows using the same scroll projection.
    fn show_viewport_impl(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        options: &TableViewport<'_, Row>,
        selection: &TableSelection<Row>,
        features: TableViewportFeatures<'_, Row, Key>,
        tree: Option<(TableTree<'_, Row, Key>, bool)>,
    ) -> TableViewportOutput {
        let TableViewportFeatures {
            show_header,
            header_height,
            cell_padding,
            bordered,
            row_hoverable,
            preserve_pin_gaps,
            scroll_to_first_row_on_change,
            pagination,
            mut pagination_state,
            utility_columns,
            headers,
            header_spans,
            column_display,
            selection_actions,
            summary,
            mut expansion,
            expansion_behavior: behavior,
            variable_rows,
            index,
            scroll_to,
        } = features;
        let index = index.filter(|index| index.matches(self.rows, self.row_key));
        if self.selectable {
            selection.normalize(&mut state.selected);
        }
        let reorder =
            state.sort.is_some() || !state.multiple_sorts.is_empty() || !state.filters.is_empty();
        let buffer_id = egui::Id::unique("egui-antd viewport order buffer");
        let order = reorder.then(|| {
            // Take the buffer before invoking host rendering callbacks. Nested tables
            // can borrow independently without accessing this frame's row projection.
            let mut buffer = ui
                .data_mut(|data| data.remove_temp::<ViewportOrderBuffer>(buffer_id))
                .unwrap_or_default();
            self.fill_order(self.rows, state, &mut buffer.indexes);
            buffer
        });
        let order_slice = order.as_ref().map(|buffer| buffer.indexes.as_slice());
        let row_count = order_slice.map_or(self.rows.len(), <[usize]>::len);
        let mut page_size = pagination_state
            .as_ref()
            .map_or_else(
                || self.page_size.unwrap_or(row_count),
                |pager| pager.page_size,
            )
            .max(1);
        let pages = row_count.div_ceil(page_size).max(1);
        let scroll_to = scroll_to.or_else(|| {
            options
                .scroll_to_row
                .map(|index| TableScrollTo::Index(index, TableScrollAlignment::Start))
        });
        let full_flat_projection =
            tree.is_none() && !reorder && self.page_size.is_none() && pagination_state.is_none();
        let target = match scroll_to {
            Some(TableScrollTo::Index(position, _)) => (position < row_count).then_some(position),
            Some(TableScrollTo::Key(key, _) | TableScrollTo::KeyOffset(key, _)) => {
                if let Some(variable) = variable_rows.as_ref().filter(|variable| {
                    full_flat_projection
                        && variable.heights.source_revision == Some(variable.revision)
                        && variable.heights.list.len() == row_count
                }) {
                    variable.heights.list.index_of(&key)
                } else {
                    self.display_index(key, order_slice, index)
                }
            }
            _ => None,
        };
        if let Some(target) = target {
            state.page = target / page_size;
        }
        state.page = state.page.min(pages - 1);
        let layout_id = if tree.is_some() {
            self.id.with("tree viewport")
        } else if expansion.is_some() {
            self.id.with("expandable viewport")
        } else {
            self.id
        };
        if let Some(align) = pagination.and_then(|placement| placement.top) {
            self.viewport_pagination(
                ui,
                layout_id.with("top viewport pager"),
                state,
                row_count,
                &mut page_size,
                align,
                pagination_state.as_deref_mut(),
            );
            ui.add_space(12.0);
        }
        let view_id = layout_id.with("last row set");
        let row_set = row_id((
            state.page,
            if variable_rows.is_some() && self.page_size.is_none() && pagination_state.is_none() {
                0
            } else {
                page_size
            },
            state.sort,
            &state.multiple_sorts,
            &state.filters,
        ));
        let replaced = ui.data_mut(|data| {
            let previous = data.get_temp::<u64>(view_id);
            data.insert_temp(view_id, row_set);
            previous.is_some_and(|previous| previous != row_set)
        });
        if replaced {
            self.clear_selection_anchor(ui);
        }
        let replaced = scroll_to_first_row_on_change && replaced;
        let from = state.page * page_size;
        let page = TablePage {
            range: from..from.saturating_add(page_size).min(row_count),
            order: order_slice,
        };
        let visible_columns = visible_columns(ui, column_display, self.columns.len());
        let mut entries = Vec::new();
        let mut mixed = BTreeSet::new();
        let mut tree_target = None;
        let mut tree = tree;
        let mut tree = tree.as_mut().map(|(tree, linked)| {
            if !column_visible(
                &visible_columns,
                tree.column.min(self.columns.len().saturating_sub(1)),
            ) && let Some(first) = visible_columns.iter().position(|visible| *visible)
            {
                tree.column = first;
            }
            let linked =
                *linked && self.selectable && selection.mode == TableSelectionMode::Checkbox;
            if linked && !state.selected.is_empty() {
                for row in self.rows {
                    self.normalize_tree_checks(
                        row,
                        &mut state.selected,
                        &mut mixed,
                        tree,
                        selection,
                        false,
                    );
                }
            }
            let rows = if reorder {
                for (position, source) in page.indexes().enumerate() {
                    if target.is_some_and(|target| target - from == position) {
                        tree_target = Some(entries.len());
                    }
                    self.flatten_tree_row(&self.rows[source], state, tree, None, &mut entries);
                }
                ViewportTreeRows::Ordered(&entries)
            } else {
                let mut runs = VirtualTreeRuns::new();
                let mut remaining = tree.expanded.len();
                if let Some(target) = target {
                    self.collect_tree_runs(
                        &self.rows[from..target],
                        tree,
                        &mut remaining,
                        None,
                        0,
                        &mut runs,
                    );
                    tree_target = Some(runs.len);
                }
                self.collect_tree_runs(
                    &self.rows[target.unwrap_or(from)..page.range.end],
                    tree,
                    &mut remaining,
                    None,
                    0,
                    &mut runs,
                );
                ViewportTreeRows::Runs(runs)
            };
            ViewportTree {
                options: tree,
                rows,
                mixed: linked.then_some(&mixed),
            }
        });
        let display_target = tree_target.or_else(|| target.map(|target| target - from));
        let first_position = if tree.is_some() { 0 } else { from };
        let expand_width = expansion
            .as_ref()
            .filter(|_| behavior.show_expand_column)
            .map(|expansion| expansion.options.width());
        let select_width =
            if !selection_actions.is_empty() && selection.mode == TableSelectionMode::Checkbox {
                64.0
            } else {
                48.0
            };
        let mut tracks = Tracks::new(
            self,
            options,
            expand_width,
            &visible_columns,
            select_width,
            preserve_pin_gaps,
            utility_columns,
        );
        tracks.cell_padding = cell_padding;
        tracks.bordered = bordered;
        let row_height = positive(options.row_height, 55.0);
        let header_height = header_height.map_or(row_height, |height| positive(height, row_height));
        let len = tree.as_ref().map_or_else(|| page.len(), ViewportTree::len);
        let mut widths = Vec::new();
        let mut measure = None;
        let variable = variable_rows.map(|variable| {
            let cache = variable.heights;
            let projection = row_id((
                row_set,
                variable.revision,
                len,
                tree.as_ref().map(|tree| &tree.options.expanded),
            ));
            if cache.projection != Some(projection) {
                cache.list.replace_keys((0..len).map(|i| {
                    let row = tree
                        .as_ref()
                        .map_or_else(|| &self.rows[page.get(i)], |tree| tree.row(i).0);
                    (self.row_key)(row)
                }));
                cache.projection = Some(projection);
            }
            cache.source_revision = full_flat_projection.then_some(variable.revision);
            widths.resize(self.columns.len(), 0.0);
            for track in &tracks.items {
                if let TrackKind::Data(column) = track.kind {
                    widths[column] = track.width - 2.0 * cell_inset(track.width, cell_padding);
                }
            }
            if cache.widths != widths {
                if !cache.widths.is_empty() {
                    cache.list.invalidate_measurements();
                }
                cache.widths.clone_from(&widths);
            }
            measure = Some(variable.measure);
            cache
        });
        let mut positions = RowPositions {
            variable,
            len,
            height: row_height,
            detail_height: expansion
                .as_ref()
                .map_or(0.0, |expansion| positive(expansion.detail_height, 55.0)),
            open: Vec::new(),
        };
        if let Some(expansion) = expansion
            .as_ref()
            .filter(|expansion| !expansion.expanded.is_empty())
        {
            positions.open = self.open_positions(&page, expansion, index);
        }
        let view_width = tracks.width.min(ui.available_width()).max(1.0);
        let header_layout = (show_header && !headers.is_empty())
            .then(|| HeaderLayout::new(headers, self.columns.len(), &visible_columns));
        let header = show_header.then(|| {
            let rows = header_layout.as_ref().map_or(1, |layout| layout.rows);
            ui.allocate_space(vec2(view_width, header_height * rows as f32))
                .1
        });
        let summary_size = summary.map_or(0.0, |summary| {
            summary.height(row_height) * summary.rows.len() as f32
        });
        let top_summary = summary
            .filter(|summary| summary.placement == TableSummaryPlacement::Top)
            .map(|_| ui.allocate_space(vec2(view_width, summary_size)).1);
        let body_height = positive(options.height, 400.0);
        let scroll_id = layout_id.with("viewport scrollbar");
        let vertical_scroll_id = layout_id.with("vertical viewport scrollbar");
        let area_id = egui::IdSalt::new(layout_id.with("viewport"));
        let mut area = ScrollArea::both()
            .id_salt(area_id.clone())
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
            .content_margin(0)
            .max_width(view_width)
            .min_scrolled_width(view_width)
            .max_height(body_height)
            .min_scrolled_height(body_height)
            .auto_shrink([false, false]);
        if let Some(offset) = scrollbar::scrollbar_input(
            ui,
            scroll_id,
            scrollbar::ScrollAxis::Horizontal,
            "Scroll table horizontally",
        ) {
            area = area.horizontal_scroll_offset(offset);
        }
        let height = body_height.min(ui.available_height().max(0.0));
        let measure_row = |ui: &Ui, i: usize, tree: Option<&ViewportTree<'_, '_, Row, Key>>| {
            let row = tree.map_or_else(|| &self.rows[page.get(i)], |tree| tree.row(i).0);
            positive(
                measure.expect("variable row measurement")(ui, row, &widths),
                row_height,
            )
        };
        if let (Some(target), Some(cache)) = (display_target, positions.variable.as_mut()) {
            cache
                .list
                .measure(target, measure_row(ui, target, tree.as_ref()));
        }
        let last_offset = (positions.top(positions.len) - height).max(0.0);
        let offset = match scroll_to {
            Some(TableScrollTo::Top(offset)) if offset.is_finite() => Some(offset),
            Some(TableScrollTo::KeyOffset(_, offset)) if offset.is_finite() => {
                display_target.map(|target| positions.top(target) - offset)
            }
            Some(TableScrollTo::Key(_, align) | TableScrollTo::Index(_, align)) => display_target
                .map(|target| {
                    let current = if align == TableScrollAlignment::Nearest && !replaced {
                        egui::scroll_area::State::load(
                            ui.ctx(),
                            ui.make_persistent_id(area_id.clone()),
                        )
                        .map_or(0.0, |state| state.clamped_offset().y)
                    } else {
                        0.0
                    };
                    positions.aligned(target, height, current, align)
                }),
            _ => None,
        };
        let dragged_offset = scrollbar::scrollbar_input(
            ui,
            vertical_scroll_id,
            scrollbar::ScrollAxis::Vertical,
            "Scroll table vertically",
        );
        // Do not override the scroll physics on an idle frame. Only an actual anchor displacement
        // (e.g. a row inserted above the viewport) should set a new egui scroll offset.
        let anchor_correction = positions.anchored_offset().filter(|offset| {
            let current =
                egui::scroll_area::State::load(ui.ctx(), ui.make_persistent_id(area_id.clone()))
                    .map_or(0.0, |s| s.clamped_offset().y);
            (*offset - current).abs() > 0.25
        });
        if let Some(offset) = offset
            .or(replaced.then_some(0.0))
            .or(dragged_offset)
            .or(anchor_correction)
        {
            area = area.vertical_scroll_offset(offset.clamp(0.0, last_offset));
        }
        let fade = std::mem::replace(&mut ui.spacing_mut().scroll.fade.strength, 0.0);
        let outcome = area.show_viewport(ui, |ui, viewport| {
            let origin = ui.max_rect().min;
            let clip = Rect::from_min_size(origin + viewport.min.to_vec2(), viewport.size())
                .intersect(ui.clip_rect());
            if measure.is_some() {
                // A short measured row can expose another record in this frame. Measure forward
                // until the actual heights cover the viewport, without invoking any cell renderer.
                let mut i = positions.row_at(viewport.min.y);
                while i < len && positions.top(i) < viewport.max.y {
                    let actual = measure_row(ui, i, tree.as_ref());
                    if let Some(cache) = positions.variable.as_mut() {
                        cache.list.measure(i, actual);
                    }
                    i += 1;
                }
            }
            ui.set_min_size(vec2(tracks.width, positions.top(positions.len).max(1.0)));
            let range = positions.visible(viewport.min.y, viewport.max.y);
            self.viewport_body(
                ui,
                state,
                options,
                &tracks,
                &page,
                first_position,
                &positions,
                origin,
                clip,
                range.clone(),
                selection,
                expansion.as_mut(),
                behavior,
                tree.as_mut(),
                row_hoverable,
                row_set,
            );
            (
                first_position + range.start..first_position + range.end,
                viewport.min.x,
            )
        });
        if positions.variable.is_some() {
            let offset = outcome.state.clamped_offset().y;
            let i = positions.row_at(offset);
            let inset = offset - positions.top(i);
            if let Some(cache) = positions.variable.as_mut() {
                cache.anchor = cache.list.key_at(i).map(|key| (*key, inset));
            }
        }
        ui.spacing_mut().scroll.fade.strength = fade;
        scrollbar::overlay_scrollbar_paint(
            ui,
            vertical_scroll_id,
            outcome.inner_rect,
            outcome.content_size.y,
            outcome.state.clamped_offset().y,
            scrollbar::ScrollAxis::Vertical,
        );
        if let Some(header) = header {
            let header_clip = header.intersect(ui.clip_rect());
            self.viewport_header(
                ui,
                state,
                &page,
                &tracks,
                header,
                header_clip,
                outcome.inner.1,
                selection,
                expansion.as_mut(),
                behavior,
                header_layout.as_ref(),
                header_height,
                header_spans,
                selection_actions,
                tree.as_ref().map(|tree| tree.options.children),
            );
            paint_scroll_shadows(ui, &tracks, header, outcome.inner.1);
        }
        if let Some(summary) = summary {
            let rect =
                top_summary.unwrap_or_else(|| ui.allocate_space(vec2(view_width, summary_size)).1);
            self.viewport_summary(
                ui,
                &page,
                &tracks,
                rect,
                outcome.inner.1,
                row_height,
                summary,
            );
        }
        if bordered {
            let bounds = header.map_or(outcome.inner_rect, |head| head.union(outcome.inner_rect));
            ui.painter().rect_stroke(
                bounds,
                0.0,
                Stroke::new(1.0, super::table_divider(Theme::current(ui))),
                egui::StrokeKind::Inside,
            );
        }
        scrollbar::scrollbar_paint(
            ui,
            scroll_id,
            outcome.inner_rect,
            outcome.content_size.x,
            outcome.state.clamped_offset().x,
        );
        if page.len() == 0 && !crate::provider::provider_empty(ui, crate::EmptyComponent::Table) {
            data_text(ui, "No data", true);
        }
        if let Some(align) = pagination.and_then(|placement| placement.bottom) {
            ui.add_space(12.0);
            self.viewport_pagination(
                ui,
                layout_id.with("bottom viewport pager"),
                state,
                row_count,
                &mut page_size,
                align,
                pagination_state,
            );
        } else if pagination.is_none() && pages > 1 {
            self.pagination(ui, state, pages, view_width);
        }
        if let Some(buffer) = order {
            ui.data_mut(|data| {
                let available = data.get_temp_mut_or_default::<ViewportOrderBuffer>(buffer_id);
                if available.indexes.capacity() < buffer.indexes.capacity() {
                    *available = buffer;
                }
            });
        }
        TableViewportOutput {
            visible_rows: outcome.inner.0,
            scroll_offset: outcome.state.clamped_offset(),
        }
    }

    /// Update a viewport pager. Example: selecting 20 per page preserves the pager's current item.
    #[allow(clippy::too_many_arguments)]
    fn viewport_pagination(
        &self,
        ui: &mut Ui,
        id: egui::Id,
        state: &mut TableState<Key>,
        row_count: usize,
        page_size: &mut usize,
        align: Align,
        pager: Option<&mut PaginationState>,
    ) {
        let Some(pager) = pager else {
            self.positioned_pagination(ui, id, state, row_count, *page_size, align);
            return;
        };
        pager.current = state.page + 1;
        if pagination_with(
            ui,
            id,
            row_count,
            pager,
            PaginationOptions {
                align,
                ..Default::default()
            },
        ) {
            state.page = pager.current.saturating_sub(1);
            *page_size = pager.page_size.max(1);
            ui.request_repaint();
        }
    }

    /// Find a source key in the current display order. Example: a filtered record resolves to None.
    fn display_index(
        &self,
        key: Key,
        order: Option<&[usize]>,
        index: Option<&TableRowIndex<'_, Row, Key>>,
    ) -> Option<usize> {
        if let Some(index) = index {
            let source = *index.positions.get(&key)?;
            return order.map_or(Some(source), |order| {
                order.iter().position(|row| *row == source)
            });
        }
        match order {
            Some(order) => order
                .iter()
                .position(|source| (self.row_key)(&self.rows[*source]) == key),
            None => self.rows.iter().position(|row| (self.row_key)(row) == key),
        }
    }

    /// Project fixed summary cells with the horizontal body offset. Example: a pinned total stays under its column.
    #[allow(clippy::too_many_arguments)]
    fn viewport_summary(
        &self,
        ui: &mut Ui,
        page: &TablePage<'_>,
        tracks: &Tracks,
        rect: Rect,
        offset: f32,
        row_height: f32,
        config: &TableSummary<'_, Row>,
    ) {
        let cell_height = config.height(row_height);
        let page = TableSummaryRows {
            rows: self.rows,
            order: page.order,
            start: page.range.start,
            len: page.len(),
        };
        let clip = rect.intersect(ui.clip_rect());
        let scrolling = tracks.scrolling_band(rect, offset);
        for (row_index, cells) in config.rows.iter().enumerate() {
            let top = rect.top() + row_index as f32 * cell_height;
            let band = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), cell_height));
            summary::paint_band(
                ui,
                band,
                config.placement == TableSummaryPlacement::Bottom && row_index == 0,
            );
            for (index, cell) in cells.iter().enumerate() {
                if cell.span == 0 {
                    continue;
                }
                let columns = cell.column..cell.column.saturating_add(cell.span);
                let covers = |track: &Track| matches!(track.kind, TrackKind::Data(column) if columns.contains(&column));
                let Some(slot) = tracks.items.iter().position(covers) else {
                    continue;
                };
                let track = &tracks.items[slot];
                // Fixed and scrolling cells have separate clipping bands. Keep a merged
                // summary cell within the starting column's band during horizontal movement.
                let width = tracks.items[slot..]
                    .iter()
                    .take_while(|next| next.pin == track.pin && covers(next))
                    .map(|next| next.width)
                    .sum();
                let x = tracks.x(track, rect.left() - offset, rect);
                let cell_rect = Rect::from_min_size(pos2(x, top), vec2(width, cell_height));
                summary::draw_cell(
                    ui,
                    self.id.with(("viewport summary", row_index, index)),
                    cell_rect,
                    tracks.track_band(clip, scrolling, track.pin),
                    cell,
                    &page,
                );
            }
        }
        paint_scroll_shadows(ui, tracks, rect, offset);
    }

    /// Resolve open details in display order. Example: a filtered-out record contributes no height.
    fn open_positions(
        &self,
        page: &TablePage<'_>,
        expansion: &TableViewportExpansion<'_, Row, Key>,
        index: Option<&TableRowIndex<'_, Row, Key>>,
    ) -> Vec<usize> {
        let Some(index) = index else {
            return page
                .indexes()
                .enumerate()
                .filter_map(|(position, source)| {
                    let row = &self.rows[source];
                    (expansion.expanded.contains(&(self.row_key)(row))
                        && expansion.options.can_expand(row))
                    .then_some(position)
                })
                .collect();
        };
        let mut open: Vec<_> = expansion
            .expanded
            .iter()
            .filter_map(|key| index.positions.get(key).copied())
            .filter(|source| expansion.options.can_expand(&self.rows[*source]))
            .collect();
        if open.is_empty() {
            return open;
        }
        open.sort_unstable();
        if let Some(order) = page.order {
            // Sorting and filtering already resolved the display order. Scan its index
            // slice without calling the host for the key of every record again.
            return order[page.range.clone()]
                .iter()
                .enumerate()
                .filter_map(|(position, source)| {
                    open.binary_search(source).is_ok().then_some(position)
                })
                .collect();
        }
        open.retain(|source| page.range.contains(source));
        for position in &mut open {
            *position -= page.range.start;
        }
        open
    }

    /// Paint header labels using the body's scroll projection. Example: filters remain on the sticky header.
    #[allow(clippy::too_many_arguments)]
    fn viewport_header(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        page: &TablePage<'_>,
        tracks: &Tracks,
        rect: Rect,
        clip: Rect,
        offset: f32,
        selection: &TableSelection<Row>,
        mut expansion: Option<&mut TableViewportExpansion<'_, Row, Key>>,
        behavior: TableExpansionBehavior,
        layout: Option<&HeaderLayout<'_>>,
        row_height: f32,
        spans: &[usize],
        selection_actions: &[TableSelectionAction<'_, Key>],
        children: Option<fn(&Row) -> &[Row]>,
    ) {
        let theme = Theme::current(ui);
        let fill = if theme.is_dark() {
            theme.disabled_fill
        } else {
            Color32::from_gray(250)
        };
        ui.painter().with_clip_rect(clip).rect_filled(
            rect,
            egui::CornerRadius {
                nw: 8,
                ne: 8,
                sw: 0,
                se: 0,
            },
            fill,
        );
        let painter = ui.painter().with_clip_rect(clip);
        let rule = Stroke::new(1.0, theme.hover_fill);
        painter.hline(rect.x_range(), rect.bottom() - 0.5, rule);
        if let Some(layout) = layout {
            self.viewport_header_groups(ui, tracks, rect, clip, offset, layout, row_height);
        }
        let scrolling = tracks.scrolling_band(rect, offset);
        for (index, track) in tracks.items.iter().enumerate() {
            let mut width = track.width;
            if let TrackKind::Data(column) = track.kind {
                let span = spans.get(column).copied().unwrap_or(1);
                if span == 0 {
                    continue;
                }
                if span > 1 {
                    let end = column.saturating_add(span);
                    width = tracks.items[index..]
                        .iter()
                        .take_while(|next| {
                            next.pin == track.pin
                                && matches!(next.kind, TrackKind::Data(next) if (column..end).contains(&next))
                        })
                        .map(|track| track.width)
                        .sum();
                }
            }
            let x = tracks.x(track, rect.left() - offset, rect);
            let row = match (layout, track.kind) {
                (Some(layout), TrackKind::Data(column)) => layout.leaf_rows[column],
                _ => 0,
            };
            let cell = Rect::from_min_max(
                pos2(x, rect.top() + row as f32 * row_height),
                pos2(x + width, rect.bottom()),
            );
            let band = tracks.track_band(clip, scrolling, track.pin);
            let Some(mut child) = viewport_cell(
                ui,
                self.id.with(("header", index)),
                cell,
                band,
                tracks.cell_padding,
            ) else {
                continue;
            };
            match track.kind {
                TrackKind::Expand => {
                    if let Some(expansion) = expansion.as_deref_mut()
                        && expansion.options.show_expand_all
                        && self.expand_page(
                            &mut expansion_ui(&mut child, cell.center()),
                            expansion.expanded,
                            &expansion.options,
                            page.indexes(),
                            behavior,
                        )
                    {
                        ui.request_repaint();
                    }
                }
                TrackKind::Select => {
                    if let Some(children) =
                        children.filter(|_| selection.mode == TableSelectionMode::Checkbox)
                    {
                        self.virtual_tree_selection(
                            &mut child,
                            state,
                            page,
                            selection,
                            children,
                            selection_actions,
                        );
                    } else {
                        self.page_selection(
                            &mut child,
                            state,
                            page.indexes(),
                            selection,
                            selection_actions,
                        );
                    }
                }
                TrackKind::Number => {
                    data_text(&mut child, "No.", false);
                }
                TrackKind::Data(column) => {
                    self.column_header(&mut child, column, &self.columns[column], state)
                }
            }
            if index + 1 < tracks.items.len() && matches!(track.kind, TrackKind::Data(_)) {
                let line = if tracks.bordered {
                    cell.top()..=cell.bottom()
                } else {
                    cell.center().y - 11.0..=cell.center().y + 11.0
                };
                painter
                    .with_clip_rect(band)
                    .vline(cell.right() - 0.5, line, rule);
            }
        }
    }

    /// Draw and apply virtual-tree selection actions to the eligible records.
    fn virtual_tree_selection(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        page: &TablePage<'_>,
        selection: &TableSelection<Row>,
        children: fn(&Row) -> &[Row],
        actions: &[TableSelectionAction<'_, Key>],
    ) {
        let Some(action) = Self::selection_menu(ui, actions, |ui| {
            self.select_virtual_tree_page(ui, state, page, selection, children);
        }) else {
            return;
        };
        self.clear_selection_anchor(ui);
        let mut keys = BTreeSet::new();
        match action {
            TableSelectionAction::All => {
                self.visit_tree_page(
                    self.order(state).into_iter(),
                    state,
                    children,
                    false,
                    |row| {
                        let key = (self.row_key)(row);
                        if selection.row_enabled(row) || state.selected.contains(&key) {
                            keys.insert(key);
                        }
                        true
                    },
                );
                state.selected = keys;
            }
            TableSelectionAction::None => {
                self.visit_tree_page(
                    0..self.rows.len(),
                    &TableState::default(),
                    children,
                    false,
                    |row| {
                        if !selection.row_enabled(row) {
                            let key = (self.row_key)(row);
                            if state.selected.contains(&key) {
                                keys.insert(key);
                            }
                        }
                        true
                    },
                );
                state.selected = keys;
            }
            TableSelectionAction::Invert | TableSelectionAction::Custom { .. } => {
                let mut page_keys = Vec::new();
                self.visit_tree_page(
                    page.indexes(),
                    state,
                    children,
                    matches!(action, TableSelectionAction::Custom { .. }),
                    |row| {
                        if selection.row_enabled(row) {
                            page_keys.push((self.row_key)(row));
                        }
                        true
                    },
                );
                match action {
                    TableSelectionAction::Custom { apply, .. } => {
                        apply(&page_keys, &mut state.selected);
                    }
                    _ => {
                        for key in page_keys {
                            if !state.selected.remove(&key) {
                                state.selected.insert(key);
                            }
                        }
                    }
                }
            }
        }
        ui.request_repaint();
    }

    /// Draw a page checkbox without materializing all descendants on each frame.
    fn select_virtual_tree_page(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        page: &TablePage<'_>,
        selection: &TableSelection<Row>,
        children: fn(&Row) -> &[Row],
    ) {
        let mut any_checked = false;
        let mut any_unchecked = false;
        if state.selected.is_empty() && selection.disabled.is_none() {
            any_unchecked = page.len() > 0;
        } else {
            self.visit_tree_page(page.indexes(), state, children, false, |row| {
                if selection.row_enabled(row) {
                    if !state.selected.is_empty() && state.selected.contains(&(self.row_key)(row)) {
                        any_checked = true;
                    } else {
                        any_unchecked = true;
                    }
                }
                // Mixed requires one row in either state. Once both are found,
                // further descendants cannot change the page indicator.
                !(any_unchecked && (any_checked || state.selected.is_empty()))
            });
        }
        let mut checked = any_checked && !any_unchecked;
        if !ui.is_enabled() || !(any_checked || any_unchecked) {
            selection.row_control(ui, "Select page", false, &mut checked);
        } else if crate::checkbox_mixed(ui, "", &mut checked, any_checked && any_unchecked)
            .accessible_name("Select page")
            .changed()
        {
            self.clear_selection_anchor(ui);
            let mut keys = Vec::new();
            self.visit_tree_page(page.indexes(), state, children, false, |row| {
                if selection.row_enabled(row) {
                    keys.push((self.row_key)(row));
                }
                true
            });
            if checked {
                state.selected.extend(keys);
            } else {
                for key in keys {
                    state.selected.remove(&key);
                }
            }
            ui.request_repaint();
        }
    }

    /// Apply an independent virtual row check or a Shift range in current page order.
    #[allow(clippy::too_many_arguments)]
    fn select_viewport_row(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        selection: &TableSelection<Row>,
        row: &Row,
        key: Key,
        page: &TablePage<'_>,
        position: usize,
        row_set: u64,
        children: Option<fn(&Row) -> &[Row]>,
    ) {
        let mut checked = state.selected.contains(&key);
        let name = format!("Select {}", (self.row_label)(row));
        let response = selection.row_control(ui, &name, selection.row_enabled(row), &mut checked);
        if !response.changed() {
            return;
        }
        let anchor_id = self.id.with("shift selection");
        let shift = response.clicked_by(egui::PointerButton::Primary)
            && ui.input(|input| {
                input
                    .events
                    .iter()
                    .rev()
                    .find_map(|event| match event {
                        egui::Event::PointerButton {
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            modifiers,
                            ..
                        } => Some(modifiers.shift),
                        _ => None,
                    })
                    .unwrap_or(input.modifiers.shift)
            });
        let anchor = (shift && !state.selected.is_empty())
            .then(|| ui.data(|data| data.get_temp::<(u64, usize, u64)>(anchor_id)))
            .flatten()
            .filter(|(previous_set, _, _)| *previous_set == row_set);
        let range = anchor.and_then(|(_, anchor, anchor_key)| {
            if let Some(children) = children {
                let keys = self.tree_shift_keys(state, selection, page, children, anchor_key, key);
                return (!keys.is_empty())
                    .then(|| toggle_range(&mut state.selected, keys.iter().copied()));
            }
            if anchor >= page.len() {
                return None;
            }
            let anchor_row = &self.rows[page.get(anchor)];
            let key = (self.row_key)(anchor_row);
            if row_id(key) != anchor_key
                || !selection.row_enabled(anchor_row)
                || !state.selected.contains(&key)
            {
                return None;
            }
            let keys = (position.min(anchor)..=position.max(anchor)).filter_map(|index| {
                let row = &self.rows[page.get(index)];
                selection.row_enabled(row).then(|| (self.row_key)(row))
            });
            Some(toggle_range(&mut state.selected, keys))
        });
        let next_anchor = range.unwrap_or_else(|| {
            if checked {
                state.selected.insert(key);
            } else {
                state.selected.remove(&key);
            }
            checked
        });
        ui.data_mut(|data| {
            if next_anchor {
                data.insert_temp(anchor_id, (row_set, position, row_id(key)));
            } else {
                data.remove::<(u64, usize, u64)>(anchor_id);
            }
        });
        ui.request_repaint();
    }

    /// Read the live tree order only after a Shift click. Collapsed descendants belong to the root page.
    #[allow(clippy::too_many_arguments)]
    fn tree_shift_keys(
        &self,
        state: &TableState<Key>,
        selection: &TableSelection<Row>,
        page: &TablePage<'_>,
        children: fn(&Row) -> &[Row],
        anchor: u64,
        target: Key,
    ) -> Vec<Key> {
        let mut keys = Vec::new();
        let mut found_anchor = false;
        let mut found_target = false;
        self.visit_tree_page(page.indexes(), state, children, true, |row| {
            if selection.row_enabled(row) {
                let key = (self.row_key)(row);
                found_anchor |= row_id(key) == anchor && state.selected.contains(&key);
                found_target |= key == target;
                if found_anchor || found_target {
                    keys.push(key);
                }
            }
            !(found_anchor && found_target)
        });
        if !(found_anchor && found_target) {
            keys.clear();
        }
        keys
    }

    /// Draw ancestor titles with the same clipping and horizontal movement as their leaves.
    /// Example: an Address band above Street and ZIP spans both widths.
    #[allow(clippy::too_many_arguments)]
    fn viewport_header_groups(
        &self,
        ui: &mut Ui,
        tracks: &Tracks,
        rect: Rect,
        clip: Rect,
        offset: f32,
        layout: &HeaderLayout<'_>,
        row_height: f32,
    ) {
        let rule = Stroke::new(1.0, Theme::current(ui).hover_fill);
        let scrolling = tracks.scrolling_band(rect, offset);
        for (index, group) in layout.groups.iter().enumerate() {
            let top = rect.top() + group.row as f32 * row_height;
            for pin in [
                TableColumnPin::Start,
                TableColumnPin::Scroll,
                TableColumnPin::End,
            ] {
                let mut members = tracks.items.iter().filter(|track| {
                    track.pin == pin
                        && matches!(track.kind, TrackKind::Data(column) if group.columns.contains(&column))
                });
                let Some(first) = members.next() else {
                    continue;
                };
                let last = members.next_back().unwrap_or(first);
                let origin = rect.left() - offset;
                let left = tracks.x(first, origin, rect);
                let right = tracks.x(last, origin, rect) + last.width;
                let cell = Rect::from_min_max(pos2(left, top), pos2(right, top + row_height));
                let band = tracks.track_band(clip, scrolling, pin);
                let visible = cell.intersect(band);
                if !visible.is_positive() {
                    continue;
                }
                group_title(
                    ui,
                    self.id.with(("header group", index, pin as u8)),
                    cell,
                    visible,
                    group.title,
                );
                let painter = ui.painter().with_clip_rect(visible);
                painter.hline(cell.x_range(), cell.bottom() - 0.5, rule);
                if right < rect.right() - 0.5 {
                    painter.vline(
                        right - 0.5,
                        cell.center().y - 11.0..=cell.center().y + 11.0,
                        rule,
                    );
                }
            }
        }
    }

    /// Render intersecting rows and spans anchored immediately before them. Example: a four-row merge survives a partial scroll.
    #[allow(clippy::too_many_arguments)]
    fn viewport_body(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        options: &TableViewport<'_, Row>,
        tracks: &Tracks,
        page: &TablePage<'_>,
        from: usize,
        positions: &RowPositions<'_, Key>,
        origin: Pos2,
        clip: Rect,
        visible: Range<usize>,
        selection: &TableSelection<Row>,
        mut expansion: Option<&mut TableViewportExpansion<'_, Row, Key>>,
        behavior: TableExpansionBehavior,
        mut tree: Option<&mut ViewportTree<'_, '_, Row, Key>>,
        row_hoverable: bool,
        row_set: u64,
    ) {
        let theme = Theme::current(ui);
        let painter = ui.painter().with_clip_rect(clip);
        let scrolling = tracks.scrolling_band(clip, clip.left() - origin.x);
        painter.rect_filled(clip, 0, theme.surface);
        let hovered = (row_hoverable && ui.rect_contains_pointer(clip))
            .then(|| ui.input(|input| input.pointer.hover_pos()))
            .flatten()
            .and_then(|point| {
                let y = point.y - origin.y;
                let index = positions.row_at(y);
                (visible.contains(&index) && y < positions.top(index) + positions.row_height(index))
                    .then_some(index)
            });
        let row_fill = |selected, index| match (selected, hovered == Some(index)) {
            (true, true) => theme.primary.background_hover,
            (true, false) => theme.primary.background,
            (false, true) if theme.is_dark() => theme.disabled_fill,
            (false, true) => Color32::from_gray(250),
            _ => theme.surface,
        };
        let rule = Stroke::new(1.0, theme.hover_fill);
        for index in visible.clone() {
            let y = origin.y + positions.top(index) + positions.row_height(index) - 0.5;
            let row = tree
                .as_ref()
                .map_or_else(|| &self.rows[page.get(index)], |tree| tree.row(index).0);
            let selected =
                !state.selected.is_empty() && state.selected.contains(&(self.row_key)(row));
            let fill = row_fill(selected, index);
            if fill != theme.surface {
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(clip.left(), y - positions.row_height(index) + 0.5),
                        pos2(clip.right(), y),
                    ),
                    0,
                    fill,
                );
            }
            painter.hline(clip.x_range(), y, rule);
        }
        // Paint the body shadows after row backgrounds so hover and selection cannot cover them.
        // Expanded content is painted later across the full viewport and covers both bands.
        paint_scroll_shadows(ui, tracks, clip, clip.left() - origin.x);

        // A span may begin above the viewport. Only the declared overlap needs to be visited.
        let before = if options.span.is_some() {
            options.max_row_span.saturating_sub(1)
        } else {
            0
        };
        let start = visible.start.saturating_sub(before);
        // Only tables with declared spans need storage for previous multi-cell occupancy.
        let mut occupied_until = options.span.map(|_| vec![0; tracks.items.len()]);
        for index in start..visible.end {
            let row = tree
                .as_ref()
                .map_or_else(|| &self.rows[page.get(index)], |tree| tree.row(index).0);
            let key = (self.row_key)(row);
            let key_id = row_id(key);
            let top = positions.top(index);
            if behavior.expand_row_by_click
                && visible.contains(&index)
                && let Some(expansion) = expansion.as_deref_mut()
                && expansion.options.can_expand(row)
            {
                let rect = Rect::from_min_size(
                    pos2(clip.left(), origin.y + top),
                    vec2(clip.width(), positions.row_height(index)),
                );
                if rect.intersects(clip)
                    && self.expand_row_target(ui, rect, row, key, expansion.expanded, behavior)
                {
                    ui.request_repaint();
                }
            }
            for (slot, track) in tracks.items.iter().enumerate() {
                if occupied_until
                    .as_ref()
                    .is_some_and(|occupied| occupied[slot] > index)
                {
                    continue;
                }
                let span = match track.kind {
                    TrackKind::Data(column) => options
                        .span
                        .map_or_else(TableSpan::default, |span| span(row, from + index, column)),
                    _ => TableSpan::default(),
                };
                if span.rows == 0 || span.columns == 0 {
                    continue;
                }
                let rows = span.rows.min(positions.len - index);
                let width = if let Some(occupied) = &mut occupied_until {
                    let covers = match track.kind {
                        TrackKind::Data(column) => {
                            Some(column..column.saturating_add(span.columns))
                        }
                        _ => None,
                    };
                    tracks.items[slot..]
                        .iter()
                        .zip(&mut occupied[slot..])
                        .take_while(|(next, _)| {
                            next.pin == track.pin
                                && match (&covers, next.kind) {
                                    (Some(columns), TrackKind::Data(column)) => {
                                        columns.contains(&column)
                                    }
                                    (None, _) => next.kind == track.kind,
                                    _ => false,
                                }
                        })
                        .map(|(next, occupied)| {
                            *occupied = index + rows;
                            next.width
                        })
                        .sum()
                } else {
                    track.width
                };
                if index + rows <= visible.start {
                    continue;
                }
                let x = tracks.x(track, origin.x, clip);
                let rect = Rect::from_min_max(
                    pos2(x, origin.y + top),
                    pos2(x + width, origin.y + positions.span_bottom(index, rows)),
                );
                let clip = tracks.track_band(clip, scrolling, track.pin);
                let Some(mut child) = viewport_cell(
                    ui,
                    self.id.with((key_id, slot)),
                    rect,
                    clip,
                    tracks.cell_padding,
                ) else {
                    continue;
                };
                if rows > 1 {
                    painter.with_clip_rect(clip).rect_filled(
                        rect.shrink2(vec2(0.0, 0.5)),
                        0,
                        row_fill(state.selected.contains(&key), index),
                    );
                }
                if tracks.bordered {
                    painter
                        .with_clip_rect(clip)
                        .vline(rect.right() - 0.5, rect.y_range(), rule);
                }
                match track.kind {
                    TrackKind::Expand => {
                        if let Some(expansion) = expansion.as_deref_mut()
                            && self.expand_record(
                                &mut expansion_ui(&mut child, rect.center()),
                                row,
                                expansion.expanded,
                                &expansion.options,
                                behavior,
                            )
                        {
                            ui.request_repaint();
                        }
                    }
                    TrackKind::Select => {
                        if let Some(tree) = tree.as_ref()
                            && let Some(mixed) = tree.mixed
                        {
                            let mut parent = tree.row(index).1;
                            let ancestors = std::iter::from_fn(|| {
                                let (row, grandparent) = tree.row(parent?);
                                parent = grandparent;
                                Some(((self.row_key)(row), selection.row_enabled(row)))
                            });
                            self.tree_check_control(
                                &mut child,
                                state,
                                row,
                                tree.options,
                                selection,
                                ancestors,
                                mixed,
                            );
                        } else if selection.mode == TableSelectionMode::Checkbox {
                            self.select_viewport_row(
                                &mut child,
                                state,
                                selection,
                                row,
                                key,
                                page,
                                index,
                                row_set,
                                tree.as_ref().map(|tree| tree.options.children),
                            );
                        } else {
                            self.select_row(&mut child, state, row, selection);
                        }
                    }
                    TrackKind::Number => {
                        let number = from + index + 1;
                        data_text(&mut child, number.to_string(), false);
                    }
                    TrackKind::Data(column) => {
                        if let Some(tree) = tree.as_mut()
                            && column
                                == tree
                                    .options
                                    .column
                                    .min(self.columns.len().saturating_sub(1))
                        {
                            let (depth, expandable, open) = tree.disclosure(index, key);
                            if self.tree_cell(
                                &mut child,
                                row,
                                &self.columns[column],
                                key,
                                open,
                                expandable,
                                depth as f32 * tree.options.indentation(),
                            ) {
                                if open {
                                    tree.options.expanded.remove(&key);
                                } else {
                                    tree.options.expanded.insert(key);
                                }
                                ui.request_repaint();
                            }
                        } else {
                            (self.columns[column].cell)(&mut child, row);
                        }
                    }
                }
            }
            if let Some(expansion) = expansion.as_ref()
                && visible.contains(&index)
                && positions.open.binary_search(&index).is_ok()
            {
                let rect = Rect::from_min_max(
                    pos2(clip.left(), origin.y + top + positions.row_height(index)),
                    pos2(clip.right(), origin.y + positions.top(index + 1)),
                );
                viewport_detail(
                    ui,
                    self.id.with(("viewport detail", key_id)),
                    rect,
                    clip,
                    row,
                    expansion.options.render,
                );
            }
        }
    }
}

/// Select a range with any unchecked row, or clear it when every row is checked.
fn toggle_range<Key: Ord>(
    selected: &mut BTreeSet<Key>,
    keys: impl Iterator<Item = Key> + Clone,
) -> bool {
    if keys.clone().any(|key| !selected.contains(&key)) {
        selected.extend(keys);
        true
    } else {
        for key in keys {
            selected.remove(&key);
        }
        false
    }
}

/// Draw a fixed-height detail across the mounted viewport. Example: a horizontally scrolled row still starts at the left edge.
fn viewport_detail<Row>(
    ui: &mut Ui,
    id: egui::Id,
    rect: Rect,
    viewport: Rect,
    row: &Row,
    content: &dyn Fn(&mut Ui, &Row),
) {
    let clip = viewport.intersect(rect);
    if !clip.is_positive() {
        return;
    }
    let theme = Theme::current(ui);
    let painter = ui.painter().with_clip_rect(clip);
    painter.rect_filled(rect, 0, theme.surface);
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, theme.hover_fill),
    );
    let content_rect = rect.shrink2(vec2(
        16.0_f32.min(rect.width() * 0.3),
        16.0_f32.min(rect.height() * 0.3),
    ));
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(content_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(clip.intersect(content_rect));
    content(&mut child, row);
}

/// Paint a soft divider beside hidden columns. Example: scrolling right reveals the leading shadow.
fn paint_scroll_shadows(ui: &Ui, tracks: &Tracks, viewport: Rect, offset: f32) {
    let band = tracks.scrolling_band(viewport, offset);
    let shadow_width = band.width().min(12.0);
    if shadow_width <= 0.0 {
        return;
    }
    let tint = if Theme::current(ui).is_dark() {
        Color32::from_white_alpha(14)
    } else {
        Color32::from_black_alpha(13)
    };
    let painter = ui.painter().with_clip_rect(band);
    if offset > 0.5 {
        let rect = Rect::from_min_max(band.min, pos2(band.left() + shadow_width, band.bottom()));
        painter.add(Shape::gradient_rect(
            rect,
            Direction::LeftToRight,
            [tint, Color32::TRANSPARENT],
        ));
    }
    if offset + viewport.width() + 0.5 < tracks.width {
        let rect = Rect::from_min_max(pos2(band.right() - shadow_width, band.top()), band.max);
        painter.add(Shape::gradient_rect(
            rect,
            Direction::RightToLeft,
            [tint, Color32::TRANSPARENT],
        ));
    }
}

/// Allocate one clipped cell. Example: a completely offscreen cell never invokes the row renderer.
fn viewport_cell(
    ui: &mut Ui,
    id: egui::Id,
    rect: Rect,
    band: Rect,
    padding: Option<f32>,
) -> Option<Ui> {
    let clip = rect.intersect(band).intersect(ui.clip_rect());
    if !clip.is_positive() {
        return None;
    }
    let inset = rect.shrink2(vec2(cell_inset(rect.width(), padding), 0.0));
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(inset)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.set_clip_rect(clip);
    Some(child)
}

/// Compute one horizontal inset for painting and text measurement. Example: a 100pt cell uses 16pt.
fn cell_inset(width: f32, padding: Option<f32>) -> f32 {
    padding.unwrap_or(16.0).clamp(0.0, width * 0.3)
}

/// Choose a valid positive layout metric. Example: NaN uses the control's fallback height.
fn positive(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        fallback
    }
}
