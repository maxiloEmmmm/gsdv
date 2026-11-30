use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::Hash;

use egui::{
    Align2, Color32, Frame, Grid, Id, Margin, Rect, Role, ScrollArea, Sense, Ui, WidgetInfo,
    accesskit::SortDirection, pos2, scroll_area::ScrollBarVisibility, vec2,
};

use crate::{
    IconColors, IconStyle, OfficialIcon, Size, Theme, ThemeMetrics, checkbox_mixed, pagination,
};

use super::{TableFilter, TableSelection, TableSelectionMode, data_text, row_id};
use columns::{column_visible, visible_columns};
use header::{HeaderLayout, group_title};

#[path = "table_bulk.rs"]
mod bulk;
#[path = "table_columns.rs"]
mod columns;
#[path = "table_edit.rs"]
mod edit;
#[path = "table_expand.rs"]
mod expand;
#[path = "table_header.rs"]
mod header;
#[path = "table_heights.rs"]
mod heights;
#[path = "table_reorder.rs"]
mod reorder;
use crate::scrollbar;
#[path = "table_summary.rs"]
mod summary;
#[path = "table_tree.rs"]
mod tree;
#[path = "table_viewport.rs"]
mod viewport;
pub use bulk::TableSelectionAction;
pub use columns::{TableColumnDisplay, table_cell_ellipsis, table_header_ellipsis};
pub use edit::table_editable_text;
pub use expand::{TableExpansion, TableExpansionBehavior};
pub use header::TableHeaderGroup;
pub use heights::{TableRowHeights, TableVariableRows, table_text_height};
pub use reorder::TableRowMove;
pub use summary::{TableSummary, TableSummaryCell, TableSummaryPlacement, TableSummaryRows};
pub use tree::TableTree;
pub use viewport::{
    TableColumnPin, TableRowIndex, TableScrollAlignment, TableScrollTo, TableSpan,
    TableUtilityColumns, TableViewport, TableViewportExpansion, TableViewportFeatures,
    TableViewportOutput,
};

/// A named table column.
pub struct TableColumn<'a, Row> {
    /// Header text.
    pub title: &'a str,
    /// Minimum column width including cell padding. Use None to size to visible content.
    pub width: Option<f32>,
    /// Renderer for a cell in this column.
    pub cell: fn(&mut Ui, &Row),
    /// Comparer used when the user sorts this column.
    pub sort: Option<fn(&Row, &Row) -> Ordering>,
    /// Enables simultaneous sorting for this column. Higher values compare first.
    pub sort_priority: Option<usize>,
    /// Optional column filter menu and record predicate.
    pub filter: Option<TableFilter<'a, Row>>,
}

/// Presentation for an ordinary paginated table.
pub struct TablePresentation<'a, Row> {
    /// Draw the outer border and column separators.
    pub bordered: bool,
    /// Draw horizontal dividers between rows without drawing a column grid.
    pub row_dividers: bool,
    /// Place a pager at either or both table edges. The default keeps the existing automatic pager.
    pub pagination: Option<TablePaginationPlacement>,
    /// Draw content above the header inside the table frame.
    pub title: Option<fn(&mut Ui)>,
    /// Draw content below the body inside the table frame.
    pub footer: Option<fn(&mut Ui)>,
    /// Omit hidden data columns without changing the indexes used by sorting or filtering.
    pub visible_columns: &'a [bool],
    /// Table density. Large uses the default 16-point padding, middle and small use compact padding.
    pub size: Option<Size>,
    /// Drag enabled rows to reorder the caller's data by stable key.
    pub drag_rows: bool,
    /// Limit row dragging to the centered handle in a data column.
    pub drag_handle_column: Option<usize>,
    /// Receive the source and destination indexes from a header drag.
    /// The caller moves column descriptors and their associated state together.
    pub on_column_move: Option<&'a mut dyn FnMut(usize, usize)>,
    /// Handle a cell in the current record. Return false to use the column renderer.
    pub render_cell: Option<&'a mut dyn FnMut(&mut Ui, usize, &Row) -> bool>,
    /// Render a heading through the caller's text style. Sort and filter headings retain their controls.
    pub render_header: Option<fn(&mut Ui, &str)>,
    /// Render a replacement empty body below the table header.
    pub render_empty: Option<&'a mut dyn FnMut(&mut Ui)>,
    /// Shared alignment for plain-text columns, with overrides indexed by data column.
    pub column_align: Option<egui::Align>,
    /// Per-column alignment overrides. None uses `column_align`.
    pub column_align_overrides: &'a [Option<egui::Align>],
    /// Render the table's text values using shared width and overflow rules.
    pub column_text: Option<fn(usize, &Row) -> &str>,
    /// Truncate text from `column_text` and expose the full value on hover.
    pub column_ellipsis: bool,
}

impl<Row> Default for TablePresentation<'_, Row> {
    /// Keep the default body. Example: set `bordered: true` to enable grid lines.
    fn default() -> Self {
        Self {
            bordered: false,
            row_dividers: false,
            pagination: None,
            title: None,
            footer: None,
            visible_columns: &[],
            size: None,
            drag_rows: false,
            drag_handle_column: None,
            on_column_move: None,
            render_cell: None,
            render_header: None,
            render_empty: None,
            column_align: None,
            column_align_overrides: &[],
            column_text: None,
            column_ellipsis: false,
        }
    }
}

/// Alignment of the two optional pagers of an ordinary table.
#[derive(Clone, Copy, Debug, Default)]
pub struct TablePaginationPlacement {
    /// Alignment above the table. None hides the top pager.
    pub top: Option<egui::Align>,
    /// Alignment below the table. None hides the bottom pager.
    pub bottom: Option<egui::Align>,
}

/// Sort, pagination, and row selection state owned by the application.
#[derive(Clone, Debug)]
pub struct TableState<Key> {
    /// Current zero-based page index.
    pub page: usize,
    /// Selected row keys, including selections on other pages.
    pub selected: BTreeSet<Key>,
    /// Column index and descending flag. An unset sort preserves input order.
    pub sort: Option<(usize, bool)>,
    /// Active multi-column sort directions keyed by column index. True sorts descending.
    pub multiple_sorts: BTreeMap<usize, bool>,
    /// Active filter values keyed by column index. Values in the same column match as alternatives.
    pub filters: BTreeMap<usize, BTreeSet<String>>,
}

