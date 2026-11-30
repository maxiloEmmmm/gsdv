use egui::{
    Align2, Color32, CursorIcon, Galley, Id, Key, Popup, PopupCloseBehavior, Rect, Response, Role,
    Sense, Ui, WidgetInfo, pos2, vec2,
};
use std::sync::Arc;

use super::{
    CalendarOptions, Date, DatePanel, DatePickerBehavior, DatePickerOptions, FieldAppearance,
    TemporalFieldOptions,
    calendar::{date_month_width, multiple_picker_panel, panel_label, same_picker_period},
    confirm_footer,
    field::temporal_popup_frame,
};
use crate::{IconColors, IconStyle, OfficialIcon, Size, Theme, ThemeMetrics};

/// Number of date tags to display in the field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DateTagCount {
    /// Wrap all tags onto additional rows as needed.
    #[default]
    All,
    /// Show at most this many tags and summarize the remainder.
    Limit(usize),
    /// Keep a single row and summarize tags that do not fit.
    Responsive,
}

/// Presentation and restrictions of the multiple DatePicker.
#[derive(Clone, Copy)]
pub struct DateMultipleOptions<'a> {
    /// Formatting and inclusive date limits.
    pub date: DatePickerOptions<'a>,
    /// Locale, disabled days, footer, confirmation, and clear behavior.
    pub calendar: DatePickerBehavior<'a>,
    /// Field size and tag height. Middle follows the provider unless date.field.size is set.
    pub size: Size,
    /// Calendar period to toggle. Example: use Month to choose several months.
    pub panel: DatePanel,
    /// Tag overflow policy.
    pub max_tag_count: DateTagCount,
    /// Sort selected dates before submitting.
    pub order: bool,
}

impl Default for DateMultipleOptions<'_> {
    /// Use ISO dates, automatic ordering, and submit when closing the popup.
    fn default() -> Self {
        Self {
            date: DatePickerOptions::default(),
            calendar: DatePickerBehavior {
                allow_clear: true,
                show_today: false,
                ..Default::default()
            },
            size: Size::Middle,
            panel: DatePanel::Date,
            max_tag_count: DateTagCount::All,
            order: true,
        }
    }
}

/// Calendar view and pending tags while the picker is open.
#[derive(Clone)]
struct MultipleDraft {
    /// Controlled value when editing began.
    source: Vec<Date>,
    /// Draft dates displayed as tags.
    dates: Vec<Date>,
    /// Month shown by the calendar.
    month: Date,
    /// Whether the calendar is open.
    open: bool,
}

impl MultipleDraft {
    /// Reset the draft and show the first selected date's month, or the supplied initial month.
    fn new(source: &[Date], month: Date) -> Self {
        Self {
            source: source.to_vec(),
            dates: source.to_vec(),
            month: source.first().copied().unwrap_or(month),
            open: false,
        }
    }
}

/// Choose several days in one field. Activating a selected day removes it.
pub fn date_picker_multiple(
    ui: &mut Ui,
    id: Id,
    placeholder: &str,
    initial_month: Date,
    selected: &mut Vec<Date>,
    options: DateMultipleOptions<'_>,
) -> Response {
    let enabled = options.date.enabled && ui.is_enabled();
    let state_id = id.with("date-multiple");
    let mut state = ui
        .data(|data| data.get_temp::<MultipleDraft>(state_id))
        .filter(|state| state.open && state.source == *selected)
        .unwrap_or_else(|| MultipleDraft::new(selected, initial_month));
    state.open &= enabled;
    let values = if state.open {
        state.dates.as_slice()
    } else {
        selected.as_slice()
    };
    let field = multiple_field(ui, id, placeholder, values, state.open, enabled, options);
    let mut response = field.response;
    if field.clear {
        selected.clear();
        state.open = false;
        response.mark_changed();
    } else if let Some(index) = field.remove {
        if state.open {
            state.dates.remove(index);
        } else {
            selected.remove(index);
            response.mark_changed();
        }
    } else if enabled && response.clicked() {
        state.open = true;
        response.request_focus();
    }
    if state.open {
        let escape = ui.input(|input| input.key_pressed(Key::Escape));
        let accepted = !escape && show_multiple_popup(ui, id, &response, &mut state, options);
        let outside = !state.open;
        if accepted || outside && !options.calendar.need_confirm {
            if options.order && state.dates != state.source {
                state.dates.sort_unstable();
            }
            if *selected != state.dates {
                selected.clone_from(&state.dates);
                response.mark_changed();
            }
        }
        if accepted || outside || escape {
            state.open = false;
            response.surrender_focus();
        }
    }
    ui.data_mut(|data| data.insert_temp(state_id, state));
    response
}

