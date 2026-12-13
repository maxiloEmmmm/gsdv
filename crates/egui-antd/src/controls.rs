use std::{hash::Hash, ops::RangeInclusive, sync::Arc};

use egui::{
    Color32, CursorIcon, EventFilter, Id, Key, Modifiers, PointerButton, Rect, Response, Role,
    Sense, Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use crate::{
    ComponentDefaults, IconColors, IconStyle, InputStatus, InputVariant, OfficialIcon, Size,
    TextKind, Theme, ThemeMetrics,
    overlays::{
        capture_shapes, css_bezier, release_paint, replay_shapes, retain_paint, retained_paint,
        shape_count,
    },
    tooltip, typography,
};

/// Toggle a boolean check. Example: `checkbox(ui, "Subscribe", &mut enabled)`.
pub fn checkbox(ui: &mut Ui, label: &str, checked: &mut bool) -> Response {
    checkbox_mixed(ui, label, checked, false)
}

/// Draw a checked, unchecked or mixed selection. Example: a partially checked page shows a blue square.
pub fn checkbox_mixed(ui: &mut Ui, label: &str, checked: &mut bool, mixed: bool) -> Response {
    checkbox_state(
        ui,
        label,
        checked,
        mixed,
        ui.is_enabled(),
        None,
        CheckboxStyle::default(),
    )
}

/// Local checkbox colors and corner radius.
#[derive(Clone, Copy, Debug, Default)]
pub struct CheckboxStyle {
    /// Indicator corner radius.
    pub radius: Option<u8>,
    /// Indicator border for either state.
    pub border: Option<Color32>,
    /// Checked indicator fill.
    pub checked_fill: Option<Color32>,
    /// Label color, which the caller may update with the value.
    pub text: Option<Color32>,
}

/// Paint a styled checkbox while preserving normal mouse and keyboard behavior.
pub fn checkbox_with_style(
    ui: &mut Ui,
    label: &str,
    checked: &mut bool,
    style: CheckboxStyle,
) -> Response {
    checkbox_state(ui, label, checked, false, ui.is_enabled(), None, style)
}

/// Paint a checkbox with the caller's interaction state. Example: a disabled group item stays visible.
fn checkbox_state(
    ui: &mut Ui,
    label: &str,
    checked: &mut bool,
    mixed: bool,
    enabled: bool,
    group_item_id: Option<Id>,
    style: CheckboxStyle,
) -> Response {
    let size = ThemeMetrics::current(ui).height(Size::Middle) * 0.5;
    let (indicator, mut response) = choice_layout(
        ui,
        label,
        vec2(size, size),
        Sense::click(),
        enabled,
        group_item_id,
        style.text,
    );
    if enabled && response.clicked() {
        *checked = mixed || !*checked;
        response.mark_changed();
        if !response.has_focus() {
            response.request_focus();
        }
    }
    let mixed = mixed && !response.changed();
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, *checked, label));
    if mixed {
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_toggled(egui::accesskit::Toggled::Mixed)
        });
    }
    let theme = Theme::current(ui);
    let solid = *checked && !mixed;
    let (border, fill, mark) = if !enabled {
        (theme.border, theme.disabled_fill, theme.muted)
    } else if solid {
        let color = if response.hovered() {
            theme.primary.hover
        } else {
            theme.primary.normal
        };
        (color, color, theme.on_accent)
    } else {
        let border = if response.hovered() {
            theme.primary.normal
        } else {
            theme.border
        };
        (border, theme.surface, theme.primary.normal)
    };
    let radius = style.radius.unwrap_or(4);
    let border = if enabled {
        style.border.unwrap_or(border)
    } else {
        border
    };
    let fill = if solid && enabled {
        style.checked_fill.unwrap_or(fill)
    } else {
        fill
    };
    let painter = ui.painter();
    painter.rect(
        indicator,
        radius,
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    if mixed {
        painter.rect_filled(
            Rect::from_center_size(indicator.center(), Vec2::splat(size * 0.5)),
            0,
            mark,
        );
    } else if solid {
        let center = indicator.center();
        let scale = size / 16.0;
        painter.add(Shape::line(
            vec![
                center + vec2(-4.0, 0.0) * scale,
                center + vec2(-1.0, 3.0) * scale,
                center + vec2(4.0, -3.0) * scale,
            ],
            Stroke::new(1.6 * scale, mark),
        ));
    }
    paint_choice_focus(ui, &response, indicator, radius);
    response
}

/// One labeled option in a Checkbox group.
#[derive(Clone, Debug)]
pub struct CheckboxOption<'a, T> {
    /// Stable value that identifies the option within its group.
    pub value: T,
    /// Visible and accessible option label.
    pub label: &'a str,
    /// Override the group's disabled state for this option.
    pub disabled: Option<bool>,
    /// Optional hover title for this option.
    pub title: Option<&'a str>,
}

impl<'a, T> CheckboxOption<'a, T> {
    /// Create a labeled choice. Example: `CheckboxOption::new("pear", "Pear")`.
    pub fn new(value: T, label: &'a str) -> Self {
        Self {
            value,
            label,
            disabled: None,
            title: None,
        }
    }
}

/// Render a controlled group. Example: selecting Pear inserts its value in the order of the options.
pub fn checkbox_group<T: Eq + Hash + Clone + std::fmt::Debug>(
    ui: &mut Ui,
    id: Id,
    label: &str,
    options: &[CheckboxOption<'_, T>],
    values: &mut Vec<T>,
    disabled: bool,
) -> Response {
    let metrics = ThemeMetrics::current(ui);
    let row_height = (metrics.font_size * (22.0 / 14.0)).round();
    let available = ui.available_rect_before_wrap();
    let mut response = ui.scope_builder(
        egui::UiBuilder::new()
            .scope_id(id)
            .max_rect(Rect::from_min_size(
                available.min,
                vec2(available.width(), row_height),
            ))
            .layout(egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true))
            .accessibility_label(label)
            .accessibility_role(Role::Group),
        |ui| {
            // Adjacent wrappers include eight points after their labels in addition to the group gap.
            ui.spacing_mut().item_spacing = vec2(metrics.spacing + 8.0, 0.0);
            let mut changed = false;
            for option in options {
                let mut checked = values.contains(&option.value);
                let enabled = ui.is_enabled() && !option.disabled.unwrap_or(disabled);
                let target = checkbox_state(
                    ui,
                    option.label,
                    &mut checked,
                    false,
                    enabled,
                    Some(id.with(&option.value)),
                    CheckboxStyle::default(),
                );
                if let Some(title) = option.title {
                    tooltip(target.clone(), title);
                }
                if target.changed() {
                    if checked {
                        values.push(option.value.clone());
                    } else {
                        values.retain(|value| *value != option.value);
                    }
                    changed = true;
                }
            }
            if changed {
                *values = options
                    .iter()
                    .filter(|option| values.contains(&option.value))
                    .map(|option| option.value.clone())
                    .collect();
            }
            changed
        },
    );
    if response.inner {
        response.response.mark_changed();
    }
    response.response
}

/// Pick exactly one option. Example: `radio(ui, &["Low", "High"], &mut selected)`.
pub fn radio(ui: &mut Ui, options: &[&str], selected: &mut usize) -> Response {
    let before = *selected;
    let enabled = ui.is_enabled();
    let theme = Theme::current(ui);
    let size = ThemeMetrics::current(ui).font(Size::Large).size;
    let mut response = ui
        .horizontal_wrapped(|ui| {
            let mut items = Vec::with_capacity(options.len());
            for (index, label) in options.iter().enumerate() {
                let tab_stop = if *selected < options.len() {
                    *selected
                } else {
                    0
                };
                let sense = if enabled && tab_stop != index {
                    Sense::CLICK
                } else {
                    Sense::click()
                };
                let (indicator, option) = choice_with_sense(ui, label, size, size, sense);
                if option.clicked() {
                    *selected = index;
                    if !option.has_focus() {
                        option.request_focus();
                    }
                }
                items.push((indicator, option));
            }
            if enabled
                && let Some(focused) = items.iter().position(|(_, response)| response.has_focus())
            {
                lock_choice_arrows(ui, items[focused].1.id, true);
                let direction = choice_delta(ui, true);
                if direction != 0 {
                    let next = (focused as isize + direction as isize)
                        .rem_euclid(items.len() as isize) as usize;
                    *selected = next;
                    if next != focused {
                        items[next].1.request_focus();
                    }
                }
            }
            for (index, (indicator, option)) in items.into_iter().enumerate() {
                let checked = *selected == index;
                option.widget_info(|| {
                    WidgetInfo::selected(Role::RadioButton, enabled, checked, options[index])
                });
                let (border, fill, dot) = if !enabled {
                    (theme.border, theme.disabled_fill, theme.muted)
                } else if checked {
                    let color = if option.hovered() {
                        theme.primary.hover
                    } else {
                        theme.primary.normal
                    };
                    (color, color, theme.on_accent)
                } else {
                    let border = if option.hovered() {
                        theme.primary.normal
                    } else {
                        theme.border
                    };
                    (border, theme.surface, theme.on_accent)
                };
                ui.painter().circle(
                    indicator.center(),
                    size * 0.5 - 0.5,
                    fill,
                    Stroke::new(1.0, border),
                );
                if checked {
                    ui.painter().circle_filled(
                        indicator.center(),
                        (size * 0.5 - 5.0).max(1.0),
                        dot,
                    );
                }
                paint_choice_focus(ui, &option, indicator, (size * 0.5).round() as u8);
            }
        })
        .response;
    if *selected != before {
        response.mark_changed();
    }
    response
}

/// Selectable item in a Radio button group.
#[derive(Clone, Copy, Debug)]
pub struct RadioButtonItem<'a> {
    /// Visible and accessible option label.
    pub label: &'a str,
    /// Skip this option during clicks and keyboard navigation.
    pub disabled: bool,
}

impl<'a> RadioButtonItem<'a> {
    /// Create an enabled option. Example: `RadioButtonItem::new("Apple")`.
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            disabled: false,
        }
    }
}

/// Layout and interaction options for a group of circular radios.
#[derive(Clone, Copy, Debug, Default)]
pub struct RadioGroupOptions {
    /// Stack options with an eight-point gap.
    pub vertical: bool,
    /// Occupy the parent width and center the contents within each option.
    pub block: bool,
    /// Group size. Ant Design applies this setting only to button-style radios.
    pub size: Size,
    /// Disable all options in the group.
    pub disabled: bool,
}

/// Style overrides for one circular radio. Example: a checked field can use an orange indicator.
#[derive(Clone, Copy, Debug, Default)]
pub struct RadioStyle {
    /// Background of the radio option's root.
    pub root_fill: Option<Color32>,
    /// Corner rounding of the root background.
    pub root_radius: u8,
    /// Corner rounding of the indicator. None preserves the round shape.
    pub indicator_radius: Option<u8>,
    /// Indicator border while the option is enabled.
    pub border: Option<Color32>,
    /// Indicator fill and border when selected.
    pub checked_fill: Option<Color32>,
    /// Label color while the option is enabled.
    pub text: Option<Color32>,
    /// Label color when the option is enabled and selected.
    pub checked_text: Option<Color32>,
    /// Use a bold label.
    pub bold: bool,
}