impl<Key> Default for TableState<Key> {
    /// Start on the first page with input row order and no selection. Example: `page == 0`.
    fn default() -> Self {
        Self {
            page: 0,
            selected: BTreeSet::new(),
            sort: None,
            multiple_sorts: BTreeMap::new(),
            filters: BTreeMap::new(),
        }
    }
}

impl<Key> TableState<Key> {
    /// Remove every sort while keeping filters and selection. Example: rows return to input order.
    pub fn clear_sorters(&mut self) {
        self.sort = None;
        self.multiple_sorts.clear();
    }

    /// Apply a column filter and return to page one. Example: `set_filter(1, ["design".into()].into())`.
    pub fn set_filter(&mut self, column: usize, values: BTreeSet<String>) {
        if values.is_empty() {
            if self.filters.remove(&column).is_some() {
                self.page = 0;
            }
        } else if self.filters.get(&column) != Some(&values) {
            self.filters.insert(column, values);
            self.page = 0;
        }
    }

    /// Clear active filters. Example: keep the sort order and show all records from page one.
    pub fn clear_filters(&mut self) {
        if !self.filters.is_empty() {
            self.filters.clear();
            self.page = 0;
        }
    }
}

/// Paginated table with custom cells, sorting, and stable row selection.
pub struct Table<'a, Row, Key> {
    /// ID used for the table grid and nested interaction.
    pub id: Id,
    /// Records in their original order.
    pub rows: &'a [Row],
    /// Visible columns and their optional sort comparers.
    pub columns: &'a [TableColumn<'a, Row>],
    /// Returns a unique key for a record.
    pub row_key: fn(&Row) -> Key,
    /// Returns the accessible name of a record for selection controls.
    pub row_label: fn(&Row) -> String,
    /// Whether to display row selection controls.
    pub selectable: bool,
    /// Maximum rows per page. Use `None` for a single page.
    pub page_size: Option<usize>,
}

