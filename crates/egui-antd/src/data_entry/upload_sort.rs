use egui::{CursorIcon, Id, Key, Pos2, Rect, Role, Sense, Ui, Vec2, WidgetInfo, layers::ShapeIdx};

use super::{Upload, UploadFile};

/// Source file and pointer at the start of a sort gesture.
#[derive(Clone, Copy)]
struct Drag {
    /// Stable ID from the application's queue.
    source: Id,
    /// Pointer in the upload's paint layer.
    origin: Pos2,
    /// Whether the pointer has crossed the activation threshold.
    active: bool,
}

/// Geometry and paint span for one file in the current frame.
pub(super) struct SortRow {
    /// Stable queue ID.
    id: Id,
    /// Drop target bounds before visual displacement.
    bounds: Rect,
    /// First painted shape belonging to this row.
    start: ShapeIdx,
}

/// A row with its complete paint span available for translation.
#[derive(Clone, Copy)]
struct PaintedRow {
    /// Stable queue ID.
    id: Id,
    /// Drop target bounds before visual displacement.
    bounds: Rect,
    /// First painted shape belonging to this row.
    start: ShapeIdx,
    /// End of the row's paint span.
    end: ShapeIdx,
}

/// Collect rows for a single call to `Upload::sortable`.
#[derive(Clone, Default)]
struct SortPass {
    /// Source selected by the pointer hit test.
    armed: Option<Drag>,
    /// Rows in the order painted by the current upload view.
    rows: Vec<PaintedRow>,
}

impl Upload<'_> {
    /// Cancel a stale sort when a view stops accepting drag input.
    pub(super) fn clear_sort(&self, ui: &Ui) {
        ui.data_mut(|data| data.remove::<Drag>(self.id.with("active-sort")));
    }

    /// Enable pointer sorting for one upload view. Example: moving A onto C calls `reorder(A, C)`.
    ///
    /// The application moves the source to the target's former index in its controlled list.
    /// A pointer must move at least ten points before sorting starts.
    pub fn sortable<R>(
        &self,
        ui: &mut Ui,
        render: impl FnOnce(&Self, &mut Ui) -> R,
        mut reorder: impl FnMut(Id, Id),
    ) -> R {
        let frame_id = self.id.with("sort-pass");
        let enabled_id = frame_id.with("enabled");
        let moving_id = frame_id.with("moving");
        let source_id = self.id.with("active-sort");
        let active = ui.data(|data| data.get_temp::<Drag>(source_id));
        let enabled = self.enabled
            && ui.is_enabled()
            && ui.memory(|memory| memory.allows_interaction(ui.layer_id()));
        if !enabled || self.files.len() < 2 {
            ui.data_mut(|data| data.remove::<Drag>(source_id));
            return render(self, ui);
        }
        ui.data_mut(|data| {
            data.insert_temp(frame_id, SortPass::default());
            data.insert_temp(enabled_id, true);
            data.insert_temp(moving_id, active.is_some_and(|drag| drag.active));
        });
        let result = render(self, ui);
        let pass = ui.data_mut(|data| {
            data.remove::<bool>(enabled_id);
            data.remove::<bool>(moving_id);
            data.remove_temp::<SortPass>(frame_id).unwrap_or_default()
        });
        if let Some((source, target)) = self.finish_sort(ui, source_id, active, pass) {
            reorder(source, target);
        }
        result
    }

    /// Register a sortable hit region and record its initial paint index. Example: action buttons still receive clicks.
    pub(super) fn sort_row(&self, ui: &Ui, file: &UploadFile, bounds: Rect) -> Option<SortRow> {
        let frame_id = self.id.with("sort-pass");
        if !ui.data(|data| {
            data.get_temp::<bool>(frame_id.with("enabled"))
                .unwrap_or(false)
        }) {
            return None;
        }
        let response = ui
            .interact(bounds, file.id.with("sort"), Sense::DRAG)
            .on_hover_cursor(CursorIcon::Move);
        response.widget_info(|| {
            WidgetInfo::labeled(
                Role::ListItem,
                ui.is_enabled(),
                format!("Sort {}", file.name),
            )
        });
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(origin) = ui.input(|input| input.pointer.press_origin())
        {
            let origin = pointer_in_layer(ui, origin);
            ui.data_mut(|data| {
                data.get_temp_mut_or_default::<SortPass>(frame_id).armed = Some(Drag {
                    source: file.id,
                    origin,
                    active: false,
                });
            });
        }
        let start = ui
            .ctx()
            .graphics_mut(|graphics| graphics.entry(ui.layer_id()).next_idx());
        Some(SortRow {
            id: file.id,
            bounds,
            start,
        })
    }

    /// Keep the current paint range for a row. Example: name and progress move together.
    pub(super) fn finish_sort_row(&self, ui: &Ui, row: Option<SortRow>) {
        if let Some(row) = row {
            let end = ui
                .ctx()
                .graphics_mut(|graphics| graphics.entry(ui.layer_id()).next_idx());
            ui.data_mut(|data| {
                data.get_temp_mut_or_default::<SortPass>(self.id.with("sort-pass"))
                    .rows
                    .push(PaintedRow {
                        id: row.id,
                        bounds: row.bounds,
                        start: row.start,
                        end,
                    });
            });
        }
    }

    /// Check whether file actions should be suppressed during a sort. Example: releasing over a preview does not open it.
    pub(super) fn sorting(&self, ui: &Ui) -> bool {
        ui.data(|data| {
            data.get_temp::<bool>(self.id.with("sort-pass").with("moving"))
                .unwrap_or(false)
        })
    }

    /// Resolve activation, feedback, and release for the current upload view.
    fn finish_sort(
        &self,
        ui: &Ui,
        source_id: Id,
        active: Option<Drag>,
        pass: SortPass,
    ) -> Option<(Id, Id)> {
        let mut drag = active.or(pass.armed)?;
        let (pointer, released, held, cancelled) = ui.input(|input| {
            let released = input.pointer.primary_released();
            (
                if released {
                    input.pointer.interact_pos()
                } else {
                    input.pointer.latest_pos()
                },
                released,
                input.pointer.primary_down(),
                input.key_pressed(Key::Escape) || !input.focused,
            )
        });
        let source_index = pass.rows.iter().position(|row| row.id == drag.source);
        if cancelled || pointer.is_none() || source_index.is_none() || (!held && !released) {
            ui.data_mut(|data| data.remove::<Drag>(source_id));
            if cancelled {
                ui.ctx().stop_dragging();
            }
            return None;
        }
        let point = pointer_in_layer(ui, pointer?);
        let rows = &pass.rows;
        let index = source_index?;
        let delta = point - drag.origin;
        if !drag.active && delta.length_sq() < 100.0 {
            if held {
                // Keep the pointer's actual origin through the activation threshold.
                ui.data_mut(|data| data.insert_temp(source_id, drag));
            }
            return None;
        }
        drag.active = true;
        let visible = ui.clip_rect();
        let target = visible
            .contains(point)
            .then(|| rows.iter().position(|row| row.bounds.contains(point)))
            .flatten();
        if released {
            ui.data_mut(|data| data.remove::<Drag>(source_id));
            return target
                .filter(|&slot| slot != index)
                .map(|slot| (drag.source, rows[slot].id));
        }
        ui.data_mut(|data| data.insert_temp(source_id, drag));
        ui.ctx().set_cursor_icon(CursorIcon::Move);
        draw_reorder(ui, rows, index, target.unwrap_or(index), delta);
        None
    }
}