/// Show circular radios with independently disabled options. Example: Down skips a disabled middle row.
pub fn radio_group(
    ui: &mut Ui,
    id: Id,
    label: &str,
    items: &[RadioButtonItem<'_>],
    selected: &mut usize,
    options: RadioGroupOptions,
) -> Response {
    radio_group_with_styles(ui, id, label, items, selected, options, &[])
}

/// Show circular radios with per-option styling. Example: the second option's selected label can be orange.
pub fn radio_group_with_styles(
    ui: &mut Ui,
    id: Id,
    label: &str,
    items: &[RadioButtonItem<'_>],
    selected: &mut usize,
    options: RadioGroupOptions,
    styles: &[RadioStyle],
) -> Response {
    if items.is_empty() {
        return ui.allocate_response(Vec2::ZERO, Sense::hover());
    }
    let metrics = ThemeMetrics::current(ui);
    let theme = Theme::current(ui);
    let size = metrics.font(Size::Large).size;
    let font = metrics.font(Size::Middle);
    let height = (font.size * 22.0 / 14.0).round().max(size);
    let gap = 8.0;
    let style = |index| styles.get(index).copied().unwrap_or_default();
    let contents: Vec<_> = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let mut format = egui::text::TextFormat::simple(font.clone(), Color32::PLACEHOLDER);
            if style(index).bold {
                format.coords.push("wght", 700.0);
            }
            let text = ui
                .painter()
                .layout_job(egui::text::LayoutJob::simple_format(
                    item.label.to_owned(),
                    format,
                ));
            let width = size
                + if item.label.is_empty() {
                    0.0
                } else {
                    text.size().x + gap * 2.0
                };
            (text, width)
        })
        .collect();
    let gaps = gap * items.len().saturating_sub(1) as f32;
    let natural_width = if options.vertical {
        contents.iter().map(|(_, width)| *width).fold(0.0, f32::max)
    } else {
        contents.iter().map(|(_, width)| *width).sum::<f32>() + gaps
    };
    let available = ui.available_width();
    let width = if options.block && available.is_finite() {
        available.max(1.0)
    } else {
        natural_width
    };
    let height_total = if options.vertical {
        height * items.len() as f32 + gaps
    } else {
        height
    };
    let (_, outer) = ui.allocate_space(vec2(width, height_total));
    let mut layout = ui.new_child(
        egui::UiBuilder::new()
            .scope_id(id)
            .max_rect(outer)
            .accessibility_role(Role::RadioGroup)
            .accessibility_label(label),
    );
    layout.set_min_size(outer.size());
    let group_enabled = ui.is_enabled() && !options.disabled;
    let enabled = |index: usize| group_enabled && !items[index].disabled;
    let tab = (*selected < items.len() && enabled(*selected))
        .then_some(*selected)
        .or_else(|| (0..items.len()).find(|index| enabled(*index)));
    let before = *selected;
    let mut cursor = outer.min;
    let targets: Vec<_> = contents
        .iter()
        .enumerate()
        .map(|(index, (_, natural))| {
            let item_width = if options.vertical {
                width
            } else if options.block {
                (natural + (width - natural_width) / items.len() as f32).max(1.0)
            } else {
                *natural
            };
            let rect = Rect::from_min_size(cursor, vec2(item_width, height));
            let sense = if !enabled(index) {
                Sense::hover()
            } else if tab == Some(index) {
                Sense::click()
            } else {
                Sense::CLICK
            };
            let response = layout.interact(rect, id.with(index), sense);
            if response.clicked() && enabled(index) {
                *selected = index;
                if !response.has_focus() {
                    response.request_focus();
                }
            }
            if options.vertical {
                cursor.y += height + gap;
            } else {
                cursor.x += item_width + gap;
            }
            response
        })
        .collect();
    let keyboard = navigate_radios(ui, id, &targets, selected, enabled);
    for (index, ((text, natural), option)) in contents.into_iter().zip(&targets).enumerate() {
        let available = option.rect.width();
        let offset = if options.block {
            (available - natural).max(0.0) * 0.5
        } else {
            0.0
        };
        let center = pos2(
            option.rect.left() + offset + size * 0.5,
            option.rect.center().y,
        );
        let checked = *selected == index;
        let style = style(index);
        let (mut border, mut fill, dot) = if !enabled(index) {
            (theme.border, theme.disabled_fill, theme.muted)
        } else if checked {
            let accent = if option.hovered() {
                theme.primary.hover
            } else {
                theme.primary.normal
            };
            (accent, accent, theme.on_accent)
        } else {
            let border = if option.hovered() {
                theme.primary.normal
            } else {
                theme.border
            };
            (border, theme.surface, theme.on_accent)
        };
        let painter = ui.painter().with_clip_rect(outer);
        if let Some(fill) = style.root_fill {
            painter.rect_filled(option.rect, style.root_radius, fill);
        }
        if enabled(index) {
            if let Some(color) = style.border {
                border = color;
            }
            if checked && let Some(color) = style.checked_fill {
                border = color;
                fill = color;
            }
        }
        let indicator = Rect::from_center_size(center, Vec2::splat(size));
        let radius = style.indicator_radius.unwrap_or((size * 0.5).round() as u8);
        painter.rect(
            indicator,
            radius,
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        if checked {
            painter.circle_filled(center, (size * 0.5 - 5.0).max(1.0), dot);
        }
        if !items[index].label.is_empty() {
            let origin = pos2(center.x + size * 0.5 + gap, center.y - text.size().y * 0.5);
            painter.with_clip_rect(option.rect).galley(
                origin,
                text,
                if enabled(index) {
                    style
                        .checked_text
                        .filter(|_| checked)
                        .or(style.text)
                        .unwrap_or(theme.text)
                } else {
                    theme.muted
                },
            );
        }
        option.widget_info(|| {
            WidgetInfo::selected(
                Role::RadioButton,
                enabled(index),
                checked,
                items[index].label,
            )
        });
        if enabled(index) {
            option.clone().on_hover_cursor(CursorIcon::PointingHand);
            if keyboard {
                paint_choice_focus(ui, option, indicator, radius);
            }
        }
    }
    let mut response = layout.response();
    response.rect = outer;
    if *selected != before {
        response.mark_changed();
    }
    response
}

/// Move focus around enabled radios. Example: Right from the last item wraps to the first.
fn navigate_radios(
    ui: &mut Ui,
    id: Id,
    targets: &[Response],
    selected: &mut usize,
    enabled: impl Fn(usize) -> bool,
) -> bool {
    let focus_id = id.with("radio keyboard");
    let mut keyboard = ui
        .data(|data| data.get_temp::<bool>(focus_id))
        .unwrap_or(false);
    if let Some((index, focused)) = targets
        .iter()
        .enumerate()
        .find(|(index, target)| enabled(*index) && target.has_focus())
    {
        if focused.clicked_by(PointerButton::Primary) {
            keyboard = false;
        } else if focused.gained_focus() {
            keyboard = true;
        }
        lock_choice_arrows(ui, focused.id, true);
        let direction = choice_delta(ui, true);
        let count = targets.len();
        if direction != 0
            && let Some(next) = (1..=count)
                .map(|step| {
                    (index as isize + step as isize * direction as isize).rem_euclid(count as isize)
                        as usize
                })
                .find(|index| enabled(*index))
        {
            *selected = next;
            keyboard = true;
            if index != next {
                targets[next].request_focus();
            }
        }
    }
    ui.data_mut(|data| data.insert_temp(focus_id, keyboard));
    keyboard
}

/// Layout and interaction options for joined Radio buttons.
#[derive(Clone, Copy, Debug, Default)]
pub struct RadioButtonOptions {
    /// Fill the selected option with the primary color.
    pub solid: bool,
    /// Stack options in a column.
    pub vertical: bool,
    /// Use the full parent width.
    pub block: bool,
    /// Shared control height and text size.
    pub size: Option<Size>,
    /// Disable the group.
    pub disabled: bool,
}

/// Render an accessible joined button group. Example: Right moves to the next enabled option.
pub fn radio_buttons(
    ui: &mut Ui,
    id: Id,
    label: &str,
    items: &[RadioButtonItem<'_>],
    selected: &mut usize,
    options: RadioButtonOptions,
) -> Response {
    let count = items.len();
    if count == 0 {
        return ui.allocate_response(Vec2::ZERO, Sense::hover());
    }
    let metrics = ThemeMetrics::current(ui);
    let theme = Theme::current(ui);
    let size = options
        .size
        .or(ComponentDefaults::current(ui).size)
        .unwrap_or_default();
    let font = metrics.font(size);
    let height = metrics.height(size);
    let padding = if size == Size::Small { 8.0 } else { 16.0 };
    let contents: Vec<_> = items
        .iter()
        .map(|item| {
            ui.painter()
                .layout_no_wrap(item.label.to_owned(), font.clone(), Color32::PLACEHOLDER)
        })
        .collect();
    let widths: Vec<_> = contents
        .iter()
        .map(|text| text.size().x + 2.0 * padding)
        .collect();
    let available = ui.available_width();
    let natural_width = if options.vertical {
        widths.iter().copied().fold(0.0_f32, f32::max)
    } else {
        widths.iter().sum::<f32>() - (count - 1) as f32
    };
    let width = if options.block && available.is_finite() {
        available.max(1.0)
    } else {
        natural_width
    };
    let full_height = if options.vertical {
        (height - 1.0) * count as f32 + 1.0
    } else {
        height
    };
    let (_, outer) = ui.allocate_space(vec2(width, full_height));
    let mut layout = ui.new_child(
        egui::UiBuilder::new()
            .scope_id(id)
            .max_rect(outer)
            .accessibility_role(Role::RadioGroup)
            .accessibility_label(label),
    );
    layout.set_min_size(outer.size());
    let group_enabled = ui.is_enabled() && !options.disabled;
    let enabled = |index: usize| group_enabled && !items[index].disabled;
    let tab = if *selected < count && enabled(*selected) {
        Some(*selected)
    } else {
        (0..count).find(|index| enabled(*index))
    };
    let before = *selected;
    let mut cursor = outer.min;
    let mut targets = Vec::with_capacity(count);
    for (index, natural) in widths.into_iter().enumerate() {
        let item_width = if options.vertical {
            width
        } else if options.block {
            (width + (count - 1) as f32) / count as f32
        } else {
            natural
        };
        let rect = Rect::from_min_size(cursor, vec2(item_width, height));
        let sense = if !enabled(index) {
            Sense::hover()
        } else if tab == Some(index) {
            Sense::click()
        } else {
            Sense::CLICK
        };
        let response = layout.interact(rect, id.with(index), sense);
        if response.clicked() && enabled(index) {
            *selected = index;
            if !response.has_focus() {
                response.request_focus();
            }
        }
        targets.push(response);
        if options.vertical {
            cursor.y += height - 1.0;
        } else {
            cursor.x += item_width - 1.0;
        }
    }
    let keyboard = navigate_radios(ui, id, &targets, selected, enabled);
    let radius = metrics.radius(size).nw;
    for active in [false, true] {
        for (index, (text, response)) in contents.iter().zip(&targets).enumerate() {
            if (*selected == index) != active {
                continue;
            }
            let enabled = enabled(index);
            let corners = radio_button_corners(index, count, options.vertical, radius);
            let accent = if response.is_pointer_button_down_on() {
                theme.primary.active
            } else if response.hovered() {
                theme.primary.hover
            } else {
                theme.primary.normal
            };
            let (fill, border, ink) = if !enabled {
                (
                    if active {
                        theme.active_fill
                    } else {
                        theme.disabled_fill
                    },
                    theme.border,
                    theme.muted,
                )
            } else if active && options.solid {
                (accent, accent, theme.on_accent)
            } else if active {
                (theme.surface, accent, accent)
            } else {
                (
                    theme.surface,
                    theme.border,
                    if response.hovered() {
                        theme.primary.normal
                    } else {
                        theme.text
                    },
                )
            };
            ui.painter().rect(
                response.rect,
                corners,
                fill,
                Stroke::new(1.0, border),
                StrokeKind::Inside,
            );
            ui.painter().with_clip_rect(response.rect).galley(
                response.rect.center() - text.size() * 0.5,
                text.clone(),
                ink,
            );
            if enabled && response.has_focus() && keyboard && metrics.focus_outline {
                ui.painter().rect_stroke(
                    response.rect.expand(1.0),
                    corners + 1,
                    Stroke::new(3.0, theme.primary.background_active),
                    StrokeKind::Outside,
                );
            }
            response.widget_info(|| {
                WidgetInfo::selected(Role::RadioButton, enabled, active, items[index].label)
            });
            if enabled {
                response.clone().on_hover_cursor(CursorIcon::PointingHand);
            }
        }
    }
    let mut response = layout.response();
    response.rect = outer;
    if *selected != before {
        response.mark_changed();
    }
    response
}

/// Round only the group's outside corners. Example: the middle of a row has four square corners.
fn radio_button_corners(
    index: usize,
    count: usize,
    vertical: bool,
    radius: u8,
) -> egui::CornerRadius {
    let start = if index == 0 { radius } else { 0 };
    let end = if index + 1 == count { radius } else { 0 };
    if vertical {
        egui::CornerRadius {
            nw: start,
            ne: start,
            sw: end,
            se: end,
        }
    } else {
        egui::CornerRadius {
            nw: start,
            sw: start,
            ne: end,
            se: end,
        }
    }
}

/// Switch dimensions, in-track labels and interaction state.
#[derive(Clone, Copy, Debug, Default)]
pub struct SwitchOptions<'a> {
    /// Use the compact 28-by-16-point track at the default density.
    pub small: bool,
    /// Explicit size. Middle and Large use the standard track.
    pub size: Option<Size>,
    /// Text displayed inside the track while checked.
    pub checked_label: &'a str,
    /// Text displayed inside the track while unchecked.
    pub unchecked_label: &'a str,
    /// Icon inside the checked track.
    pub checked_icon: Option<OfficialIcon>,
    /// Icon inside the unchecked track.
    pub unchecked_icon: Option<OfficialIcon>,
    /// Prevent activation and fade the switch.
    pub disabled: bool,
    /// Show a loading mark in the handle and prevent activation.
    pub loading: bool,
    /// Place the checked handle on the left.
    pub rtl: bool,
    /// Local dimensions and paint for the track and indicator.
    pub style: SwitchStyle,
}

/// Independent track and thumb styling.
#[derive(Clone, Copy, Debug, Default)]
pub struct SwitchStyle {
    /// Custom track width.
    pub width: Option<f32>,
    /// Custom track height.
    pub height: Option<f32>,
    /// Custom thumb diameter.
    pub thumb_size: Option<f32>,
    /// Leading inset on either end, allowing the thumb to overhang the track.
    pub thumb_inset: Option<f32>,
    /// Unchecked track color.
    pub unchecked_color: Option<Color32>,
    /// Checked track color.
    pub checked_color: Option<Color32>,
    /// Thumb color.
    pub thumb_color: Option<Color32>,
}

/// Change a setting immediately with a toggle. Example: `switch(ui, "Airplane mode", &mut enabled)`.
pub fn switch(ui: &mut Ui, label: &str, value: &mut bool) -> Response {
    switch_with(ui, label, value, SwitchOptions::default())
}

/// Draw a switch with controlled state. Example: `small: true` with labels "1" and "0".
pub fn switch_with(
    ui: &mut Ui,
    label: &str,
    value: &mut bool,
    options: SwitchOptions<'_>,
) -> Response {
    let options = SwitchOptions {
        rtl: options.rtl || crate::AntDirection::current(ui) == crate::AntDirection::Rtl,
        ..options
    };
    let metrics = ThemeMetrics::current(ui);
    let theme = Theme::current(ui);
    let small = options
        .size
        .or(options.small.then_some(Size::Small))
        .or(ComponentDefaults::current(ui).size)
        == Some(Size::Small);
    let height = options
        .style
        .height
        .filter(|size| size.is_finite() && *size > 0.0)
        .unwrap_or_else(|| {
            if small {
                metrics.height(Size::Middle) * 0.5
            } else {
                (metrics.font_size * 22.0 / 14.0).round()
            }
        })
        .max(5.0);
    let thumb_size = options
        .style
        .thumb_size
        .filter(|size| size.is_finite() && *size > 0.0)
        .unwrap_or(height - 4.0);
    // Ant's switch label uses fontSizeSM.
    let font = metrics.small_font();
    let labels = [options.unchecked_label, options.checked_label].map(|text| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER)
    });
    let icons = [options.unchecked_icon, options.checked_icon];
    let widths = [0, 1].map(|index| {
        labels[index].size().x
            + if icons[index].is_some() {
                font.size + if labels[index].is_empty() { 0.0 } else { 4.0 }
            } else {
                0.0
            }
    });
    let width = options
        .style
        .width
        .filter(|size| size.is_finite() && *size > 0.0)
        .unwrap_or_else(|| {
            (thumb_size * 2.0 + if small { 4.0 } else { 8.0 })
                .max(thumb_size + 6.0 + thumb_size / 2.0 + widths[0].max(widths[1]))
        });
    let enabled = ui.is_enabled() && !options.disabled && !options.loading;
    let before = *value;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, mut response) = choice_with_sense(ui, label, width, height, sense);
    if enabled && response.clicked() {
        *value = !*value;
        if !response.has_focus() {
            response.request_focus();
        }
    }
    if enabled && response.has_focus() {
        lock_choice_arrows(ui, response.id, false);
        match choice_delta(ui, false) {
            -1 => *value = false,
            1 => *value = true,
            _ => {}
        }
    }
    response.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, *value, label));
    let opacity = if enabled { 1.0 } else { 0.65 };
    let duration = if metrics.motion { 0.2 } else { 0.0 };
    let checked = ui.ctx().animate_bool_with_time_and_easing(
        response.id.with("switch track checked"),
        *value,
        duration,
        |time| css_bezier(time, 0.25, 0.1, 0.25, 1.0),
    );
    let hovered = ui.ctx().animate_bool_with_time_and_easing(
        response.id.with("switch track hovered"),
        enabled && response.hovered(),
        duration,
        |time| css_bezier(time, 0.25, 0.1, 0.25, 1.0),
    );
    let off = if theme.is_dark() {
        Color32::from_white_alpha
    } else {
        Color32::from_black_alpha
    };
    let unchecked = options
        .style
        .unchecked_color
        .unwrap_or_else(|| off(64).lerp_to_gamma(off(115), hovered));
    let on = options.style.checked_color.unwrap_or_else(|| {
        theme
            .primary
            .normal
            .lerp_to_gamma(theme.primary.hover, hovered)
    });
    let track = unchecked.lerp_to_gamma(on, checked);
    let right = *value != options.rtl;
    let position = ui.ctx().animate_bool_with_time_and_easing(
        response.id.with("switch position"),
        right,
        duration,
        egui::emath::easing::cubic_in_out,
    );
    let pressed = ui.ctx().animate_bool_with_time_and_easing(
        response.id.with("switch pressed"),
        enabled && response.is_pointer_button_down_on(),
        duration,
        egui::emath::easing::cubic_in_out,
    );
    let inset = options
        .style
        .thumb_inset
        .filter(|inset| inset.is_finite())
        .unwrap_or(2.0);
    let left = rect.left() + inset + position * (width - thumb_size - inset * 2.0);
    let mut thumb = Rect::from_min_size(
        pos2(left, rect.center().y - thumb_size / 2.0),
        Vec2::splat(thumb_size),
    );
    if right {
        thumb.min.x -= thumb_size * 0.3 * pressed;
    } else {
        thumb.max.x += thumb_size * 0.3 * pressed;
    }

    let radius = (height * 0.5).round() as u8;
    let thumb_radius = (thumb_size * 0.5).round() as u8;
    let painter = ui.painter();
    painter.rect_filled(rect, radius, track.gamma_multiply(opacity));
    let label_bounds = if right {
        Rect::from_min_max(
            pos2(rect.left() + thumb_size / 2.0, rect.top()),
            pos2(rect.right() - thumb_size - 6.0, rect.bottom()),
        )
    } else {
        Rect::from_min_max(
            pos2(rect.left() + thumb_size + 6.0, rect.top()),
            pos2(rect.right() - thumb_size / 2.0, rect.bottom()),
        )
    };
    let index = usize::from(*value);
    let label = labels[index].clone();
    let mut origin = pos2(
        label_bounds.center().x - widths[index] / 2.0,
        label_bounds.center().y - label.size().y / 2.0,
    );
    if let Some(icon) = icons[index] {
        let center = pos2(origin.x + font.size * 0.5, label_bounds.center().y);
        icon.paint(
            ui,
            Rect::from_center_size(center, Vec2::splat(font.size)),
            IconColors {
                primary: Color32::WHITE.gamma_multiply(opacity),
                secondary: track,
            },
        );
        origin.x += font.size + 4.0;
    }
    painter
        .with_clip_rect(rect)
        .galley(origin, label, Color32::WHITE.gamma_multiply(opacity));
    if enabled {
        let shadow = egui::epaint::Shadow {
            offset: [0, 2],
            blur: 4,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(0, 35, 11, 51),
        };
        painter.add(shadow.as_shape(thumb, thumb_radius));
    }
    painter.rect_filled(
        thumb,
        thumb_radius,
        options
            .style
            .thumb_color
            .unwrap_or(Color32::WHITE)
            .gamma_multiply(opacity),
    );
    if options.loading {
        paint_switch_loading(ui, thumb.center(), theme, *value, metrics.motion, small);
    }
    paint_choice_focus(ui, &response, rect, radius);
    if *value != before {
        response.mark_changed();
    }
    response
}

