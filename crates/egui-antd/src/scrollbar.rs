use egui::{
    Color32, EventFilter, Id, Key, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo,
    pos2, vec2,
};

use crate::{Theme, ThemeMetrics};

const HEIGHT: f32 = 8.0;
const VERTICAL_VISIBILITY_SECONDS: f64 = 3.0;

/// Axis driven by one custom table scrollbar.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum ScrollAxis {
    /// Sticky track below the table body.
    Horizontal,
    /// Overlay track on the right side of the virtual body.
    Vertical,
}

/// Geometry of the last drawn table scrollbar.
#[derive(Clone, Copy)]
struct Scrollbar {
    /// Visible track below or beside the body.
    track: Rect,
    /// Grab handle on the track.
    thumb: Rect,
    /// Current offset in content points.
    offset: f32,
    /// Last reachable offset.
    max_offset: f32,
}

/// Drive the hidden scroll area from the visible scrollbar. Example: End scrolls to the last column.
pub(super) fn scrollbar_input(ui: &Ui, id: Id, axis: ScrollAxis, label: &str) -> Option<f32> {
    let bar = ui.data(|data| data.get_temp::<Scrollbar>(id))?;
    let enabled = ui.is_enabled();
    let response = ui.interact(
        bar.track,
        id,
        if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    if enabled && response.clicked() && !response.has_focus() {
        response.request_focus();
    }
    let offset = if enabled {
        scrollbar_offset(ui, id, &response, bar, axis)
    } else {
        None
    };
    let value = offset.unwrap_or(bar.offset);
    response.widget_info(|| WidgetInfo {
        value: Some(f64::from(value)),
        ..WidgetInfo::labeled(Role::ScrollBar, enabled, label)
    });
    if enabled {
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                id,
                EventFilter {
                    horizontal_arrows: axis == ScrollAxis::Horizontal,
                    vertical_arrows: axis == ScrollAxis::Vertical,
                    ..Default::default()
                },
            );
        });
        ui.ctx().accesskit_node_builder(id, |node| {
            node.set_orientation(match axis {
                ScrollAxis::Horizontal => egui::accesskit::Orientation::Horizontal,
                ScrollAxis::Vertical => egui::accesskit::Orientation::Vertical,
            });
            node.set_min_numeric_value(0.0);
            node.set_max_numeric_value(f64::from(bar.max_offset));
            node.add_action(egui::accesskit::Action::SetValue);
        });
    }
    offset
}

/// Resolve drag, keyboard, or accessibility changes. Example: dragging to the end returns max_offset.
fn scrollbar_offset(
    ui: &Ui,
    id: Id,
    response: &Response,
    bar: Scrollbar,
    axis: ScrollAxis,
) -> Option<f32> {
    let drag = id.with("grab");
    if response.is_pointer_button_down_on() || response.dragged() || response.clicked() {
        let pointer = response.interact_pointer_pos()?;
        let origin = ui
            .input(|input| input.pointer.press_origin())
            .unwrap_or(pointer);
        let (pointer, origin_coordinate, track_start, thumb_start, track_length, thumb_length) =
            match axis {
                ScrollAxis::Horizontal => (
                    pointer.x,
                    origin.x,
                    bar.track.left(),
                    bar.thumb.left(),
                    bar.track.width(),
                    bar.thumb.width(),
                ),
                ScrollAxis::Vertical => (
                    pointer.y,
                    origin.y,
                    bar.track.top(),
                    bar.thumb.top(),
                    bar.track.height(),
                    bar.thumb.height(),
                ),
            };
        let grab = ui.data_mut(|data| {
            *data.get_temp_mut_or_insert_with(drag, || {
                if bar.thumb.contains(origin) {
                    origin_coordinate - thumb_start
                } else {
                    thumb_length * 0.5
                }
            })
        });
        let travel = track_length - thumb_length;
        return Some(((pointer - track_start - grab) / travel).clamp(0.0, 1.0) * bar.max_offset);
    }
    ui.data_mut(|data| data.remove::<f32>(drag));
    let has_focus = response.has_focus();
    ui.input(|input| {
        if let Some(offset) = input
            .accesskit_action_requests(id, egui::accesskit::Action::SetValue)
            .find_map(|request| match request.data {
                Some(egui::accesskit::ActionData::NumericValue(value)) if value.is_finite() => {
                    Some(value as f32)
                }
                _ => None,
            })
        {
            return Some(offset.clamp(0.0, bar.max_offset));
        }
        if !has_focus {
            return None;
        }
        let (previous, next) = match axis {
            ScrollAxis::Horizontal => (Key::ArrowLeft, Key::ArrowRight),
            ScrollAxis::Vertical => (Key::ArrowUp, Key::ArrowDown),
        };
        [
            (previous, bar.offset - 40.0),
            (next, bar.offset + 40.0),
            (Key::Home, 0.0),
            (Key::End, bar.max_offset),
        ]
        .into_iter()
        .find_map(|(key, value)| {
            input
                .key_pressed(key)
                .then_some(value.clamp(0.0, bar.max_offset))
        })
    })
}

