use egui::{Color32, Key, Rect, Response, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};

use super::{
    ColorPickerOptions, ColorPickerPreview, checkerboard, color_panel, gradient, picker_popup,
    picker_trigger, rgb_text,
};
use crate::Theme;

/// One stop of a horizontal color gradient.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorStop {
    /// Position from 0 to 100 percent.
    pub percent: f32,
    /// Color, including opacity, at that position.
    pub color: Color32,
}

/// Edit a controlled gradient. Example: clicking the middle of a two-color bar inserts a blended stop.
pub fn gradient_color_picker(
    ui: &mut Ui,
    label: &str,
    stops: &mut Vec<ColorStop>,
    options: ColorPickerOptions<'_>,
) -> Response {
    let mut ordered = ordered_stops(stops);
    let text = options.show_text.then(|| gradient_text(&ordered));
    let mut response = picker_trigger(
        ui,
        label,
        text,
        options,
        ColorPickerPreview::Gradient(&ordered),
        None,
        |ui, swatch, radius| paint_stops(ui, swatch, &ordered, f32::from(radius)),
    );
    let mut changed = false;
    picker_popup(ui, &response, options, |ui| {
        let id = response.id.with("gradient");
        let (format_rect, edited) = gradient_panel(ui, id, &mut ordered, options);
        changed = edited;
        format_rect
    });
    if changed && *stops != ordered {
        *stops = ordered;
        response.mark_changed();
    }
    response
}

/// List gradient stops using RGB and their percent positions. Example: `rgb(0,0,0) 0%`.
pub(super) fn gradient_text(stops: &[ColorStop]) -> String {
    stops
        .iter()
        .map(|stop| format!("{} {:.0}%", rgb_text(stop.color), stop.percent))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Normalize and order stops for painting. Example: 120% becomes the right edge.
pub(super) fn ordered_stops(stops: &[ColorStop]) -> Vec<ColorStop> {
    let mut ordered = stops.to_vec();
    for stop in &mut ordered {
        stop.percent = if stop.percent.is_finite() {
            stop.percent.clamp(0.0, 100.0)
        } else {
            0.0
        };
    }
    ordered.sort_by(|left, right| left.percent.total_cmp(&right.percent));
    ordered
}

/// Build a uniform gradient. Example: a single blue value becomes two blue stops.
pub(super) fn uniform_stops(color: Color32) -> Vec<ColorStop> {
    vec![
        ColorStop {
            percent: 0.0,
            color,
        },
        ColorStop {
            percent: 100.0,
            color,
        },
    ]
}

/// Draw the gradient bar and the shared channel editor for its active stop.
pub(super) fn gradient_panel(
    ui: &mut Ui,
    id: egui::Id,
    ordered: &mut Vec<ColorStop>,
    options: ColorPickerOptions<'_>,
) -> (Option<Rect>, bool) {
    // An incomplete value gets a local editor draft until the user changes it.
    if ordered.len() < 2 {
        let color = ordered
            .first()
            .map_or(Theme::current(ui).primary.normal, |stop| stop.color);
        *ordered = uniform_stops(color);
    }
    let selection_id = id.with("active");
    let mut active = ui
        .data(|data| data.get_temp::<usize>(selection_id))
        .unwrap_or(0)
        .min(ordered.len() - 1);
    let moved = edit_stops(ui, ordered, &mut active);
    ui.data_mut(|data| data.insert_temp(selection_id, active));
    ui.add_space(4.0);
    let before = ordered[active].color;
    let format_rect = color_panel(ui, id.with(active), &mut ordered[active].color, options);
    (format_rect, moved || ordered[active].color != before)
}

/// Render the editable bar and keep the active color attached when its stop crosses another.
fn edit_stops(ui: &mut Ui, stops: &mut Vec<ColorStop>, active: &mut usize) -> bool {
    let (id, rect) = ui.allocate_space(vec2(ui.available_width(), 16.0));
    let bar = Rect::from_center_size(rect.center(), vec2(rect.width(), 8.0));
    let rail = ui.interact(bar, id, Sense::click());
    let track_id = id.with("dragging");
    let previous = ui.data(|data| data.get_temp::<usize>(track_id));
    let mut changed = false;
    let mut moving = None;
    let mut delete = None;
    let mut pointer_focus = None;
    for (index, stop) in stops.iter().enumerate() {
        let center = pos2(
            bar.left() + bar.width() * stop.percent / 100.0,
            bar.center().y,
        );
        let knob = ui.interact(
            Rect::from_center_size(center, vec2(14.0, 16.0)),
            id.with(index),
            Sense::click_and_drag(),
        );
        knob.widget_info(|| {
            WidgetInfo::slider(
                true,
                f64::from(stop.percent),
                format!("Color stop {}", index + 1),
            )
        });
        ui.ctx().accesskit_node_builder(knob.id, |node| {
            node.set_min_numeric_value(0.0);
            node.set_max_numeric_value(100.0);
        });
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                knob.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                },
            );
        });
        if knob.clicked() || knob.drag_started() {
            *active = index;
            pointer_focus = Some(knob.clone());
        }
        if knob.has_focus() {
            *active = previous.unwrap_or(index);
            let key = ui.input(|input| {
                if input.key_pressed(Key::Delete) || input.key_pressed(Key::Backspace) {
                    Some(None)
                } else if input.key_pressed(Key::ArrowLeft) {
                    Some(Some(stop.percent - 1.0))
                } else if input.key_pressed(Key::ArrowRight) {
                    Some(Some(stop.percent + 1.0))
                } else {
                    None
                }
            });
            match key {
                Some(None) if stops.len() > 2 => delete = Some(*active),
                Some(Some(value)) => moving = Some((*active, value)),
                _ => {}
            }
        }
        if knob.dragged()
            && let Some(pointer) = knob.interact_pointer_pos()
        {
            moving = Some((previous.unwrap_or(index), percent_at(bar, pointer.x)));
        }
    }
    if let Some(knob) = pointer_focus
        && !knob.has_focus()
    {
        knob.request_focus();
    }
    let dragging = ui.input(|input| input.pointer.primary_down());
    if let Some(index) = delete {
        stops.remove(index);
        *active = index.min(stops.len() - 1);
        ui.memory_mut(|memory| memory.request_focus(id.with(*active)));
        changed = true;
    } else if let Some((index, percent)) = moving {
        let percent = percent.clamp(0.0, 100.0);
        let mut stop = stops.remove(index);
        changed = stop.percent != percent;
        stop.percent = percent;
        *active = stops.partition_point(|next| next.percent <= percent);
        stops.insert(*active, stop);
        if dragging {
            ui.data_mut(|data| data.insert_temp(track_id, *active));
        } else {
            ui.memory_mut(|memory| memory.request_focus(id.with(*active)));
        }
    } else if rail.clicked()
        && let Some(pointer) = rail.interact_pointer_pos()
    {
        let percent = percent_at(bar, pointer.x);
        let color = sample(stops, percent);
        *active = stops.partition_point(|stop| stop.percent <= percent);
        stops.insert(*active, ColorStop { percent, color });
        ui.memory_mut(|memory| memory.request_focus(id.with(*active)));
        changed = true;
    }
    if !dragging {
        if previous.is_some() {
            ui.memory_mut(|memory| memory.request_focus(id.with(*active)));
        }
        ui.data_mut(|data| data.remove::<usize>(track_id));
    }
    paint_stops(ui, bar, stops, 4.0);
    let theme = Theme::current(ui);
    for (index, stop) in stops.iter().enumerate() {
        let center = pos2(
            bar.left() + bar.width() * stop.percent / 100.0,
            bar.center().y,
        );
        if index == *active {
            ui.painter()
                .circle_filled(center, 7.0, theme.primary.normal);
        }
        ui.painter()
            .circle(center, 5.5, stop.color, Stroke::new(2.0, theme.surface));
    }
    changed
}