/// Paint an inset loading arc. Example: a compact handle uses a four-point radius.
fn paint_switch_loading(
    ui: &Ui,
    center: egui::Pos2,
    theme: Theme,
    checked: bool,
    motion: bool,
    small: bool,
) {
    let radius = if small { 4.0 } else { 5.0 };
    let start = if motion {
        ui.ctx().request_repaint();
        ui.input(|input| input.time as f32) * std::f32::consts::TAU
    } else {
        0.0
    };
    let color = if checked {
        theme.primary.normal
    } else {
        Color32::from_black_alpha(166)
    };
    let points = (0..=12)
        .map(|index| {
            let angle = start + std::f32::consts::TAU * index as f32 * 0.75 / 12.0;
            center + Vec2::angled(angle) * radius
        })
        .collect();
    ui.painter()
        .add(Shape::line(points, Stroke::new(1.4, color)));
}

/// Lay out a control with an explicit hit target. Example: a loading switch accepts hover only.
fn choice_with_sense(
    ui: &mut Ui,
    label: &str,
    width: f32,
    height: f32,
    sense: Sense,
) -> (Rect, Response) {
    choice_layout(
        ui,
        label,
        vec2(width, height),
        sense,
        ui.is_enabled(),
        None,
        None,
    )
}

/// Lay out a choice and optionally use an item key. Example: grouped checks retain focus when options reorder.
fn choice_layout(
    ui: &mut Ui,
    label: &str,
    size: Vec2,
    sense: Sense,
    enabled: bool,
    id: Option<Id>,
    text_color: Option<Color32>,
) -> (Rect, Response) {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let text = ui.painter().layout_no_wrap(
        label.to_owned(),
        metrics.font(Size::Middle),
        Color32::PLACEHOLDER,
    );
    let gap = if label.is_empty() { 0.0 } else { 8.0 };
    let line_height = if id.is_some() {
        (metrics.font_size * (22.0 / 14.0)).round()
    } else {
        size.y
    };
    let (automatic_id, rect) = ui.allocate_space(vec2(
        size.x + gap + text.size().x,
        line_height.max(text.size().y),
    ));
    let response = ui.interact(
        rect,
        id.unwrap_or(automatic_id),
        if enabled { sense } else { Sense::hover() },
    );
    let indicator = Rect::from_center_size(pos2(rect.left() + size.x / 2.0, rect.center().y), size);
    if !label.is_empty() {
        let origin = pos2(
            rect.left() + size.x + gap,
            rect.center().y - text.size().y / 2.0,
        );
        ui.painter().galley(
            origin,
            text,
            if enabled {
                text_color.unwrap_or(theme.text)
            } else {
                theme.muted
            },
        );
    }
    let response = if enabled && sense.senses_click() {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };
    (indicator, response)
}

/// Draw a focus ring around a keyboard-focused choice. Example: a focused checkbox gets a blue outline.
fn paint_choice_focus(ui: &Ui, response: &Response, indicator: Rect, radius: u8) {
    if response.has_focus() && ThemeMetrics::current(ui).focus_outline {
        ui.painter().rect_stroke(
            indicator.expand(1.0),
            radius.saturating_add(1),
            Stroke::new(3.0, Theme::current(ui).primary.background_active),
            StrokeKind::Outside,
        );
    }
}

/// Rate display and interaction settings.
#[derive(Clone, Copy)]
pub struct RateOptions<'a> {
    /// Accept a half-star when the pointer is on the leading half.
    pub allow_half: bool,
    /// Click the selected value again to clear it.
    pub allow_clear: bool,
    /// Change the value with the left or right arrow.
    pub keyboard: bool,
    /// Block pointer and keyboard edits.
    pub disabled: bool,
    /// Read the scale from right to left.
    pub rtl: bool,
    /// Default sizing for the icons.
    pub size: Size,
    /// Override the official filled star.
    pub icon: Option<OfficialIcon>,
    /// Draw a custom text glyph at the given zero-based position.
    pub character: Option<&'a dyn Fn(usize) -> Option<String>>,
    /// Draw different official artwork at individual zero-based positions.
    pub character_icon: Option<&'a dyn Fn(usize) -> Option<OfficialIcon>>,
    /// Report pointer ratings and report None when the pointer leaves.
    pub on_hover_change: Option<&'a dyn Fn(Option<f64>)>,
    /// Optional help text for each rating.
    pub tooltips: &'a [&'a str],
}

impl Default for RateOptions<'_> {
    /// Use full stars with clearing and keyboard input, like the Ant Design basic example.
    fn default() -> Self {
        Self {
            allow_half: false,
            allow_clear: true,
            keyboard: true,
            disabled: false,
            rtl: false,
            size: Size::Middle,
            icon: None,
            character: None,
            character_icon: None,
            on_hover_change: None,
            tooltips: &[],
        }
    }
}

/// Pick an integer rating by star. Example: `rate(ui, 5, &mut stars)`.
pub fn rate(ui: &mut Ui, maximum: usize, value: &mut usize) -> Response {
    let mut rating = *value as f64;
    let response = rate_with(ui, maximum, &mut rating, RateOptions::default());
    if response.changed() {
        *value = rating as usize;
    }
    response
}

/// Pick and preview a rating. Example: `allow_half: true` lets the first half of star three select 2.5.
pub fn rate_with(
    ui: &mut Ui,
    maximum: usize,
    value: &mut f64,
    options: RateOptions<'_>,
) -> Response {
    let options = RateOptions {
        rtl: options.rtl || crate::AntDirection::current(ui) == crate::AntDirection::Rtl,
        ..options
    };
    let metrics = ThemeMetrics::current(ui);
    let theme = Theme::current(ui);
    let size = metrics.height(options.size) * 0.625;
    let gap = metrics.spacing;
    let width = (size + gap) * maximum as f32 - gap;
    let (id, bounds) = ui.allocate_space(vec2(width.max(0.0), size));
    let mut response = ui.interact(bounds, id, Sense::hover());
    if maximum == 0 {
        return response;
    }

    let enabled = ui.is_enabled() && !options.disabled;
    let before = *value;
    let focused_star = rating_star(*value, maximum);
    let focus_was_in_group =
        (0..maximum).any(|index| ui.memory(|memory| memory.has_focus(id.with(index))));
    let mut targets = Vec::with_capacity(maximum);
    for index in 0..maximum {
        let position = if options.rtl {
            maximum - 1 - index
        } else {
            index
        };
        let rect = Rect::from_min_size(
            bounds.min + vec2((size + gap) * position as f32, 0.0),
            Vec2::splat(size),
        );
        let sense = if enabled {
            if index == focused_star {
                Sense::click()
            } else {
                Sense::CLICK
            }
        } else {
            Sense::hover()
        };
        let target = ui.interact(rect, id.with(index), sense);
        targets.push(target);
    }
    let mut preview = None;
    let mut pointer_rating = None;
    let clear_id = id.with("cleared");
    let mut cleared = ui.data(|data| data.get_temp::<f64>(clear_id));
    let mut pointer_edit = false;
    for (index, target) in targets.iter().enumerate() {
        if !enabled {
            break;
        }
        if let Some(pointer) = target.hover_pos() {
            let hover = rating_at(index, target.rect, pointer.x, options);
            pointer_rating = Some(hover);
            if cleared != Some(hover) {
                cleared = None;
                preview = Some(hover);
            }
        }
        if target.clicked() {
            let pointer = target
                .interact_pointer_pos()
                .filter(|_| target.clicked_by(PointerButton::Primary));
            let rating = pointer.map_or(index as f64 + 1.0, |pointer| {
                rating_at(index, target.rect, pointer.x, options)
            });
            *value = if options.allow_clear && rating == *value {
                0.0
            } else {
                rating
            };
            pointer_edit = pointer.is_some();
            preview = None;
            cleared = (*value == 0.0).then_some(rating);
            targets[rating_star(*value, maximum)].request_focus();
        }
    }
    if preview.is_none() && !targets.iter().any(Response::hovered) {
        cleared = None;
    }
    ui.data_mut(|data| {
        if let Some(cleared) = cleared {
            data.insert_temp(clear_id, cleared);
        } else {
            data.remove::<f64>(clear_id);
        }
    });
    if let Some(on_hover) = options.on_hover_change {
        let hover_id = id.with("rating pointer preview");
        let previous = ui.data_mut(|data| {
            let previous = data.get_temp::<Option<f64>>(hover_id).flatten();
            data.insert_temp(hover_id, pointer_rating);
            previous
        });
        if previous != pointer_rating {
            on_hover(pointer_rating);
        }
    }

    let focus_id = id.with("keyboard-focus");
    let mut keyboard_focus = ui
        .data(|data| data.get_temp::<bool>(focus_id))
        .unwrap_or(false);
    if enabled && let Some(focused) = targets.iter().find(|target| target.has_focus()) {
        if pointer_edit {
            keyboard_focus = false;
        } else if !focus_was_in_group
            || focused.gained_focus() && ui.input(|input| input.key_pressed(Key::Tab))
        {
            keyboard_focus = true;
        }
        if options.keyboard {
            lock_choice_arrows(ui, focused.id, false);
            let direction = choice_delta(ui, false) * if options.rtl { -1 } else { 1 };
            if direction != 0 {
                let step = if options.allow_half { 0.5 } else { 1.0 };
                *value = (*value + f64::from(direction) * step).clamp(0.0, maximum as f64);
                preview = None;
                keyboard_focus = true;
                let next = &targets[rating_star(*value, maximum)];
                if next.id != focused.id {
                    next.request_focus();
                }
            }
        }
    }
    ui.data_mut(|data| data.insert_temp(focus_id, keyboard_focus));

    let shown = preview.unwrap_or(*value);
    let selected = rating_star(*value, maximum);
    let filled = if theme.is_dark() {
        Color32::from_rgb(232, 210, 48)
    } else {
        Color32::from_rgb(250, 219, 20)
    };
    let empty = if theme.is_dark() {
        Color32::from_white_alpha(31)
    } else {
        Color32::from_black_alpha(15)
    };
    let icon = options
        .icon
        .or_else(|| OfficialIcon::find("star", IconStyle::Filled));
    for (index, target) in targets.into_iter().enumerate() {
        let visual_focus = enabled && target.has_focus() && keyboard_focus && metrics.focus_outline;
        let scale = ui.ctx().animate_bool_with_time(
            target.id.with("scale"),
            enabled && (target.hovered() || visual_focus),
            if metrics.motion { 0.2 } else { 0.0 },
        );
        let art = Rect::from_center_size(
            target.rect.center(),
            Vec2::splat(size * (1.0 + 0.1 * scale)),
        );
        let fraction = (shown - index as f64).clamp(0.0, 1.0) as f32;
        if let Some(text) = options.character.and_then(|character| character(index)) {
            let font = egui::FontId::proportional(art.height());
            paint_rating_character(ui, text, font, art, filled, empty, fraction, options.rtl);
        } else if let Some(icon) = options
            .character_icon
            .and_then(|character| character(index))
            .or(icon)
        {
            paint_rating_icon(ui, icon, art, filled, empty, fraction, options.rtl);
        }
        if visual_focus {
            let border = target.rect.expand(1.0);
            ui.painter().extend(Shape::dashed_line(
                &[
                    border.left_top(),
                    border.right_top(),
                    border.right_bottom(),
                    border.left_bottom(),
                    border.left_top(),
                ],
                Stroke::new(1.0, filled),
                2.0,
                2.0,
            ));
        }
        target.widget_info(|| {
            WidgetInfo::selected(
                Role::Button,
                enabled,
                *value > 0.0 && selected == index,
                format!("Rate {}", index + 1),
            )
        });
        if enabled {
            if let Some(help) = options.tooltips.get(index) {
                tooltip(target.on_hover_cursor(CursorIcon::PointingHand), help);
            } else {
                target.on_hover_cursor(CursorIcon::PointingHand);
            }
        }
    }
    if value.to_bits() != before.to_bits() {
        response.mark_changed();
    }
    response
}