impl<Row, Key: Copy + Ord + Hash> Table<'_, Row, Key> {
    /// Draw the current page and handle sort, paging and selection. Example: `table.show(ui, &mut state)`.
    pub fn show(&self, ui: &mut Ui, state: &mut TableState<Key>) {
        self.show_with_selection(ui, state, &TableSelection::default());
    }

    /// Draw a table with row selection options. Example: a predicate can lock archived rows.
    pub fn show_with_selection(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        selection: &TableSelection<Row>,
    ) {
        self.show_grid(ui, state, selection, None, &[], &[], &[]);
    }

    /// Render custom cells and optionally report a row drop. Example: apply `source` at `target` after drawing.
    pub fn show_with_presentation(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        selection: &TableSelection<Row>,
        presentation: TablePresentation<'_, Row>,
    ) -> Option<TableRowMove<Key>> {
        let visible = presentation.visible_columns;
        self.show_grid_with(ui, state, selection, None, &[], visible, &[], presentation)
    }

    /// Render page totals in the same columns. Example: a summary cell can span Borrow and Repayment.
    pub fn show_with_summary(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        selection: &TableSelection<Row>,
        summary: &TableSummary<'_, Row>,
    ) {
        self.show_grid(ui, state, selection, Some(summary), &[], &[], &[]);
    }

    /// Draw grouped headings above ordinary paginated rows and optional totals.
    /// Example: a group spanning columns 1 and 2 leaves column 0 aligned with all heading bands.
    pub fn show_with_headers(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        selection: &TableSelection<Row>,
        groups: &[TableHeaderGroup<'_>],
        summary: Option<&TableSummary<'_, Row>>,
    ) {
        self.show_grid(ui, state, selection, summary, groups, &[], &[]);
    }

    /// Draw breakpoints with optional groups and summary rows.
    /// Example: hide Address below Md while retaining its original leaf index in state.
    #[allow(clippy::too_many_arguments)]
    pub fn show_with_column_display(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        selection: &TableSelection<Row>,
        display: &[TableColumnDisplay<'_>],
        groups: &[TableHeaderGroup<'_>],
        summary: Option<&TableSummary<'_, Row>>,
    ) {
        let visible = visible_columns(ui, display, self.columns.len());
        self.show_grid(ui, state, selection, summary, groups, &visible, &[]);
    }

    /// Draw a paginated table with a bulk selection menu. Example: show All, Invert and None.
    pub fn show_with_bulk_selection(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        selection: &TableSelection<Row>,
        actions: &[TableSelectionAction<'_, Key>],
    ) {
        self.show_grid(ui, state, selection, None, &[], &[], actions);
    }

    /// Draw the regular body and optional summary in a shared grid.
    #[allow(clippy::too_many_arguments)]
    fn show_grid(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        selection: &TableSelection<Row>,
        summary: Option<&TableSummary<'_, Row>>,
        groups: &[TableHeaderGroup<'_>],
        visible: &[bool],
        actions: &[TableSelectionAction<'_, Key>],
    ) {
        self.show_grid_with(
            ui,
            state,
            selection,
            summary,
            groups,
            visible,
            actions,
            TablePresentation::default(),
        );
    }

    /// Draw optional interactive cells over the same grid tracks as the standard table.
    #[allow(clippy::too_many_arguments)]
    fn show_grid_with(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        selection: &TableSelection<Row>,
        summary: Option<&TableSummary<'_, Row>>,
        groups: &[TableHeaderGroup<'_>],
        visible: &[bool],
        actions: &[TableSelectionAction<'_, Key>],
        mut presentation: TablePresentation<'_, Row>,
    ) -> Option<TableRowMove<Key>> {
        let size = presentation
            .size
            .or_else(|| crate::ComponentDefaults::current(ui).size)
            .unwrap_or(Size::Large);
        let padding = match size {
            Size::Large => Margin::same(16),
            Size::Middle => Margin::symmetric(8, 12),
            Size::Small => Margin::same(8),
        };
        self.show_paginated(
            ui,
            state,
            selection,
            self.id,
            presentation.render_empty.take(),
            presentation.pagination,
            |ui, state, page| {
                let theme = Theme::current(ui);
                let header_fill = if theme.is_dark() {
                    theme.disabled_fill
                } else {
                    Color32::from_gray(250)
                };
                let leading_summary = summary
                    .filter(|summary| summary.placement == TableSummaryPlacement::Top)
                    .map_or(0, |summary| summary.rows.len());
                let selected_rows: BTreeSet<_> = page
                    .iter()
                    .enumerate()
                    .filter_map(|(index, row)| {
                        state
                            .selected
                            .contains(&(self.row_key)(&self.rows[*row]))
                            .then_some(index + 1 + leading_summary)
                    })
                    .collect();
                let count = if visible.is_empty() {
                    self.columns.len()
                } else {
                    visible.iter().filter(|visible| **visible).count()
                };
                let drag_rows = presentation.drag_rows
                    && state.sort.is_none()
                    && state.multiple_sorts.is_empty()
                    && state.filters.is_empty();
                let mut drag = drag_rows.then(|| reorder::TableDrag::new(ui, self.id));
                let background = drag_rows.then(|| ui.painter().add(egui::Shape::Noop));
                let mut row_move = None;
                if let Some(title) = presentation.title {
                    table_caption(ui, title, presentation.bordered, true);
                }
                let grid = Grid::new(self.id)
                    .num_columns((count + usize::from(self.selectable)).max(1))
                    .spacing([0.0, 1.0])
                    .with_row_color(move |row, _| {
                        if drag_rows && row > 0 {
                            return None;
                        }
                        Some(if row == 0 {
                            header_fill
                        } else if selected_rows.contains(&row) {
                            theme.primary.background
                        } else {
                            theme.surface
                        })
                    })
                    .show(ui, |ui| {
                        let start = ui.cursor().min;
                        let geometry = if groups.is_empty() {
                            self.header_cells_with_padding(
                                ui,
                                state,
                                summary.is_some()
                                    || presentation.bordered
                                    || presentation.row_dividers
                                    || drag_rows
                                    || presentation.on_column_move.is_some(),
                                visible,
                                padding,
                                Some(&presentation),
                                |ui, state| {
                                    self.page_selection(
                                        ui,
                                        state,
                                        page.iter().copied(),
                                        selection,
                                        actions,
                                    );
                                },
                            )
                        } else {
                            self.grouped_grid_header(ui, state, page, selection, groups, visible)
                        };
                        let header_bottom = ui.cursor().top();
                        if let Some(summary) = summary
                            .filter(|summary| summary.placement == TableSummaryPlacement::Top)
                        {
                            self.summary_grid(ui, page, summary, &geometry);
                        }
                        let row_right = geometry.last().copied();
                        for &row_index in page {
                            let row = &self.rows[row_index];
                            let row_top = ui.cursor().min.y;
                            if let Some(drag) = &mut drag {
                                drag.row_start(ui, (self.row_key)(row));
                            }
                            if let Some(render) = presentation.render_cell.as_deref_mut() {
                                self.grid_row_with_padding(
                                    ui,
                                    row,
                                    visible,
                                    padding,
                                    |ui| self.select_row(ui, state, row, selection),
                                    |ui, index, column| {
                                        if !render(ui, index, row) {
                                            (column.cell)(ui, row);
                                        }
                                    },
                                );
                            } else {
                                self.grid_row_with_padding(
                                    ui,
                                    row,
                                    visible,
                                    padding,
                                    |ui| self.select_row(ui, state, row, selection),
                                    |ui, index, column| {
                                        if let Some(value) = presentation.column_text {
                                            let width = column.width.map_or(
                                                ui.available_width(),
                                                |width| {
                                                    width
                                                        - f32::from(padding.left)
                                                        - f32::from(padding.right)
                                                },
                                            );
                                            let align = presentation
                                                .column_align_overrides
                                                .get(index)
                                                .copied()
                                                .flatten()
                                                .or(presentation.column_align)
                                                .unwrap_or(egui::Align::Min);
                                            columns::table_cell_text(
                                                ui,
                                                value(index, row),
                                                width,
                                                align,
                                                presentation.column_ellipsis,
                                                crate::TextKind::Body,
                                            );
                                        } else {
                                            (column.cell)(ui, row);
                                        }
                                    },
                                );
                            }
                            if let Some(drag) = &mut drag {
                                let handle = presentation.drag_handle_column.map(|column| {
                                    geometry
                                        .get(column)
                                        .zip(geometry.get(column.saturating_add(1)))
                                        .filter(|(left, right)| left < right)
                                        .map(|(&left, &right)| (left + right) * 0.5)
                                });
                                drag.row_end(
                                    ui,
                                    row_right,
                                    handle,
                                    state.selected.contains(&(self.row_key)(row)),
                                    || (self.row_label)(row),
                                );
                            }
                            if (presentation.bordered || presentation.row_dividers)
                                && let Some(right) = row_right
                            {
                                let stroke = egui::Stroke::new(1.0, table_divider(theme));
                                ui.painter().hline(start.x..=right, row_top - 0.5, stroke);
                            }
                        }
                        if presentation.row_dividers
                            && let Some(right) = row_right
                        {
                            ui.painter().hline(
                                start.x..=right,
                                ui.cursor().top() - 0.5,
                                (1.0, table_divider(theme)),
                            );
                        }
                        if let Some(summary) = summary
                            .filter(|summary| summary.placement == TableSummaryPlacement::Bottom)
                        {
                            self.summary_grid(ui, page, summary, &geometry);
                        }
                        if let Some(drag) = drag {
                            row_move = drag.finish(ui);
                        }
                        if let Some(moved) = presentation.on_column_move.as_deref_mut()
                            && groups.is_empty()
                            && let Some((source, destination)) = reorder::column_drag(
                                ui,
                                self.id,
                                &self.columns,
                                &geometry,
                                start.y,
                                header_bottom,
                                ui.cursor().top(),
                            )
                        {
                            moved(source, destination);
                            ui.request_repaint();
                        }
                        if presentation.bordered {
                            let bounds = Rect::from_min_max(
                                start,
                                pos2(
                                    row_right.unwrap_or(ui.min_rect().right()),
                                    ui.cursor().min.y - 1.0,
                                ),
                            );
                            let stroke = egui::Stroke::new(1.0, table_divider(theme));
                            ui.painter()
                                .rect_stroke(bounds, 8.0, stroke, egui::StrokeKind::Inside);
                            for &edge in geometry.iter().skip(1).take(count.saturating_sub(1)) {
                                ui.painter().vline(edge - 0.5, bounds.y_range(), stroke);
                            }
                        }
                    });
                if let Some(background) = background {
                    // The stationary table surface stays white in the space exposed by a drag.
                    ui.painter().set(
                        background,
                        egui::Shape::rect_filled(grid.response.rect, 8.0, theme.surface),
                    );
                }
                if let Some(footer) = presentation.footer {
                    table_caption(ui, footer, presentation.bordered, false);
                }
                row_move
            },
        )
    }

    /// Layout nested headers on the same grid tracks as ordinary cells and summaries.
    fn grouped_grid_header(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        page: &[usize],
        selection: &TableSelection<Row>,
        groups: &[TableHeaderGroup<'_>],
        visible: &[bool],
    ) -> Vec<f32> {
        let layout = HeaderLayout::new(groups, self.columns.len(), visible);
        if layout.groups.is_empty() {
            return self.header_cells_visible(ui, state, true, visible, |ui, state| {
                self.select_page(ui, state, page.iter().copied(), selection);
            });
        }
        let band = 55.0;
        let top = ui.cursor().min.y;
        let height = layout.rows as f32 * band;
        if self.selectable {
            table_cell(ui, None, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.set_min_height(height - 32.0);
                    ui.add_space((height - 16.0) * 0.5 - 16.0);
                    self.select_page(ui, state, page.iter().copied(), selection);
                });
            });
        }
        let mut edges = Vec::with_capacity(self.columns.len() + 1);
        for (index, column) in self.columns.iter().enumerate() {
            edges.push(ui.cursor().min.x);
            if !column_visible(visible, index) {
                continue;
            }
            table_cell(ui, column.width, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.set_min_height(height - 32.0);
                    let start = layout.leaf_rows[index] as f32 * band;
                    let control = ThemeMetrics::current(ui).height(Size::Small);
                    ui.add_space(((start + height - control) * 0.5 - 16.0).max(0.0));
                    ui.horizontal(|ui| self.column_header(ui, index, column, state));
                });
            });
        }
        edges.push(ui.cursor().min.x);
        ui.end_row();
        let clip = ui.clip_rect();
        let painter = ui.painter().clone();
        let rule = egui::Stroke::new(1.0, Theme::current(ui).hover_fill);
        for (index, group) in layout.groups.iter().enumerate() {
            let y = top + group.row as f32 * band;
            let rect = Rect::from_min_max(
                pos2(edges[group.columns.start], y),
                pos2(edges[group.columns.end], y + band),
            );
            group_title(
                ui,
                self.id.with(("grid group", index)),
                rect,
                clip,
                group.title,
            );
            painter.hline(rect.x_range(), rect.bottom() - 0.5, rule);
            if group.columns.end < self.columns.len() {
                painter.vline(
                    rect.right() - 0.5,
                    rect.center().y - 11.0..=rect.center().y + 11.0,
                    rule,
                );
            }
        }
        painter.hline(
            edges[0]..=edges[self.columns.len()],
            top + height - 0.5,
            rule,
        );
        edges
    }

    /// Fit a table body into the available width and navigate pages. Example: an overflow uses the themed scrollbar.
    fn show_paginated<R>(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        selection: &TableSelection<Row>,
        layout_id: Id,
        render_empty: Option<&mut dyn FnMut(&mut Ui)>,
        placement: Option<TablePaginationPlacement>,
        draw: impl FnOnce(&mut Ui, &mut TableState<Key>, &[usize]) -> R,
    ) -> R {
        if self.selectable {
            selection.normalize(&mut state.selected);
        }
        let page_size = self.page_size.unwrap_or(self.rows.len()).max(1);
        let order = self.order(state);
        let pages = order.len().div_ceil(page_size).max(1);
        state.page = state.page.min(pages - 1);
        if let Some(align) = placement.and_then(|placement| placement.top) {
            self.positioned_pagination(
                ui,
                layout_id.with("top pager"),
                state,
                order.len(),
                page_size,
                align,
            );
            ui.add_space(12.0);
        }
        let from = state.page * page_size;
        let page = &order[from..from.saturating_add(page_size).min(order.len())];

        let theme = Theme::current(ui);
        let body = Frame::new()
            .fill(theme.hover_fill)
            .corner_radius(8)
            .show(ui, |ui| {
                ui.spacing_mut().scroll.fade.strength = 0.0;
                let scroll_id = layout_id.with("horizontal scrollbar");
                let mut area = ScrollArea::horizontal()
                    .id_salt(layout_id.with("horizontal"))
                    .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
                if let Some(offset) = scrollbar::scrollbar_input(
                    ui,
                    scroll_id,
                    scrollbar::ScrollAxis::Horizontal,
                    "Scroll table horizontally",
                ) {
                    area = area.horizontal_scroll_offset(offset);
                }
                let output = area.show(ui, |ui| draw(ui, state, page));
                // ScrollArea returns its initial viewport rectangle even when the
                // horizontal-only area shrinks to the measured body height.
                let mut scrollbar_viewport = output.inner_rect;
                scrollbar_viewport.max.y = scrollbar_viewport.min.y + output.content_size.y;
                scrollbar::scrollbar_paint(
                    ui,
                    scroll_id,
                    scrollbar_viewport,
                    output.content_size.x,
                    output.state.clamped_offset().x,
                );
                output.inner
            });
        if page.is_empty() {
            if let Some(render_empty) = render_empty {
                render_empty(ui);
            } else if !crate::provider::provider_empty(ui, crate::EmptyComponent::Table) {
                data_text(ui, "No data", true);
            }
        }
        if let Some(align) = placement.and_then(|placement| placement.bottom) {
            ui.add_space(12.0);
            self.positioned_pagination(
                ui,
                layout_id.with("bottom pager"),
                state,
                order.len(),
                page_size,
                align,
            );
        } else if placement.is_none() && pages > 1 {
            self.pagination(ui, state, pages, body.response.rect.width());
        }
        body.inner
    }

    /// Draw a numbered pager that shares the table's zero-based page state with its other edge.
    fn positioned_pagination(
        &self,
        ui: &mut Ui,
        id: Id,
        state: &mut TableState<Key>,
        total: usize,
        page_size: usize,
        align: egui::Align,
    ) {
        let mut pager = crate::PaginationState {
            current: state.page + 1,
            page_size,
        };
        if crate::pagination_with(
            ui,
            id,
            total,
            &mut pager,
            crate::PaginationOptions {
                align,
                show_size_changer: Some(false),
                ..Default::default()
            },
        ) {
            state.page = pager.current.saturating_sub(1);
            ui.ctx().request_repaint();
        }
    }

    /// Resolve row order, preserving input order for ties. Example: no sort gives `[0, 1, 2]`.
    fn order(&self, state: &TableState<Key>) -> Vec<usize> {
        self.order_rows(self.rows, state)
    }

    /// Sort and filter one sibling group. Example: tree children use the same column state as roots.
    fn order_rows(&self, rows: &[Row], state: &TableState<Key>) -> Vec<usize> {
        let mut order = Vec::new();
        self.fill_order(rows, state, &mut order);
        order
    }

    /// Rebuild record order in reusable storage. Example: changed rows are filtered and sorted again.
    fn fill_order(&self, rows: &[Row], state: &TableState<Key>, order: &mut Vec<usize>) {
        order.clear();
        let filters = state
            .filters
            .iter()
            .filter_map(|(index, values)| {
                let filter = self.columns.get(*index)?.filter.as_ref()?;
                (!values.is_empty()).then_some((filter.matches, values))
            })
            .collect::<Vec<_>>();
        if filters.is_empty() {
            order.extend(0..rows.len());
        } else {
            order.extend(rows.iter().enumerate().filter_map(|(index, row)| {
                filters
                    .iter()
                    .all(|(matches, values)| values.iter().any(|value| matches(row, value)))
                    .then_some(index)
            }));
        }
        let mut sorters = self
            .columns
            .iter()
            .enumerate()
            .filter_map(|(index, column)| {
                let active = state
                    .sort
                    .filter(|(active, _)| *active == index)
                    .map(|(_, direction)| direction);
                let direction = if state.sort.is_some() {
                    active
                } else {
                    column
                        .sort_priority
                        .and_then(|_| state.multiple_sorts.get(&index).copied())
                };
                Some((column.sort_priority.unwrap_or(0), column.sort?, direction?))
            })
            .collect::<Vec<_>>();
        sorters.sort_by_key(|(priority, _, _)| std::cmp::Reverse(*priority));
        if let [
            (_, primary, primary_descending),
            (_, secondary, secondary_descending),
        ] = sorters.as_slice()
        {
            // Compare the common two-column case without walking the sorter
            // slice for each pair. Stable sort preserves input order on ties.
            order.sort_by(|&a, &b| {
                let a = &rows[a];
                let b = &rows[b];
                directed_order(primary(a, b), *primary_descending)
                    .then_with(|| directed_order(secondary(a, b), *secondary_descending))
            });
        } else if !sorters.is_empty() {
            let compare = |a: &usize, b: &usize| {
                sorters
                    .iter()
                    .find_map(|(_, compare, descending)| {
                        let ordering = compare(&rows[*a], &rows[*b]);
                        (ordering != Ordering::Equal)
                            .then_some(directed_order(ordering, *descending))
                    })
                    .unwrap_or(Ordering::Equal)
            };
            if sorters.len() == 1 {
                // Monotonic input already has a stable result. Reverse only a strictly
                // descending run so equal records retain their original order.
                let mut adjacent = order.windows(2);
                match adjacent.next().map(|pair| compare(&pair[0], &pair[1])) {
                    None => {}
                    Some(Ordering::Greater)
                        if adjacent
                            .all(|pair| compare(&pair[0], &pair[1]) == Ordering::Greater) =>
                    {
                        order.reverse();
                    }
                    Some(Ordering::Equal | Ordering::Less)
                        if adjacent
                            .all(|pair| compare(&pair[0], &pair[1]) != Ordering::Greater) => {}
                    _ => order.sort_by(compare),
                }
            } else {
                order.sort_by(compare);
            }
        }
    }

    /// Draw headings and page selection. Example: selecting page one leaves page two unchanged.
    fn header(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        page: &[usize],
        selection: &TableSelection<Row>,
    ) {
        self.header_layout(ui, state, page, selection, false);
    }

    /// Record data column edges while drawing headings when a summary needs the measured widths.
    fn header_layout(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        page: &[usize],
        selection: &TableSelection<Row>,
        measure: bool,
    ) -> Vec<f32> {
        self.header_cells(ui, state, measure, |ui, state| {
            self.select_page(ui, state, page.iter().copied(), selection);
        })
    }

    /// Draw headers with a caller-supplied selection control, including tree descendants.
    fn header_cells(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        measure: bool,
        select: impl FnOnce(&mut Ui, &mut TableState<Key>),
    ) -> Vec<f32> {
        self.header_cells_visible(ui, state, measure, &[], select)
    }

    /// Draw the visible headings while preserving original column indexes in the measured edges.
    fn header_cells_visible(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        measure: bool,
        visible: &[bool],
        select: impl FnOnce(&mut Ui, &mut TableState<Key>),
    ) -> Vec<f32> {
        self.header_cells_with_padding(ui, state, measure, visible, Margin::same(16), None, select)
    }

    /// Use the configured cell padding for a density-aware header. Example: small uses 8 points.
    fn header_cells_with_padding(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        measure: bool,
        visible: &[bool],
        padding: Margin,
        presentation: Option<&TablePresentation<'_, Row>>,
        select: impl FnOnce(&mut Ui, &mut TableState<Key>),
    ) -> Vec<f32> {
        if self.selectable {
            padded_table_cell(ui, None, padding, |ui| select(ui, state));
        }
        let mut edges = if measure {
            Vec::with_capacity(self.columns.len() + 1)
        } else {
            Vec::new()
        };
        for (index, column) in self.columns.iter().enumerate() {
            if measure {
                edges.push(ui.cursor().min.x);
            }
            if !column_visible(visible, index) {
                continue;
            }
            padded_table_cell(ui, column.width, padding, |ui| {
                if let Some(render) = presentation.and_then(|props| props.render_header)
                    && column.sort.is_none()
                    && column.filter.is_none()
                {
                    render(ui, column.title);
                    return;
                }
                let align = presentation.and_then(|props| {
                    props
                        .column_align_overrides
                        .get(index)
                        .copied()
                        .flatten()
                        .or(props.column_align)
                });
                if let Some(align) = align
                    && column.sort.is_none()
                    && column.filter.is_none()
                {
                    let width = column.width.map_or(ui.available_width(), |width| {
                        width - f32::from(padding.left) - f32::from(padding.right)
                    });
                    columns::table_cell_text(
                        ui,
                        column.title,
                        width,
                        align,
                        false,
                        crate::TextKind::Strong,
                    );
                } else {
                    ui.horizontal(|ui| self.column_header(ui, index, column, state));
                }
            });
        }
        if measure {
            edges.push(ui.cursor().min.x);
        }
        ui.end_row();
        edges
    }

    /// Insert a summary without letting its text widen the data columns.
    fn summary_grid(
        &self,
        ui: &mut Ui,
        page: &[usize],
        summary: &TableSummary<'_, Row>,
        edges: &[f32],
    ) {
        let Some(right) = edges.last().copied() else {
            return;
        };
        let page = TableSummaryRows {
            rows: self.rows,
            order: Some(page),
            start: 0,
            len: page.len(),
        };
        let row_height = summary.height(55.0).max(1.0);
        for (row_index, cells) in summary.rows.iter().enumerate() {
            let start = ui.cursor().min;
            let rect = Rect::from_min_max(start, pos2(right, start.y + row_height));
            summary::paint_band(
                ui,
                rect,
                summary.placement == TableSummaryPlacement::Bottom && row_index == 0,
            );
            for (index, cell) in cells.iter().enumerate() {
                if cell.span == 0 || cell.column >= edges.len().saturating_sub(1) {
                    continue;
                }
                let last = cell.column.saturating_add(cell.span).min(edges.len() - 1);
                if edges[last] <= edges[cell.column] {
                    continue;
                }
                let rect = Rect::from_min_max(
                    pos2(edges[cell.column], rect.top()),
                    pos2(edges[last], rect.bottom()),
                );
                summary::draw_cell(
                    ui,
                    self.id.with(("summary", row_index, index)),
                    rect,
                    ui.clip_rect(),
                    cell,
                    &page,
                );
            }
            // Fill the row's height in Grid without counting the entire summary as one column.
            ui.allocate_space(vec2(0.0, row_height));
            ui.end_row();
        }
    }

    /// Toggle all row keys in the current page. Example: a partially checked page is mixed.
    fn select_page(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        page: impl ExactSizeIterator<Item = usize> + Clone,
        selection: &TableSelection<Row>,
    ) {
        self.select_page_records(ui, state, page.map(|index| &self.rows[index]), selection);
    }

    /// Toggle all enabled records in the page. Example: collapsed tree children can remain selected.
    fn select_page_records<'b>(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        page: impl ExactSizeIterator<Item = &'b Row> + Clone,
        selection: &TableSelection<Row>,
    ) where
        Row: 'b,
    {
        if selection.mode == TableSelectionMode::Radio {
            ui.allocate_space(vec2(16.0, 16.0));
            return;
        }
        let keys = || {
            page.clone()
                .filter_map(|row| selection.row_enabled(row).then(|| (self.row_key)(row)))
        };
        let (any_checked, any_unchecked) = if state.selected.is_empty() {
            (
                false,
                if selection.disabled.is_none() {
                    page.len() != 0
                } else {
                    page.clone().any(|row| selection.row_enabled(row))
                },
            )
        } else {
            let mut any_checked = false;
            let mut any_unchecked = false;
            for key in keys() {
                if state.selected.contains(&key) {
                    any_checked = true;
                } else {
                    any_unchecked = true;
                }
                // Mixed is known once a checked and an unchecked record are found.
                // The remainder of a large page cannot change the indicator.
                if any_checked && any_unchecked {
                    break;
                }
            }
            (any_checked, any_unchecked)
        };
        let mut all = any_checked && !any_unchecked;
        let mixed = any_checked && any_unchecked;
        if !(any_checked || any_unchecked) || !ui.is_enabled() {
            selection.row_control(ui, "Select page", false, &mut all);
            return;
        }
        let changed = checkbox_mixed(ui, "", &mut all, mixed)
            .accessible_name("Select page")
            .changed();
        if changed {
            self.clear_selection_anchor(ui);
            if all {
                state.selected.extend(keys());
            } else {
                for key in keys() {
                    state.selected.remove(&key);
                }
            }
        }
    }

    /// Clear the virtual range anchor after a page-level selection action.
    fn clear_selection_anchor(&self, ui: &Ui) {
        ui.data_mut(|data| data.remove::<(u64, usize, u64)>(self.id.with("shift selection")));
    }

    /// Draw column sorting and filtering together. Example: sorting Reviews keeps the current page.
    fn column_header(
        &self,
        ui: &mut Ui,
        index: usize,
        column: &TableColumn<'_, Row>,
        state: &mut TableState<Key>,
    ) {
        if column.sort.is_some() {
            let sort = if let Some((sorted, direction)) = state.sort {
                (sorted == index).then_some(direction)
            } else {
                column
                    .sort_priority
                    .and_then(|_| state.multiple_sorts.get(&index).copied())
            };
            let label = match sort {
                Some(false) => format!("{} ↑", column.title),
                Some(true) => format!("{} ↓", column.title),
                None => column.title.to_owned(),
            };
            let theme = Theme::current(ui);
            let metrics = ThemeMetrics::current(ui);
            let height = metrics.height(Size::Small);
            let mut job = egui::text::LayoutJob::default();
            job.append(
                column.title,
                0.0,
                crate::display::typography_format(ui, crate::TextKind::Strong),
            );
            let header_label = ui.fonts_mut(|fonts| fonts.layout_job(job));
            let filter_space = if column.filter.is_some() {
                height + ui.spacing().item_spacing.x
            } else {
                0.0
            };
            let width = column
                .width
                .map_or(0.0, |width| width - 32.0 - filter_space)
                .max(header_label.size().x + 14.0);
            let sense = if ui.is_enabled() {
                Sense::click()
            } else {
                Sense::hover()
            };
            let (id, rect) = ui.allocate_space(vec2(width, height));
            // The official header responds across its padding. Stop before a neighboring
            // filter button so its pointer and keyboard events stay independent.
            let hit = Rect::from_min_max(
                rect.min - vec2(16.0, 16.0),
                rect.max + vec2(if column.filter.is_some() { 0.0 } else { 16.0 }, 16.0),
            )
            .intersect(ui.clip_rect());
            let response = ui
                .interact(hit, id, sense)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() && !response.has_focus() {
                response.request_focus();
            }
            response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), &label));
            let tip = match sort {
                None => "Click to sort ascending",
                Some(false) => "Click to sort descending",
                Some(true) => "Click to cancel sorting",
            };
            ui.ctx().accesskit_node_builder(id, |node| {
                if let Some(descending) = sort {
                    node.set_sort_direction(if descending {
                        SortDirection::Descending
                    } else {
                        SortDirection::Ascending
                    });
                }
            });
            if sort.is_some() || response.hovered() {
                let fill = if response.hovered() {
                    theme.hover_fill
                } else {
                    theme.disabled_fill
                };
                ui.painter().rect_filled(hit, 0, fill);
            }
            let position = Align2::LEFT_CENTER
                .align_size_within_rect(header_label.size(), rect)
                .min;
            if response.has_focus() {
                ui.painter().galley_with_override_text_color(
                    position,
                    header_label,
                    theme.primary.normal,
                );
            } else {
                ui.painter().galley(position, header_label, theme.text);
            }
            let center = pos2(rect.right() - 5.5, rect.center().y);
            for (name, direction, y) in [("caret-up", false, -3.0), ("caret-down", true, 3.0)] {
                if let Some(icon) = OfficialIcon::find(name, IconStyle::Filled) {
                    let color = if sort == Some(direction) {
                        theme.primary.normal
                    } else {
                        theme.muted
                    };
                    icon.paint(
                        ui,
                        Rect::from_center_size(center + vec2(0.0, y), vec2(11.0, 11.0)),
                        IconColors {
                            primary: color,
                            secondary: color,
                        },
                    );
                }
            }
            if response.clicked() {
                self.cycle_sort(state, index, sort);
                ui.ctx().request_repaint();
            }
            crate::tooltip(response, tip);
        } else {
            let response = crate::typography(ui, crate::TextKind::Strong, column.title);
            ui.ctx().accesskit_node_builder(response.id, |node| {
                node.set_role(Role::ColumnHeader);
                node.set_label(column.title);
            });
        }
        if let Some(filter) = &column.filter
            && let Some(values) = filter.show(
                ui,
                self.id.with(("filter", index)),
                column.title,
                state.filters.get(&index),
            )
        {
            state.set_filter(index, values);
            ui.ctx().request_repaint();
        }
    }

    /// Cycle ascending, descending, then off. Example: changing a prioritized field preserves the other prioritized fields.
    fn cycle_sort(&self, state: &mut TableState<Key>, index: usize, current: Option<bool>) {
        let next = match current {
            None => Some(false),
            Some(false) => Some(true),
            Some(true) => None,
        };
        if self.columns[index].sort_priority.is_none() {
            state.multiple_sorts.clear();
            state.sort = next.map(|direction| (index, direction));
            return;
        }
        if let Some((previous, direction)) = state.sort.take() {
            state.multiple_sorts.clear();
            if self
                .columns
                .get(previous)
                .is_some_and(|column| column.sort_priority.is_some())
            {
                state.multiple_sorts.insert(previous, direction);
            }
        }
        if let Some(direction) = next {
            state.multiple_sorts.insert(index, direction);
        } else {
            state.multiple_sorts.remove(&index);
        }
    }

    /// Draw a record with stable cell IDs. Example: key 14 and column 2 identify one cell.
    fn row(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        row: &Row,
        selection: &TableSelection<Row>,
    ) {
        self.row_visible(ui, state, row, selection, &[]);
    }

    /// Draw a regular row with only the currently visible data columns.
    fn row_visible(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        row: &Row,
        selection: &TableSelection<Row>,
        visible: &[bool],
    ) {
        self.grid_row_visible(
            ui,
            row,
            visible,
            |ui| self.select_row(ui, state, row, selection),
            |ui, _, column| (column.cell)(ui, row),
        );
    }

    /// Draw the regular selection control and provide each data cell to the row renderer.
    fn grid_row(
        &self,
        ui: &mut Ui,
        row: &Row,
        select: impl FnOnce(&mut Ui),
        cell: impl FnMut(&mut Ui, usize, &TableColumn<'_, Row>),
    ) {
        self.grid_row_visible(ui, row, &[], select, cell);
    }

    /// Draw the utility cell and the visible data cells, keeping renderer indexes stable.
    fn grid_row_visible(
        &self,
        ui: &mut Ui,
        row: &Row,
        visible: &[bool],
        select: impl FnOnce(&mut Ui),
        cell: impl FnMut(&mut Ui, usize, &TableColumn<'_, Row>),
    ) {
        self.grid_row_with_padding(ui, row, visible, Margin::same(16), select, cell);
    }

    /// Draw a record using the configured density. Example: small rows keep eight-point padding.
    fn grid_row_with_padding(
        &self,
        ui: &mut Ui,
        row: &Row,
        visible: &[bool],
        padding: Margin,
        select: impl FnOnce(&mut Ui),
        mut cell: impl FnMut(&mut Ui, usize, &TableColumn<'_, Row>),
    ) {
        let key = (self.row_key)(row);
        let id = row_id(key);
        if self.selectable {
            centered_table_cell(ui, (id, "selection"), None, padding, select);
        }
        for (index, column) in self.columns.iter().enumerate() {
            if !column_visible(visible, index) {
                continue;
            }
            centered_table_cell(ui, (id, index), column.width, padding, |ui| {
                cell(ui, index, column)
            });
        }
        ui.end_row();
    }

    /// Apply one enabled row action. Example: selecting a radio clears the previous key.
    fn select_row(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        row: &Row,
        selection: &TableSelection<Row>,
    ) {
        let key = (self.row_key)(row);
        let mut checked = state.selected.contains(&key);
        let name = format!("Select {}", (self.row_label)(row));
        let enabled = selection.row_enabled(row);
        if selection
            .row_control(ui, &name, enabled, &mut checked)
            .changed()
        {
            if checked {
                if selection.mode == TableSelectionMode::Radio {
                    state.selected.clear();
                }
                state.selected.insert(key);
            } else {
                state.selected.remove(&key);
            }
            ui.ctx().request_repaint();
        }
    }

    /// Navigate between visible pages. Example: Next page from page one shows page two.
    fn pagination(&self, ui: &mut Ui, state: &mut TableState<Key>, pages: usize, width: f32) {
        let mut page = state.page + 1;
        let first = page.saturating_sub(2).max(1);
        let last = page.saturating_add(2).min(pages);
        let buttons = (last - first + 3) as f32;
        let control_width = ThemeMetrics::current(ui).height(Size::Middle);
        let gap = ui.spacing().item_spacing.x;
        let bar_width = buttons * control_width + (buttons - 1.0) * gap;
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space((width - bar_width - gap).max(0.0));
            if pagination(ui, pages, &mut page) {
                state.page = page - 1;
                ui.ctx().request_repaint();
            }
        });
    }
}

