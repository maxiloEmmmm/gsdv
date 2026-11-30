use chrono::Local;
use egui::{Id, Popup, PopupCloseBehavior, Response, Sense, Stroke, Ui, vec2};

use super::{
    CalendarOptions, Date, DatePickerBehavior, DatePickerOptions, DateRangeEndpoint,
    DateRangeOrder, DateRangeSeparator, DateTime, Time, TimeDraft, TimePickerBehavior,
    TimePickerOptions,
    calendar::{RangeSelection, date_month_width, date_panel, date_panel_range},
    confirm_footer, draw_picker_popup,
    field::temporal_popup_frame,
    format_temporal,
    range::{RangeInput, draw_range_presets},
    temporal_trigger, time_columns, time_panel_width,
};
use crate::{Size, Theme, ThemeMetrics};

/// Reject a particular time on the supplied date.
pub type DateTimeDisabled<'a> = &'a dyn Fn(Date, Time) -> bool;

/// Options shared by both halves of a date and time picker.
#[derive(Clone, Copy)]
pub struct DateTimePickerOptions<'a> {
    /// Calendar constraints and enabled state.
    pub date: DatePickerOptions<'a>,
    /// Calendar labels, additional disabled dates and footer options.
    pub calendar: DatePickerBehavior<'a>,
    /// Time bounds, steps and visible columns.
    pub time: TimePickerOptions<'a>,
    /// Reject time choices based on the selected date.
    pub disabled_time: Option<DateTimeDisabled<'a>>,
    /// Hide time values that are disabled for the selected date.
    pub hide_disabled_options: bool,
    /// Time used when selecting the first date.
    pub default_open_time: Time,
    /// Chrono format shown in the combined field.
    pub format: &'a str,
    /// Report a changed date or clock draft before committing its full timestamp.
    pub on_calendar_change: Option<&'a dyn Fn(Option<DateTime>)>,
    /// Report the timestamp when the user presses OK.
    pub on_ok: Option<&'a dyn Fn(DateTime)>,
    /// Report a changed committed value, including a clear.
    pub on_change: Option<&'a dyn Fn(Option<DateTime>)>,
    /// Report the explicit clear gesture after its value change.
    pub on_clear: Option<&'a dyn Fn()>,
}

impl Default for DateTimePickerOptions<'_> {
    /// Use an ISO date and 24-hour time. A fresh date selection starts at midnight.
    fn default() -> Self {
        Self {
            date: DatePickerOptions::default(),
            calendar: DatePickerBehavior::default(),
            time: TimePickerOptions::default(),
            disabled_time: None,
            hide_disabled_options: false,
            default_open_time: Time::MIN,
            format: "%Y-%m-%d %H:%M:%S",
            on_calendar_change: None,
            on_ok: None,
            on_change: None,
            on_clear: None,
        }
    }
}

/// Date, time and view retained while the confirmed value is being edited.
#[derive(Clone)]
struct Draft {
    /// Last confirmed value supplied by the caller.
    source: Option<DateTime>,
    /// Current visible calendar month.
    month: Date,
    /// Tentative date.
    date: Option<Date>,
    /// Tentative time of day.
    time: TimeDraft,
}

impl Draft {
    /// Restore the field from its confirmed value. Example: a new date opens at the supplied month.
    fn new(source: Option<DateTime>, month: Date, default_time: Time) -> Self {
        Self {
            source,
            month: source.map_or(month, |value| value.date()),
            date: source.map(|value| value.date()),
            time: TimeDraft::from_time(source.map_or(default_time, |value| value.time())),
        }
    }

    /// Read the timestamp picked so far. Example: a missing date keeps the draft empty.
    fn timestamp(&self, show_seconds: bool) -> Option<DateTime> {
        self.date
            .zip(self.time.time(show_seconds))
            .map(|(date, time)| date.and_time(time))
    }
}

/// Choose a date and time in one popup. Example: the caller's value updates after pressing OK.
pub fn date_time_picker(
    ui: &mut Ui,
    id: Id,
    label: &str,
    initial_month: Date,
    selected: &mut Option<DateTime>,
    options: DateTimePickerOptions<'_>,
) -> Response {
    let era = options.calendar.locale.picker_era(options.date.era).era;
    let display = selected.map(|value| era.format_datetime(value, options.format));
    let enabled = options.date.enabled && options.time.enabled;
    let (mut response, clear) = temporal_trigger(
        ui,
        options.date.field,
        display.as_deref().unwrap_or(label),
        display.is_none(),
        "calendar",
        enabled,
        (options.calendar.allow_clear && selected.is_some()).then_some("Clear date and time"),
    );
    let popup_id = id.with("popup");
    if clear {
        *selected = None;
        if let Some(notify) = options.on_calendar_change {
            notify(None);
        }
        if let Some(notify) = options.on_change {
            notify(None);
        }
        if let Some(notify) = options.on_clear {
            notify();
        }
        Popup::close_id(ui.ctx(), popup_id);
        response.mark_changed();
        return response;
    }
    show_date_time_popup(ui, id, response, initial_month, selected, options, None)
}

