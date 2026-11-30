use std::ops::RangeInclusive;

use egui::{Id, Key, PointerButton, Pos2, Rect, Response, Sense, Ui, Vec2};

use super::{
    Axis, SliderOptions, clicked_mark, identify, keyboard_complete, non_pointer_value,
    paint_handle, paint_rail, pointer_complete, slider_size, slider_tooltip,
};

/// Options for an ordered set of slider handles.
#[derive(Default)]
pub struct SliderPointsOptions<'a> {
    /// Common geometry, keyboard, and tooltip options.
    pub slider: SliderOptions<'a>,
    /// Insert handles on the rail and remove them with Delete or a perpendicular drag.
    pub editable: bool,
    /// Minimum number of points when removing handles.
    pub min_count: usize,
    /// Maximum number of points when adding handles.
    pub max_count: Option<usize>,
    /// Disable individual positions in the sorted sequence.
    pub disabled_points: &'a [bool],
}

impl SliderPointsOptions<'_> {
    /// Resolve both disable masks. Example: the first mask can disable the first handle.
    fn point_disabled(&self, index: usize) -> bool {
        self.disabled_points.get(index).copied().unwrap_or(false)
            || self
                .slider
                .disabled_handles
                .get(index)
                .copied()
                .unwrap_or(false)
    }
}

/// Operate several ordered handles. Example: editable `[20.0, 80.0]` accepts a click at 50 to insert a third point.
pub fn slider_points(
    ui: &mut Ui,
    label: &str,
    values: &mut Vec<f64>,
    range: RangeInclusive<f64>,
    options: SliderPointsOptions<'_>,
) -> Response {
    let (id, rect) = ui.allocate_space(slider_size(ui, &options.slider));
    let axis = Axis::new(rect, range, &options.slider);
    let enabled = ui.is_enabled() && !options.slider.disabled && axis.valid();
    let mut points = values.clone();
    if axis.valid() {
        for point in &mut points {
            *point = if point.is_nan() {
                axis.min
            } else {
                axis.snap(*point, &options.slider)
            };
        }
        points.sort_by(f64::total_cmp);
    }
    let any_disabled = (0..points.len()).any(|index| options.point_disabled(index));
    let editable = enabled && options.editable && !any_disabled;
    let rail_enabled = enabled
        && (points.is_empty() || (0..points.len()).any(|index| !options.point_disabled(index)));
    let mut response = ui.interact(
        rect,
        id,
        if rail_enabled {
            Sense::CLICK | Sense::DRAG
        } else {
            Sense::hover()
        },
    );
    let drag_id = id.with("points-drag");
    let mut drag = ui.data(|data| data.get_temp::<PointsDrag>(drag_id));
    let mouse_down = ui.input(|input| input.pointer.button_down(PointerButton::Primary));
    let pointer = response.interact_pointer_pos();
    let active_pointer = pointer.or_else(|| {
        drag.as_ref()
            .filter(|_| response.is_pointer_button_down_on() || response.drag_stopped())
            .and_then(|_| ui.ctx().pointer_interact_pos())
    });
    let mut focus = None;
    let mut changed = false;
    let mut complete_edit = false;
    if rail_enabled {
        if let Some(mark) = clicked_mark(ui, id, &axis, &options.slider) {
            let result = start_drag(
                &mut points,
                &axis,
                axis.position(mark),
                &options,
                editable,
                Some(mark),
            );
            changed = result.1;
            if let Some(PointsDrag::Handle(grab)) = result.0 {
                focus = Some(grab.index);
                complete_edit = true;
            }
        } else if drag.is_none()
            && (response.is_pointer_button_down_on() && mouse_down || response.clicked())
            && let Some(pointer) = pointer
        {
            let result = start_drag(&mut points, &axis, pointer, &options, editable, None);
            drag = result.0;
            changed = result.1;
            if let Some(PointsDrag::Handle(grab)) = &drag {
                focus = Some(grab.index);
            }
        }
        if let Some(active) = &mut drag {
            if let Some(pointer) = active_pointer {
                changed |= active.update(&mut points, &axis, pointer, &options, editable);
            }
            if !mouse_down {
                complete_edit |= pointer_complete(&response)
                    || ui.input(|input| input.pointer.button_released(PointerButton::Primary));
                if let PointsDrag::Handle(grab) = active {
                    focus = Some(if grab.removed {
                        grab.index.saturating_sub(1)
                    } else {
                        grab.index
                    });
                }
                drag = None;
            }
        }
    } else {
        drag = None;
    }

    if enabled && drag.is_none() && focus.is_none() {
        // Use the input state of the previous pass before registering handle bounds.
        // Deletion and crossings change the sorted positions and geometry immediately.
        for index in 0..points.len() {
            if options.point_disabled(index) {
                continue;
            }
            let Some(handle) = ui.ctx().read_response(handle_id(id, index)) else {
                continue;
            };
            complete_edit |= keyboard_complete(ui, &handle, &options.slider);
            if editable
                && points.len() > options.min_count
                && handle.has_focus()
                && ui.input(|input| {
                    input.key_pressed(Key::Delete) || input.key_pressed(Key::Backspace)
                })
            {
                handle.surrender_focus();
                points.remove(index);
                focus = Some(index.saturating_sub(1));
                changed = true;
                complete_edit = true;
                break;
            }
            if let Some(value) =
                non_pointer_value(ui, &handle, points[index], &axis, &options.slider)
            {
                let current = points[index];
                let next = move_point(&mut points, index, value, &options);
                if handle.has_focus() {
                    focus = Some(next);
                }
                changed = current != points[next];
                break;
            }
        }
    }
    let grabbed = match &drag {
        Some(PointsDrag::Handle(grab)) if !grab.removed => Some(grab.index),
        _ => None,
    };
    let dragging = drag.is_some();
    let dragging_track = matches!(drag, Some(PointsDrag::Track { .. }));
    ui.data_mut(|data| {
        if let Some(drag) = drag {
            data.insert_temp(drag_id, drag);
        } else {
            data.remove::<PointsDrag>(drag_id);
        }
    });
    let first = points.first().copied().unwrap_or(axis.min);
    let last = points.last().copied().unwrap_or(first);
    let hovered = rail_enabled && response.hovered();
    paint_rail(
        ui,
        &axis,
        axis.position(first),
        axis.position(last),
        rail_enabled,
        hovered || grabbed.is_some() || dragging_track,
        &options.slider,
    );
    let hover_point = response.hover_pos();
    for (index, value) in points.iter().copied().enumerate() {
        let center = axis.position(value);
        let enabled = enabled && !options.point_disabled(index);
        let rect = Rect::from_center_size(center, Vec2::splat(20.0));
        let handle = ui.interact(
            rect,
            handle_id(id, index),
            if enabled {
                Sense::focusable_noninteractive()
            } else {
                Sense::hover()
            },
        );
        if enabled && focus == Some(index) && !handle.has_focus() {
            handle.request_focus();
        }
        let active = grabbed == Some(index)
            || hover_point.is_some_and(|pointer| center.distance_sq(pointer) <= 100.0);
        let name = format!("{label} {}", index + 1);
        identify(
            ui,
            &handle,
            &name,
            value,
            enabled,
            &axis,
            options.slider.keyboard,
        );
        let focused = if dragging {
            grabbed == Some(index)
        } else {
            handle.has_focus()
        };
        paint_handle(ui, center, enabled, active, focused, options.slider.style);
        slider_tooltip(
            &handle,
            center,
            value,
            &options.slider,
            enabled && (active || focused),
        );
    }
    if changed && *values != points {
        *values = points;
        response.mark_changed();
    }
    if complete_edit && let Some(complete) = options.slider.on_change_complete {
        complete(values);
    }
    response
}