/// Find the one keyboard stop corresponding to the value. Example: 2.5 focuses star three.
fn rating_star(value: f64, maximum: usize) -> usize {
    (value.ceil() as usize).clamp(1, maximum) - 1
}

/// Convert a point on a star to a value. Example: the left half of star three selects 2.5.
fn rating_at(index: usize, rect: Rect, pointer_x: f32, options: RateOptions<'_>) -> f64 {
    let half = options.allow_half && ((pointer_x < rect.center().x) != options.rtl);
    index as f64 + if half { 0.5 } else { 1.0 }
}

/// Draw a star using official artwork. Example: a half rating clips the filled copy at its center.
fn paint_rating_icon(
    ui: &mut Ui,
    icon: OfficialIcon,
    rect: Rect,
    filled: Color32,
    empty: Color32,
    fraction: f32,
    rtl: bool,
) {
    if fraction < 1.0 {
        icon.paint(
            ui,
            rect,
            IconColors {
                primary: empty,
                secondary: empty,
            },
        );
    }
    if fraction > 0.0 {
        let painter_clip = ui.clip_rect();
        let mut selected = rect;
        if rtl {
            selected.min.x = rect.right() - rect.width() * fraction;
        } else {
            selected.max.x = rect.left() + rect.width() * fraction;
        }
        ui.set_clip_rect(painter_clip.intersect(selected));
        icon.paint(
            ui,
            rect,
            IconColors {
                primary: filled,
                secondary: filled,
            },
        );
        ui.set_clip_rect(painter_clip);
    }
}

/// Draw custom text using the same half-width fill as a star. Example: a leading half of "3" is gold.
fn paint_rating_character(
    ui: &Ui,
    text: String,
    font: egui::FontId,
    rect: Rect,
    filled: Color32,
    empty: Color32,
    fraction: f32,
    rtl: bool,
) {
    let painter = ui.painter();
    let galley = painter.layout_no_wrap(text, font, Color32::PLACEHOLDER);
    let origin = rect.center() - galley.size() * 0.5;
    if fraction < 1.0 {
        painter.galley(origin, galley.clone(), empty);
    }
    if fraction > 0.0 {
        let mut tint = rect;
        if rtl {
            tint.min.x = rect.right() - rect.width() * fraction;
        } else {
            tint.max.x = rect.left() + rect.width() * fraction;
        }
        painter.with_clip_rect(tint).galley(origin, galley, filled);
    }
}

/// One option in a segmented control.
#[derive(Clone, Copy, Debug, Default)]
pub struct SegmentedItem<'a> {
    /// Visible label. An icon-only option may leave it blank.
    pub label: &'a str,
    /// Optional official icon before the text.
    pub icon: Option<OfficialIcon>,
    /// Prevent this option from being selected.
    pub disabled: bool,
    /// Optional tooltip text.
    pub tooltip: Option<&'a str>,
}

impl<'a> SegmentedItem<'a> {
    /// Make an enabled text option. Example: `SegmentedItem::new("Week")`.
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            ..Self::default()
        }
    }

    /// Identify an icon-only item by its tooltip or official icon name. Example: appstore → "appstore".
    fn name(self) -> &'a str {
        if self.label.is_empty() {
            self.tooltip
                .or(self.icon.map(OfficialIcon::name))
                .unwrap_or_default()
        } else {
            self.label
        }
    }
}

/// Group sizing and interaction for segmented controls.
#[derive(Clone, Copy, Debug, Default)]
pub struct SegmentedOptions {
    /// Track size.
    pub size: Option<Size>,
    /// Lay out the options in a column.
    pub vertical: bool,
    /// Fill the available width.
    pub block: bool,
    /// Use a pill-shaped track and thumb.
    pub round: bool,
    /// Make all options read-only.
    pub disabled: bool,
}

/// Option layout and custom paint. Example: an Avatar above its label occupies a 56-point cell.
pub struct SegmentedContent<'a> {
    /// Inner content width and height in points.
    pub size: Vec2,
    /// Paint the visible content in its allocated rect using the foreground for this state.
    pub paint: &'a dyn Fn(&Ui, Rect, Color32),
}

/// Resolve custom content per option. Example: opt out on any item that uses its regular text and icon.
pub type SegmentedContentLookup<'a> = &'a dyn Fn(usize) -> Option<SegmentedContent<'a>>;

/// Visual overrides for the segmented track and its contents.
#[derive(Default)]
pub struct SegmentedPresentation<'a> {
    /// Frame space outside the options, default two points.
    pub padding: Option<f32>,
    /// Optional border inside the track.
    pub border: Stroke,
    /// Left-align text and icons inside the chosen cell.
    pub align_start: bool,
    /// Uniform color for official item icons.
    pub icon_color: Option<Color32>,
    /// Custom option visuals and content bounds per index.
    pub content: Option<SegmentedContentLookup<'a>>,
    /// Resolve an optional custom tooltip background.
    pub tooltip_background: Option<&'a dyn Fn(usize) -> Option<Color32>>,
}

/// Switch between a short list of mutually exclusive options. Example: day and week modes.
pub fn segmented(ui: &mut Ui, choices: &[&str], selected: &mut usize) -> Response {
    render_segmented(
        ui,
        choices.iter().map(|label| SegmentedItem::new(label)),
        selected,
        SegmentedOptions::default(),
        SegmentedPresentation::default(),
    )
}

/// Draw a segmented control with optional icons and disabled choices. Example: `vertical: true` stacks the items.
pub fn segmented_with(
    ui: &mut Ui,
    choices: &[SegmentedItem<'_>],
    selected: &mut usize,
    options: SegmentedOptions,
) -> Response {
    segmented_presented(
        ui,
        choices,
        selected,
        options,
        SegmentedPresentation::default(),
    )
}

/// Draw a Segmented with custom option content or scoped styling.
/// Example: a rich option keeps the same keyboard and pointer semantics as a text option.
pub fn segmented_presented(
    ui: &mut Ui,
    choices: &[SegmentedItem<'_>],
    selected: &mut usize,
    options: SegmentedOptions,
    presentation: SegmentedPresentation<'_>,
) -> Response {
    render_segmented(ui, choices.iter().copied(), selected, options, presentation)
}

/// Lay out and operate the group. Example: Right wraps from the last option to the first.
fn render_segmented<'a>(
    ui: &mut Ui,
    choices: impl Iterator<Item = SegmentedItem<'a>>,
    selected: &mut usize,
    options: SegmentedOptions,
    presentation: SegmentedPresentation<'_>,
) -> Response {
    let before = *selected;
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let size = options
        .size
        .or(ComponentDefaults::current(ui).size)
        .unwrap_or_default();
    let font = metrics.font(size);
    let inset = presentation.padding.unwrap_or(2.0).max(0.0);
    let mut height = (metrics.height(size) - inset * 2.0).max(1.0);
    let padding = if size == Size::Small { 7.0 } else { 11.0 };
    let mut items: Vec<_> = choices
        .enumerate()
        .map(|(index, item)| {
            let icon_spacing = if item.icon.is_some() {
                font.size + if item.label.is_empty() { 0.0 } else { 6.0 }
            } else {
                0.0
            };
            let label = ui.painter().layout_no_wrap(
                item.label.to_owned(),
                font.clone(),
                Color32::PLACEHOLDER,
            );
            let custom = presentation.content.and_then(|resolve| resolve(index));
            let content_width = custom
                .as_ref()
                .map_or(label.size().x + icon_spacing, |value| value.size.x);
            let natural_width = (content_width + 2.0 * padding).max(height);
            (item, label, icon_spacing, natural_width, custom)
        })
        .collect();
    let count = items.len();
    if count == 0 {
        return ui.allocate_response(Vec2::ZERO, Sense::hover());
    }
    height = items
        .iter()
        .filter_map(|item| item.4.as_ref().map(|content| content.size.y))
        .fold(height, f32::max);
    let largest = items.iter().map(|item| item.3).fold(0.0_f32, f32::max);
    let width = if options.block {
        (ui.available_width() - inset * 2.0).max(1.0)
    } else if options.vertical {
        largest
    } else {
        items.iter().map(|item| item.3).sum()
    };
    let rows = if options.vertical { count } else { 1 };
    let (id, bounds) = ui.allocate_space(vec2(
        width + inset * 2.0,
        height * rows as f32 + inset * 2.0,
    ));
    let mut response = ui.interact(bounds, id, Sense::hover());
    let can_edit = ui.is_enabled() && !options.disabled;
    let group_focus = items
        .get(*selected)
        .filter(|item| !item.0.disabled)
        .map(|_| *selected)
        .or_else(|| items.iter().position(|item| !item.0.disabled));
    let mut cursor = bounds.min + Vec2::splat(inset);
    let mut targets = Vec::with_capacity(count);
    for (index, (item, _, _, natural_width, _)) in items.iter().enumerate() {
        let item_width = if options.vertical {
            width
        } else if options.block {
            width / count as f32
        } else {
            *natural_width
        };
        let rect = Rect::from_min_size(cursor, vec2(item_width, height));
        let sense = if can_edit && !item.disabled {
            if Some(index) == group_focus {
                Sense::click()
            } else {
                Sense::CLICK
            }
        } else {
            Sense::hover()
        };
        targets.push(ui.interact(rect, id.with(index), sense));
        if options.vertical {
            cursor.y += height;
        } else {
            cursor.x += item_width;
        }
    }

    let focus_id = id.with("keyboard-focus");
    let mut keyboard_focus = ui
        .data(|data| data.get_temp::<bool>(focus_id))
        .unwrap_or(false);
    if can_edit {
        if let Some(clicked) = targets.iter().position(Response::clicked) {
            *selected = clicked;
            keyboard_focus = !targets[clicked].clicked_by(PointerButton::Primary);
            targets[clicked].request_focus();
        }
        if let Some((index, focused)) = targets
            .iter()
            .enumerate()
            .find(|(index, target)| !items[*index].0.disabled && target.has_focus())
        {
            if focused.gained_focus() && !focused.clicked_by(PointerButton::Primary) {
                keyboard_focus = true;
            }
            lock_choice_arrows(ui, focused.id, true);
            let direction = choice_delta(ui, true);
            if direction != 0 {
                // Search from the focused point so an externally invalid index can be repaired by navigation.
                let next = (1..=count)
                    .map(|step| {
                        (index as isize + step as isize * direction as isize)
                            .rem_euclid(count as isize) as usize
                    })
                    .find(|next| !items[*next].0.disabled);
                if let Some(next) = next {
                    *selected = next;
                    keyboard_focus = true;
                    if next != index {
                        targets[next].request_focus();
                    }
                }
            }
        }
    }
    ui.data_mut(|data| data.insert_temp(focus_id, keyboard_focus));

    let track_radius = if options.round {
        255
    } else {
        metrics.radius(size).nw
    };
    let item_radius = if options.round {
        255
    } else {
        match size {
            Size::Small => 2.min(metrics.border_radius),
            Size::Middle => metrics.radius(Size::Small).nw,
            Size::Large => metrics.radius(Size::Middle).nw,
        }
    };
    let track = if theme.is_dark() {
        Color32::BLACK
    } else {
        theme.disabled_fill
    };
    let thumb = if theme.is_dark() && theme.surface == Theme::DARK.surface {
        Color32::from_gray(31)
    } else {
        theme.surface
    };
    ui.painter().rect_filled(bounds, track_radius, track);
    ui.painter().rect_stroke(
        bounds,
        track_radius,
        presentation.border,
        StrokeKind::Inside,
    );
    if let Some(target) = targets.get(*selected) {
        let rect = segmented_thumb(ui, id, bounds.min, target.rect, metrics.motion);
        let shadow = egui::epaint::Shadow {
            offset: [0, 1],
            blur: 4,
            spread: 0,
            color: Color32::from_black_alpha(16),
        };
        ui.painter().add(shadow.as_shape(rect, item_radius));
        ui.painter().rect_filled(rect, item_radius, thumb);
    } else {
        ui.data_mut(|data| data.remove::<SegmentedThumb>(id.with("thumb")));
    }
    for (index, ((item, label, icon_spacing, _, custom), target)) in
        items.drain(..).zip(targets).enumerate()
    {
        let active = *selected == index;
        let enabled = can_edit && !item.disabled;
        let rect = target.rect;
        if enabled && !active && (target.hovered() || target.is_pointer_button_down_on()) {
            let background = if target.is_pointer_button_down_on() {
                if theme.is_dark() {
                    Color32::from_white_alpha(46)
                } else {
                    Color32::from_black_alpha(38)
                }
            } else if theme.is_dark() {
                Color32::from_white_alpha(31)
            } else {
                Color32::from_black_alpha(15)
            };
            ui.painter().rect_filled(rect, item_radius, background);
        }
        let color = if !enabled {
            theme.muted
        } else if target.hovered() || active {
            theme.text
        } else {
            theme.secondary_text()
        };
        let content = rect.shrink2(vec2(padding.min(rect.width() / 2.0), 0.0));
        let label_width = (content.width() - icon_spacing).max(0.0);
        let label = if label.size().x > label_width {
            let mut job = egui::text::LayoutJob::simple(
                item.label.to_owned(),
                font.clone(),
                Color32::PLACEHOLDER,
                label_width,
            );
            job.wrap.max_rows = 1;
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        } else {
            label
        };
        let mut origin =
            rect.center() - vec2((label.size().x + icon_spacing) / 2.0, label.size().y / 2.0);
        if presentation.align_start {
            origin.x = content.left();
        }
        if let Some(custom) = custom {
            let bounds = Rect::from_center_size(rect.center(), custom.size).intersect(content);
            (custom.paint)(ui, bounds, color);
        } else {
            if let Some(icon) = item.icon {
                icon.paint(
                    ui,
                    Rect::from_min_size(
                        pos2(origin.x, rect.center().y - font.size / 2.0),
                        Vec2::splat(font.size),
                    ),
                    IconColors {
                        primary: presentation.icon_color.unwrap_or(color),
                        secondary: theme.surface,
                    },
                );
            }
            ui.painter().with_clip_rect(content).galley(
                origin + vec2(icon_spacing, 0.0),
                label,
                color,
            );
        }
        if enabled && keyboard_focus && target.has_focus() && metrics.focus_outline {
            ui.painter().rect_stroke(
                rect.expand(1.0),
                item_radius.saturating_add(1),
                Stroke::new(3.0, theme.primary.background_active),
                StrokeKind::Outside,
            );
        }
        target
            .widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, active, item.name()));
        let target = if enabled {
            target.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            target
        };
        if let Some(help) = item.tooltip {
            if let Some(fill) = presentation
                .tooltip_background
                .and_then(|resolve| resolve(index))
            {
                crate::tooltip_with(target, help, fill, Default::default());
            } else {
                tooltip(target, help);
            }
        }
    }
    if *selected != before {
        response.mark_changed();
    }
    response
}