/// Anchor the combined date and time editor to the supplied field.
pub(super) fn show_date_time_popup(
    ui: &mut Ui,
    id: Id,
    mut response: Response,
    initial_month: Date,
    selected: &mut Option<DateTime>,
    options: DateTimePickerOptions<'_>,
    masked: Option<super::mask::MaskPopup<DateTime>>,
) -> Response {
    let before = *selected;
    let popup_id = id.with("popup");
    let enabled = options.date.enabled && options.time.enabled;
    if !enabled || !ui.is_enabled() {
        Popup::close_id(ui.ctx(), popup_id);
        return response;
    }
    let opening = masked
        .as_ref()
        .map_or_else(|| response.clicked(), |entry| entry.open);
    let preview = masked.and_then(|entry| entry.preview);
    let draft_id = id.with("date-time");
    let reset = || Draft::new(*selected, initial_month, options.default_open_time);
    let mut draft = if opening {
        reset()
    } else {
        ui.data(|data| data.get_temp::<Draft>(draft_id))
            .filter(|draft| draft.source == *selected)
            .unwrap_or_else(reset)
    };
    if let Some(value) = preview
        && ui.data(|data| data.get_temp::<DateTime>(draft_id.with("typed"))) != Some(value)
    {
        draft.month = value.date();
        draft.date = Some(value.date());
        draft.time = TimeDraft::from_time(value.time());
        ui.data_mut(|data| data.insert_temp(draft_id.with("typed"), value));
        if let Some(notify) = options.on_calendar_change {
            notify(Some(value));
        }
    } else if preview.is_none() {
        ui.data_mut(|data| data.remove::<DateTime>(draft_id.with("typed")));
    }
    let width = date_month_width(ui) + time_panel_width(ui, options.time.show_seconds);
    let popup = Popup::menu(&response);
    let popup = if masked.is_some() {
        popup.open_memory(opening.then_some(egui::SetOpenCommand::Bool(true)))
    } else {
        popup
    };
    let frame = temporal_popup_frame(ui, options.date.field);
    popup
        .id(popup_id)
        .align(options.calendar.placement)
        .gap(4.0)
        .width(width)
        .frame(egui::Frame::NONE)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            crate::stacking::register(
                ui.ctx(),
                ui.layer_id(),
                Some(response.layer_id),
                crate::stacking::PopupType::DatePicker,
            );
            crate::surface::popup_surface(ui, frame, |ui| {
                let panel = draw_picker_popup(ui, options.calendar.panel_render, |ui| {
                    draw_date_time_panel(
                        ui,
                        id,
                        &mut draft,
                        options,
                        opening,
                        options.calendar.show_today,
                        "Set date and time",
                        None,
                    )
                });
                if let Some((Some(value), _)) = panel {
                    *selected = Some(value);
                    ui.close();
                }
            })
        });
    ui.data_mut(|data| data.insert_temp(draft_id, draft));
    if before != *selected {
        response.mark_changed();
        if let Some(notify) = options.on_change {
            notify(*selected);
        }
    }
    response
}

