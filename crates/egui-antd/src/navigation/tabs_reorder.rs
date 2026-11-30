use egui::{Id, Key, PointerButton, Rect, Ui};

use super::{TabHeading, TabItem, TabReorder};

/// Pointer origin retained until the primary button is released.
#[derive(Clone, Copy)]
struct PointerDrag {
    /// Stable tab key in this bar's scope.
    key: Id,
    /// Axis coordinate where the pointer pressed the heading.
    origin: f32,
    /// Whether the gesture crossed the activation distance.
    activated: bool,
}

/// Preview of an ongoing tab move.
pub(super) struct ReorderPreview {
    /// Position of the dragged item in the caller's current order.
    pub index: usize,
    /// Position closest to the translated heading.
    target: usize,
    /// Pointer travel along the strip.
    offset: f32,
}

impl ReorderPreview {
    /// Fill the space vacated by the drag. Example: moving index 0 to 2 shifts 1 and 2 left.
    pub fn translation(&self, index: usize, extent: f32, gutter: f32) -> f32 {
        if index == self.index {
            self.offset
        } else if self.index < index && index <= self.target {
            -(extent + gutter)
        } else if self.target <= index && index < self.index {
            extent + gutter
        } else {
            0.0
        }
    }
}

/// Find the heading's size along the strip. Example: a vertical tab occupies one row height.
pub(super) fn extent(heading: &TabHeading, vertical: bool, height: f32) -> f32 {
    if vertical { height } else { heading.width }
}

/// Preview a pointer move and commit it inside the viewport. Example: moving "first" over "third"
/// reports their keys once on release.
#[allow(clippy::too_many_arguments)]
pub(super) fn update(
    ui: &Ui,
    id: Id,
    viewport: Rect,
    axis: usize,
    axis_origin: f32,
    height: f32,
    headings: &[TabHeading],
    items: &[(Id, TabItem<'_>)],
    item_id: impl Fn(usize) -> Id,
    report: &dyn Fn(TabReorder<'_>),
) -> Option<ReorderPreview> {
    let (position, press, released, escape) = ui.input(|input| {
        (
            input.pointer.interact_pos(),
            input.pointer.press_origin(),
            input.pointer.button_released(PointerButton::Primary),
            input.key_pressed(Key::Escape),
        )
    });
    let dragged = ui.ctx().dragged_id();
    let stopped = ui.ctx().drag_stopped_id();
    let index = items.iter().enumerate().position(|(index, (_, item))| {
        !item.disabled && dragged.or(stopped) == Some(item_id(index))
    });
    let Some((index, position)) = index.zip(position).filter(|_| !escape) else {
        if escape && index.is_some() {
            ui.ctx().stop_dragging();
        }
        ui.data_mut(|data| data.remove::<PointerDrag>(id));
        return None;
    };
    let key = items[index].0;
    let previous = ui
        .data(|data| data.get_temp::<PointerDrag>(id))
        .filter(|state| state.key == key);
    let mut drag = match previous {
        Some(drag) => drag,
        None if released => return None,
        None => PointerDrag {
            key,
            origin: press?[axis],
            activated: false,
        },
    };
    let offset = position[axis] - drag.origin;
    drag.activated |= press.map_or(offset.abs(), |origin| position.distance(origin)) >= 10.0;
    let center_at = |heading: &TabHeading| {
        axis_origin + heading.left + extent(heading, axis == 1, height) * 0.5
    };
    let center = center_at(&headings[index]) + offset;
    let visible = viewport.intersect(ui.clip_rect());
    let target = headings
        .iter()
        .enumerate()
        .filter(|(target, heading)| {
            !items[*target].1.disabled
                && axis_origin + heading.left < visible.max[axis]
                && axis_origin + heading.left + extent(heading, axis == 1, height)
                    > visible.min[axis]
        })
        .min_by(|(_, first), (_, second)| {
            (center_at(first) - center)
                .abs()
                .total_cmp(&(center_at(second) - center).abs())
        })
        .map_or(index, |(target, _)| target);
    if released || stopped.is_some() {
        ui.data_mut(|data| data.remove::<PointerDrag>(id));
        if released && drag.activated && target != index && visible.contains(position) {
            report(TabReorder {
                key: items[index].1.key,
                over: items[target].1.key,
            });
            ui.ctx().request_repaint();
        }
        return None;
    }
    ui.data_mut(|data| data.insert_temp(id, drag));
    drag.activated.then_some(ReorderPreview {
        index,
        target,
        offset,
    })
}