/// Paint an 8-point overlay for a virtual body's vertical overflow.
/// Example: a 245-point viewport over 440 points of content has a 136-point thumb.
pub(super) fn overlay_scrollbar_paint(
    ui: &Ui,
    id: Id,
    viewport: Rect,
    content_length: f32,
    offset: f32,
    axis: ScrollAxis,
) {
    let (length, thickness) = match axis {
        ScrollAxis::Vertical => (viewport.height(), viewport.width()),
        ScrollAxis::Horizontal => (viewport.width(), viewport.height()),
    };
    let max_offset = content_length - length;
    let activity_id = id.with("activity");
    if max_offset < 0.5 || length <= 2.0 || thickness < HEIGHT {
        ui.data_mut(|data| {
            data.remove::<(f32, bool, f64)>(activity_id);
            data.remove::<Scrollbar>(id);
            data.remove::<f32>(id.with("grab"));
        });
        return;
    }
    let handle = (length * length / content_length)
        .max(20.0)
        .floor()
        .min(length - 0.5);
    let start = (length - handle) * (offset / max_offset).clamp(0.0, 1.0);
    let (track, thumb) = match axis {
        ScrollAxis::Vertical => {
            let origin = pos2(viewport.right() - HEIGHT, viewport.top());
            (
                Rect::from_min_size(origin, vec2(HEIGHT, length)),
                Rect::from_min_size(origin + vec2(0.0, start), vec2(HEIGHT, handle)),
            )
        }
        ScrollAxis::Horizontal => {
            let origin = pos2(viewport.left(), viewport.bottom() - HEIGHT);
            (
                Rect::from_min_size(origin, vec2(length, HEIGHT)),
                Rect::from_min_size(origin + vec2(start, 0.0), vec2(handle, HEIGHT)),
            )
        }
    };
    let now = ui.input(|input| input.time);
    let over_body = ui.rect_contains_pointer(viewport);
    let over_track = ui.rect_contains_pointer(track);
    let dragging = ui.ctx().dragged_id() == Some(id);
    let focused = ui.memory(|memory| memory.has_focus(id));
    let deadline = ui.data_mut(|data| {
        let previous = data.get_temp::<(f32, bool, f64)>(activity_id);
        let deadline = previous.map_or(
            now + VERTICAL_VISIBILITY_SECONDS,
            |(old_offset, old_hover, deadline)| {
                if old_offset != offset || (over_body && !old_hover) || over_track || dragging {
                    now + VERTICAL_VISIBILITY_SECONDS
                } else {
                    deadline
                }
            },
        );
        data.insert_temp(activity_id, (offset, over_body, deadline));
        data.insert_temp(
            id,
            Scrollbar {
                track,
                thumb,
                offset,
                max_offset,
            },
        );
        deadline
    });
    if !dragging && !focused && now >= deadline {
        return;
    }
    if deadline > now && !focused && !over_track && !dragging {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(deadline - now));
    }
    let theme = Theme::current(ui);
    let painter = ui.painter().with_clip_rect(viewport);
    if over_track || dragging {
        let fill = if theme.is_dark() {
            Color32::from_white_alpha(10)
        } else {
            Color32::from_black_alpha(5)
        };
        painter.rect_filled(track, 0, fill);
    }
    let fill = if theme.is_dark() {
        Color32::from_white_alpha(16)
    } else {
        Color32::from_rgba_unmultiplied(5, 5, 5, 15)
    };
    painter.rect_filled(thumb, 99, fill);
    if focused && ThemeMetrics::current(ui).focus_outline {
        painter.rect_stroke(
            thumb,
            99,
            Stroke::new(1.0, theme.primary.normal),
            StrokeKind::Inside,
        );
    }
}

/// Paint the eight-point Ant sticky scrollbar. Example: 400 of 800 visible points produce a half-width thumb.
pub(super) fn scrollbar_paint(
    ui: &mut Ui,
    id: Id,
    viewport: Rect,
    content_width: f32,
    offset: f32,
) {
    let width = viewport.width();
    let max_offset = content_width - width;
    if max_offset < 0.5 || width <= 2.0 {
        ui.data_mut(|data| {
            data.remove::<Scrollbar>(id);
            data.remove::<f32>(id.with("grab"));
        });
        return;
    }
    let track = Rect::from_min_size(viewport.left_bottom(), vec2(width, HEIGHT));
    // Follow the content ratio and preserve a drag target even for very wide tables.
    let handle = (width * width / content_width).clamp(1.0, width - 0.5);
    let x = track.left() + (width - handle) * (offset / max_offset).clamp(0.0, 1.0);
    let thumb = Rect::from_min_size(pos2(x, track.top()), vec2(handle, HEIGHT));
    ui.data_mut(|data| {
        data.insert_temp(
            id,
            Scrollbar {
                track,
                thumb,
                offset,
                max_offset,
            },
        )
    });
    ui.advance_cursor_after_rect(track);
    let theme = Theme::current(ui);
    let active =
        ui.is_enabled() && (ui.rect_contains_pointer(thumb) || ui.ctx().dragged_id() == Some(id));
    // Ant composites the thumb and track before applying the group opacity of 0.65.
    let (track_fill, thumb_fill, divider) = if theme.is_dark() {
        let thumb = if active { theme.text } else { theme.muted };
        (
            theme.surface.blend(theme.hover_fill.gamma_multiply(0.65)),
            theme.surface.blend(thumb.gamma_multiply(0.65)),
            theme.hover_fill,
        )
    } else {
        (
            theme.surface.blend(Color32::from_black_alpha(9)),
            theme
                .surface
                .blend(Color32::from_black_alpha(if active { 143 } else { 48 })),
            Color32::from_gray(240),
        )
    };
    let painter = ui.painter();
    painter.rect_filled(track, 0, track_fill);
    painter.hline(
        track.x_range(),
        track.top() + 0.5,
        Stroke::new(1.0, divider),
    );
    painter.rect_filled(thumb, 4, thumb_fill);
    if ThemeMetrics::current(ui).focus_outline && ui.memory(|memory| memory.has_focus(id)) {
        painter.rect_stroke(
            thumb,
            4,
            Stroke::new(1.0, theme.primary.normal),
            StrokeKind::Inside,
        );
    }
}