/// Draw the date and time columns with a shared confirmation footer. Example: a range hides Now.
fn draw_date_time_panel(
    ui: &mut Ui,
    id: Id,
    draft: &mut Draft,
    options: DateTimePickerOptions<'_>,
    opening: bool,
    show_now: bool,
    confirm_label: &str,
    range: Option<RangeSelection>,
) -> (Option<DateTime>, Option<Date>) {
    let report_single = range.is_none();
    let previous = draft.timestamp(options.time.show_seconds);
    let width = date_month_width(ui) + time_panel_width(ui, options.time.show_seconds);
    let limits = CalendarOptions {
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
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let hovered = ui
        .horizontal_top(|ui| {
            let (chosen, hovered) = ui
                .vertical(|ui| {
                    if let Some(selection) = range {
                        let result = date_panel_range(
                            ui,
                            id.with("date"),
                            &mut draft.month,
                            selection,
                            limits,
                        );
                        return (result.chosen, result.hovered);
                    }
                    (
                        date_panel(ui, id.with("date"), &mut draft.month, draft.date, limits),
                        None,
                    )
                })
                .inner;
            if let Some(date) = chosen {
                draft.date = Some(date);
                draft.time.is_chosen = true;
            }
            let blocked = |time| {
                options
                    .disabled_time
                    .is_some_and(|disabled| disabled(draft.date.unwrap_or(draft.month), time))
            };
            let clock = ui.vertical(|ui| {
                let theme = Theme::current(ui);
                let metrics = ThemeMetrics::current(ui);
                let width = time_panel_width(ui, options.time.show_seconds);
                let (header, _) = ui
                    .allocate_exact_size(vec2(width, metrics.height(Size::Large)), Sense::hover());
                let format = if options.time.show_seconds {
                    "%H:%M:%S"
                } else {
                    "%H:%M"
                };
                if let Some(time) = draft
                    .time
                    .time(options.time.show_seconds)
                    .filter(|_| range.is_none() || draft.date.is_some())
                {
                    let label = format_temporal(time.format(format), || time.to_string());
                    let mut format =
                        egui::text::TextFormat::simple(metrics.font(Size::Middle), theme.text);
                    format.coords.push("wght", 600.0);
                    let mut job = egui::text::LayoutJob::default();
                    job.append(&label, 0.0, format);
                    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                    ui.painter()
                        .galley(header.center() - galley.size() * 0.5, galley, theme.text);
                }
                let (rule, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
                ui.painter().hline(
                    rule.x_range(),
                    rule.center().y,
                    Stroke::new(1.0, theme.hover_fill),
                );
                time_columns(
                    ui,
                    id.with("time"),
                    &mut draft.time,
                    options.time,
                    opening,
                    TimePickerBehavior {
                        disabled_time: options
                            .disabled_time
                            .map(|_| &blocked as super::TimeDisabled<'_>),
                        hide_disabled_options: options.hide_disabled_options,
                        preview_on_hover: false,
                        ..Default::default()
                    },
                    260.0,
                    range.is_some(),
                );
            });
            let theme = Theme::current(ui);
            ui.painter().vline(
                clock.response.rect.left(),
                clock.response.rect.y_range(),
                Stroke::new(1.0, theme.hover_fill),
            );
            hovered
        })
        .inner;
    if let Some(footer) = options.calendar.extra_footer {
        footer(ui);
    }
    let time = draft
        .time
        .time(options.time.show_seconds)
        .filter(|time| options.time.allows(*time));
    let pending = draft
        .date
        .filter(|date| limits.allows(*date))
        .zip(time)
        .filter(|(date, time)| {
            options
                .disabled_time
                .is_none_or(|disabled| !disabled(*date, *time))
        })
        .map(|(date, time)| date.and_time(time));
    if report_single
        && let Some(value) = pending.filter(|value| Some(*value) != previous)
        && let Some(notify) = options.on_calendar_change
    {
        notify(Some(value));
    }
    let now = Local::now().naive_local();
    let now = TimeDraft::from_time(now.time())
        .time(options.time.show_seconds)
        .filter(|time| options.time.allows(*time))
        .filter(|_| limits.allows(now.date()))
        .filter(|time| {
            options
                .disabled_time
                .is_none_or(|disabled| !disabled(now.date(), *time))
        })
        .map(|time| now.date().and_time(time));
    let confirmed = confirm_footer(
        ui,
        width,
        limits.locale.now,
        now,
        pending,
        (show_now, true),
        (limits.locale.confirm, confirm_label),
        report_single.then_some(options.on_ok).flatten(),
    );
    (confirmed, hovered)
}

/// Reject a timestamp using its endpoint index and the opposing draft.
pub type DateTimeRangeDisabled<'a> = &'a dyn Fn(usize, DateTime, Option<DateTime>) -> bool;

/// Options for the shared date and time range panel.
#[derive(Clone, Copy)]
pub struct DateTimeRangeOptions<'a> {
    /// Date and time bounds, display format, and placement.
    pub picker: DateTimePickerOptions<'a>,
    /// Override the time shown for an empty start or end.
    pub default_open_times: Option<[Time; 2]>,
    /// Reject a timestamp based on the active endpoint and the opposing draft.
    pub disabled_time: Option<DateTimeRangeDisabled<'a>>,
}

impl Default for DateTimeRangeOptions<'_> {
    /// Use the ISO date and time format and display a clear action.
    fn default() -> Self {
        let mut picker = DateTimePickerOptions::default();
        picker.calendar.allow_clear = true;
        Self {
            picker,
            default_open_times: None,
            disabled_time: None,
        }
    }
}

/// Values for a date and time range preset.
#[derive(Clone, Copy)]
pub enum DateTimeRangePresetValue<'a> {
    /// Fixed timestamps for both endpoints.
    Dates([Option<DateTime>; 2]),
    /// Resolve timestamps when rendering the preset list.
    Dynamic(&'a dyn Fn() -> [Option<DateTime>; 2]),
}

/// A quick choice in the date and time range popup.
#[derive(Clone, Copy)]
pub struct DateTimeRangePreset<'a> {
    /// Visible and accessible label of the preset.
    pub label: &'a str,
    /// Timestamps submitted by the preset.
    pub value: DateTimeRangePresetValue<'a>,
}