/// Animation endpoints relative to the track, so moving the group does not move its thumb inside it.
#[derive(Clone, Copy)]
struct SegmentedThumb {
    /// Previous geometry when motion started.
    from: Rect,
    /// Current selection geometry.
    to: Rect,
    /// Input time at the start of the transition.
    started: f64,
}

impl SegmentedThumb {
    /// Interpolate motion at an input timestamp. Example: after 300 ms the thumb reaches the new item.
    fn at(self, now: f64) -> Rect {
        let progress = ((now - self.started) / 0.3).clamp(0.0, 1.0) as f32;
        let eased = segmented_ease(progress);
        Rect::from_min_max(
            self.from.min.lerp(self.to.min, eased),
            self.from.max.lerp(self.to.max, eased),
        )
    }
}

/// Animate the selected thumb's position and size. Example: Day moves and expands to fit Month.
fn segmented_thumb(ui: &Ui, id: Id, origin: egui::Pos2, target: Rect, motion: bool) -> Rect {
    let id = id.with("thumb");
    let local = target.translate(-origin.to_vec2());
    let now = ui.input(|input| input.time);
    let thumb = ui.data_mut(|data| {
        let mut thumb = data
            .get_temp::<SegmentedThumb>(id)
            .unwrap_or(SegmentedThumb {
                from: local,
                to: local,
                started: now,
            });
        if !motion {
            thumb.from = local;
            thumb.to = local;
        } else if thumb.to != local {
            thumb = SegmentedThumb {
                from: thumb.at(now),
                to: local,
                started: now,
            };
        }
        data.insert_temp(id, thumb);
        thumb
    });
    if thumb.from != thumb.to && now < thumb.started + 0.3 {
        ui.ctx().request_repaint();
    }
    thumb.at(now).translate(origin.to_vec2())
}

/// Solve Ant Design's cubic-bezier easing for progress. Example: 0.0 → 0.0 and 1.0 → 1.0.
fn segmented_ease(progress: f32) -> f32 {
    if progress == 0.0 || progress == 1.0 {
        return progress;
    }
    let mut low = 0.0f32;
    let mut high = 1.0f32;
    for _ in 0..12 {
        let time = (low + high) * 0.5;
        let rest = 1.0 - time;
        let x = 3.0 * rest * rest * time * 0.645 + 3.0 * rest * time * time * 0.355 + time.powi(3);
        if x < progress {
            low = time;
        } else {
            high = time;
        }
    }
    let time = (low + high) * 0.5;
    let rest = 1.0 - time;
    3.0 * rest * rest * time * 0.045 + 3.0 * rest * time * time + time.powi(3)
}

/// Keep the arrows with the active control. Example: Right changes the value without moving focus out.
fn lock_choice_arrows(ui: &Ui, id: Id, vertical: bool) {
    ui.memory_mut(|memory| {
        memory.set_focus_lock_filter(
            id,
            EventFilter {
                horizontal_arrows: true,
                vertical_arrows: vertical,
                ..Default::default()
            },
        )
    });
}

/// Read one navigation step. Example: Left → -1, Down → 1 when vertical arrows are accepted.
fn choice_delta(ui: &mut Ui, vertical: bool) -> i32 {
    ui.input_mut(|input| {
        let previous = input.consume_key(Modifiers::NONE, Key::ArrowLeft)
            || vertical && input.consume_key(Modifiers::NONE, Key::ArrowUp);
        let next = input.consume_key(Modifiers::NONE, Key::ArrowRight)
            || vertical && input.consume_key(Modifiers::NONE, Key::ArrowDown);
        i32::from(next) - i32::from(previous)
    })
}

/// Drag or key in a numeric value. Example: `input_number(ui, "Quantity", &mut value, 0.0..=99.0)`.
pub fn input_number(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    range: RangeInclusive<f64>,
) -> Response {
    input_number_with(ui, label, value, range, InputNumberOptions::default())
}

/// Configure numeric editing. Example: `InputNumberOptions { step: 0.25, precision: Some(2), ..Default::default() }`.
#[derive(Clone, Copy, Debug)]
pub struct InputNumberOptions {
    /// Positive finite delta for keyboard and button stepping. Invalid deltas use 1.
    pub step: f64,
    /// Optional number of decimal places, capped at the useful precision of an f64.
    pub precision: Option<usize>,
    /// Whether to show the decrement and increment buttons.
    pub controls: bool,
    /// Whether the editor and buttons can accept input.
    pub enabled: bool,
}

impl Default for InputNumberOptions {
    /// Return the basic enabled input with a step of one.
    fn default() -> Self {
        Self {
            step: 1.0,
            precision: None,
            controls: true,
            enabled: true,
        }
    }
}

/// Edit a controlled number while applying bounds only to user edits.
///
/// Example: an external value of 99 remains visible when the range narrows to `0.0..=10.0`.
pub fn input_number_with(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    range: RangeInclusive<f64>,
    options: InputNumberOptions,
) -> Response {
    let mut optional = Some(*value);
    let response = render_input_number(
        ui,
        label,
        &mut optional,
        range,
        InputNumberFieldOptions {
            number: options,
            ..Default::default()
        },
        false,
        false,
    );
    *value = optional.unwrap_or(*value);
    response
}

/// Presentation and parsing callbacks for a numeric field.
#[derive(Clone, Copy)]
pub struct InputNumberFormat<'a> {
    /// Format a number for display, including prefixes or grouping.
    pub format: &'a dyn Fn(f64) -> String,
    /// Parse edited display text back into a number.
    pub parse: &'a dyn Fn(&str) -> Option<f64>,
}

/// Edit a formatted number. Example: render 1000 as "$ 1,000" and parse the same text back to 1000.
pub fn input_number_formatted(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    range: RangeInclusive<f64>,
    options: InputNumberOptions,
    format: InputNumberFormat<'_>,
) -> Response {
    let mut optional = Some(*value);
    let response = render_input_number(
        ui,
        label,
        &mut optional,
        range,
        InputNumberFieldOptions {
            number: options,
            format: Some(format),
            ..Default::default()
        },
        false,
        false,
    );
    *value = optional.unwrap_or(*value);
    response
}

/// Arrangement of a number field's controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputNumberMode {
    /// Put the up and down arrows at the trailing edge.
    #[default]
    Input,
    /// Put minus and plus buttons on either side of a centered editor.
    Spinner,
}

/// Source of an InputNumber step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputNumberStepSource {
    /// Pressing an on-screen step button.
    Handler,
    /// Pressing an arrow key while editing.
    Keyboard,
    /// Moving the wheel over the focused field.
    Wheel,
}

/// One step reported by InputNumber.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputNumberStep {
    /// New bounded value.
    pub value: f64,
    /// Positive step size. Shift multiplies this by ten.
    pub offset: f64,
    /// Whether this step moves toward the upper bound.
    pub increase: bool,
    /// Input that issued the step.
    pub source: InputNumberStepSource,
}

/// Select the text position when focusing a rendered number field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputNumberCursor {
    /// Preserve the current caret and selection.
    #[default]
    Preserve,
    /// Move to the first character.
    Start,
    /// Move past the last character.
    End,
    /// Select the whole displayed draft.
    All,
}

/// Focus a number field after drawing it. Example: `InputNumberCursor::All` selects the displayed value.
pub fn focus_input_number(response: &Response, cursor: InputNumberCursor) {
    let key = response.id.with("number cursor length");
    let Some(length) = response.ctx.data(|data| data.get_temp::<usize>(key)) else {
        return;
    };
    response.request_focus();
    if cursor == InputNumberCursor::Preserve {
        return;
    }
    let Some(mut state) = egui::TextEdit::load_state(&response.ctx, response.id) else {
        return;
    };
    let start = egui::text::CCursor::new(0);
    let end = egui::text::CCursor::new(length);
    let range = match cursor {
        InputNumberCursor::Start => egui::text::CCursorRange::one(start),
        InputNumberCursor::End => egui::text::CCursorRange::one(end),
        InputNumberCursor::All | InputNumberCursor::Preserve => {
            egui::text::CCursorRange::two(start, end)
        }
    };
    state.cursor.set_char_range(Some(range));
    egui::TextEdit::store_state(&response.ctx, response.id, state);
}

/// Layout and editing options for a numeric field.
#[derive(Clone, Copy)]
pub struct InputNumberFieldOptions<'a> {
    /// Step, precision, control buttons, and whether the field is enabled.
    pub number: InputNumberOptions,
    /// The control's height and text size.
    pub size: Option<Size>,
    /// Outlined, filled, borderless, or underlined treatment.
    pub variant: Option<InputVariant>,
    /// Validation color.
    pub status: InputStatus,
    /// Text before the number.
    pub prefix: &'a str,
    /// Optional official icon in place of the prefix text.
    pub prefix_icon: Option<OfficialIcon>,
    /// Text after the number.
    pub suffix: &'a str,
    /// Hint displayed when the draft is empty.
    pub placeholder: &'a str,
    /// Accessible name of the clear action for an optional numeric field.
    pub clear_label: Option<&'a str>,
    /// Include the clear button in Tab navigation.
    pub clear_tab_stop: bool,
    /// Width of the field in points, excluding its label.
    pub width: f32,
    /// Hide the visible label while retaining its accessible name.
    pub hide_label: bool,
    /// Allow text selection and copying while blocking edits and steppers.
    pub read_only: bool,
    /// Step with the arrow keys. Shift applies ten steps.
    pub keyboard: bool,
    /// Clamp pending input when focus leaves the control.
    pub change_on_blur: bool,
    /// Accept wheel steps while the number is focused and under the pointer.
    pub change_on_wheel: bool,
    /// Placement and presentation of the step buttons.
    pub mode: InputNumberMode,
    /// Notify the caller after a bounded step. Text editing does not emit this callback.
    pub on_step: Option<&'a dyn Fn(InputNumberStep)>,
    /// Receive the finalized controlled value on Enter.
    pub on_press_enter: Option<&'a dyn Fn(Option<f64>)>,
    /// Override the increase button's official icon.
    pub up_icon: Option<OfficialIcon>,
    /// Override the decrease button's official icon.
    pub down_icon: Option<OfficialIcon>,
    /// Custom decimal separator, used when a formatter is absent.
    pub decimal_separator: Option<char>,
    /// Optional formatter and parser, which take precedence over built-in formatting.
    pub format: Option<InputNumberFormat<'a>>,
}