/// Apply a sort direction to a comparison. Example: descending changes Less to Greater.
fn directed_order(ordering: Ordering, descending: bool) -> Ordering {
    if descending {
        ordering.reverse()
    } else {
        ordering
    }
}

/// Resolve the neutral table divider. Example: the light theme uses #f0f0f0.
fn table_divider(theme: Theme) -> Color32 {
    if theme.is_dark() {
        theme.border
    } else {
        Color32::from_gray(240)
    }
}

/// Center a cell within the measured row. Example: a 54-point cell in a 76-point row moves down 11 points.
fn centered_table_cell<R>(
    ui: &mut Ui,
    cell_id: impl egui::AsIdSalt + Hash + Copy,
    width: Option<f32>,
    padding: Margin,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    let height_id = ui.make_persistent_id(("cell height", cell_id));
    let previous = ui.data(|data| data.get_temp::<f32>(height_id));
    // Grid reports the previous natural row height through the center of its next cell.
    // Translating the child bounds preserves the natural measured size and moves its hit targets too.
    let row_height = (ui.next_widget_position().y - ui.cursor().min.y) * 2.0;
    let offset = previous.map_or(0.0, |height| ((row_height - height) * 0.5).max(0.0));
    let bounds = ui.available_rect_before_wrap().translate(vec2(0.0, offset));
    let result = ui.scope_builder(
        egui::UiBuilder::new()
            .id_salt(cell_id)
            .max_rect(bounds)
            .layout(egui::Layout::left_to_right(egui::Align::Min)),
        |ui| padded_table_cell(ui, width, padding, content),
    );
    let height = result.response.rect.height();
    if previous != Some(height) {
        ui.data_mut(|data| data.insert_temp(height_id, height));
        ui.request_repaint();
    }
    result.inner
}