/// Additional range interactions and popup lifecycle.
#[derive(Clone, Copy, Default)]
pub struct DateTimeRangeBehavior<'a> {
    /// Replace the default arrow with content in the separator slot.
    pub separator: Option<DateRangeSeparator<'a>>,
    /// Default panel month for each endpoint, independently of the default clock values.
    pub default_picker_months: [Option<Date>; 2],
    /// Edit both endpoint timestamps by numeric segments.
    pub masked_input: bool,
    /// Block typing while retaining calendar and clock selection.
    pub input_read_only: bool,
    /// Lock endpoints independently. Example: [false, true] fixes the end.
    pub disabled: [bool; 2],
    /// Fast choices displayed alongside the calendar and time columns.
    pub presets: &'a [DateTimeRangePreset<'a>],
    /// Allow the matching endpoint to remain empty after confirming the other field.
    pub allow_empty: [bool; 2],
    /// Ordering applied on commit. Preserve accepts crossed timestamps in field order.
    pub order: DateRangeOrder,
    /// Explicit popup visibility. Example: Some(true) opens the panel on the first frame.
    pub open: Option<bool>,
    /// Report a user request to open or close the panel.
    pub on_open_change: Option<&'a dyn Fn(bool)>,
    /// Report the updated timestamp draft and the endpoint edited.
    pub on_calendar_change: Option<&'a dyn Fn([Option<DateTime>; 2], DateRangeEndpoint)>,
    /// Report the provisional range when the user presses OK for either endpoint.
    pub on_ok: Option<&'a dyn Fn([Option<DateTime>; 2])>,
    /// Report the committed endpoints or the values retained after clearing.
    pub on_change: Option<&'a dyn Fn([Option<DateTime>; 2])>,
    /// Report an explicit click on the range's clear action.
    pub on_clear: Option<&'a dyn Fn()>,
}

/// Store both endpoint edits until the range can be submitted.
#[derive(Clone)]
struct DateTimeRangeDraft {
    /// Whether the common popup is open.
    open: bool,
    /// Index of the active input.
    active: usize,
    /// Focus the current time values when switching to the other endpoint.
    realign_time: bool,
    /// Controlled values captured at the start of the edit.
    source: [Option<DateTime>; 2],
    /// Independent calendar and time drafts for both fields.
    endpoints: [Draft; 2],
    /// Values the user has explicitly confirmed in this session.
    confirmed: [Option<DateTime>; 2],
    /// Whole-range preview from a hovered preset.
    hovered_preset: Option<[Option<DateTime>; 2]>,
    /// Calendar day temporarily shown while the pointer is over an enabled cell.
    hovered_date: Option<Date>,
}

impl DateTimeRangeDraft {
    /// Start the edit from the controlled endpoints. Empty fields borrow the opposing month.
    fn new(source: [Option<DateTime>; 2], month: Date, options: DateTimeRangeOptions<'_>) -> Self {
        let defaults = options
            .default_open_times
            .unwrap_or([options.picker.default_open_time; 2]);
        Self {
            open: false,
            active: 0,
            realign_time: false,
            source,
            endpoints: [0, 1].map(|index| {
                let mut draft = Draft::new(
                    source[index],
                    source[1 - index].map_or(month, |value| value.date()),
                    defaults[index],
                );
                draft.time.is_chosen = source[index].is_some();
                draft
            }),
            confirmed: [None; 2],
            hovered_preset: None,
            hovered_date: None,
        }
    }

    /// Show the provisional date and time in each input once its day has been selected.
    fn values(&self, show_seconds: bool) -> [Option<DateTime>; 2] {
        self.endpoints
            .each_ref()
            .map(|draft| draft.timestamp(show_seconds))
    }
}

/// Pick both endpoints with independent confirmations. The first OK advances to the other field.
pub fn date_time_range_picker(
    ui: &mut Ui,
    id: Id,
    labels: [&str; 2],
    initial_month: Date,
    selected: &mut [Option<DateTime>; 2],
    options: DateTimeRangeOptions<'_>,
) -> Response {
    date_time_range_picker_configured(
        ui,
        id,
        labels,
        initial_month,
        selected,
        options,
        DateTimeRangeBehavior::default(),
    )
}