/// Draw the date grid and optionally submit with OK. Clicking outside closes the popup.
fn show_multiple_popup(
    ui: &mut Ui,
    id: Id,
    trigger: &Response,
    state: &mut MultipleDraft,
    options: DateMultipleOptions<'_>,
) -> bool {
    let width = date_month_width(ui);
    let calendar = CalendarOptions {
        locale: options
            .calendar
            .locale
            .resolve(ui)
            .picker_era(options.date.era),
        valid_range: Some((
            options.date.min.unwrap_or(Date::MIN),
            options.date.max.unwrap_or(Date::MAX),
        )),
        disabled_date: options.calendar.disabled_date,
        show_week_numbers: options.calendar.show_week_numbers,
    };
    let frame = temporal_popup_frame(ui, options.date.field);
    let popup = Popup::from_response(trigger)
        .id(id.with("popup"))
        .open_bool(&mut state.open)
        .align(options.calendar.placement)
        .gap(4.0)
        .width(width)
        .frame(egui::Frame::NONE)
        .close_behavior(PopupCloseBehavior::IgnoreClicks)
        .show(|ui| {
            crate::stacking::register(
                ui.ctx(),
                ui.layer_id(),
                Some(trigger.layer_id),
                crate::stacking::PopupType::DatePicker,
            );
            crate::surface::popup_surface(ui, frame, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                if let Some(date) = multiple_picker_panel(
                    ui,
                    id,
                    &mut state.month,
                    &state.dates,
                    options.panel,
                    calendar,
                ) {
                    let count = state.dates.len();
                    state.dates.retain(|value| {
                        !same_picker_period(options.panel, calendar.locale, *value, date)
                    });
                    if state.dates.len() == count {
                        state.dates.push(date);
                    }
                }
                if let Some(footer) = options.calendar.extra_footer {
                    footer(ui);
                }
                options.calendar.need_confirm
                    && confirm_footer(
                        ui,
                        width,
                        calendar.locale.today,
                        None,
                        Some(()),
                        (false, true),
                        (calendar.locale.confirm, "Set dates"),
                        None,
                    )
                    .is_some()
            })
        });
    if let Some(popup) = popup {
        let trigger_rect = ui
            .ctx()
            .layer_transform_to_global(trigger.layer_id)
            .map_or(trigger.rect, |transform| transform * trigger.rect);
        let outside = ui.input(|input| {
            input.pointer.any_click()
                && input.pointer.interact_pos().is_some_and(|point| {
                    !trigger_rect.contains(point) && !popup.response.rect.contains(point)
                })
        });
        state.open &= !outside;
        popup.inner
    } else {
        false
    }
}

/// A position and its formatted text before the field's absolute geometry is known.
struct DateTag {
    /// Index of the represented date, or no index for overflow.
    index: Option<usize>,
    /// Text galley containing the full value.
    text: Arc<Galley>,
    /// Rectangle relative to the trigger origin.
    rect: Rect,
}

/// Results of drawing the multiple-date field.
struct MultipleField {
    /// Trigger and popup anchor.
    response: Response,
    /// Index of the clicked close icon, if any.
    remove: Option<usize>,
    /// Whether the clear-all control was clicked.
    clear: bool,
}