/// Keep egui focus attached to a sorted handle position. Example: index zero receives the first Tab stop.
fn handle_id(id: Id, index: usize) -> Id {
    id.with(("point", index))
}

/// Pointer drag in progress, with the original grab coordinates.
#[derive(Clone)]
enum PointsDrag {
    /// Drag an existing point, including a point just inserted on the rail.
    Handle(PointGrab),
    /// Translate the entire selected track.
    Track {
        /// Axis value under the pointer at press.
        pointer: f64,
        /// Values before translation.
        values: Vec<f64>,
    },
}

/// Original pointer offset and current handle location through crossings and deletion preview.
#[derive(Clone, Copy)]
struct PointGrab {
    /// Current sorted position, or the last position before dragging out.
    index: usize,
    /// Value before movement started.
    origin: f64,
    /// Axis value under the pointer at press.
    pointer: f64,
    /// Cross-axis coordinate under the pointer at press.
    perpendicular: f32,
    /// Whether the handle is temporarily out of the list.
    removed: bool,
}

impl PointsDrag {
    /// Move the active point or translate the track. Example: dragging out temporarily removes a point.
    fn update(
        &mut self,
        points: &mut Vec<f64>,
        axis: &Axis,
        pointer: Pos2,
        options: &SliderPointsOptions<'_>,
        editable: bool,
    ) -> bool {
        match self {
            Self::Handle(grab) => {
                if !grab.removed && grab.index >= points.len() {
                    return false;
                }
                let value = axis.snap(
                    grab.origin + (axis.pointer_value(pointer) - grab.pointer),
                    &options.slider,
                );
                let across = if axis.vertical { pointer.x } else { pointer.y };
                if editable
                    && (across - grab.perpendicular).abs() > 130.0
                    && (grab.removed || points.len() > options.min_count)
                {
                    if !grab.removed {
                        points.remove(grab.index);
                        grab.removed = true;
                        return true;
                    }
                    return false;
                }
                if grab.removed {
                    grab.index = insert_point(points, value);
                    grab.removed = false;
                    return true;
                }
                let previous = points[grab.index];
                grab.index = move_point(points, grab.index, value, options);
                previous != points[grab.index]
            }
            Self::Track {
                pointer: origin,
                values,
            } => {
                let (Some(first), Some(last)) = (values.first(), values.last()) else {
                    return false;
                };
                if points.len() != values.len() {
                    return false;
                }
                let shift = axis.pointer_value(pointer) - *origin;
                let shift = axis.snap(
                    (*first + shift).clamp(axis.min, axis.max - (*last - *first)),
                    &options.slider,
                ) - *first;
                let shift = shift.clamp(axis.min - *first, axis.max - *last);
                let mut changed = false;
                for (point, original) in points.iter_mut().zip(values) {
                    let moved = (*original + shift).clamp(axis.min, axis.max);
                    changed |= moved != *point;
                    *point = moved;
                }
                changed
            }
        }
    }
}