/// Pick a range with quick choices. Example: a review window is submitted with one click.
pub fn date_time_range_picker_configured(
    ui: &mut Ui,
    id: Id,
    labels: [&str; 2],
    initial_month: Date,
    selected: &mut [Option<DateTime>; 2],
    options: DateTimeRangeOptions<'_>,
    behavior: DateTimeRangeBehavior<'_>,
) -> Response {
    let before = *selected;
    let picker = options.picker;
    let enabled = picker.date.enabled && picker.time.enabled && ui.is_enabled();
    let text_input = behavior.masked_input || behavior.input_read_only;
    let era = picker.calendar.locale.picker_era(picker.date.era).era;
    let example = era.format_datetime(initial_month.and_time(Time::MIN), picker.format);
    let font = ThemeMetrics::current(ui).font(Size::Middle);
    // rc-picker reserves two extra characters per input. The date-only width already includes
    // that reserve and the separator. A 19-character timestamp adds 132 points at 14-point text.
    let additional_characters = example.chars().count().saturating_sub(10) as f32;
    let nominal_width = 264.0 + additional_characters * font.size * (22.0 / 21.0);
    let label_width = ui
        .painter()
        .layout_no_wrap(example, font, Theme::current(ui).text)
        .size()
        .x;
    let width = nominal_width.round().max(label_width * 2.0 + 86.0);
    let input = RangeInput::with_disabled(
        ui,
        id,
        enabled,
        width,
        picker.date.field,
        behavior.disabled,
        behavior.separator,
    );
    let enabled = input.endpoint_enabled.contains(&true);
    let state_id = id.with("date-time-range");
    let reset = || DateTimeRangeDraft::new(*selected, initial_month, options);
    let previous = ui.data(|data| data.get_temp::<DateTimeRangeDraft>(state_id));
    let previous_endpoint = previous.as_ref().map_or(0, |state| state.active);
    let mut state = previous
        .filter(|state| state.open && state.source == *selected)
        .unwrap_or_else(reset);
    if enabled && !input.endpoint_enabled[state.active] {
        state = reset();
        state.active = usize::from(!input.endpoint_enabled[0]);
    }
    let mut opening = std::mem::take(&mut state.realign_time);
    let was_visible = state.open;
    let original_active = state.active;
    if let Some(open) = behavior.open {
        opening |= enabled && open && !state.open;
        state.open = enabled && open;
        if input.endpoint_enabled[previous_endpoint] {
            state.active = previous_endpoint;
        }
    }
    let was_open = state.open;
    let mut requested = state.open;
    if let Some(active) = input.activated_or_focused(text_input, state.open.then_some(state.active))
    {
        opening |= !state.open || state.active != active;
        requested = true;
        state.active = active;
        state.hovered_date = None;
    }
    let escape = was_open && ui.input(|input| input.key_pressed(egui::Key::Escape));
    if escape || !enabled {
        requested = false;
        input.endpoints[state.active].surrender_focus();
    }
    state.open = enabled && behavior.open.unwrap_or(requested);
    if state.open
        && (!was_visible || state.active != original_active)
        && let Some(month) = behavior.default_picker_months[state.active]
    {
        state.endpoints[state.active].month = month;
    }
    let values = if state.open {
        state.values(picker.time.show_seconds)
    } else {
        *selected
    };
    let clearable = picker.calendar.allow_clear && input.has_clear(values);
    let mut cleared = false;
    if input.clear(ui, clearable, "Clear date and time range") {
        input.clear_values(selected);
        report_datetime_range_draft(behavior, values, *selected);
        requested = false;
        cleared = true;
        input.endpoints[state.active].surrender_focus();
    }
    if escape || cleared {
        let active = state.active;
        state = DateTimeRangeDraft::new(*selected, initial_month, options);
        state.active = active;
        state.open = enabled && behavior.open.unwrap_or(requested);
        if let Some(month) = behavior.default_picker_months[active] {
            state.endpoints[active].month = month;
        }
        opening = state.open;
        ui.ctx().request_repaint();
    }
    let mut masked = None;
    if state.open && behavior.masked_input && !behavior.input_read_only && !escape && !cleared {
        let active = state.active;
        let values = state.values(picker.time.show_seconds);
        let other = state.confirmed[1 - active].or(values[1 - active]);
        let fallback = if picker.time.show_seconds {
            "%Y-%m-%d %H:%M:%S"
        } else {
            "%Y-%m-%d %H:%M"
        };
        masked = input.edit_mask(
            ui,
            active,
            values[active],
            picker.format,
            fallback,
            era,
            |value: DateTime| {
                let date = value.date();
                picker.date.min.is_none_or(|min| date >= min)
                    && picker.date.max.is_none_or(|max| date <= max)
                    && picker
                        .calendar
                        .disabled_date
                        .is_none_or(|disabled| !disabled(date))
                    && picker.time.allows(value.time())
                    && !date_time_range_disabled(value, active, other, options, behavior)
            },
        );
        if let Some(edit) = &masked {
            if let Some(value) = edit.preview {
                let before_edit = state.values(picker.time.show_seconds);
                let draft = &mut state.endpoints[active];
                draft.month = value.date();
                draft.date = Some(value.date());
                draft.time = TimeDraft::from_time(value.time());
                state.confirmed[active] = None;
                report_datetime_range_draft(
                    behavior,
                    before_edit,
                    state.values(picker.time.show_seconds),
                );
                opening = true;
            }
            if let Some(value) = edit.submitted {
                accept_date_time(ui, &input, &mut state, selected, options, behavior, value);
                requested = state.open;
                masked = None;
            }
        }
    }
    let format =
        |value: Option<DateTime>| value.map(|value| era.format_datetime(value, picker.format));
    let display = if state.open {
        state.values(picker.time.show_seconds)
    } else {
        *selected
    }
    .map(format);
    let preview = state
        .open
        .then(|| {
            if let Some(preset) = state.hovered_preset {
                return [0, 1].map(|index| {
                    Some(format(preset[index]).unwrap_or_else(|| labels[index].to_owned()))
                });
            }
            let active = state.active;
            let mut preview = [None, None];
            preview[active] = format(
                state
                    .hovered_date
                    .zip(state.endpoints[active].time.time(picker.time.show_seconds))
                    .map(|(date, time)| date.and_time(time)),
            );
            preview
        })
        .unwrap_or_default();
    input.paint_with_clear(
        ui,
        labels,
        &display,
        state.open,
        state.active,
        [preview[0].as_deref(), preview[1].as_deref()],
        "calendar",
        clearable,
        text_input,
        behavior.input_read_only,
        masked.as_ref().map(|edit| &edit.display),
        behavior.separator,
    );
    if state.open {
        show_date_time_range(
            ui, id, &input, &mut state, selected, options, behavior, opening,
        );
        if !escape && !cleared {
            let tab = ui.input(|input| input.key_pressed(egui::Key::Tab));
            if tab && submit_open_endpoint(&state, selected, options, behavior) {
                state.open = false;
                input.endpoints[state.active].surrender_focus();
            }
            requested = state.open;
        }
    }
    if before != *selected
        && let Some(notify) = behavior.on_change
    {
        notify(*selected);
    }
    if let Some(on_open_change) = behavior.on_open_change
        && requested != was_open
    {
        on_open_change(requested);
    }
    if cleared && let Some(notify) = behavior.on_clear {
        notify();
    }
    if enabled && behavior.open == Some(true) && !state.open {
        let active = state.active;
        state = DateTimeRangeDraft::new(*selected, initial_month, options);
        state.active = active;
        state.realign_time = true;
        ui.ctx().request_repaint();
    }
    ui.data_mut(|data| data.insert_temp(state_id, state));
    input.response(before != *selected)
}