/// Draw date tags and the calendar suffix with independent remove hit targets.
fn multiple_field(
    ui: &mut Ui,
    id: Id,
    placeholder: &str,
    dates: &[Date],
    open: bool,
    enabled: bool,
    options: DateMultipleOptions<'_>,
) -> MultipleField {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let appearance = FieldAppearance::new(
        ui,
        TemporalFieldOptions {
            size: options
                .date
                .field
                .size
                .or((options.size != Size::Middle).then_some(options.size)),
            ..options.date.field
        },
    );
    let height = appearance.height(metrics);
    let tag_height = (height - 8.0).max(12.0);
    let available = ui.available_width().max(80.0);
    let width = appearance.width.unwrap_or(available).clamp(80.0, available);
    let font = metrics.font(appearance.size);
    let color = if enabled { theme.text } else { theme.muted };
    let text = |label| ui.painter().layout_no_wrap(label, font.clone(), color);
    let locale = options
        .calendar
        .locale
        .resolve(ui)
        .picker_era(options.date.era);
    let labels = dates
        .iter()
        .map(|value| {
            let fallback = || panel_label(options.panel, *value, locale);
            let label = if options.panel != DatePanel::Date
                && options.date.format == DatePickerOptions::default().format
            {
                fallback()
            } else {
                locale
                    .era
                    .format_date_or(*value, options.date.format, fallback)
            };
            text(label)
        })
        .collect::<Vec<_>>();
    let suffix_extra = appearance.suffix_width() - 14.0;
    let max_x = (width - 31.0 - suffix_extra).max(4.0);
    let padding = if enabled { 31.0 } else { 16.0 };
    let start = 4.0 + appearance.prefix_width();
    let mut count = match options.max_tag_count {
        DateTagCount::Limit(count) => count.min(dates.len()),
        _ => dates.len(),
    };
    if options.max_tag_count == DateTagCount::Responsive {
        let mut occupied: f32 = labels
            .iter()
            .map(|label| label.size().x + padding + 4.0)
            .sum();
        while count > 0 {
            let summary = if count < dates.len() {
                text(format!("+ {} ...", dates.len() - count)).size().x + 16.0
            } else {
                0.0
            };
            if start + occupied + summary <= max_x {
                break;
            }
            count -= 1;
            occupied -= labels[count].size().x + padding + 4.0;
        }
    }
    let overflow = (count < dates.len()).then(|| text(format!("+ {} ...", dates.len() - count)));
    let mut cursor = pos2(start, 4.0);
    let mut tags = Vec::with_capacity(count + usize::from(overflow.is_some()));
    for (index, text) in labels
        .iter()
        .take(count)
        .cloned()
        .enumerate()
        .map(|(i, g)| (Some(i), g))
        .chain(overflow.map(|galley| (None, galley)))
    {
        let extra = if index.is_some() { padding } else { 16.0 };
        let tag_width = (text.size().x + extra).min((max_x - start).max(0.0));
        if cursor.x + tag_width > max_x && cursor.x > start {
            cursor.x = start;
            cursor.y += tag_height + 4.0;
        }
        tags.push(DateTag {
            index,
            text,
            rect: Rect::from_min_size(cursor, vec2(tag_width, tag_height)),
        });
        cursor.x += tag_width + 4.0;
    }
    let (_, rect) = ui.allocate_space(vec2(width, cursor.y + tag_height + 4.0));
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
        .on_hover_cursor(if enabled {
            CursorIcon::Text
        } else {
            CursorIcon::NotAllowed
        });
    response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, enabled, placeholder));
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_expanded(open));
    let focused = enabled && (open || response.has_focus());
    appearance.paint(ui, rect, enabled, focused);
    appearance.paint_prefix(ui, rect, enabled);
    if tags.is_empty() {
        ui.painter().text(
            pos2(
                rect.left() + 11.0 + appearance.prefix_width(),
                rect.center().y,
            ),
            Align2::LEFT_CENTER,
            placeholder,
            font,
            theme.muted,
        );
    }
    let mut remove = None;
    for tag in tags {
        let tag_rect = tag.rect.translate(rect.min.to_vec2());
        let removable = enabled && tag.index.is_some();
        ui.painter()
            .rect_filled(tag_rect, metrics.radius(Size::Small), theme.hover_fill);
        let label = Rect::from_min_max(
            pos2(tag_rect.left() + 8.0, tag_rect.top()),
            pos2(
                tag_rect.right() - if removable { 17.0 } else { 4.0 },
                tag_rect.bottom(),
            ),
        );
        ui.painter().with_clip_rect(label).galley(
            pos2(label.left(), label.center().y - tag.text.size().y * 0.5),
            tag.text.clone(),
            color,
        );
        if let Some(index) = tag.index.filter(|_| removable) {
            let target = Rect::from_min_max(pos2(label.right(), tag_rect.top()), tag_rect.max);
            let action = ui
                .interact(target, id.with(("remove", dates[index])), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            action.widget_info(|| {
                WidgetInfo::labeled(Role::Button, true, format!("Remove {}", tag.text.text()))
            });
            let color = if action.hovered() || action.has_focus() {
                theme.text
            } else {
                theme.secondary_text()
            };
            paint_date_affix(
                ui,
                "close",
                IconStyle::Outlined,
                target.center(),
                10.0,
                color,
            );
            if action.clicked() {
                remove = Some(index);
            }
        } else if tag.index.is_none() {
            let summary = ui.interact(tag_rect, id.with("overflow"), Sense::hover());
            summary.widget_info(|| WidgetInfo::labeled(Role::Label, enabled, tag.text.text()));
            if summary.hovered() {
                let hidden = labels[count..]
                    .iter()
                    .map(|label| label.text())
                    .collect::<Vec<_>>()
                    .join("\n");
                crate::tooltip(summary, &hidden);
            }
        }
    }
    let suffix = Rect::from_center_size(
        pos2(rect.right() - 18.0 - suffix_extra * 0.5, rect.center().y),
        vec2(24.0 + suffix_extra, height),
    );
    let can_clear = enabled && options.calendar.allow_clear && !dates.is_empty();
    let clear = can_clear.then(|| {
        let action = ui
            .interact(suffix, id.with("clear"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        action.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Clear dates"));
        action
    });
    let clearing = can_clear
        && (ui.rect_contains_pointer(rect) || clear.as_ref().is_some_and(Response::has_focus));
    appearance.paint_suffix(ui, suffix.center(), "calendar", clearing, enabled);
    MultipleField {
        response,
        remove,
        clear: clear.is_some_and(|action| action.clicked()),
    }
}

/// Paint a leading or trailing icon. Example: a ten-point close glyph fits a date tag.
fn paint_date_affix(
    ui: &Ui,
    name: &str,
    style: IconStyle,
    center: egui::Pos2,
    size: f32,
    color: Color32,
) {
    if let Some(icon) = OfficialIcon::find(name, style) {
        icon.paint(
            ui,
            Rect::from_center_size(center, vec2(size, size)),
            IconColors {
                primary: color,
                secondary: Color32::TRANSPARENT,
            },
        );
    }
}
