use std::{collections::BTreeSet, hash::Hash};

use egui::{
    Color32, Frame, Grid, Id, Layout, Margin, Rect, Role, Sense, Shape, Stroke, StrokeKind, Ui,
    UiBuilder, WidgetInfo, pos2, vec2,
};

use crate::Theme;

use super::{Table, TableSelection, TableState, row_id};

/// Expandable detail rows for an Ant Design table.
pub struct TableExpansion<'a, Row> {
    /// Render a row's details at the full table width.
    pub render: &'a dyn Fn(&mut Ui, &Row),
    /// Decide which records can expand. An unset predicate permits every row.
    pub row_expandable: Option<fn(&Row) -> bool>,
    /// Whether the header offers one action for all expandable records on the current page.
    pub show_expand_all: bool,
    /// Width of the leading expansion column. An unset width uses 48 points.
    pub column_width: Option<f32>,
}

/// Pointer, keyboard and icon behavior for expandable table rows.
#[derive(Clone, Copy)]
pub struct TableExpansionBehavior {
    /// Let a pointer click in the record row toggle its detail.
    pub expand_row_by_click: bool,
    /// Include the leading disclosure column and optional header action.
    pub show_expand_column: bool,
    /// Paint the disclosure using the supplied rectangle, expansion state and current ink.
    pub draw_icon: Option<fn(&Ui, Rect, bool, Color32)>,
}

impl Default for TableExpansionBehavior {
    /// Use Ant Design's disclosure column and its built-in icon. Example: clicking a record cell leaves it closed.
    fn default() -> Self {
        Self {
            expand_row_by_click: false,
            show_expand_column: true,
            draw_icon: None,
        }
    }
}

impl<'a, Row> TableExpansion<'a, Row> {
    /// Show an expand button for each row. Example: `TableExpansion::new(&render_details)`.
    pub fn new(render: &'a dyn Fn(&mut Ui, &Row)) -> Self {
        Self {
            render,
            row_expandable: None,
            show_expand_all: false,
            column_width: None,
        }
    }

    /// Resolve the caller's predicate. Example: an archived record can keep an empty expansion cell.
    pub(super) fn can_expand(&self, row: &Row) -> bool {
        self.row_expandable.is_none_or(|predicate| predicate(row))
    }

    /// Resolve the utility column width. Example: a missing value uses Ant Design's 48 points.
    pub(super) fn width(&self) -> f32 {
        self.column_width
            .filter(|width| width.is_finite() && *width > 0.0)
            .unwrap_or(48.0)
            .max(17.0)
    }
}