/// Draw one shared calendar and time panel. Example: confirming the start changes the active endpoint.
fn show_date_time_range(
    ui: &mut Ui,
    id: Id,
    input: &RangeInput,
    state: &mut DateTimeRangeDraft,
    selected: &mut [Option<DateTime>; 2],
    options: DateTimeRangeOptions<'_>,
    behavior: DateTimeRangeBehavior<'_>,
    opening: bool,
) {
    let active = state.active;
    let other = state.confirmed[1 - active].or(state.source[1 - active]);
    let mut picker = options.picker;
    if let Some(locked_date) = other
        .filter(|_| behavior.disabled[1 - active])
        .map(|value| value.date())
    {
        if active == 0 {
            picker.date.max = Some(
                picker
                    .date
                    .max
                    .map_or(locked_date, |max| max.min(locked_date)),
            );
        } else {
            picker.date.min = Some(
                picker
                    .date
                    .min
                    .map_or(locked_date, |min| min.max(locked_date)),
            );
        }
    }
    let disabled = |date: Date, time| {
        date_time_range_disabled(date.and_time(time), active, other, options, behavior)
    };
    let values = state.values(picker.time.show_seconds);
    let selection = RangeSelection {
        endpoints: state
            .hovered_preset
            .unwrap_or(values)
            .map(|value| value.map(|value| value.date())),
        hovered_date: state
            .hovered_date
            .filter(|_| state.hovered_preset.is_none()),
        active,
        short_labels: true,
    };
    let theme = Theme::current(ui);
    let font = ThemeMetrics::current(ui).font(Size::Middle);
    let preset_width = behavior
        .presets
        .iter()
        .map(|preset| {
            ui.painter()
                .layout_no_wrap(preset.label.to_owned(), font.clone(), theme.text)
                .size()
                .x
                + 32.0
        })
        .reduce(f32::max)
        .map_or(0.0, |width| width.clamp(120.0, 200.0));
    let frame = temporal_popup_frame(ui, picker.date.field);
    let Some(popup) = Popup::from_response(&input.endpoints[active])
        .id(id.with("popup"))
        .anchor(input.global_rect(ui))
        .align(picker.calendar.placement)
        .open_bool(&mut state.open)
        .close_behavior(PopupCloseBehavior::IgnoreClicks)
        .gap(14.0)
        .width(preset_width + date_month_width(ui) + time_panel_width(ui, picker.time.show_seconds))
        .frame(egui::Frame::NONE)
        .show(|ui| {
            crate::stacking::register(
                ui.ctx(),
                ui.layer_id(),
                Some(input.endpoints[active].layer_id),
                crate::stacking::PopupType::DatePicker,
            );
            crate::surface::popup_surface(ui, frame, |ui| {
                draw_picker_popup(ui, picker.calendar.panel_render, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    ui.horizontal_top(|ui| {
                        let presets = (preset_width > 0.0).then(|| {
                            let rows = behavior.presets.iter().map(|preset| {
                                let values = match preset.value {
                                    DateTimeRangePresetValue::Dates(values) => values,
                                    DateTimeRangePresetValue::Dynamic(resolve) => resolve(),
                                };
                                let values = [0, 1].map(|index| {
                                    if behavior.disabled[index] {
                                        state.source[index]
                                    } else {
                                        values[index]
                                    }
                                });
                                (
                                    preset.label,
                                    valid_date_time_range(values, options, behavior),
                                )
                            });
                            draw_range_presets(
                                ui,
                                id.with("presets"),
                                preset_width,
                                352.0,
                                true,
                                rows,
                            )
                        });
                        let (confirmed, hovered) = ui
                            .vertical(|ui| {
                                draw_date_time_panel(
                                    ui,
                                    id.with(active),
                                    &mut state.endpoints[active],
                                    DateTimePickerOptions {
                                        disabled_time: Some(&disabled),
                                        ..picker
                                    },
                                    opening,
                                    false,
                                    ["Set start date and time", "Set end date and time"][active],
                                    Some(selection),
                                )
                            })
                            .inner;
                        (presets, confirmed, hovered)
                    })
                    .inner
                })
            })
        })
    else {
        return;
    };
    let next_values = state.values(picker.time.show_seconds);
    if next_values[active] != values[active] {
        state.confirmed[active] = None;
        report_datetime_range_draft(behavior, values, next_values);
    }
    let Some((presets, confirmed, hovered)) = popup.inner else {
        if input.clicked_outside(ui, &popup.response) || popup.response.should_close() {
            state.open = false;
        }
        return;
    };
    if state.hovered_date != hovered {
        state.hovered_date = hovered;
        ui.ctx().request_repaint();
    }
    if let Some(presets) = presets {
        if state.hovered_preset != presets.hovered {
            state.hovered_preset = presets.hovered;
            ui.ctx().request_repaint();
        }
        if let Some(range) = presets.chosen {
            report_datetime_range_draft(behavior, next_values, range);
            *selected = range;
            state.open = false;
        }
    }
    if let Some(value) = confirmed {
        if let Some(notify) = behavior.on_ok {
            let mut confirmed_values = next_values;
            confirmed_values[active] = Some(value);
            notify(confirmed_values);
        }
        accept_date_time(ui, input, state, selected, options, behavior, value);
    }
    if input.clicked_outside(ui, &popup.response) {
        submit_open_endpoint(state, selected, options, behavior);
        state.open = false;
    }
    if state.open {
        input.paint_arrow(ui, state.active, &popup.response);
    } else {
        input.endpoints[state.active].surrender_focus();
    }
}