impl Default for InputNumberFieldOptions<'_> {
    /// Create a 90-point outlined input with standard step controls.
    fn default() -> Self {
        Self {
            number: InputNumberOptions::default(),
            size: None,
            variant: None,
            status: InputStatus::Normal,
            prefix: "",
            prefix_icon: None,
            suffix: "",
            placeholder: "",
            clear_label: None,
            clear_tab_stop: true,
            width: 90.0,
            hide_label: false,
            read_only: false,
            keyboard: true,
            change_on_blur: true,
            change_on_wheel: false,
            mode: InputNumberMode::Input,
            on_step: None,
            on_press_enter: None,
            up_icon: None,
            down_icon: None,
            decimal_separator: None,
            format: None,
        }
    }
}

/// Edit a numeric field with full input styling. Example: `prefix: "$", suffix: "USD"` adds affixes.
pub fn input_number_field(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    range: RangeInclusive<f64>,
    options: InputNumberFieldOptions<'_>,
) -> Response {
    let mut optional = Some(*value);
    let response = render_input_number(ui, label, &mut optional, range, options, true, false);
    *value = optional.unwrap_or(*value);
    response
}

/// Edit an optional number with the regular input styles. Example: clearing 3 yields `None`.
pub fn input_number_optional(
    ui: &mut Ui,
    label: &str,
    value: &mut Option<f64>,
    range: RangeInclusive<f64>,
    options: InputNumberFieldOptions<'_>,
) -> Response {
    render_input_number(ui, label, value, range, options, true, true)
}

/// Share numeric editing with legacy and styled entry points. Example: a draft of 20 commits as 10 against a maximum of 10.
fn render_input_number(
    ui: &mut Ui,
    label: &str,
    value: &mut Option<f64>,
    range: RangeInclusive<f64>,
    options: InputNumberFieldOptions<'_>,
    immediate: bool,
    nullable: bool,
) -> Response {
    let defaults = ComponentDefaults::current(ui);
    let compact = crate::layout::CompactItem::current(ui);
    let size = options
        .size
        .or(compact.and_then(|item| item.size))
        .or(defaults.size)
        .unwrap_or_default();
    let variant = options
        .variant
        .or(defaults.input_variant)
        .unwrap_or_default();
    let low = if range.start().is_nan() {
        f64::NEG_INFINITY
    } else {
        *range.start()
    };
    let high = if range.end().is_nan() {
        f64::INFINITY
    } else {
        *range.end()
    };
    let (low, high) = (low.min(high), low.max(high));
    let step = if options.number.step.is_finite() && options.number.step > 0.0 {
        options.number.step
    } else {
        1.0
    };
    let step_precision = number_precision(step);
    let precision = options.number.precision.map(|digits| digits.min(15));
    let before = value.map(f64::to_bits);
    let id = ui.next_auto_id().with("numeric-input");
    let mut draft = ui
        .data_mut(|data| data.remove_temp::<NumberDraft>(id))
        .unwrap_or_default();
    let format_number = |current: f64| match &options.format {
        Some(format) => (format.format)(current),
        None => {
            let text = match precision {
                Some(digits) => format!("{current:.digits$}"),
                None => current.to_string(),
            };
            if let Some(delimiter) = options.decimal_separator {
                text.replace('.', &delimiter.to_string())
            } else {
                text
            }
        }
    };
    let format_value = |current: Option<f64>| current.map_or_else(String::new, format_number);
    if !draft.focused || draft.value != before {
        draft.text = format_value(*value);
    }
    let inline = options.hide_label && compact.is_some();
    let draw = |ui: &mut Ui| {
        let accessible_label = (!options.hide_label).then(|| typography(ui, TextKind::Body, label));
        let enabled = options.number.enabled && ui.is_enabled();
        let editable = enabled && !options.read_only;
        let has_controls = options.number.controls && editable;
        let direction = if options.keyboard && editable && draft.focused {
            ui.input_mut(|input| {
                let shift = input.modifiers.shift;
                let modifiers = if shift {
                    Modifiers::SHIFT
                } else {
                    Modifiers::NONE
                };
                let amount = if immediate && shift { 10.0 } else { 1.0 };
                if input.consume_key(modifiers, Key::ArrowUp) {
                    amount
                } else if input.consume_key(modifiers, Key::ArrowDown) {
                    -amount
                } else {
                    0.0
                }
            })
        } else {
            0.0
        };
        let mut field = crate::Input::new(&mut draft.text)
            .enabled(enabled)
            .read_only(options.read_only)
            .keep_focus_on_enter(immediate)
            .size(size)
            .status(options.status)
            .variant(variant)
            .prefix(options.prefix)
            .suffix(options.suffix)
            .placeholder(options.placeholder)
            .width(options.width);
        if nullable && let Some(clear_label) = options.clear_label {
            field = field
                .allow_clear(clear_label)
                .clear_tab_stop(options.clear_tab_stop);
        }
        if let Some(icon) = options.prefix_icon {
            field = field.prefix_icon(icon);
        }
        if let Some(label) = accessible_label {
            field = field.labelled_by(label.id);
        }
        let metrics = ThemeMetrics::current(ui);
        let controls_width = if options.mode == InputNumberMode::Spinner {
            let padding = if size == Size::Small { 7.0 } else { 11.0 };
            metrics.font(Size::Middle).size + padding * 2.0 + 1.0
        } else {
            (metrics.height(Size::Small) - 2.0).max(10.0)
        };
        if immediate {
            field = field.keep_normal_status_text();
        }
        if options.mode == InputNumberMode::Spinner {
            field = field.centered(if has_controls { controls_width } else { 0.0 });
        } else if has_controls {
            field = if immediate && !(nullable && options.clear_label.is_some()) {
                field.trailing_reserved_when_active(controls_width)
            } else {
                field.trailing_reserved(controls_width)
            };
        }
        let response = ui.add(field).accessible_name(label);
        let cursor_key = response.id.with("number cursor length");
        ui.data_mut(|data| {
            if enabled {
                data.insert_temp(cursor_key, draft.text.chars().count());
            } else {
                data.remove::<usize>(cursor_key);
            }
        });
        let escape = editable && draft.focused && ui.input(|input| input.key_pressed(Key::Escape));
        let pass = ui.ctx().cumulative_pass_nr();
        let composing = ui.data(|data| {
            data.get_temp::<u64>(response.id.with("ant-input-composition-submit")) == Some(pass)
        });
        let enter = editable
            && draft.focused
            && !composing
            && ui.input(|input| input.key_pressed(Key::Enter));
        let commit = enter || (options.change_on_blur && response.lost_focus());
        if escape {
            response.surrender_focus();
            draft.text = format_value(*value);
        } else if editable && (commit || (immediate && response.changed())) {
            if nullable && draft.text.trim().is_empty() {
                *value = None;
            } else {
                let parsed = parse_number(&draft.text, options);
                let number = if commit {
                    parsed.or(if immediate { *value } else { None })
                } else {
                    parsed.filter(|number| (low..=high).contains(number))
                };
                if let Some(number) = number.filter(|number| number.is_finite()) {
                    *value = Some(normalized_number(number, precision, low, high));
                }
            }
            if commit {
                draft.text = format_value(*value);
            }
        }
        let decrease = editable && value.is_none_or(|value| value > low);
        let increase = editable && value.is_none_or(|value| value < high);
        let buttons = if has_controls {
            numeric_steps_with_width(
                ui,
                &response,
                label,
                decrease,
                increase,
                controls_width,
                variant,
                &options,
            )
        } else {
            0.0
        };
        let direction = if (direction > 0.0 && increase) || (direction < 0.0 && decrease) {
            direction
        } else {
            0.0
        };
        let wheel = if !escape
            && editable
            && options.change_on_wheel
            && response.has_focus()
            && ui.rect_contains_pointer(response.rect)
        {
            wheel_steps(ui, &mut draft)
        } else {
            draft.wheel_distance = 0.0;
            0.0
        };
        let shift = if immediate && ui.input(|input| input.modifiers.shift) {
            10.0
        } else {
            1.0
        };
        for (delta, source) in [
            (direction, InputNumberStepSource::Keyboard),
            (buttons * shift, InputNumberStepSource::Handler),
            (wheel * shift, InputNumberStepSource::Wheel),
        ] {
            if !(delta > 0.0 && value.is_none_or(|value| value < high)
                || delta < 0.0 && value.is_none_or(|value| value > low))
            {
                continue;
            }
            let current = value.unwrap_or(0.0);
            let edited = normalized_number(
                current + delta * step,
                precision.or(Some(step_precision.max(number_precision(current)))),
                low,
                high,
            );
            if edited.is_finite() {
                *value = Some(edited);
                draft.text = format_value(*value);
                if source == InputNumberStepSource::Handler && !response.has_focus() {
                    response.request_focus();
                }
                if let Some(on_step) = options.on_step {
                    on_step(InputNumberStep {
                        value: edited,
                        offset: step * delta.abs(),
                        increase: delta > 0.0,
                        source,
                    });
                }
            }
        }
        if enter && let Some(on_enter) = options.on_press_enter {
            on_enter(*value);
        }
        draft.focused = response.has_focus() && !escape;
        if immediate {
            ui.ctx().accesskit_node_builder(response.id, |node| {
                node.set_role(Role::SpinButton);
                if low.is_finite() {
                    node.set_min_numeric_value(low);
                }
                if high.is_finite() {
                    node.set_max_numeric_value(high);
                }
                if let Some(value) = value.filter(|value| value.is_finite()) {
                    node.set_numeric_value(value);
                } else {
                    node.clear_numeric_value();
                }
                node.set_numeric_value_step(step);
                if !enabled {
                    node.set_disabled();
                }
                if options.read_only {
                    node.set_read_only();
                }
            });
        }
        response
    };
    let mut response = if inline {
        // Center the compact field using its actual height, without the generic row floor.
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), ThemeMetrics::current(ui).height(size)),
            egui::Layout::left_to_right(egui::Align::Center),
            draw,
        )
    } else {
        ui.horizontal(draw)
    }
    .inner;
    draft.value = value.map(f64::to_bits);
    ui.data_mut(|data| data.insert_temp(id, draft));
    response.flags.remove(egui::response::Flags::CHANGED);
    if value.map(f64::to_bits) != before {
        response.mark_changed();
    }
    response
}

/// Decode input with the configured parser or decimal separator. Example: `"1,25"` becomes 1.25.
fn parse_number(text: &str, options: InputNumberFieldOptions<'_>) -> Option<f64> {
    let number = if let Some(format) = options.format {
        (format.parse)(text)
    } else {
        let normalized = text.replace('。', ".");
        if let Some(separator) = options.decimal_separator {
            normalized.replace(separator, ".").trim().parse().ok()
        } else {
            normalized.trim().parse().ok()
        }
    };
    number.filter(|number| number.is_finite())
}

/// Preserve the input's useful decimal digits while stepping. Example: 0.125 needs three digits.
fn number_precision(value: f64) -> usize {
    value
        .to_string()
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len().min(15))
}

/// Editor state for a formatted number.
#[derive(Clone, Default)]
struct NumberDraft {
    /// The text as typed, including incomplete input.
    text: String,
    /// Bits of the controlled value seen in the previous frame.
    value: Option<u64>,
    /// Whether the text field had focus in the previous frame.
    focused: bool,
    /// Wheel distance accumulated since the last step.
    wheel_distance: f32,
    /// Time of the most recent wheel packet.
    wheel_time: f64,
}

/// Accumulate the wheel gesture while the numeric input owns it. Example: two 50-point packets yield one step.
fn wheel_steps(ui: &mut Ui, draft: &mut NumberDraft) -> f64 {
    ui.input_mut(|input| {
        let mut steps = 0.0;
        let mut consumed = false;
        for event in &input.events {
            let egui::Event::MouseWheel {
                unit,
                delta,
                modifiers,
                ..
            } = event
            else {
                continue;
            };
            if delta.y == 0.0 || !delta.y.is_finite() || modifiers.command || modifiers.ctrl {
                continue;
            }
            consumed = true;
            let distance = delta.y
                * match unit {
                    egui::MouseWheelUnit::Point => 1.0,
                    egui::MouseWheelUnit::Line => 40.0,
                    egui::MouseWheelUnit::Page => 800.0,
                };
            if input.time - draft.wheel_time > 0.2
                || draft.wheel_distance.signum() != distance.signum()
            {
                draft.wheel_distance = 0.0;
            }
            draft.wheel_time = input.time;
            draft.wheel_distance += distance;
            if draft.wheel_distance.abs() >= 100.0 {
                let direction = draft.wheel_distance.signum();
                steps += f64::from(direction);
                draft.wheel_distance -= direction * 100.0;
            }
        }
        if consumed {
            input.smooth_scroll_delta.y = 0.0;
        }
        steps
    })
}

