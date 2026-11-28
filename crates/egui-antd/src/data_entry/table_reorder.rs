use std::hash::Hash;

use egui::{
    CursorIcon, Id, PointerButton, Rect, Role, Sense, Ui, WidgetInfo, layers::ShapeIdx, vec2,
};

use crate::{IconColors, IconStyle, OfficialIcon, Theme};

/// Resolve a horizontal drag and show its insertion edge. Example: dragging 0 over 2 emits `(0, 2)`.
pub(super) fn column_drag<Row>(
    ui: &Ui,
    id: Id,
    columns: &[super::TableColumn<'_, Row>],
    edges: &[f32],
    top: f32,
    header_bottom: f32,
    bottom: f32,
) -> Option<(usize, usize)> {
    let dragged = ui.ctx().dragged_id();
    let stopped = ui.ctx().drag_stopped_id();
    let header = |index: usize| {
        Rect::from_min_max(
            egui::pos2(edges[index], top),
            egui::pos2(edges[index + 1], header_bottom),
        )
    };
    let mut active = None;
    for (index, column) in columns.iter().enumerate() {
        // Interactive headers already own their pointer targets for sort and filter controls.
        if column.sort.is_some() || column.filter.is_some() || edges[index] >= edges[index + 1] {
            continue;
        }
        let handle = id.with(("drag column", index));
        let response = ui.interact(header(index), handle, Sense::drag());
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Move);
        }
        if dragged == Some(handle) || stopped == Some(handle) {
            active = Some(index);
        }
    }
    let source = active?;
    let origin_id = id.with("column drag origin");
    let (pointer, press, released, escape) = ui.input(|input| {
        (
            input.pointer.interact_pos(),
            input.pointer.press_origin(),
            input.pointer.button_released(PointerButton::Primary),
            input.key_pressed(egui::Key::Escape),
        )
    });
    if escape {
        ui.ctx().stop_dragging();
        ui.data_mut(|data| data.remove::<f32>(origin_id));
        return None;
    }
    let pointer = pointer?;
    // The press origin is cleared on release, so keep it until the drop is evaluated.
    let origin = ui.data_mut(|data| match press {
        Some(press) => {
            data.insert_temp(origin_id, press.x);
            Some(press.x)
        }
        None => data.remove_temp::<f32>(origin_id),
    })?;
    let delta = pointer.x - origin;
    let center = header(source).center().x + delta;
    let target = (0..columns.len())
        .filter(|&index| edges[index] < edges[index + 1])
        .min_by(|&first, &second| {
            (header(first).center().x - center)
                .abs()
                .total_cmp(&(header(second).center().x - center).abs())
        })?;
    if stopped.is_some() || released {
        let span = Rect::from_min_max(
            egui::pos2(edges[0], top),
            egui::pos2(*edges.last()?, bottom),
        );
        return (released && source != target && span.contains(pointer))
            .then_some((source, target));
    }

    ui.ctx().set_cursor_icon(CursorIcon::Move);
    let painter = ui.painter();
    let fill = egui::Color32::from_black_alpha(48);
    let source_header = header(source);
    let tint = Rect::from_min_max(source_header.min, egui::pos2(source_header.right(), bottom));
    painter.rect_filled(tint, 0.0, fill);
    if target != source {
        let edge = edges[target + usize::from(target > source)] - 0.5;
        let path = [egui::pos2(edge, top), egui::pos2(edge, bottom)];
        painter.extend(egui::Shape::dashed_line(
            &path,
            egui::Stroke::new(1.0, egui::Color32::GRAY),
            3.0,
            3.0,
        ));
    }
    let overlay = source_header.translate(vec2(delta, 0.0));
    painter.rect_filled(overlay, 0.0, egui::Color32::GRAY);
    painter.text(
        overlay.left_center() + vec2(16.0, 0.0),
        egui::Align2::LEFT_CENTER,
        columns[source].title,
        egui::FontId::proportional(crate::ThemeMetrics::current(ui).font_size),
        Theme::current(ui).text,
    );
    None
}