impl<Row, Key: Copy + Ord + Hash> Table<'_, Row, Key> {
    /// Render caller-controlled detail rows. Example: inserting a row key before rendering opens its details.
    pub fn show_expandable(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        selection: &TableSelection<Row>,
        expanded: &mut BTreeSet<Key>,
        options: TableExpansion<'_, Row>,
    ) -> bool {
        self.show_expandable_with_behavior(
            ui,
            state,
            selection,
            expanded,
            options,
            TableExpansionBehavior::default(),
        )
    }

    /// Render details with custom row interaction. Example: hide the disclosure column for click-to-expand rows.
    pub fn show_expandable_with_behavior(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        selection: &TableSelection<Row>,
        expanded: &mut BTreeSet<Key>,
        options: TableExpansion<'_, Row>,
        behavior: TableExpansionBehavior,
    ) -> bool {
        let layout_id = self.id.with(("expandable", behavior.show_expand_column));
        self.show_paginated(
            ui,
            state,
            selection,
            layout_id,
            None,
            None,
            |ui, state, page| {
                self.expandable_grid(ui, state, selection, expanded, &options, page, behavior)
            },
        )
    }

    /// Lay out records and full-width details on one grid. Example: opening record 1 moves record 2 downward.
    #[allow(clippy::too_many_arguments)]
    fn expandable_grid(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        selection: &TableSelection<Row>,
        expanded: &mut BTreeSet<Key>,
        options: &TableExpansion<'_, Row>,
        page: &[usize],
        behavior: TableExpansionBehavior,
    ) -> bool {
        let grid_id = self
            .id
            .with(("expandable grid", behavior.show_expand_column));
        let expand_width = options.width();
        let width_id = grid_id.with("width");
        let previous_width = ui
            .data(|data| data.get_temp::<f32>(width_id))
            .unwrap_or(ui.available_width());
        let theme = Theme::current(ui);
        let header = if theme.is_dark() {
            theme.disabled_fill
        } else {
            Color32::from_gray(250)
        };
        let body = Grid::new(grid_id)
            .num_columns(
                (self.columns.len()
                    + usize::from(self.selectable)
                    + usize::from(behavior.show_expand_column))
                .max(1),
            )
            .spacing([0.0, 1.0])
            .striped(false)
            .show(ui, |ui| {
                // A manually painted row background follows the record even when expanded rows shift grid indexes.
                let start = ui.cursor().min;
                let shape = ui.painter().add(Shape::Noop);
                let mut changed = false;
                if behavior.show_expand_column {
                    expansion_cell(ui, expand_width, |ui| {
                        changed = options.show_expand_all
                            && self.expand_page(
                                ui,
                                expanded,
                                options,
                                page.iter().copied(),
                                behavior,
                            );
                    });
                }
                self.header(ui, state, page, selection);
                paint_grid_row(ui, shape, start, previous_width, header, true);
                for &index in page {
                    let row = &self.rows[index];
                    let key = (self.row_key)(row);
                    let start = ui.cursor().min;
                    let shape = ui.painter().add(Shape::Noop);
                    let row_action = self.id.with(("record row disclosure", row_id(key)));
                    if behavior.expand_row_by_click && options.can_expand(row) {
                        // Grid measures rows while drawing their cells. Use the last measured
                        // height for hit testing, then record the new height after all cells.
                        let last_height = ui
                            .data(|data| data.get_temp::<f32>(row_action))
                            .unwrap_or(54.0);
                        let rect = Rect::from_min_size(start, vec2(previous_width, last_height));
                        changed |= self.expand_row_target(ui, rect, row, key, expanded, behavior);
                    }
                    if behavior.show_expand_column {
                        expansion_cell(ui, expand_width, |ui| {
                            changed |= self.expand_record(ui, row, expanded, options, behavior);
                        });
                    }
                    self.row(ui, state, row, selection);
                    let row_rect = grid_row_rect(ui, start, previous_width);
                    if behavior.expand_row_by_click {
                        ui.data_mut(|data| data.insert_temp(row_action, row_rect.height()));
                    }
                    let hovered = ui.rect_contains_pointer(row_rect);
                    let fill = match (state.selected.contains(&key), hovered) {
                        (true, true) => theme.primary.background_hover,
                        (true, false) => theme.primary.background,
                        (false, true) => header,
                        _ => theme.surface,
                    };
                    paint_grid_row(ui, shape, start, previous_width, fill, false);
                    if expanded.contains(&key) && options.can_expand(row) {
                        detail_row(
                            ui,
                            grid_id.with(("detail", row_id(key))),
                            row,
                            previous_width,
                            header,
                            options.render,
                        );
                    }
                }
                changed
            });
        if (previous_width - body.response.rect.width()).abs() > 0.5 {
            ui.data_mut(|data| data.insert_temp(width_id, body.response.rect.width()));
            ui.ctx().request_repaint();
        }
        body.inner
    }

    /// Change expansion for the visible page. Example: locked rows and keys on other pages stay untouched.
    pub(super) fn expand_page(
        &self,
        ui: &mut Ui,
        expanded: &mut BTreeSet<Key>,
        options: &TableExpansion<'_, Row>,
        page: impl Iterator<Item = usize> + Clone,
        behavior: TableExpansionBehavior,
    ) -> bool {
        let mut keys = page.filter_map(|index| {
            let row = &self.rows[index];
            options.can_expand(row).then(|| (self.row_key)(row))
        });
        if keys.clone().next().is_none() {
            return false;
        }
        let all = keys.clone().all(|key| expanded.contains(&key));
        let label = if all {
            "Collapse current page"
        } else {
            "Expand current page"
        };
        if !expansion_button(
            ui,
            self.id.with("expand current page"),
            label,
            all,
            behavior,
        ) {
            return false;
        }
        if all {
            keys.for_each(|key| {
                expanded.remove(&key);
            });
        } else {
            expanded.extend(&mut keys);
        }
        true
    }

    /// Toggle the stable record key. Example: reopening record 42 after paging restores its details.
    pub(super) fn expand_record(
        &self,
        ui: &mut Ui,
        row: &Row,
        expanded: &mut BTreeSet<Key>,
        options: &TableExpansion<'_, Row>,
        behavior: TableExpansionBehavior,
    ) -> bool {
        if !options.can_expand(row) {
            return false;
        }
        let key = (self.row_key)(row);
        let open = expanded.contains(&key);
        let name = (self.row_label)(row);
        let label = if open {
            format!("Collapse {name}")
        } else {
            format!("Expand {name}")
        };
        if !expansion_button(
            ui,
            self.id.with(("expand record", row_id(key))),
            &label,
            open,
            behavior,
        ) {
            return false;
        }
        if open {
            expanded.remove(&key);
        } else {
            expanded.insert(key);
        }
        true
    }

    /// Toggle a detail from the record's background. Example: a nested cell button keeps its own pointer action.
    pub(super) fn expand_row_target(
        &self,
        ui: &Ui,
        rect: Rect,
        row: &Row,
        key: Key,
        expanded: &mut BTreeSet<Key>,
        behavior: TableExpansionBehavior,
    ) -> bool {
        if !ui.is_enabled() {
            return false;
        }
        let id = self.id.with(("record row disclosure", row_id(key)));
        let open = expanded.contains(&key);
        // Register before the cells so they win hit testing where they overlap the row.
        // The visible disclosure button is the keyboard target when the column is shown.
        let response = ui
            .interact(
                rect,
                id,
                if behavior.show_expand_column {
                    Sense::CLICK
                } else {
                    Sense::click()
                },
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if !behavior.show_expand_column {
            let label = (self.row_label)(row);
            let name = if open {
                format!("Collapse {label}")
            } else {
                format!("Expand {label}")
            };
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
            if response.has_focus() {
                let theme = Theme::current(ui);
                ui.painter().rect_stroke(
                    rect,
                    0,
                    Stroke::new(1.0, theme.primary.normal),
                    StrokeKind::Inside,
                );
            }
        }
        let toggled = if behavior.show_expand_column {
            response.clicked()
        } else {
            disclosure_activated(ui, &response, open)
        };
        if !toggled {
            return false;
        }
        if !behavior.show_expand_column && !response.has_focus() {
            response.request_focus();
        }
        if open {
            expanded.remove(&key);
        } else {
            expanded.insert(key);
        }
        true
    }
}