/// Report the first changed endpoint. Example: clearing both timestamps reports Start once.
fn report_datetime_range_draft(
    behavior: DateTimeRangeBehavior<'_>,
    previous: [Option<DateTime>; 2],
    next: [Option<DateTime>; 2],
) {
    if previous != next
        && let Some(notify) = behavior.on_calendar_change
    {
        let endpoint = if previous[0] != next[0] {
            DateRangeEndpoint::Start
        } else {
            DateRangeEndpoint::End
        };
        notify(next, endpoint);
    }
}

/// Apply timestamp constraints shared by text input and the clock panel.
fn date_time_range_disabled(
    candidate: DateTime,
    active: usize,
    other: Option<DateTime>,
    options: DateTimeRangeOptions<'_>,
    behavior: DateTimeRangeBehavior<'_>,
) -> bool {
    let locked = behavior.disabled[1 - active];
    let reversed_time = other.is_some_and(|value| {
        // A disabled endpoint bounds the calendar day. Ant Design still allows either clock time
        // on that day while keeping the locked timestamp in its original field.
        if locked {
            if active == 0 {
                candidate.date() > value.date()
            } else {
                candidate.date() < value.date()
            }
        } else {
            behavior.order != DateRangeOrder::Preserve
                && (value.date() == candidate.date()
                    || behavior.order == DateRangeOrder::Constrained)
                && if active == 0 {
                    candidate > value
                } else {
                    candidate < value
                }
        }
    });
    reversed_time
        || options
            .picker
            .disabled_time
            .is_some_and(|disabled| disabled(candidate.date(), candidate.time()))
        || options
            .disabled_time
            .is_some_and(|disabled| disabled(active, candidate, other))
}