/// A row dropped over another row in the displayed input order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TableRowMove<Key> {
    /// Stable key of the dragged row.
    pub source: Key,
    /// Stable key of the row at the destination index.
    pub target: Key,
}

/// Geometry and paint range for one mounted draggable row.
struct Row<Key> {
    /// Stable record identifier.
    key: Key,
    /// Rect from the first cell to the last cell.
    rect: Rect,
    /// Row background and cell shapes before the following row begins.
    shapes: std::ops::Range<usize>,
}

/// Draw and resolve the current page's vertical pointer drag.
pub(super) struct TableDrag<Key> {
    /// Scope used for row pointer targets.
    id: Id,
    /// Row geometry in input order.
    rows: Vec<Row<Key>>,
    /// Drag widget reported by egui at frame start.
    dragged: Option<Id>,
    /// Widget whose drag ended during this frame.
    stopped: Option<Id>,
    /// Index of the active row, if it still exists on this page.
    active: Option<usize>,
}

impl<Key: Copy + Hash> TableDrag<Key> {
    /// Read the pointer interaction for this table. Example: idle starts with no source.
    pub(super) fn new(ui: &Ui, id: Id) -> Self {
        Self {
            id,
            rows: Vec::new(),
            dragged: ui.ctx().dragged_id(),
            stopped: ui.ctx().drag_stopped_id(),
            active: None,
        }
    }

    /// Reserve the row background before painting its cells. Example: key 20 identifies a drag target.
    pub(super) fn row_start(&mut self, ui: &Ui, key: Key) {
        let id = self.id.with(("drag row", super::row_id(key)));
        if self.dragged.or(self.stopped) == Some(id) {
            self.active = Some(self.rows.len());
        }
        let origin = ui.cursor().min;
        let index = ui.painter().add(egui::Shape::Noop).0;
        self.rows.push(Row {
            key,
            rect: Rect::from_min_max(origin, origin),
            shapes: index..index,
        });
    }

    /// Register the row after its cells have resolved its height. Example: wrapped text raises the drop target.
    pub(super) fn row_end(
        &mut self,
        ui: &mut Ui,
        right: Option<f32>,
        handle: Option<Option<f32>>,
        selected: bool,
        label: impl Fn() -> String,
    ) {
        let active = self.active == self.rows.len().checked_sub(1);
        let Some(row) = self.rows.last_mut() else {
            return;
        };
        let theme = Theme::current(ui);
        row.rect.max.x = right.unwrap_or(ui.min_rect().right());
        row.rect.max.y = ui.cursor().min.y;
        let target = handle.map_or(row.rect, |center| {
            center.map_or(Rect::NOTHING, |center| {
                Rect::from_center_size(egui::pos2(center, row.rect.center().y), vec2(24.0, 24.0))
            })
        });
        let handle_hovered = ui.rect_contains_pointer(target);
        if let Some(Some(_)) = handle {
            if handle_hovered {
                ui.painter().rect_filled(target, 4.0, theme.hover_fill);
            }
            if let Some(icon) = OfficialIcon::find("holder", IconStyle::Outlined) {
                icon.paint(
                    ui,
                    Rect::from_center_size(target.center(), vec2(14.0, 14.0)),
                    IconColors {
                        primary: theme.text,
                        secondary: egui::Color32::TRANSPARENT,
                    },
                );
            }
        }
        let response = ui.interact(
            target,
            self.id.with(("drag row", super::row_id(row.key))),
            Sense::drag(),
        );
        if handle.is_some() {
            response.widget_info(|| {
                WidgetInfo::labeled(Role::Button, ui.is_enabled(), format!("Move {}", label()))
            });
        } else {
            response.widget_info(|| WidgetInfo::labeled(Role::Row, ui.is_enabled(), label()));
        }
        let hovered = ui.rect_contains_pointer(row.rect);
        if handle_hovered && self.dragged.is_none() {
            ui.ctx().set_cursor_icon(CursorIcon::Move);
        }
        let fill = match (selected, hovered && self.dragged.is_none() || active) {
            (true, true) => theme.primary.background_hover,
            (true, false) => theme.primary.background,
            (false, true) if !theme.is_dark() => egui::Color32::from_gray(250),
            (false, true) => theme.hover_fill,
            (false, false) => theme.surface,
        };
        ui.painter().set(
            ShapeIdx(row.shapes.start),
            egui::Shape::rect_filled(row.rect, 0.0, fill),
        );
        ui.painter().hline(
            row.rect.x_range(),
            row.rect.bottom() - 0.5,
            (1.0, super::table_divider(theme)),
        );
        let layer = ui.layer_id();
        row.shapes.end = ui.ctx().graphics(|graphics| {
            graphics
                .get(layer)
                .map_or(row.shapes.start, |list| list.next_idx().0)
        });
    }

