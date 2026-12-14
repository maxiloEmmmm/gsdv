use egui::{Color32, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};

use super::stops::{
    ColorStop, gradient_panel, gradient_text, ordered_stops, paint_stops, uniform_stops,
};
use super::{
    ColorPickerOptions, ColorPickerPreview, color_panel, color_text, paint_trigger_swatch,
    picker_popup, picker_trigger,
};
use crate::{SegmentedItem, SegmentedOptions, Size, Theme, segmented_with};

/// Controlled ColorPicker value for the combined Single and Gradient modes.
#[derive(Clone, Debug, PartialEq)]
pub enum ColorPickerValue {
    /// A cleared swatch, distinct from an explicitly selected transparent color.
    Clear,
    /// A single color, including opacity.
    Single(Color32),
    /// A horizontal gradient defined by its color stops.
    Gradient(Vec<ColorStop>),
}

/// Edit a color that can be switched between modes. Example: an unchanged Single preview restores its prior gradient.
pub fn color_picker_modes(
    ui: &mut Ui,
    label: &str,
    value: &mut ColorPickerValue,
    options: ColorPickerOptions<'_>,
) -> Response {
    edit_color_value(ui, label, value, options, true)
}

/// Edit a solid color with a distinct cleared state. Example: clear a swatch to get `None`.
pub fn color_picker_optional(
    ui: &mut Ui,
    label: &str,
    color: &mut Option<Color32>,
    options: ColorPickerOptions<'_>,
) -> Response {
    let mut value = color.map_or(ColorPickerValue::Clear, ColorPickerValue::Single);
    let response = edit_color_value(ui, label, &mut value, options, false);
    *color = match value {
        ColorPickerValue::Single(color) => Some(color),
        _ => None,
    };
    response
}