/// Confirm a timestamp from the text input or panel, then submit the pair or advance.
fn accept_date_time(
    ui: &Ui,
    input: &RangeInput,
    state: &mut DateTimeRangeDraft,
    selected: &mut [Option<DateTime>; 2],
    options: DateTimeRangeOptions<'_>,
    behavior: DateTimeRangeBehavior<'_>,
    value: DateTime,
) {
    let active = state.active;
    state.confirmed[active] = Some(value);
    if behavior.disabled[1 - active] || state.confirmed.iter().all(Option::is_some) {
        let values = [0, 1].map(|index| {
            if behavior.disabled[index] {
                state.source[index]
            } else {
                state.confirmed[index]
            }
        });
        if let Some(range) = valid_date_time_range(values, options, behavior) {
            *selected = range;
            state.open = false;
            input.endpoints[active].surrender_focus();
        }
    } else {
        state.active = 1 - active;
        state.realign_time = true;
        if let Some(month) = behavior.default_picker_months[state.active] {
            state.endpoints[state.active].month = month;
        } else if state.endpoints[state.active].date.is_none() {
            state.endpoints[state.active].month = value.date();
        }
        input.endpoints[state.active].request_focus();
        ui.ctx().request_repaint();
    }
}

/// Validate and normalize a complete range before submitting a preset.
fn valid_date_time_range(
    mut values: [Option<DateTime>; 2],
    options: DateTimeRangeOptions<'_>,
    behavior: DateTimeRangeBehavior<'_>,
) -> Option<[Option<DateTime>; 2]> {
    if let [Some(start), Some(end)] = values
        && start > end
    {
        if behavior.disabled.contains(&true) {
            if start.date() != end.date() {
                return None;
            }
        } else {
            match behavior.order {
                DateRangeOrder::AutoSort => values.swap(0, 1),
                DateRangeOrder::Constrained => return None,
                DateRangeOrder::Preserve => {}
            }
        }
    }
    let picker = options.picker;
    for (index, value) in values.into_iter().enumerate() {
        let Some(value) = value else {
            if behavior.allow_empty[index] {
                continue;
            }
            return None;
        };
        if behavior.disabled[index] {
            continue;
        }
        let date = value.date();
        let time = value.time();
        if picker.date.min.is_some_and(|min| date < min)
            || picker.date.max.is_some_and(|max| date > max)
            || picker
                .calendar
                .disabled_date
                .is_some_and(|disabled| disabled(date))
            || !picker.time.allows(time)
            || picker
                .disabled_time
                .is_some_and(|disabled| disabled(date, time))
            || options
                .disabled_time
                .is_some_and(|disabled| disabled(index, value, values[1 - index]))
        {
            return None;
        }
    }
    Some(values)
}

/// Submit the confirmed endpoint when its permitted empty partner is left blank.
fn submit_open_endpoint(
    state: &DateTimeRangeDraft,
    selected: &mut [Option<DateTime>; 2],
    options: DateTimeRangeOptions<'_>,
    behavior: DateTimeRangeBehavior<'_>,
) -> bool {
    let empty = state.active;
    if !behavior.allow_empty[empty]
        || state.endpoints[empty].date.is_some()
        || state.confirmed[1 - empty].is_none()
    {
        return false;
    }
    let Some(range) = valid_date_time_range(state.confirmed, options, behavior) else {
        return false;
    };
    *selected = range;
    true
}