/// Convert a position to a whole percentage on the editable bar.
fn percent_at(bar: Rect, x: f32) -> f32 {
    ((x - bar.left()) / bar.width() * 100.0)
        .round()
        .clamp(0.0, 100.0)
}

/// Sample the surrounding stops in sRGB. Example: 50 uses the middle between stops at 0 and 100.
fn sample(stops: &[ColorStop], percent: f32) -> Color32 {
    let upper = stops.partition_point(|stop| stop.percent <= percent);
    match (
        upper.checked_sub(1).and_then(|index| stops.get(index)),
        stops.get(upper),
    ) {
        (Some(left), Some(right)) => left.color.lerp_to_gamma(
            right.color,
            (percent - left.percent) / (right.percent - left.percent),
        ),
        (Some(stop), None) | (None, Some(stop)) => stop.color,
        (None, None) => Color32::TRANSPARENT,
    }
}

/// Paint a continuous strip with a rounded outside edge. Duplicate stops produce a hard edge.
pub(super) fn paint_stops(ui: &Ui, rect: Rect, stops: &[ColorStop], radius: f32) {
    if stops.iter().any(|stop| stop.color.a() < 255) || stops.is_empty() {
        checkerboard(ui, rect);
    }
    let edges = [
        ColorStop {
            percent: 0.0,
            color: stops
                .first()
                .map_or(Color32::TRANSPARENT, |stop| stop.color),
        },
        ColorStop {
            percent: 100.0,
            color: stops.last().map_or(Color32::TRANSPARENT, |stop| stop.color),
        },
    ];
    let mut points = std::iter::once(edges[0])
        .chain(stops.iter().copied())
        .chain(std::iter::once(edges[1]));
    let mut left = points.next().expect("leading edge");
    for right in points {
        if right.percent > left.percent {
            let start = rect.left() + rect.width() * left.percent / 100.0;
            let end = rect.left() + rect.width() * right.percent / 100.0;
            let segment = Rect::from_min_max(pos2(start, rect.top()), pos2(end, rect.bottom()));
            let limit = radius.min(segment.width() * 0.5).min(rect.height() * 0.5);
            gradient(
                ui,
                segment,
                [left.color, right.color, right.color, left.color],
                [
                    if left.percent == 0.0 { limit } else { 0.0 },
                    if right.percent == 100.0 { limit } else { 0.0 },
                ],
            );
        }
        left = right;
    }
}