/// Paint and hit-test the two numeric actions. Example: a filled number uses the filled action surface.
pub(crate) fn numeric_steps_with_width(
    ui: &mut Ui,
    field: &Response,
    label: &str,
    decrease_enabled: bool,
    increase_enabled: bool,
    width: f32,
    variant: InputVariant,
    options: &InputNumberFieldOptions<'_>,
) -> f64 {
    let theme = Theme::current(ui);
    let rect = field.rect.shrink(1.0);
    let rail = Rect::from_min_max(
        pos2(rect.right() - (width - 1.0), rect.top()),
        rect.right_bottom(),
    );
    let spinner = options.mode == InputNumberMode::Spinner;
    let show = spinner || ui.rect_contains_pointer(field.rect) || field.has_focus();
    let mut step = 0.0;
    for (direction, enabled, name) in [
        (1.0, increase_enabled, "Increase"),
        (-1.0, decrease_enabled, "Decrease"),
    ] {
        let (top, bottom) = if direction > 0.0 {
            (rail.top(), rail.center().y)
        } else {
            (rail.center().y, rail.bottom())
        };
        let area = if spinner {
            let left = if direction > 0.0 {
                rect.right() - (width - 1.0)
            } else {
                rect.left()
            };
            Rect::from_min_size(pos2(left, rect.top()), vec2(width - 1.0, rect.height()))
        } else {
            Rect::from_min_max(pos2(rail.left(), top), pos2(rail.right(), bottom))
        };
        let button = ui.interact(
            area,
            field.id.with(name),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        button
            .widget_info(|| WidgetInfo::labeled(Role::Button, enabled, format!("{name} {label}")));
        if button.clicked() && enabled {
            step = direction;
        }
        if show || button.has_focus() {
            let active = enabled && button.is_pointer_button_down_on();
            let background = if active {
                theme.disabled_fill
            } else if variant == InputVariant::Filled && !spinner {
                theme.hover_fill
            } else if spinner
                || matches!(variant, InputVariant::Borderless | InputVariant::Underlined)
            {
                Color32::TRANSPARENT
            } else {
                theme.surface
            };
            ui.painter().rect_filled(area, 0, background);
            let color = if !enabled {
                theme.muted
            } else if button.hovered() || button.has_focus() {
                theme.primary.normal
            } else {
                theme.secondary_text()
            };
            let (icon, name) = if direction > 0.0 {
                (options.up_icon, if spinner { "plus" } else { "up" })
            } else {
                (options.down_icon, if spinner { "minus" } else { "down" })
            };
            if let Some(icon) = icon.or_else(|| OfficialIcon::find(name, IconStyle::Outlined)) {
                let size = ThemeMetrics::current(ui).font(Size::Middle).size
                    * if spinner { 1.0 } else { 0.5 };
                let rect = Rect::from_center_size(area.center(), Vec2::splat(size));
                icon.paint(
                    ui,
                    rect,
                    IconColors {
                        primary: color,
                        secondary: background,
                    },
                );
            }
            if spinner {
                let separator = if direction > 0.0 {
                    area.left()
                } else {
                    area.right()
                };
                ui.painter()
                    .vline(separator, area.y_range(), Stroke::new(1.0, theme.border));
            }
        }
    }
    if show && !spinner {
        ui.painter().hline(
            rail.x_range(),
            rail.center().y,
            Stroke::new(1.0, theme.border),
        );
        ui.painter()
            .vline(rail.left(), rail.y_range(), Stroke::new(1.0, theme.border));
    }
    step
}

/// Round a user edit then keep it inside its ordered bounds. Example: 1.256 at precision 2 becomes 1.26.
fn normalized_number(value: f64, precision: Option<usize>, low: f64, high: f64) -> f64 {
    let rounded = precision.map_or(value, |digits| {
        egui::emath::round_to_decimals(value, digits)
    });
    rounded.clamp(low, high)
}

/// Surface variant for a Collapse group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CollapseStyle {
    /// Gray headers and white content within an outline.
    #[default]
    Bordered,
    /// Gray surface with separators between panels.
    Borderless,
    /// Transparent headers and content with no separators.
    Ghost,
}

/// Layout and selection mode for a Collapse group.
#[derive(Clone, Copy, Debug, Default)]
pub struct CollapseOptions {
    /// Keep at most one panel visible.
    pub accordion: bool,
    /// Choose borders and surface colors.
    pub style: CollapseStyle,
    /// Set header typography and padding.
    pub size: Size,
}

/// One Collapse item, identified by a stable key.
#[derive(Clone, Copy, Debug)]
pub struct CollapsePanel<'key, 'title> {
    /// Key used in the caller's active panel list.
    pub key: &'key str,
    /// Visible title and accessible name.
    pub title: &'title str,
    /// Prevent the header from changing the open state.
    pub disabled: bool,
    /// Paint the standard disclosure icon beside the title.
    pub show_arrow: bool,
}

impl<'key, 'title> CollapsePanel<'key, 'title> {
    /// Create an enabled item with a standard arrow. Example: `CollapsePanel::new("details", "Details")`.
    pub fn new(key: &'key str, title: &'title str) -> Self {
        Self {
            key,
            title,
            disabled: false,
            show_arrow: true,
        }
    }
}

/// Select where a panel responds to pointer and keyboard activation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CollapseTrigger {
    /// Activate anywhere on the row, outside its extra action.
    #[default]
    Row,
    /// Activate through the visible title or disclosure arrow.
    Header,
    /// Activate through the disclosure arrow only.
    Icon,
    /// Keep the panel visible without allowing it to toggle.
    Disabled,
}

/// Select the disclosure arrow side within a Collapse header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CollapseArrowPlacement {
    /// Place the arrow before the title.
    #[default]
    Start,
    /// Place the arrow at the end, after the extra action.
    End,
}

/// Geometry and state supplied to a custom Collapse icon.
#[derive(Clone, Copy, Debug)]
pub struct CollapseIconState {
    /// Rectangle for the icon.
    pub rect: Rect,
    /// Whether the panel is expanded.
    pub open: bool,
    /// Resolved title color, including disabled styling.
    pub color: Color32,
}

/// Per-panel header content and interaction.
#[derive(Clone, Copy, Default)]
pub struct CollapseHeader<'a> {
    /// Override the group's activation area.
    pub trigger: Option<CollapseTrigger>,
    /// Width in points reserved for the interactive extra content.
    pub extra_width: f32,
    /// Draw an interactive node beside the title. Example: a settings button.
    pub extra: Option<&'a dyn Fn(&mut Ui, bool)>,
    /// Draw an icon before the title. Example: a 14-point chart glyph.
    pub title_icon: Option<&'a dyn Fn(&Ui, CollapseIconState)>,
    /// Replace the disclosure arrow. Example: a plus that becomes a minus when open.
    pub expand_icon: Option<&'a dyn Fn(&Ui, CollapseIconState)>,
    /// Optional surface around this panel. Example: a rounded card with a 24-point bottom margin.
    pub panel_frame: Option<egui::Frame>,
}

/// Style overrides for the group and its headers.
#[derive(Clone, Copy, Default)]
pub struct CollapseAppearance {
    /// Group background fill.
    pub root_fill: Option<Color32>,
    /// Group outline.
    pub root_stroke: Option<Stroke>,
    /// Group corner radius.
    pub root_radius: Option<egui::CornerRadius>,
    /// Fill behind each header.
    pub header_fill: Option<Color32>,
    /// Text color for enabled headers.
    pub header_text: Option<Color32>,
    /// Header padding in points.
    pub header_padding: Option<egui::Margin>,
}

/// Group defaults for customized Collapse headers.
#[derive(Clone, Copy, Default)]
pub struct CollapsePresentation<'a> {
    /// When no panel overrides it, use this activation area.
    pub trigger: CollapseTrigger,
    /// Side on which the group places disclosure arrows.
    pub arrow_placement: CollapseArrowPlacement,
    /// Header content in panel order. Omitted entries use the default header.
    pub headers: &'a [CollapseHeader<'a>],
    /// Overrides for group and header surfaces.
    pub appearance: CollapseAppearance,
}

/// Get one item's effective trigger. Example: an icon-only panel with its arrow hidden is disabled.
fn collapse_trigger(panel: CollapsePanel<'_, '_>, trigger: CollapseTrigger) -> CollapseTrigger {
    if panel.disabled || (trigger == CollapseTrigger::Icon && !panel.show_arrow) {
        CollapseTrigger::Disabled
    } else {
        trigger
    }
}

/// Show a bordered disclosure. Example: clicking the heading reveals the provided body.
pub fn collapse<R>(ui: &mut Ui, id: Id, title: &str, body: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let options = CollapseOptions::default();
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let panel = CollapsePanel::new("", title);
    let header_id = id.with("header");
    let mut open = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
    if collapse_clicked(ui, header_id, CollapseTrigger::Row) {
        open = !open;
        ui.data_mut(|data| data.insert_temp(id, open));
    }
    let body_spacing = ui.spacing().item_spacing.y;
    collapse_frame(theme, metrics, options.style)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            collapse_header(
                ui,
                header_id,
                panel,
                open,
                options.size,
                CollapsePresentation::default(),
                CollapseHeader::default(),
            );
            collapse_panel_content(ui, header_id, open, metrics, |ui| {
                collapse_body(ui, theme, metrics, options, true, |ui| {
                    ui.spacing_mut().item_spacing.y = body_spacing;
                    body(ui)
                })
            })
        })
        .inner
}

/// Display controlled panels. Example: active `["details"]` opens that key until another header is clicked.
pub fn collapse_group<'key>(
    ui: &mut Ui,
    id: Id,
    panels: &[CollapsePanel<'key, '_>],
    active: &mut Vec<&'key str>,
    options: CollapseOptions,
    body: impl FnMut(&mut Ui, &'key str),
) -> Response {
    collapse_group_presented(
        ui,
        id,
        panels,
        active,
        options,
        CollapsePresentation::default(),
        body,
    )
}

/// Display controlled panels with custom headers. Example: the gear can open settings independently.
pub fn collapse_group_presented<'key>(
    ui: &mut Ui,
    id: Id,
    panels: &[CollapsePanel<'key, '_>],
    active: &mut Vec<&'key str>,
    options: CollapseOptions,
    presentation: CollapsePresentation<'_>,
    mut body: impl FnMut(&mut Ui, &'key str),
) -> Response {
    if panels.is_empty() {
        return ui.allocate_response(Vec2::ZERO, Sense::hover());
    }
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let mut accordion_key = if options.accordion {
        active
            .iter()
            .copied()
            .find(|key| panels.iter().any(|panel| panel.key == *key))
    } else {
        None
    };
    let toggled = panels.iter().enumerate().find_map(|(index, &panel)| {
        let header = presentation.headers.get(index).copied().unwrap_or_default();
        let trigger = collapse_trigger(panel, header.trigger.unwrap_or(presentation.trigger));
        collapse_clicked(ui, id.with(panel.key), trigger).then_some(panel)
    });
    if let Some(panel) = toggled {
        if options.accordion {
            accordion_key = (accordion_key != Some(panel.key)).then_some(panel.key);
            active.clear();
            active.extend(accordion_key);
        } else if active.contains(&panel.key) {
            active.retain(|key| *key != panel.key);
        } else {
            active.push(panel.key);
        }
    }
    let body_spacing = ui.spacing().item_spacing.y;
    let appearance = presentation.appearance;
    let mut frame = collapse_frame(theme, metrics, options.style);
    frame.fill = appearance.root_fill.unwrap_or(frame.fill);
    frame.stroke = appearance.root_stroke.unwrap_or(frame.stroke);
    frame.corner_radius = appearance.root_radius.unwrap_or(frame.corner_radius);
    let mut response = frame
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (index, panel) in panels.iter().copied().enumerate() {
                let open = if options.accordion {
                    accordion_key == Some(panel.key)
                } else {
                    active.contains(&panel.key)
                };
                let last = index + 1 == panels.len();
                let header_id = id.with(panel.key);
                let header = presentation.headers.get(index).copied().unwrap_or_default();
                let mut draw_panel = |ui: &mut Ui| {
                    collapse_header(
                        ui,
                        header_id,
                        panel,
                        open,
                        options.size,
                        presentation,
                        header,
                    );
                    collapse_panel_content(ui, header_id, open, metrics, |ui| {
                        collapse_body(ui, theme, metrics, options, last, |ui| {
                            ui.spacing_mut().item_spacing.y = body_spacing;
                            body(ui, panel.key);
                        });
                    });
                };
                if let Some(frame) = header.panel_frame {
                    frame.show(ui, draw_panel);
                } else {
                    draw_panel(ui);
                }
                if !last && options.style != CollapseStyle::Ghost && header.panel_frame.is_none() {
                    collapse_separator(ui, theme.border);
                }
            }
        })
        .response;
    if toggled.is_some() {
        response.mark_changed();
    }
    response
}

/// Read the header event before laying out bodies. Example: opening the last panel closes the first in the same pass.
fn collapse_clicked(ui: &Ui, id: Id, trigger: CollapseTrigger) -> bool {
    // Hit testing uses the previous pass's geometry. Read the saved header response first
    // so an accordion never lays out two bodies while processing a header click.
    if !ui.is_enabled() || trigger == CollapseTrigger::Disabled {
        return false;
    }
    let clicked = |id| {
        ui.ctx()
            .read_response(id)
            .is_some_and(|response| response.clicked())
    };
    clicked(id)
        || match trigger {
            CollapseTrigger::Row => clicked(id.with("header tail")),
            CollapseTrigger::Header => clicked(id.with("header arrow")),
            _ => false,
        }
}