/// Position the Ant disclosure at a cell's center. Example: a 48-point track centers a 17-point icon.
pub(super) fn expansion_ui(ui: &mut Ui, center: egui::Pos2) -> Ui {
    let button = Rect::from_center_size(center, vec2(17.0, 17.0));
    ui.new_child(
        UiBuilder::new()
            .max_rect(button)
            .layout(Layout::top_down(egui::Align::Min)),
    )
}

/// Reserve the utility column even when its row cannot expand. Example: 48 points center a 17-point button.
fn expansion_cell(ui: &mut Ui, width: f32, content: impl FnOnce(&mut Ui)) {
    let (_, rect) = ui.allocate_space(vec2(width, 54.0));
    content(&mut expansion_ui(ui, rect.center()));
}

/// Paint a focusable plus or minus. Example: a collapsed row opens when Enter activates its button.
pub(super) fn expansion_button(
    ui: &mut Ui,
    id: Id,
    label: &str,
    open: bool,
    behavior: TableExpansionBehavior,
) -> bool {
    let rect = ui.max_rect();
    let enabled = ui.is_enabled();
    let response = ui
        .interact(
            rect,
            id,
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() && !response.has_focus() {
        response.request_focus();
    }
    let theme = Theme::current(ui);
    let active = enabled && (response.hovered() || response.has_focus());
    let color = if active {
        theme.primary.normal
    } else {
        theme.text
    };
    if let Some(draw) = behavior.draw_icon {
        draw(ui, rect, open, color);
    } else {
        draw_expand_icon(
            ui,
            rect,
            open,
            color,
            if active { color } else { theme.border },
        );
    }
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    disclosure_activated(ui, &response, open)
}

/// Expose the disclosure state and handle the corresponding direct accessibility action.
fn disclosure_activated(ui: &Ui, response: &egui::Response, open: bool) -> bool {
    use egui::accesskit::Action;

    let action = if open {
        Action::Collapse
    } else {
        Action::Expand
    };
    let enabled = response.enabled();
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_expanded(open);
        if enabled {
            node.add_action(action);
        }
    });
    enabled
        && (response.clicked()
            || ui.input(|input| {
                input
                    .accesskit_action_requests(response.id, action)
                    .next()
                    .is_some()
            }))
}