    /// Translate rows while dragging and report a single drop. Example: dropping 1 over 3 emits `1 → 3`.
    pub(super) fn finish(self, ui: &Ui) -> Option<TableRowMove<Key>> {
        let index = self.active?;
        let source = &self.rows[index];
        let (pointer, origin, released, escape) = ui.input(|input| {
            (
                input.pointer.interact_pos(),
                input.pointer.press_origin(),
                input.pointer.button_released(PointerButton::Primary),
                input.key_pressed(egui::Key::Escape),
            )
        });
        if escape {
            ui.ctx().stop_dragging();
            ui.data_mut(|data| data.remove::<f32>(self.id.with("row drag origin")));
            return None;
        }
        let pointer = pointer?;
        let origin_id = self.id.with("row drag origin");
        // egui clears the press origin on release, before this frame resolves the drop.
        let origin = ui.data_mut(|data| {
            if let Some(origin) = origin {
                data.insert_temp(origin_id, origin.y);
                Some(origin.y)
            } else {
                data.remove_temp::<f32>(origin_id)
            }
        })?;
        let delta = pointer.y - origin;
        let center = source.rect.center().y + delta;
        let target = self
            .rows
            .iter()
            .enumerate()
            .min_by(|(_, first), (_, second)| {
                (first.rect.center().y - center)
                    .abs()
                    .total_cmp(&(second.rect.center().y - center).abs())
            })
            .map_or(index, |(index, _)| index);
        if released || self.stopped.is_some() {
            let body = self
                .rows
                .first()?
                .rect
                .union(self.rows.last()?.rect)
                .intersect(ui.clip_rect());
            return (released && target != index && body.contains(pointer)).then_some(
                TableRowMove {
                    source: source.key,
                    target: self.rows[target].key,
                },
            );
        }

        // The Grid still lays out in input order. Translate only row shapes,
        // preserving the widget IDs and clipping to the visible table viewport.
        let painter = ui.painter();
        let layer = ui.layer_id();
        let clip = ui.clip_rect();
        let height = source.rect.height();
        ui.ctx().set_cursor_icon(CursorIcon::Move);
        let overlay = ui.ctx().graphics_mut(|graphics| {
            let list = graphics.get_mut(layer)?;
            let mut overlay = Vec::new();
            for (position, row) in self.rows.iter().enumerate() {
                let offset = if position == index {
                    delta
                } else if index < position && position <= target {
                    -height
                } else if target <= position && position < index {
                    height
                } else {
                    continue;
                };
                for shape in row.shapes.clone() {
                    list.mutate_shape(ShapeIdx(shape), |entry| {
                        entry.shape.translate(vec2(0.0, offset));
                        entry.clip_rect =
                            entry.clip_rect.translate(vec2(0.0, offset)).intersect(clip);
                        if position == index {
                            overlay.push((
                                entry.clip_rect,
                                std::mem::replace(&mut entry.shape, egui::Shape::Noop),
                            ));
                        }
                    });
                }
            }
            Some(overlay)
        });
        if let Some(overlay) = overlay {
            for (clip, shape) in overlay {
                painter.with_clip_rect(clip).add(shape);
            }
        }
        None
    }
}