/// Draw the outer Collapse surface. Example: Ghost has no fill and takes the parent background.
fn collapse_frame(theme: Theme, metrics: ThemeMetrics, style: CollapseStyle) -> egui::Frame {
    let fill = if theme.is_dark() {
        Color32::from_white_alpha(10)
    } else {
        Color32::from_black_alpha(5)
    };
    let frame = egui::Frame::new().corner_radius(metrics.radius(Size::Large));
    match style {
        CollapseStyle::Bordered => frame
            .fill(theme.surface.blend(fill))
            .stroke(Stroke::new(1.0, theme.border)),
        CollapseStyle::Borderless => frame.fill(fill),
        CollapseStyle::Ghost => frame,
    }
}

/// Draw a disclosure button with its open state. Example: Space on Details toggles its body.
fn collapse_header(
    ui: &mut Ui,
    id: Id,
    panel: CollapsePanel<'_, '_>,
    open: bool,
    size: Size,
    presentation: CollapsePresentation<'_>,
    header: CollapseHeader<'_>,
) {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let (left, right, vertical) = match size {
        Size::Small => (8.0, 12.0, 8.0),
        Size::Middle => (16.0, 16.0, 12.0),
        Size::Large => (16.0, 24.0, 16.0),
    };
    let appearance = presentation.appearance;
    let (left, right, top, bottom, arrow_inset) = appearance.header_padding.map_or(
        (left, right, vertical, vertical, right - left),
        |margin| {
            (
                margin.leftf(),
                margin.rightf(),
                margin.topf(),
                margin.bottomf(),
                0.0,
            )
        },
    );
    let font = metrics.font(size);
    let row_height = (font.size * (22.0 / 14.0)).round();
    // Small and large align the start arrow with their body while keeping the no-arrow title inset.
    let arrow_inset = if presentation.arrow_placement == CollapseArrowPlacement::Start {
        arrow_inset
    } else {
        0.0
    };
    let arrow_width = if panel.show_arrow {
        24.0 + arrow_inset
    } else {
        0.0
    };
    let title_icon_width = if header.title_icon.is_some() {
        font.size + 4.0
    } else {
        0.0
    };
    let width = ui.available_width();
    let extra_width = if header.extra.is_some() && header.extra_width.is_finite() {
        header.extra_width.clamp(
            0.0,
            (width - left - right - arrow_width - title_icon_width - 1.0).max(0.0),
        )
    } else {
        0.0
    };
    let label_width =
        (width - left - right - arrow_width - title_icon_width - extra_width).max(1.0);
    let trigger = collapse_trigger(panel, header.trigger.unwrap_or(presentation.trigger));
    let enabled = ui.is_enabled() && trigger != CollapseTrigger::Disabled;
    let color = if enabled {
        appearance.header_text.unwrap_or(theme.text)
    } else {
        theme.muted
    };
    let font_size = font.size;
    let galley = ui.fonts_mut(|fonts| {
        let mut job =
            egui::text::LayoutJob::simple(panel.title.to_owned(), font, color, label_width);
        if let Some(section) = job.sections.first_mut() {
            section.format.line_height = Some(row_height);
        }
        fonts.layout_job(job)
    });
    let (_, rect) = ui.allocate_space(vec2(width, galley.size().y.max(row_height) + top + bottom));
    if let Some(fill) = appearance.header_fill {
        ui.painter().rect_filled(rect, 0, fill);
    }
    let content = rect.left_top() + vec2(left, top);
    let start = presentation.arrow_placement == CollapseArrowPlacement::Start;
    let title_start = content + vec2(if start { arrow_width } else { 0.0 }, 0.0);
    let title_rect = Rect::from_min_size(
        title_start,
        vec2(
            galley.size().x + title_icon_width,
            galley.size().y.max(row_height),
        ),
    );
    let arrow_x = if start {
        content.x + arrow_inset
    } else {
        rect.right() - right - 12.0
    };
    let arrow_rect = Rect::from_min_size(pos2(arrow_x, content.y), vec2(12.0, row_height));
    let extra_right = if start || !panel.show_arrow {
        rect.right() - right
    } else {
        arrow_x - 12.0
    };
    let extra_rect = Rect::from_min_size(
        pos2(extra_right - extra_width, content.y),
        vec2(extra_width, row_height),
    );

    let primary_rect = match trigger {
        CollapseTrigger::Row if extra_rect.is_positive() => {
            Rect::from_min_max(rect.min, pos2(extra_rect.left(), rect.bottom()))
        }
        CollapseTrigger::Row => rect,
        CollapseTrigger::Header => title_rect,
        CollapseTrigger::Icon => arrow_rect,
        CollapseTrigger::Disabled => rect,
    };
    collapse_hit(ui, id, primary_rect, panel.title, enabled, open, metrics);
    // The extra action owns its slot. The remaining background after that slot is a row target.
    if trigger == CollapseTrigger::Row && extra_rect.is_positive() && enabled {
        let tail = Rect::from_min_max(pos2(extra_rect.right(), rect.top()), rect.max);
        ui.interact(tail, id.with("header tail"), Sense::CLICK)
            .on_hover_cursor(CursorIcon::PointingHand);
    }
    if trigger == CollapseTrigger::Header && panel.show_arrow {
        let arrow = ui.interact(arrow_rect, id.with("header arrow"), Sense::CLICK);
        if enabled {
            arrow.on_hover_cursor(CursorIcon::PointingHand);
        }
    }
    ui.painter().with_clip_rect(rect).galley(
        title_start + vec2(title_icon_width, 0.0),
        galley,
        color,
    );
    if let Some(paint) = header.title_icon {
        let center = title_start + vec2(font_size / 2.0, row_height / 2.0);
        paint(
            ui,
            CollapseIconState {
                rect: Rect::from_center_size(center, Vec2::splat(font_size)),
                open,
                color,
            },
        );
    }
    if panel.show_arrow
        && let Some(paint) = header.expand_icon
    {
        paint(
            ui,
            CollapseIconState {
                rect: Rect::from_center_size(arrow_rect.center(), Vec2::splat(12.0)),
                open,
                color,
            },
        );
    } else if panel.show_arrow
        && let Some(icon) = OfficialIcon::find("right", IconStyle::Outlined)
    {
        let progress = ui.ctx().animate_bool_with_time_and_easing(
            id.with("collapse arrow"),
            open,
            if metrics.motion { 0.3 } else { 0.0 },
            |time| css_bezier(time, 0.25, 0.1, 0.25, 1.0),
        );
        icon.paint_rotated(
            ui,
            Rect::from_center_size(arrow_rect.center(), Vec2::splat(12.0)),
            IconColors {
                primary: color,
                secondary: theme.surface,
            },
            progress * std::f32::consts::FRAC_PI_2,
        );
    }
    if let Some(extra) = header.extra.filter(|_| extra_rect.is_positive()) {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(id.with("header extra"))
                .max_rect(extra_rect),
        );
        child.set_clip_rect(child.clip_rect().intersect(extra_rect));
        extra(&mut child, open);
    }
}

/// Assign the primary header's button semantics and keyboard focus appearance.
fn collapse_hit(
    ui: &Ui,
    id: Id,
    rect: Rect,
    title: &str,
    enabled: bool,
    open: bool,
    metrics: ThemeMetrics,
) {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, id, sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, title));
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_expanded(open));
    if enabled {
        if response.clicked() && !response.has_focus() {
            response.request_focus();
        }
        let focus_id = id.with("keyboard-focus");
        let pointer_clicked = response.clicked_by(PointerButton::Primary);
        if pointer_clicked || response.gained_focus() {
            ui.data_mut(|data| data.insert_temp(focus_id, !pointer_clicked));
        }
        if ui
            .data(|data| data.get_temp::<bool>(focus_id))
            .unwrap_or(false)
        {
            paint_choice_focus(ui, &response, rect, metrics.radius(Size::Large).nw);
        }
        response.on_hover_cursor(CursorIcon::PointingHand);
    }
}

/// Draw a full-width panel separator. Example: bordered content starts below one line.
fn collapse_separator(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0, color);
}

/// Continuously scales a panel's reserved height and opacity between closed and open.
#[derive(Clone, Copy)]
struct CollapseMotion {
    /// Fraction of the full height when the target changed.
    from: f32,
    /// Logical target state.
    open: bool,
    /// Input time when this transition began.
    started: f64,
    /// Duration, reduced when reversing an incomplete transition.
    duration: f64,
    /// Most recently measured full body height.
    height: f32,
}

impl CollapseMotion {
    /// Evaluate the official easing curve. Example: a completed transition returns its target exactly.
    fn progress(self, now: f64) -> f32 {
        if self.duration == 0.0 || now >= self.started + self.duration {
            return f32::from(self.open);
        }
        let t = ((now - self.started) / self.duration).clamp(0.0, 1.0) as f32;
        let eased = css_bezier(t, 0.645, 0.045, 0.355, 1.0);
        egui::lerp(self.from..=f32::from(self.open), eased)
    }
}

/// The panel's settled paint, used on the way out without keeping its widgets active.
#[derive(Clone)]
struct CollapsePaint {
    /// Position at capture time, to account for moving preceding panels.
    origin: egui::Pos2,
    /// Shapes captured before the current animation's clipping and opacity.
    shapes: Arc<[egui::epaint::ClippedShape]>,
}

/// Advance and render one panel. Example: a closing body shrinks while its header remains focusable.
fn collapse_panel_content<R>(
    ui: &mut Ui,
    id: Id,
    open: bool,
    metrics: ThemeMetrics,
    body: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let motion_id = id.with("collapse height");
    let paint_id = id.with("collapse paint");
    if !metrics.motion {
        ui.data_mut(|data| data.remove::<CollapseMotion>(motion_id));
        release_paint::<CollapsePaint>(ui.ctx(), paint_id);
        return open.then(|| ui.push_id(id.with("collapse body"), body).inner);
    }
    let now = ui.input(|input| input.time);
    // Ant Collapse skips appear motion when the panel is initially active.
    let mut state = ui
        .data(|data| data.get_temp::<CollapseMotion>(motion_id))
        .unwrap_or(CollapseMotion {
            from: f32::from(open),
            open,
            started: now,
            duration: 0.0,
            height: 0.0,
        });
    if state.open != open {
        state.from = state.progress(now);
        state.open = open;
        state.started = now;
        state.duration = 0.2 * f64::from((f32::from(open) - state.from).abs());
    }
    let progress = state.progress(now);
    if progress != f32::from(open) {
        ui.ctx().request_repaint();
    }
    let available = ui.available_rect_before_wrap();
    let origin = available.min;
    let result = if open {
        let layer = ui.layer_id();
        let first = shape_count(ui.ctx(), layer);
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .scope_id(id.with("collapse body"))
                .max_rect(available)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        if progress < 1.0 {
            // Disable input during expansion so keyboard focus cannot move to clipped controls.
            child.disable();
            child.set_opacity(ui.opacity());
            ui.ctx()
                .accesskit_node_builder(child.unique_id(), |node| node.set_hidden());
        }
        let value = body(&mut child);
        state.height = child.min_rect().height().max(0.0);
        drop(child);
        let shapes = capture_shapes(ui.ctx(), layer, first);
        retain_paint(ui.ctx(), paint_id, CollapsePaint { origin, shapes });
        if progress < 1.0 {
            let clip = ui.clip_rect().intersect(Rect::from_min_size(
                origin,
                vec2(available.width(), state.height * progress),
            ));
            ui.ctx().graphics_mut(|graphics| {
                let list = graphics.entry(layer);
                for index in first..list.next_idx().0 {
                    list.mutate_shape(egui::layers::ShapeIdx(index), |entry| {
                        entry.clip_rect = entry.clip_rect.intersect(clip);
                        egui::epaint::shape_transform::adjust_colors(
                            &mut entry.shape,
                            move |color| {
                                if *color != Color32::PLACEHOLDER {
                                    *color = color.gamma_multiply(progress);
                                }
                            },
                        );
                    });
                }
            });
        }
        Some(value)
    } else {
        if progress == 0.0 {
            release_paint::<CollapsePaint>(ui.ctx(), paint_id);
        } else if let Some(snapshot) = retained_paint::<CollapsePaint>(ui.ctx(), paint_id) {
            let clip =
                Rect::from_min_size(origin, vec2(available.width(), state.height * progress));
            let mut painter = ui.painter().with_clip_rect(clip);
            // Captured shapes already include the parent painter's opacity.
            painter.set_opacity(progress);
            replay_shapes(&painter, &snapshot.shapes, origin - snapshot.origin);
        }
        None
    };
    ui.data_mut(|data| data.insert_temp(motion_id, state));
    if open || progress > 0.0 {
        ui.advance_cursor_after_rect(Rect::from_min_size(
            origin,
            vec2(available.width(), state.height * progress),
        ));
    }
    result
}

/// Draw the active content with padding for its variant. Example: Borderless has a four-point top inset.
fn collapse_body<R>(
    ui: &mut Ui,
    theme: Theme,
    metrics: ThemeMetrics,
    options: CollapseOptions,
    last: bool,
    body: impl FnOnce(&mut Ui) -> R,
) -> R {
    let padding = match options.size {
        Size::Small => 12,
        Size::Middle => 16,
        Size::Large => 24,
    };
    let vertical = match options.style {
        CollapseStyle::Bordered => padding,
        CollapseStyle::Borderless => 4,
        CollapseStyle::Ghost => 12,
    };
    let bottom = if options.style == CollapseStyle::Borderless {
        16
    } else {
        vertical
    };
    let mut frame = egui::Frame::new().inner_margin(egui::Margin {
        left: 16,
        right: 16,
        top: vertical,
        bottom,
    });
    if options.style == CollapseStyle::Bordered {
        collapse_separator(ui, theme.border);
        frame = frame.fill(theme.surface);
        if last {
            let radius = metrics.radius(Size::Large).sw.saturating_sub(1);
            frame = frame.corner_radius(egui::CornerRadius {
                sw: radius,
                se: radius,
                nw: 0,
                ne: 0,
            });
        }
    }
    frame
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            body(ui)
        })
        .inner
}