/// Paint the default Ant disclosure mark. Example: the open state draws a minus.
fn draw_expand_icon(ui: &Ui, rect: Rect, open: bool, color: Color32, border: Color32) {
    let painter = ui.painter();
    painter.rect(
        rect,
        6,
        Theme::current(ui).surface,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let center = rect.center();
    painter.hline(
        center.x - 4.0..=center.x + 4.0,
        center.y,
        Stroke::new(1.0, color),
    );
    if !open {
        painter.vline(
            center.x,
            center.y - 4.0..=center.y + 4.0,
            Stroke::new(1.0, color),
        );
    }
}

/// Read the finished row height from the grid cursor. Example: a 54-point row ends before the one-point divider.
fn grid_row_rect(ui: &Ui, start: egui::Pos2, width: f32) -> Rect {
    Rect::from_min_max(start, pos2(start.x + width, ui.cursor().min.y - 1.0))
}

/// Set the row background behind its cells. Example: only the header rounds its top corners.
fn paint_grid_row(
    ui: &Ui,
    shape: egui::layers::ShapeIdx,
    start: egui::Pos2,
    width: f32,
    color: Color32,
    header: bool,
) {
    let radius = if header {
        egui::CornerRadius {
            nw: 8,
            ne: 8,
            sw: 0,
            se: 0,
        }
    } else {
        egui::CornerRadius::ZERO
    };
    ui.painter().set(
        shape,
        Shape::rect_filled(grid_row_rect(ui, start, width), radius, color),
    );
}

/// Render across the measured columns. Example: a nested table grows the detail height without widening the first column.
fn detail_row<Row>(
    ui: &mut Ui,
    id: Id,
    row: &Row,
    width: f32,
    fill: Color32,
    render: &dyn Fn(&mut Ui, &Row),
) {
    let start = ui.cursor().min;
    // Grid availability describes one cell and can end above a newly added detail row.
    // Give the child the viewport's lower edge so measurement and clipping are independent.
    let span = Rect::from_min_max(
        start,
        pos2(start.x + width, start.y.max(ui.clip_rect().bottom())),
    );
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(span)
            .layout(Layout::top_down(egui::Align::Min)),
    );
    child.set_clip_rect(ui.clip_rect().intersect(span));
    let detail = Frame::new()
        .fill(fill)
        .inner_margin(Margin::same(16))
        .show(&mut child, |ui| {
            ui.set_width((width - 32.0).max(0.0));
            ui.set_min_height(22.0);
            render(ui, row);
        });
    // Record the height in the grid without measuring the entire details panel as column one.
    ui.allocate_space(vec2(0.0, detail.response.rect.height()));
    ui.end_row();
}