/// Apply the default Ant table cell padding. Example: body rows use sixteen points on each edge.
fn table_cell<R>(ui: &mut Ui, width: Option<f32>, content: impl FnOnce(&mut Ui) -> R) -> R {
    padded_table_cell(ui, width, Margin::same(16), content)
}

/// Paint a header or footer strip. Example: a top caption rounds only its upper corners.
fn table_caption(ui: &mut Ui, draw: fn(&mut Ui), bordered: bool, top: bool) {
    let theme = Theme::current(ui);
    let corners = if top {
        egui::CornerRadius {
            nw: 8,
            ne: 8,
            sw: 0,
            se: 0,
        }
    } else {
        egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: 8,
            se: 8,
        }
    };
    Frame::new()
        .fill(if theme.is_dark() {
            theme.disabled_fill
        } else {
            Color32::from_gray(250)
        })
        .stroke(if bordered {
            egui::Stroke::new(1.0, table_divider(theme))
        } else {
            egui::Stroke::NONE
        })
        .corner_radius(corners)
        .inner_margin(16)
        .show(ui, |ui| {
            if ui.available_width().is_finite() {
                ui.set_min_width(ui.available_width());
            }
            draw(ui);
        });
}

/// Apply the row padding. Example: small uses eight points on each edge.
fn padded_table_cell<R>(
    ui: &mut Ui,
    width: Option<f32>,
    padding: Margin,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    Frame::new()
        .inner_margin(padding)
        .show(ui, |ui| {
            if let Some(width) = width {
                ui.set_min_width(
                    (width - f32::from(padding.left) - f32::from(padding.right)).max(0.0),
                );
            }
            ui.set_min_height(22.0);
            content(ui)
        })
        .inner
}