/// Classify a rail press and apply any immediate edit. Example: a bare spot adds a new handle in editable mode.
fn start_drag(
    points: &mut Vec<f64>,
    axis: &Axis,
    pointer: Pos2,
    options: &SliderPointsOptions<'_>,
    editable: bool,
    mark: Option<f64>,
) -> (Option<PointsDrag>, bool) {
    let pointer_value = mark.unwrap_or_else(|| axis.pointer_value(pointer));
    let snapped = mark.unwrap_or_else(|| axis.snap(pointer_value, &options.slider));
    // A mark selects its exact value, even when the label extends past the handle hit area.
    let hit = if mark.is_some() {
        None
    } else {
        points
            .iter()
            .rposition(|point| axis.position(*point).distance_sq(pointer) <= 100.0)
    };
    if hit.is_some_and(|index| options.point_disabled(index)) {
        return (None, false);
    }
    let any_disabled = (0..points.len()).any(|index| options.point_disabled(index));
    if mark.is_none()
        && hit.is_none()
        && !options.editable
        && options.slider.draggable_track
        && !any_disabled
        && options
            .slider
            .step
            .is_some_and(|step| step.is_finite() && step > 0.0)
        && points.len() > 1
        && (points[0]..=points[points.len() - 1]).contains(&pointer_value)
    {
        return (
            Some(PointsDrag::Track {
                pointer: pointer_value,
                values: points.clone(),
            }),
            false,
        );
    }
    let room = options.max_count.is_none_or(|limit| points.len() < limit);
    let (index, changed) = if let Some(index) = hit {
        (index, false)
    } else if points.is_empty() && room {
        // The official range starts with two coincident handles when the supplied list is empty.
        let count = options.max_count.unwrap_or(2).min(2);
        points.resize(count, snapped);
        (0, true)
    } else if editable && room && !points.contains(&snapped) {
        (insert_point(points, snapped), true)
    } else if let Some(index) = points
        .iter()
        .enumerate()
        .filter(|(index, _)| !options.point_disabled(*index))
        .min_by(|(_, left), (_, right)| {
            (**left - snapped)
                .abs()
                .total_cmp(&(**right - snapped).abs())
        })
        .map(|(index, _)| index)
    {
        let previous = points[index];
        let next = move_point(points, index, snapped, options);
        (next, previous != points[next])
    } else {
        return (None, false);
    };
    let perpendicular = if axis.vertical { pointer.x } else { pointer.y };
    (
        Some(PointsDrag::Handle(PointGrab {
            index,
            origin: points[index],
            pointer: pointer_value,
            perpendicular,
            removed: false,
        })),
        changed,
    )
}

/// Insert into the ordered list. Example: 50 goes between 20 and 80.
fn insert_point(points: &mut Vec<f64>, value: f64) -> usize {
    let index = points.partition_point(|point| *point <= value);
    points.insert(index, value);
    index
}

/// Move a point across enabled neighbors and preserve its position at equal values.
fn move_point(
    points: &mut [f64],
    index: usize,
    mut value: f64,
    options: &SliderPointsOptions<'_>,
) -> usize {
    let mut target = index;
    while target > 0 && points[target - 1] > value {
        if options.point_disabled(target - 1) {
            value = points[target - 1];
            break;
        }
        points[target] = points[target - 1];
        target -= 1;
    }
    while target + 1 < points.len() && points[target + 1] < value {
        if options.point_disabled(target + 1) {
            value = points[target + 1];
            break;
        }
        points[target] = points[target + 1];
        target += 1;
    }
    points[target] = value;
    target
}