/// Draw a clearable color picker, optionally exposing the single and gradient mode switch.
fn edit_color_value(
    ui: &mut Ui,
    label: &str,
    value: &mut ColorPickerValue,
    options: ColorPickerOptions<'_>,
    switch_modes: bool,
) -> Response {
    let before = value.clone();
    let theme = Theme::current(ui);
    let stops = match value {
        ColorPickerValue::Gradient(stops) => ordered_stops(stops),
        _ => Vec::new(),
    };
    let text = options.show_text.then(|| match value {
        ColorPickerValue::Clear => "Transparent".to_owned(),
        ColorPickerValue::Single(color) => {
            let panel = ui.next_auto_id().with("color-modes").with("single");
            color_text(ui, panel, *color, options)
        }
        ColorPickerValue::Gradient(_) => gradient_text(&stops),
    });
    let preview = match *value {
        ColorPickerValue::Clear => ColorPickerPreview::Clear,
        ColorPickerValue::Single(color) => ColorPickerPreview::Solid(color),
        ColorPickerValue::Gradient(_) => ColorPickerPreview::Gradient(&stops),
    };
    let mut response = picker_trigger(
        ui,
        label,
        text,
        options,
        preview,
        None,
        |ui, swatch, radius| match *value {
            ColorPickerValue::Clear => clear_swatch(ui, swatch, theme, radius, false),
            ColorPickerValue::Single(color) => paint_trigger_swatch(ui, swatch, color, radius),
            ColorPickerValue::Gradient(_) => paint_stops(ui, swatch, &stops, f32::from(radius)),
        },
    );
    picker_popup(ui, &response, options, |ui| {
        let id = response.id.with("color-modes");
        let clear_id = id.with("clear-preview");
        let cache_id = id.with("gradient-cache");
        let mut mode = usize::from(matches!(value, ColorPickerValue::Gradient(_)));
        let previous_mode = mode;
        let cleared = (switch_modes || options.allow_clear)
            && ui
                .horizontal(|ui| {
                    if switch_modes {
                        segmented_with(
                            ui,
                            &[SegmentedItem::new("Single"), SegmentedItem::new("Gradient")],
                            &mut mode,
                            SegmentedOptions {
                                size: Some(Size::Small),
                                ..Default::default()
                            },
                            crate::SegmentedPresentation::default(),
                        );
                    }
                    options.allow_clear
                        && ui
                            .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                clear_button(ui, matches!(value, ColorPickerValue::Clear))
                            })
                            .inner
                })
                .inner;
        if switch_modes || options.allow_clear {
            ui.add_space(4.0);
        }
        if cleared {
            let previous = match value {
                ColorPickerValue::Single(color) => *color,
                ColorPickerValue::Gradient(_) => stops
                    .first()
                    .map_or(theme.primary.normal, |stop| stop.color),
                ColorPickerValue::Clear => theme.primary.normal,
            };
            ui.data_mut(|data| {
                data.insert_temp(clear_id, previous);
                data.remove::<(Color32, Vec<ColorStop>)>(cache_id);
            });
            *value = ColorPickerValue::Clear;
        } else if mode != previous_mode {
            if mode == 0 {
                let first = stops
                    .first()
                    .map_or(theme.primary.normal, |stop| stop.color);
                ui.data_mut(|data| data.insert_temp(cache_id, (first, stops)));
                *value = ColorPickerValue::Single(first);
            } else {
                let gradient = match value {
                    ColorPickerValue::Single(color) => ui
                        .data_mut(|data| data.remove_temp::<(Color32, Vec<ColorStop>)>(cache_id))
                        .filter(|(previous, _)| previous == color)
                        .map_or_else(|| uniform_stops(*color), |(_, stops)| stops),
                    _ => uniform_stops(theme.primary.normal),
                };
                *value = ColorPickerValue::Gradient(gradient);
            }
        }
        match value {
            ColorPickerValue::Gradient(stops) => {
                let mut ordered = ordered_stops(stops);
                let (format, changed) =
                    gradient_panel(ui, id.with("gradient"), &mut ordered, options);
                if changed {
                    *stops = ordered;
                }
                format
            }
            ColorPickerValue::Single(color) => {
                let before = *color;
                let format = color_panel(ui, id.with("single"), color, options);
                if before != *color {
                    ui.data_mut(|data| data.remove::<(Color32, Vec<ColorStop>)>(cache_id));
                }
                format
            }
            ColorPickerValue::Clear => {
                let previous = ui
                    .data(|data| data.get_temp::<Color32>(clear_id))
                    .unwrap_or(theme.primary.normal);
                let mut preview = previous;
                let format = color_panel(ui, id.with("clear"), &mut preview, options);
                if preview != previous {
                    *value = ColorPickerValue::Single(preview);
                }
                format
            }
        }
    });
    if *value != before {
        response.mark_changed();
    }
    response
}

/// Draw the clear control at the end of the mode row. A cleared swatch disables repeat activation.
fn clear_button(ui: &mut Ui, cleared: bool) -> bool {
    let theme = Theme::current(ui);
    let sense = if cleared {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 24.0), sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, !cleared, "Clear color"));
    clear_swatch(
        ui,
        rect,
        theme,
        4,
        !cleared && (response.hovered() || response.has_focus()),
    );
    response.clicked()
}

/// Draw the Ant Design no-color symbol with a red diagonal.
fn clear_swatch(ui: &Ui, rect: Rect, theme: Theme, radius: u8, highlighted: bool) {
    let painter = ui.painter();
    painter.rect(
        rect,
        radius,
        theme.surface,
        Stroke::new(
            1.0,
            if highlighted {
                theme.primary.hover
            } else {
                theme.border
            },
        ),
        StrokeKind::Inside,
    );
    painter.line_segment(
        [
            pos2(rect.left() + 2.0, rect.bottom() - 2.0),
            pos2(rect.right() - 2.0, rect.top() + 2.0),
        ],
        Stroke::new(2.0, theme.error.normal),
    );
}