/// Convert global pointer input to the row layer. Example: sort a list inside a transformed modal.
fn pointer_in_layer(ui: &Ui, position: Pos2) -> Pos2 {
    ui.ctx()
        .layer_transform_from_global(ui.layer_id())
        .map_or(position, |transform| transform * position)
}

/// Shift neighboring files toward the source slot and draw the active row on top.
fn draw_reorder(ui: &Ui, rows: &[PaintedRow], source: usize, target: usize, delta: Vec2) {
    let active = rows[source];
    let clip = ui.clip_rect();
    ui.ctx().graphics_mut(|graphics| {
        let list = graphics.entry(ui.layer_id());
        for (index, row) in rows.iter().enumerate() {
            let slot = if (source + 1..=target).contains(&index) {
                index - 1
            } else if (target..source).contains(&index) {
                index + 1
            } else {
                continue;
            };
            let offset = rows[slot].bounds.min - row.bounds.min;
            for index in row.start.0..row.end.0 {
                list.mutate_shape(ShapeIdx(index), |shape| {
                    shape.shape.translate(offset);
                    if shape.clip_rect != clip {
                        shape.clip_rect = shape.clip_rect.translate(offset).intersect(clip);
                    }
                });
            }
        }
        let shapes: Vec<_> = list
            .all_entries()
            .skip(active.start.0)
            .take(active.end.0 - active.start.0)
            .cloned()
            .collect();
        for index in active.start.0..active.end.0 {
            list.reset_shape(ShapeIdx(index));
        }
        for mut shape in shapes {
            shape.shape.translate(delta);
            let shape_clip = if shape.clip_rect == clip {
                clip
            } else {
                shape.clip_rect.translate(delta).intersect(clip)
            };
            list.add(shape_clip, shape.shape);
        }
    });
}
