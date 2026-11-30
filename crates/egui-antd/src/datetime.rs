use std::fmt;

use chrono::{Local, Timelike};
use egui::{
    Align, Align2, CursorIcon, Id, Key, Layout, Popup, Rect, Response, Role, Sense, Stroke,
    StrokeKind, Ui, WidgetInfo, pos2, vec2,
};

use crate::{
    Button, ButtonVariant, IconStyle, Input, InputStatus, OfficialIcon, Size, TextKind, Theme,
    ThemeMetrics, paint_text, selection::picker_scroll, typography,
};

pub use chrono::{NaiveDate as Date, NaiveDateTime as DateTime, NaiveTime as Time};

mod calendar;
mod date_time;
mod era;
mod field;
mod mask;
mod multiple;
mod range;

pub use calendar::{
    CalendarCell, CalendarCellInfo, CalendarHeader, CalendarLocale, CalendarMode, CalendarOptions,
    CalendarPresentation, CalendarSelectSource, CalendarTokens, DateCellInfo, DateCellMode,
    DateCellRender, DatePanel, DatePanelMode, DatePanelPickerOptions, DateRangeEndpoint,
    calendar_configured, calendar_with, date_picker_panel, date_picker_panel_configured,
};
use calendar::{choose_day, today_footer};
pub use date_time::{
    DateTimeDisabled, DateTimePickerOptions, DateTimeRangeBehavior, DateTimeRangeDisabled,
    DateTimeRangeOptions, DateTimeRangePreset, DateTimeRangePresetValue, date_time_picker,
    date_time_range_picker, date_time_range_picker_configured,
};
pub use era::DateEra;
pub use field::TemporalFieldOptions;
use field::{
    FieldAppearance, paint_temporal_trigger, temporal_popup_frame, temporal_trigger, time_trigger,
};
pub use mask::{date_picker_masked, date_time_picker_masked};
pub use multiple::{DateMultipleOptions, DateTagCount, date_picker_multiple};

/// Formatting and selection limits for a day picker.
#[derive(Clone, Copy, Debug)]
pub struct DatePickerOptions<'a> {
    /// Visual overrides for the field.
    pub field: TemporalFieldOptions,
    /// Chrono strftime format for selected dates. Invalid formats fall back to ISO dates.
    pub format: &'a str,
    /// Year numbering in the field and popup. Buddhist Era uses full-year formats such as %Y-%m-%d.
    pub era: DateEra,
    /// Earliest selectable date, inclusive.
    pub min: Option<Date>,
    /// Latest selectable date, inclusive.
    pub max: Option<Date>,
    /// Whether the picker can open.
    pub enabled: bool,
}

impl Default for DatePickerOptions<'_> {
    /// Use an enabled ISO date picker with unrestricted dates.
    fn default() -> Self {
        Self {
            field: TemporalFieldOptions::default(),
            format: "%Y-%m-%d",
            era: DateEra::Gregorian,
            min: None,
            max: None,
            enabled: true,
        }
    }
}

/// Display a month and select a day. Example: `calendar(ui, id, &mut month, &mut selected)`.
pub fn calendar(ui: &mut Ui, id: Id, month: &mut Date, selected: &mut Option<Date>) -> bool {
    let Some(date) = choose_day(ui, id, month, *selected, DatePickerOptions::default()) else {
        return false;
    };
    let changed = *selected != Some(date);
    *selected = Some(date);
    changed
}

/// Month navigation uses the same official chevrons as the web panel.
fn month_navigation(ui: &mut Ui, label: &str, glyph: &str, enabled: bool) -> Response {
    let button = OfficialIcon::find(glyph, IconStyle::Outlined)
        .map_or_else(|| Button::new(label), |icon| Button::icon_only(label, icon));
    ui.add(
        button
            .size(Size::Small)
            .variant(ButtonVariant::Text)
            .enabled(enabled),
    )
}

/// Open a calendar popup. Example: `date_picker(ui, id, "Due date", month, &mut date)`.
pub fn date_picker(
    ui: &mut Ui,
    id: Id,
    label: &str,
    initial_month: Date,
    selected: &mut Option<Date>,
) -> Response {
    date_picker_with(
        ui,
        id,
        label,
        initial_month,
        selected,
        DatePickerOptions::default(),
    )
}

/// Open a calendar popup with a date display format and inclusive limits.
pub fn date_picker_with(
    ui: &mut Ui,
    id: Id,
    label: &str,
    initial_month: Date,
    selected: &mut Option<Date>,
    options: DatePickerOptions<'_>,
) -> Response {
    date_picker_configured(
        ui,
        id,
        label,
        initial_month,
        selected,
        options,
        DatePickerBehavior::default(),
    )
}

/// Draw supplemental content below the calendar grid.
pub type DatePickerFooter<'a> = &'a dyn Fn(&mut Ui);

/// Draw a replacement day panel. Example: pick a date with a slider and return it on Apply.
pub type DatePickerDayPanel<'a> = &'a dyn Fn(&mut Ui, Date, Option<Date>) -> Option<Date>;

/// Wrap the original popup content. Example: add a heading and then call the panel once.
pub type DatePickerPanelRenderer<'a> = &'a dyn Fn(&mut Ui, &mut dyn FnMut(&mut Ui));

/// Place a stateful picker panel inside an optional caller layout. The draw action runs at most once.
fn draw_picker_popup<R>(
    ui: &mut Ui,
    wrapper: Option<DatePickerPanelRenderer<'_>>,
    draw: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let Some(wrapper) = wrapper else {
        return Some(draw(ui));
    };
    let mut draw = Some(draw);
    let mut result = None;
    wrapper(ui, &mut |ui| {
        if let Some(draw) = draw.take() {
            result = Some(draw(ui));
        }
    });
    result
}

/// Report a panel navigation request. Example: from November to December in Day mode.
pub type DatePanelChange<'a> = &'a dyn Fn(Date, DatePanelMode);

/// Report a navigation request for a range endpoint. Example: move the end field to December.
pub type DateRangePanelChange<'a> = &'a dyn Fn(DateRangeEndpoint, Date, DatePanelMode);

/// Value for a single-date shortcut.
#[derive(Clone, Copy)]
pub enum DatePresetValue<'a> {
    /// A fixed date. Example: the last day of a release.
    Date(Date),
    /// Resolve the date when the shortcut is hovered or clicked. Example: return yesterday.
    Dynamic(&'a dyn Fn() -> Date),
}

impl DatePresetValue<'_> {
    /// Resolve a shortcut at the time of interaction. Example: Yesterday returns the prior date.
    fn resolve(self) -> Date {
        match self {
            Self::Date(date) => date,
            Self::Dynamic(resolve) => resolve(),
        }
    }
}

/// An action in the DatePicker preset column.
#[derive(Clone, Copy)]
pub struct DatePreset<'a> {
    /// Visible title of the action. Example: Last Week.
    pub label: &'a str,
    /// Date submitted when the action is activated.
    pub value: DatePresetValue<'a>,
}

/// Additional DatePicker presentation and confirmation controls.
#[derive(Clone, Copy)]
pub struct DatePickerBehavior<'a> {
    /// Override whether the popup is open. Example: Some(true) opens it from another control.
    pub open: Option<bool>,
    /// Report requests caused by activation, dismissal, clearing or committing a date.
    pub on_open_change: Option<&'a dyn Fn(bool)>,
    /// Report a day selected in the calendar, including unconfirmed drafts.
    pub on_calendar_change: Option<&'a dyn Fn(Date)>,
    /// Report a change to the committed date.
    pub on_change: Option<&'a dyn Fn(Option<Date>)>,
    /// Report an explicit activation of the clear action.
    pub on_clear: Option<&'a dyn Fn()>,
    /// Report the date submitted by the confirmation button.
    pub on_ok: Option<&'a dyn Fn(Date)>,
    /// Block dates in addition to the inclusive minimum and maximum.
    pub disabled_date: Option<&'a dyn Fn(Date) -> bool>,
    /// Date and weekday labels used in the popup. Defaults to the provider language.
    pub locale: CalendarLocale<'a>,
    /// Require OK before applying a day picked in the calendar.
    pub need_confirm: bool,
    /// Show a shortcut for today's date.
    pub show_today: bool,
    /// Show a clear action when a date has been chosen.
    pub allow_clear: bool,
    /// Add week numbers to the month grid.
    pub show_week_numbers: bool,
    /// Preferred alignment relative to the trigger.
    pub placement: egui::RectAlign,
    /// Optional custom content below the calendar grid.
    pub extra_footer: Option<DatePickerFooter<'a>>,
    /// Replace the default label inside a picker cell.
    pub cell_render: Option<DateCellRender<'a>>,
    /// Replace the day panel with custom controls that return a proposed date.
    pub day_panel: Option<DatePickerDayPanel<'a>>,
    /// Wrap the original popup including presets, calendar and footer.
    pub panel_render: Option<DatePickerPanelRenderer<'a>>,
    /// Controlled date used to anchor the visible panel.
    pub picker_value: Option<Date>,
    /// Controlled navigation mode. Example: keep Month visible while choosing a month.
    pub mode: Option<DatePanelMode>,
    /// Report requested view changes separately from selected date changes.
    pub on_panel_change: Option<DatePanelChange<'a>>,
    /// Quick choices shown beside the calendar, in the supplied order.
    pub presets: &'a [DatePreset<'a>],
    /// Temporarily display a hovered preset in the field until the pointer leaves it.
    pub preview_presets: bool,
}

impl Default for DatePickerBehavior<'_> {
    /// Inherit the day panel language and show a Today shortcut with immediate selection.
    fn default() -> Self {
        Self {
            open: None,
            on_open_change: None,
            on_calendar_change: None,
            on_change: None,
            on_clear: None,
            on_ok: None,
            disabled_date: None,
            locale: CalendarLocale::INHERIT,
            need_confirm: false,
            show_today: true,
            allow_clear: false,
            show_week_numbers: false,
            placement: egui::RectAlign::BOTTOM_START,
            extra_footer: None,
            cell_render: None,
            day_panel: None,
            panel_render: None,
            picker_value: None,
            mode: None,
            on_panel_change: None,
            presets: &[],
            preview_presets: true,
        }
    }
}

/// Open a DatePicker with caller-chosen behavior. Example: require OK and block weekends.
pub fn date_picker_configured(
    ui: &mut Ui,
    id: Id,
    label: &str,
    initial_month: Date,
    selected: &mut Option<Date>,
    options: DatePickerOptions<'_>,
    behavior: DatePickerBehavior<'_>,
) -> Response {
    let locale = behavior.locale.resolve(ui).picker_era(options.era);
    let era = locale.era;
    let preview = date_preset_preview(ui, id, options, behavior);
    let display = preview
        .or(*selected)
        .map(|value| era.format_date(value, options.format));
    let (mut response, cleared) = paint_temporal_trigger(
        ui,
        options.field,
        display.as_deref().unwrap_or(label),
        preview.is_some() || display.is_none(),
        "calendar",
        options.enabled,
        (behavior.allow_clear && selected.is_some()).then_some(locale.clear),
        None,
        !behavior.presets.is_empty() && date_popup_visible(ui, id, behavior),
    );
    if cleared {
        *selected = None;
        if let Some(notify) = behavior.on_change {
            notify(None);
        }
        if date_popup_visible(ui, id, behavior)
            && let Some(notify) = behavior.on_open_change
        {
            notify(false);
        }
        Popup::close_id(ui.ctx(), id.with("popup"));
        if let Some(notify) = behavior.on_clear {
            notify();
        }
        response.mark_changed();
        return response;
    }
    show_date_popup(
        ui,
        id,
        response,
        initial_month,
        selected,
        options,
        behavior,
        None,
    )
}

/// Attach a date panel to an existing trigger. Example: show it from a Dropdown's Customize action.
pub fn date_picker_on(
    ui: &mut Ui,
    id: Id,
    trigger: &Response,
    initial_month: Date,
    selected: &mut Option<Date>,
    options: DatePickerOptions<'_>,
    behavior: DatePickerBehavior<'_>,
) -> Response {
    show_date_popup(
        ui,
        id,
        trigger.clone(),
        initial_month,
        selected,
        options,
        behavior,
        None,
    )
}

/// Resolve the current popup visibility. Example: Some(false) overrides an already shown popup.
fn date_popup_visible(ui: &Ui, id: Id, behavior: DatePickerBehavior<'_>) -> bool {
    behavior
        .open
        .unwrap_or_else(|| Popup::is_id_open(ui.ctx(), id.with("popup")))
}

/// Dates retained between draws of a confirmation popup.
#[derive(Clone, Default)]
struct PendingDate {
    /// Last controlled value seen before the user edits.
    original: Option<Date>,
    /// Tentative selection in the calendar panel.
    draft: Option<Date>,
    /// Panel being used to navigate to a day.
    navigation: calendar::DateNavigation,
    /// Index and resolved date shown until the pointer leaves a preset.
    hovered_preset: Option<(usize, Date)>,
}

/// Read the active preset preview without mutating the picked date. Example: hovering Last Week displays its date.
fn date_preset_preview(
    ui: &Ui,
    id: Id,
    options: DatePickerOptions<'_>,
    behavior: DatePickerBehavior<'_>,
) -> Option<Date> {
    if !options.enabled || !behavior.preview_presets || !date_popup_visible(ui, id, behavior) {
        return None;
    }
    ui.data(|data| data.get_temp::<PendingDate>(id.with("pending-date")))
        .and_then(|pending| pending.hovered_preset)
        .filter(|(index, _)| *index < behavior.presets.len())
        .map(|(_, date)| date)
}

/// Open the calendar anchored to its trigger and apply a selected day.
fn show_date_popup(
    ui: &mut Ui,
    id: Id,
    mut response: Response,
    initial_month: Date,
    selected: &mut Option<Date>,
    options: DatePickerOptions<'_>,
    behavior: DatePickerBehavior<'_>,
    masked: Option<mask::MaskPopup<Date>>,
) -> Response {
    let state_id = id.with("month");
    let pending_id = id.with("pending-date");
    let visible_id = id.with("date-visible");
    let popup_id = id.with("popup");
    let enabled = options.enabled && ui.is_enabled();
    let was_open = ui
        .data(|data| data.get_temp::<bool>(visible_id))
        .unwrap_or_default();
    let mut pending = ui
        .data(|data| data.get_temp::<PendingDate>(pending_id))
        .unwrap_or_default();
    let mut month = ui
        .data(|data| data.get_temp::<Date>(state_id))
        .unwrap_or(selected.unwrap_or(initial_month));
    let activate = masked
        .as_ref()
        .map_or_else(|| response.clicked(), |entry| entry.open);
    let opening = enabled
        && (activate && behavior.open.is_none() || behavior.open == Some(true) && !was_open);
    let preview = masked.and_then(|entry| entry.preview);
    if opening {
        month = selected.unwrap_or(initial_month);
        if let Some(min) = options.min {
            month = month.max(min);
        }
        if let Some(max) = options.max {
            month = month.min(max);
        }
    }
    if !enabled {
        Popup::close_id(ui.ctx(), popup_id);
    }
    if opening || pending.original != *selected {
        pending = PendingDate {
            original: *selected,
            draft: *selected,
            navigation: calendar::DateNavigation::Day,
            hovered_preset: None,
        };
    }
    if let Some(preview) = preview
        && pending.draft != Some(preview)
    {
        month = preview;
        pending.draft = Some(preview);
    }
    let calendar = CalendarOptions {
        locale: behavior.locale.resolve(ui).picker_era(options.era),
        valid_range: Some((
            options.min.unwrap_or(Date::MIN),
            options.max.unwrap_or(Date::MAX),
        )),
        disabled_date: behavior.disabled_date,
        show_week_numbers: behavior.show_week_numbers,
    };
    let popup = Popup::menu(&response);
    let mut controlled_open = enabled && behavior.open.unwrap_or_default();
    let popup = if behavior.open.is_some() {
        popup.open_bool(&mut controlled_open)
    } else if !enabled || masked.is_some() {
        popup.open_memory((opening || !enabled).then_some(egui::SetOpenCommand::Bool(enabled)))
    } else {
        popup
    };
    let frame = temporal_popup_frame(ui, options.field);
    popup
        .id(popup_id)
        .align(behavior.placement)
        .gap(4.0)
        .frame(egui::Frame::NONE)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            crate::stacking::register(
                ui.ctx(),
                ui.layer_id(),
                Some(response.layer_id),
                crate::stacking::PopupType::DatePicker,
            );
            crate::surface::popup_surface(ui, frame, |ui| {
                draw_picker_popup(ui, behavior.panel_render, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    let presets_width = if behavior.presets.is_empty() {
                        0.0
                    } else {
                        let font = ThemeMetrics::current(ui).font(Size::Middle);
                        behavior.presets.iter().fold(120.0_f32, |width, preset| {
                            let label =
                                crate::text_metrics::layout_label(ui, preset.label, font.clone());
                            width.max((label.width + 33.0).min(200.0))
                        })
                    };
                    let mut content = ui.available_rect_before_wrap();
                    content.min.x += presets_width;
                    let panel = ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
                        let shown = if behavior.need_confirm {
                            pending.draft
                        } else {
                            preview.or(*selected)
                        };
                        let previous_view = behavior.picker_value.unwrap_or(month);
                        let previous_mode = behavior.mode.unwrap_or(pending.navigation);
                        let mut requested_view = previous_view;
                        let mut requested_mode = previous_mode;
                        let date = if previous_mode.shows_days()
                            && let Some(render) = behavior.day_panel
                        {
                            render(ui, previous_view, shown).filter(|date| calendar.allows(*date))
                        } else {
                            calendar::navigable_date_panel(
                                ui,
                                id.with("calendar"),
                                &mut requested_view,
                                shown,
                                &mut requested_mode,
                                calendar,
                                None,
                                (behavior.cell_render, None),
                            )
                        };
                        if requested_view != previous_view || requested_mode != previous_mode {
                            if let Some(notify) = behavior.on_panel_change {
                                notify(requested_view, requested_mode);
                            }
                            ui.ctx().request_repaint();
                        }
                        month = behavior.picker_value.unwrap_or(requested_view);
                        pending.navigation = behavior.mode.unwrap_or(requested_mode);
                        if !previous_mode.shows_days() || !requested_mode.shows_days() {
                            return None;
                        }
                        if let Some(date) = date
                            && shown != Some(date)
                            && let Some(notify) = behavior.on_calendar_change
                        {
                            notify(date);
                        }
                        let today = Local::now().date_naive();
                        if let Some(footer) = behavior.extra_footer {
                            footer(ui);
                        }
                        if behavior.need_confirm {
                            if let Some(date) = date {
                                pending.draft = Some(date);
                            }
                            let now = behavior
                                .show_today
                                .then_some(today)
                                .filter(|date| calendar.allows(*date));
                            confirm_footer(
                                ui,
                                calendar::date_month_width(ui),
                                calendar.locale.today,
                                now,
                                pending.draft.filter(|date| calendar.allows(*date)),
                                (behavior.show_today, true),
                                (calendar.locale.confirm, "Set date"),
                                behavior.on_ok,
                            )
                        } else {
                            date.or_else(|| {
                                behavior
                                    .show_today
                                    .then(|| {
                                        today_footer(
                                            ui,
                                            today,
                                            calendar.allows(today),
                                            calendar.locale.today,
                                        )
                                    })
                                    .flatten()
                            })
                        }
                    });
                    let preset =
                        if presets_width > 0.0 {
                            let previous = pending.hovered_preset;
                            let mut hovered = None;
                            let mut chosen = None;
                            let rect = Rect::from_min_max(
                                panel.response.rect.left_top() - vec2(presets_width, 0.0),
                                panel.response.rect.left_bottom(),
                            );
                            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                                range::draw_preset_column(
                                    ui,
                                    id.with("presets"),
                                    presets_width,
                                    rect.height(),
                                    behavior.presets.iter().enumerate().map(|(index, preset)| {
                                        (preset.label, (index, preset.value))
                                    }),
                                    |_| true,
                                    |response, (index, value)| {
                                        // Dynamic callbacks run when the pointer enters or the action fires.
                                        // Repaints while hovering keep the same value and avoid extra calls.
                                        if behavior.preview_presets && response.hovered() {
                                            hovered = Some(
                                                previous
                                                    .filter(|(key, _)| *key == index)
                                                    .unwrap_or_else(|| (index, value.resolve())),
                                            );
                                        }
                                        if response.clicked() {
                                            chosen = Some(value.resolve())
                                                .filter(|date| calendar.allows(*date));
                                        }
                                    },
                                );
                            });
                            if previous != hovered {
                                pending.hovered_preset = hovered;
                                ui.ctx().request_repaint();
                            }
                            chosen
                        } else {
                            pending.hovered_preset = None;
                            None
                        };
                    let candidate = preset.or(panel.inner);
                    if let Some(date) = candidate {
                        if *selected != Some(date) {
                            *selected = Some(date);
                            response.mark_changed();
                            if let Some(notify) = behavior.on_change {
                                notify(Some(date));
                            }
                        }
                        ui.close();
                    }
                });
            })
        });
    let (visible, requested) = if let Some(open) = behavior.open {
        let visible = enabled && open;
        let requested = if visible {
            controlled_open
        } else {
            enabled && activate
        };
        (visible, (enabled && requested != open).then_some(requested))
    } else {
        let visible = Popup::is_id_open(ui.ctx(), popup_id);
        (visible, (visible != was_open).then_some(visible))
    };
    if let Some(requested) = requested
        && let Some(notify) = behavior.on_open_change
    {
        notify(requested);
    }
    ui.data_mut(|data| data.insert_temp(visible_id, visible));
    ui.data_mut(|data| data.insert_temp(state_id, month));
    ui.data_mut(|data| data.insert_temp(pending_id, pending));
    response
}

/// Accept typed dates in the display format and any additional input formats.
/// Example: `format: "%d/%m/%Y"` with `["%Y-%m-%d"]` accepts both forms and displays day first.
pub fn date_picker_input(
    ui: &mut Ui,
    id: Id,
    label: &str,
    initial_month: Date,
    selected: &mut Option<Date>,
    options: DatePickerOptions<'_>,
    parse_formats: &[&str],
) -> Response {
    ui.horizontal_wrapped(|ui| {
        let field = temporal_input(
            ui,
            id.with("input"),
            label,
            selected,
            options.enabled,
            options.field,
            |date| options.era.format_date(date, options.format),
            |text| {
                std::iter::once(options.format)
                    .chain(parse_formats.iter().copied())
                    .find_map(|pattern| options.era.parse_date(text, pattern))
                    .filter(|date| {
                        options.min.is_none_or(|min| *date >= min)
                            && options.max.is_none_or(|max| *date <= max)
                    })
            },
        );
        let (trigger, _) = temporal_trigger(
            ui,
            options.field,
            "Open calendar",
            false,
            "calendar",
            options.enabled,
            None,
        );
        field
            | show_date_popup(
                ui,
                id,
                trigger,
                initial_month,
                selected,
                options,
                DatePickerBehavior::default(),
                None,
            )
    })
    .inner
}

/// Pick start and end dates with the same format. Example: the end date cannot precede the start.
pub fn date_range_picker(
    ui: &mut Ui,
    id: Id,
    labels: [&str; 2],
    initial_month: Date,
    selected: &mut [Option<Date>; 2],
    options: DatePickerOptions<'_>,
) -> Response {
    date_range_picker_with_order(
        ui,
        id,
        labels,
        initial_month,
        selected,
        options,
        DateRangeOrder::Constrained,
    )
}

/// How the two date inputs handle a selection across the opposite endpoint.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DateRangeOrder {
    /// Allow either order while editing and sort the completed range when committed.
    #[default]
    AutoSort,
    /// Restrict either input using its opposite endpoint and apply changes immediately.
    Constrained,
    /// Keep the endpoints in input order, even when the end precedes the start.
    Preserve,
}

/// Pick a date range with explicit ordering. Example: AutoSort commits 10 then 8 as 8 through 10.
pub fn date_range_picker_with_order(
    ui: &mut Ui,
    id: Id,
    labels: [&str; 2],
    initial_month: Date,
    selected: &mut [Option<Date>; 2],
    options: DatePickerOptions<'_>,
    order: DateRangeOrder,
) -> Response {
    date_range_picker_configured(
        ui,
        id,
        labels,
        initial_month,
        selected,
        options,
        DateRangeBehavior {
            order,
            ..Default::default()
        },
    )
}

/// Values for one quick choice in a date range panel.
#[derive(Clone, Copy)]
pub enum DateRangePresetValue<'a> {
    /// Fixed start and end.
    Dates([Option<Date>; 2]),
    /// Evaluate the dates when the item is displayed, previewed or chosen.
    Dynamic(&'a dyn Fn() -> [Option<Date>; 2]),
}

/// A labeled quick choice for both date range endpoints.
#[derive(Clone, Copy)]
pub struct DateRangePreset<'a> {
    /// User-facing name shown in the preset list.
    pub label: &'a str,
    /// Fixed or caller-calculated dates.
    pub value: DateRangePresetValue<'a>,
}

/// Return whether a candidate should be disabled relative to a chosen opposite day.
pub type DateRangeDisabled<'a> = &'a dyn Fn(Date, Option<Date>) -> bool;

/// Draw a separator clipped to the 16-point square between the range fields. Example: paint “to”.
pub type DateRangeSeparator<'a> = &'a dyn Fn(&mut Ui);

/// Advanced interactions for date ranges.
#[derive(Clone, Copy)]
pub struct DateRangeBehavior<'a> {
    /// Override popup visibility. Example: Some(true) opens a range from another control.
    pub open: Option<bool>,
    /// Tell the caller when input asks to open or dismiss the popup.
    pub on_open_change: Option<&'a dyn Fn(bool)>,
    /// Report the updated draft and the endpoint that was edited.
    pub on_calendar_change: Option<&'a dyn Fn([Option<Date>; 2], DateRangeEndpoint)>,
    /// Report changes to the committed endpoints.
    pub on_change: Option<&'a dyn Fn([Option<Date>; 2])>,
    /// Report an explicit clear action separately from value changes.
    pub on_clear: Option<&'a dyn Fn()>,
    /// Replace the default arrow with content in the separator slot.
    pub separator: Option<DateRangeSeparator<'a>>,
    /// Replace the default label in either calendar pane or a navigation panel.
    pub cell_render: Option<DateCellRender<'a>>,
    /// Wrap both panels together with their presets.
    pub panel_render: Option<DatePickerPanelRenderer<'a>>,
    /// Default panel month for each endpoint. A configured month is restored when its field opens.
    pub default_picker_months: [Option<Date>; 2],
    /// Controlled panel dates for the start and end fields, respectively.
    pub picker_value: [Option<Date>; 2],
    /// Controlled mode for each endpoint. Omit an entry to use normal date navigation.
    pub mode: [Option<DatePanelMode>; 2],
    /// Report the active endpoint and the requested panel date and mode.
    pub on_panel_change: Option<DateRangePanelChange<'a>>,
    /// Edit date segments in each field. Example: YYYY-MM-DD supports arrow navigation.
    pub masked_input: bool,
    /// Block typing while retaining calendar selection and keyboard focus.
    pub input_read_only: bool,
    /// Lock the start and end independently. Example: [false, true] fixes the end.
    pub disabled: [bool; 2],
    /// How crossed dates are handled.
    pub order: DateRangeOrder,
    /// Allow start or end to be missing when the popup is submitted.
    pub allow_empty: [bool; 2],
    /// Optional date constraint receiving a candidate and an opposing date.
    pub disabled_date: Option<DateRangeDisabled<'a>>,
    /// Quick date ranges displayed beside the calendar panels.
    pub presets: &'a [DateRangePreset<'a>],
    /// Preview dates and ranges when pointing to calendar cells or presets.
    pub preview: bool,
    /// Preferred placement of the shared popup.
    pub placement: egui::RectAlign,
}

impl Default for DateRangeBehavior<'_> {
    /// Sort complete ranges, show hover previews and place the popup below the input.
    fn default() -> Self {
        Self {
            open: None,
            on_open_change: None,
            on_calendar_change: None,
            on_change: None,
            on_clear: None,
            separator: None,
            cell_render: None,
            panel_render: None,
            default_picker_months: [None; 2],
            picker_value: [None; 2],
            mode: [None; 2],
            on_panel_change: None,
            masked_input: false,
            input_read_only: false,
            disabled: [false; 2],
            order: DateRangeOrder::AutoSort,
            allow_empty: [false; 2],
            disabled_date: None,
            presets: &[],
            preview: true,
            placement: egui::RectAlign::BOTTOM_START,
        }
    }
}

/// Select dates with optional presets and open endpoints. Example: allow an empty end for an ongoing range.
pub fn date_range_picker_configured(
    ui: &mut Ui,
    id: Id,
    labels: [&str; 2],
    initial_month: Date,
    selected: &mut [Option<Date>; 2],
    options: DatePickerOptions<'_>,
    behavior: DateRangeBehavior<'_>,
) -> Response {
    range::date_range(
        ui,
        id,
        labels,
        initial_month,
        selected,
        options,
        behavior,
        None,
    )
}

/// Anchor two date panels to an existing control. Example: open a range from a menu item.
pub fn date_range_picker_on(
    ui: &mut Ui,
    id: Id,
    trigger: &Response,
    initial_month: Date,
    selected: &mut [Option<Date>; 2],
    options: DatePickerOptions<'_>,
    behavior: DateRangeBehavior<'_>,
) -> Response {
    range::date_range(
        ui,
        id,
        ["Start date", "End date"],
        initial_month,
        selected,
        options,
        behavior,
        Some(trigger),
    )
}

/// Configure the display and available values in a time picker.
#[derive(Clone, Copy, Debug)]
pub struct TimePickerOptions<'a> {
    /// Visual overrides for the field.
    pub field: TemporalFieldOptions,
    /// Chrono strftime format for selected times. Invalid formats use the standard time display.
    pub format: &'a str,
    /// Whether to show a seconds column.
    pub show_seconds: bool,
    /// Interval between offered hour values.
    pub hour_step: usize,
    /// Interval between offered minute values.
    pub minute_step: usize,
    /// Interval between offered second values.
    pub second_step: usize,
    /// Earliest confirmed time, inclusive.
    pub min: Option<Time>,
    /// Latest confirmed time, inclusive.
    pub max: Option<Time>,
    /// Whether the picker can open.
    pub enabled: bool,
}

impl Default for TimePickerOptions<'_> {
    /// Show seconds and allow every value in the day.
    fn default() -> Self {
        Self {
            field: TemporalFieldOptions::default(),
            format: "%H:%M:%S",
            show_seconds: true,
            hour_step: 1,
            minute_step: 1,
            second_step: 1,
            min: None,
            max: None,
            enabled: true,
        }
    }
}

/// Pick hours and minutes. Example: `time_picker(ui, id, "Start time", &mut time)`.
pub fn time_picker(ui: &mut Ui, id: Id, label: &str, selected: &mut Option<Time>) -> Response {
    time_picker_with(
        ui,
        id,
        label,
        selected,
        TimePickerOptions {
            show_seconds: false,
            format: "%H:%M",
            ..TimePickerOptions::default()
        },
    )
}

/// Open a configurable time selector. Example: step minutes by 15 and seconds by 10.
pub fn time_picker_with(
    ui: &mut Ui,
    id: Id,
    label: &str,
    selected: &mut Option<Time>,
    options: TimePickerOptions<'_>,
) -> Response {
    time_picker_configured(
        ui,
        id,
        label,
        selected,
        options,
        TimePickerBehavior::default(),
    )
}

/// A predicate that receives a complete local time.
pub type TimeDisabled<'a> = &'a dyn Fn(Time) -> bool;

/// Draw additional content below the time columns. Example: a Close button can call `ui.close()`.
pub type TimePickerFooter<'a> = &'a dyn Fn(&mut Ui);

/// Value represented by a time option. Example: `Hour(13)` displays as 01 in the PM column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeCellValue {
    /// Hour in 24-hour notation, from 0 through 23.
    Hour(u32),
    /// Minute, from 0 through 59.
    Minute(u32),
    /// Second, from 0 through 59.
    Second(u32),
    /// AM when false and PM when true.
    Meridiem(bool),
}

/// Data available to a custom time row. Example: draw a marker beside `Minute(15)`.
#[derive(Clone, Copy, Debug)]
pub struct TimeCellInfo<'a> {
    /// Value chosen when this row is activated.
    pub value: TimeCellValue,
    /// Text drawn by the default row renderer.
    pub label: &'a str,
    /// Whether the current draft selects this value.
    pub selected: bool,
    /// Whether the row accepts selection.
    pub enabled: bool,
}

/// Paint a time option's contents inside its padded row. Example: customize `Hour(9)`.
pub type TimeCellRender<'a> = &'a dyn Fn(&mut Ui, TimeCellInfo<'_>);

/// Behavior of the time selection panel and its trigger.
#[derive(Clone, Copy)]
pub struct TimePickerBehavior<'a> {
    /// Control popup visibility. Example: Some(false) leaves it closed on click until the host opens it.
    pub open: Option<bool>,
    /// Initial clock position for an empty field. Example: OK can confirm midnight without edits.
    pub default_open_value: Option<Time>,
    /// Report user requests to open or close the panel.
    pub on_open_change: Option<&'a dyn Fn(bool)>,
    /// Report a committed time or a clear. Example: None represents the cleared field.
    pub on_change: Option<&'a dyn Fn(Option<Time>)>,
    /// Report an explicit click on the clear action.
    pub on_clear: Option<&'a dyn Fn()>,
    /// Report a valid draft time as the user changes the time columns.
    pub on_calendar_change: Option<&'a dyn Fn(Time)>,
    /// Report the time submitted explicitly by the confirmation button.
    pub on_ok: Option<&'a dyn Fn(Time)>,
    /// Display hours from 1 through 12 with a separate AM and PM column.
    pub use_12_hours: bool,
    /// Commit the draft with OK. When false, selecting a valid row commits immediately.
    pub need_confirm: bool,
    /// Show the Now action in the popup footer.
    pub show_now: bool,
    /// Show a clear action when the field has a value.
    pub allow_clear: bool,
    /// Expose a read-only input that opens on pointer or keyboard activation.
    pub input_read_only: bool,
    /// Content placed above the Now and OK actions when provided.
    pub extra_footer: Option<TimePickerFooter<'a>>,
    /// Replace the default label drawing with custom row contents.
    pub cell_render: Option<TimeCellRender<'a>>,
    /// Preferred position relative to the time input.
    pub placement: egui::RectAlign,
    /// Reject local times. A column remains available whenever it can form a valid time.
    pub disabled_time: Option<TimeDisabled<'a>>,
    /// Hide disabled rows from the time columns.
    pub hide_disabled_options: bool,
    /// Select the nearest enabled row after a user scroll finishes.
    pub change_on_scroll: bool,
    /// Temporarily display the time under the pointer. Example: hover Hour 10 to preview 10:00.
    pub preview_on_hover: bool,
}

impl Default for TimePickerBehavior<'_> {
    /// Show a 24-hour picker with Now and OK. The popup opens below the trigger.
    fn default() -> Self {
        Self {
            open: None,
            default_open_value: None,
            on_open_change: None,
            on_change: None,
            on_clear: None,
            on_calendar_change: None,
            on_ok: None,
            use_12_hours: false,
            need_confirm: true,
            show_now: true,
            allow_clear: false,
            input_read_only: false,
            extra_footer: None,
            cell_render: None,
            placement: egui::RectAlign::BOTTOM_START,
            disabled_time: None,
            hide_disabled_options: false,
            change_on_scroll: false,
            preview_on_hover: true,
        }
    }
}

/// Show a configurable time picker. Example: enable 12-hour mode for AM and PM selection.
pub fn time_picker_configured(
    ui: &mut Ui,
    id: Id,
    label: &str,
    selected: &mut Option<Time>,
    options: TimePickerOptions<'_>,
    behavior: TimePickerBehavior<'_>,
) -> Response {
    let format = match (behavior.use_12_hours, options.format, options.show_seconds) {
        (true, "%H:%M:%S", true) => "%I:%M:%S %p",
        (true, "%H:%M:%S", false) => "%-I:%M %P",
        (_, format, _) => format,
    };
    // A one-digit sample matches the unpadded hour token. Day.js counts A/a as one format
    // character even though the rendered meridiem contains two letters.
    let sample = Time::from_hms_opt(1, 2, 3).expect("valid sizing time");
    let meridiem_tokens = chrono::format::StrftimeItems::new(format)
        .filter(|item| {
            matches!(
                item,
                chrono::format::Item::Fixed(
                    chrono::format::Fixed::UpperAmPm | chrono::format::Fixed::LowerAmPm
                )
            )
        })
        .count();
    let format_width = format_temporal(sample.format(format), || sample.to_string())
        .encode_utf16()
        .count()
        .saturating_sub(meridiem_tokens);
    let open_id = id.with("time-visible");
    let was_open = ui
        .data(|data| data.get_temp::<bool>(open_id))
        .unwrap_or(false);
    let visible = options.enabled && ui.is_enabled() && behavior.open.unwrap_or(was_open);
    let preview = if behavior.preview_on_hover && visible {
        ui.data(|data| data.get_temp::<Time>(id.with("hover-preview")))
    } else {
        None
    };
    let display = preview
        .or(*selected)
        .map(|value| format_temporal(value.format(format), || value.to_string()));
    let (mut response, cleared) = time_trigger(
        ui,
        options.field,
        display.as_deref().unwrap_or(label),
        display.is_none() || preview.is_some(),
        options.enabled,
        (behavior.allow_clear && selected.is_some()).then_some("Clear time"),
        format_width.max(8) + 2,
    );
    if cleared {
        *selected = None;
        if let Some(notify) = behavior.on_change {
            notify(None);
        }
        if visible && let Some(notify) = behavior.on_open_change {
            notify(false);
        }
        ui.data_mut(|data| {
            data.remove::<bool>(open_id);
            data.remove::<TimeDraft>(id.with("draft"));
            data.remove::<Time>(id.with("hover-preview"));
        });
        if let Some(notify) = behavior.on_clear {
            notify();
        }
        response.request_focus();
        response.mark_changed();
        if behavior.open == Some(true) {
            response = show_time_popup(ui, id, response, selected, options, behavior);
        }
    } else {
        response = show_time_popup(ui, id, response, selected, options, behavior);
    }
    if behavior.input_read_only || preview.is_some() || behavior.open.is_some() {
        let expanded = ui
            .data(|data| data.get_temp::<bool>(open_id))
            .unwrap_or(false);
        let name =
            selected.map(|value| format_temporal(value.format(format), || value.to_string()));
        let (role, name) = if behavior.input_read_only {
            (Role::TextInput, label)
        } else {
            (Role::ComboBox, name.as_deref().unwrap_or(label))
        };
        response
            .widget_info(|| WidgetInfo::labeled(role, options.enabled && ui.is_enabled(), name));
        ui.ctx().accesskit_node_builder(response.id, |node| {
            if behavior.input_read_only {
                node.set_read_only();
            }
            node.set_expanded(expanded);
            if let Some(value) = preview.filter(|_| expanded && !cleared).or(*selected) {
                node.set_value(format_temporal(value.format(format), || value.to_string()));
            }
        });
    }
    response
}

/// Open the time panel anchored to its trigger and apply the confirmed time.
fn show_time_popup(
    ui: &mut Ui,
    id: Id,
    mut response: Response,
    selected: &mut Option<Time>,
    options: TimePickerOptions<'_>,
    behavior: TimePickerBehavior<'_>,
) -> Response {
    let state_id = id.with("draft");
    let preview_id = id.with("hover-preview");
    let open_id = id.with("time-visible");
    let from_selection = || {
        selected
            .or(behavior.default_open_value)
            .map(TimeDraft::from_time)
            .unwrap_or_default()
    };
    let popup_id = id.with("popup");
    let enabled = options.enabled && ui.is_enabled();
    if !enabled {
        ui.data_mut(|data| {
            data.remove::<bool>(open_id);
            data.remove::<Time>(preview_id);
        });
        return response;
    }
    let was_open = ui
        .data(|data| data.get_temp::<bool>(open_id))
        .unwrap_or(false);
    let activate = response.clicked();
    let baseline = behavior.open.unwrap_or(was_open);
    let requested = if activate {
        behavior.input_read_only || behavior.open.is_some() || !was_open
    } else {
        baseline
    };
    let visible = behavior.open.unwrap_or(requested);
    let opening = visible && !was_open;
    let escape = visible && ui.input(|input| input.key_pressed(Key::Escape));
    let mut close_requested = false;
    let source_id = id.with("time-draft-source");
    let source = ui.data(|data| data.get_temp::<Option<Time>>(source_id));
    let mut draft = if opening || escape || source != Some(*selected) {
        from_selection()
    } else {
        ui.data(|data| data.get_temp::<TimeDraft>(state_id))
            .unwrap_or_else(from_selection)
    };
    let panel_width = time_panel_width(ui, options.show_seconds)
        + if behavior.use_12_hours {
            ThemeMetrics::current(ui).height(Size::Large) * 1.4
        } else {
            0.0
        };
    let frame = temporal_popup_frame(ui, options.field);
    let popup = Popup::menu(&response)
        .id(popup_id)
        .open(visible)
        .close_behavior(egui::PopupCloseBehavior::IgnoreClicks)
        .align(behavior.placement)
        .gap(4.0)
        .width(panel_width)
        .frame(egui::Frame::NONE)
        .show(|ui| {
            crate::stacking::register(
                ui.ctx(),
                ui.layer_id(),
                Some(response.layer_id),
                crate::stacking::PopupType::DatePicker,
            );
            crate::surface::popup_surface(ui, frame, |ui| {
                let (choice, hovered) =
                    draw_time_panel(ui, id, &mut draft, options, opening, behavior, 4.0);
                if let Some(choice) = choice {
                    if *selected != Some(choice) {
                        *selected = Some(choice);
                        response.mark_changed();
                        if let Some(notify) = behavior.on_change {
                            notify(Some(choice));
                        }
                    }
                    if behavior.need_confirm {
                        close_requested = true;
                        response.request_focus();
                        ui.close();
                    }
                }
                hovered
            })
        });
    let outside = was_open
        && !activate
        && response.clicked_elsewhere()
        && popup
            .as_ref()
            .is_some_and(|popup| popup.response.clicked_elsewhere());
    let requested = requested
        && !outside
        && !close_requested
        && !popup
            .as_ref()
            .is_some_and(|popup| popup.response.should_close());
    let visible = behavior.open.unwrap_or(requested);
    if requested != baseline
        && let Some(notify) = behavior.on_open_change
    {
        notify(requested);
    }
    let hovered = popup
        .and_then(|popup| popup.inner)
        .filter(|_| visible && !escape);
    let preview_changed = ui.data_mut(|data| {
        data.insert_temp(state_id, draft);
        data.insert_temp(open_id, visible);
        data.insert_temp(source_id, *selected);
        let previous = data.get_temp::<Time>(preview_id);
        if let Some(time) = hovered {
            data.insert_temp(preview_id, time);
        } else {
            data.remove::<Time>(preview_id);
        }
        previous != hovered
    });
    if preview_changed {
        ui.ctx().request_repaint();
    }
    response
}

/// Width of all visible time columns. Example: hours and minutes use 112 points.
fn time_panel_width(ui: &Ui, show_seconds: bool) -> f32 {
    ThemeMetrics::current(ui).height(Size::Large) * 1.4 * if show_seconds { 3.0 } else { 2.0 }
}

/// Render the same time columns in a standalone or shared range popup.
fn draw_time_panel(
    ui: &mut Ui,
    id: Id,
    draft: &mut TimeDraft,
    options: TimePickerOptions<'_>,
    opening: bool,
    behavior: TimePickerBehavior<'_>,
    column_margin: f32,
) -> (Option<Time>, Option<Time>) {
    let panel_width = time_panel_width(ui, options.show_seconds)
        + if behavior.use_12_hours {
            ThemeMetrics::current(ui).height(Size::Large) * 1.4
        } else {
            0.0
        };
    ui.set_width(panel_width);
    // The standalone popup's columns have 4-point margins within the 224-point content area.
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.add_space(column_margin);
    let (changed, hovered) = time_columns(
        ui,
        id,
        draft,
        options,
        opening,
        behavior,
        224.0 - 2.0 * column_margin,
        false,
    );
    ui.add_space(column_margin);
    let time = draft
        .time(options.show_seconds)
        .filter(|time| draft.is_chosen && options.allows(*time) && behavior.allows(*time));
    if changed
        && let Some(time) = time
        && let Some(notify) = behavior.on_calendar_change
    {
        notify(time);
    }
    let now = TimeDraft::from_time(Local::now().time())
        .time(options.show_seconds)
        .filter(|time| options.allows(*time) && behavior.allows(*time));
    if let Some(footer) = behavior.extra_footer {
        time_extra_footer(ui, panel_width, footer);
    }
    let submitted = if behavior.need_confirm || behavior.show_now {
        confirm_footer(
            ui,
            panel_width,
            "Now",
            now,
            time,
            (behavior.show_now, behavior.need_confirm),
            ("OK", "Set time"),
            behavior.on_ok,
        )
    } else {
        None
    };
    let chosen = submitted.or_else(|| {
        (!behavior.need_confirm && changed)
            .then_some(time)
            .flatten()
    });
    (chosen, hovered)
}

/// Lay out a custom time footer above the built-in actions. Example: center a dismiss button in a 38-point row.
fn time_extra_footer(ui: &mut Ui, width: f32, content: TimePickerFooter<'_>) {
    let divider = Theme::current(ui).hover_fill;
    let height = ThemeMetrics::current(ui).height(Size::Large) - 2.0;
    let (rule, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter()
        .hline(rule.x_range(), rule.center().y, Stroke::new(1.0, divider));
    ui.allocate_ui_with_layout(
        vec2(width, height),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let rect = ui.available_rect_before_wrap().shrink2(vec2(12.0, 0.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), content);
        },
    );
}

/// Draw the visible time columns. Example: a shared date and time popup uses them without a separate footer.
fn time_columns(
    ui: &mut Ui,
    id: Id,
    draft: &mut TimeDraft,
    options: TimePickerOptions<'_>,
    opening: bool,
    behavior: TimePickerBehavior<'_>,
    height: f32,
    follow_click: bool,
) -> (bool, Option<Time>) {
    let width = ThemeMetrics::current(ui).height(Size::Large) * 1.4;
    let columns = if options.show_seconds { 3 } else { 2 };
    let choices = [
        (0..24)
            .step_by(options.hour_step.clamp(1, 24))
            .collect::<Vec<_>>(),
        (0..60).step_by(options.minute_step.clamp(1, 60)).collect(),
        if options.show_seconds {
            (0..60).step_by(options.second_step.clamp(1, 60)).collect()
        } else {
            vec![0]
        },
    ];
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.spacing_mut().scroll.fade.strength = 0.0;
    let theme = Theme::current(ui);
    let mut changed = false;
    let mut hovered = None;
    ui.add_space(4.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (index, (title, cell_value)) in [
            ("Hour", TimeCellValue::Hour as fn(u32) -> TimeCellValue),
            ("Minute", TimeCellValue::Minute),
            ("Second", TimeCellValue::Second),
        ]
        .into_iter()
        .take(columns)
        .enumerate()
        {
            let column = ui.cursor().left_top();
            let scroll_id = id.with(("time-scroll-selection", index));
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.0;
                let scroll_input = behavior.change_on_scroll
                    && ui.rect_contains_pointer(Rect::from_min_size(column, vec2(width, height)))
                    && ui.input(|input| input.smooth_scroll_delta().y != 0.0);
                let mut rows = Vec::new();
                picker_scroll(ui, id.with(title), height, |ui| {
                    let period = draft.values[0] / 12;
                    let mut values = choices[index].clone();
                    if index == 0 && behavior.use_12_hours {
                        values.retain(|value| value / 12 == period);
                    }
                    for candidate in values {
                        let current = draft.is_chosen && draft.values[index] == candidate;
                        let enabled = time_option_allowed(
                            options,
                            behavior,
                            &choices,
                            draft.values,
                            index,
                            candidate,
                        );
                        if behavior.hide_disabled_options && !enabled {
                            continue;
                        }
                        let display = if index == 0 && behavior.use_12_hours {
                            format!("{:02}", (candidate + 11) % 12 + 1)
                        } else {
                            format!("{candidate:02}")
                        };
                        let option = time_option(
                            ui,
                            &format!("{title} {display}"),
                            width,
                            TimeCellInfo {
                                value: cell_value(candidate),
                                label: &display,
                                selected: current,
                                enabled,
                            },
                            behavior.cell_render,
                        );
                        if opening && draft.values[index] == candidate {
                            option.scroll_to_me(Some(Align::Min));
                        }
                        if enabled {
                            rows.push((candidate, option.rect.top() - column.y, option.clone()));
                            if behavior.preview_on_hover && option.hovered() {
                                hovered = Some((index, candidate));
                            }
                        }
                        if option.clicked() {
                            draft.values[index] = candidate;
                            draft.is_chosen = true;
                            changed = true;
                            if follow_click {
                                option.scroll_to_me(Some(Align::Min));
                            }
                        }
                    }
                    // Trailing space lets the final item scroll up to the selection position.
                    ui.add_space(height - 28.0);
                });
                if behavior.change_on_scroll
                    && let Some(candidate) =
                        scrolled_time(ui, scroll_id, scroll_input, opening, &rows)
                {
                    draft.values[index] = candidate;
                    draft.is_chosen = true;
                    changed = true;
                }
                focus_time_row(ui, &rows);
            });
            if index != 0 {
                ui.painter().vline(
                    column.x,
                    column.y..=column.y + height,
                    Stroke::new(1.0, theme.hover_fill),
                );
            }
        }
        if behavior.use_12_hours {
            let column = ui.cursor().left_top();
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.0;
                let cases = if options.format.contains("%p") && !options.format.contains("%P") {
                    ["AM", "PM"]
                } else {
                    ["am", "pm"]
                };
                for (period, label) in ["AM", "PM"].into_iter().enumerate() {
                    let hour = draft.values[0] % 12 + period as u32 * 12;
                    let enabled =
                        time_option_allowed(options, behavior, &choices, draft.values, 0, hour);
                    if behavior.hide_disabled_options && !enabled {
                        continue;
                    }
                    let selected = draft.is_chosen && draft.values[0] / 12 == period as u32;
                    let option = time_option(
                        ui,
                        label,
                        width,
                        TimeCellInfo {
                            value: TimeCellValue::Meridiem(period == 1),
                            label: cases[period],
                            selected,
                            enabled,
                        },
                        behavior.cell_render,
                    );
                    if behavior.preview_on_hover && enabled && option.hovered() {
                        hovered = Some((0, hour));
                    }
                    if option.clicked() {
                        draft.values[0] = hour;
                        draft.is_chosen = true;
                        changed = true;
                    }
                }
                ui.add_space(height - 56.0);
            });
            ui.painter().vline(
                column.x,
                column.y..=column.y + height,
                Stroke::new(1.0, theme.hover_fill),
            );
        }
    });
    let preview = hovered.and_then(|(index, value)| {
        let mut hovered = *draft;
        hovered.values[index] = value;
        hovered.time(options.show_seconds)
    });
    (changed, preview)
}

/// Retains a user scroll until its movement has settled.
#[derive(Clone, Copy)]
struct TimeScroll {
    /// First row's last known offset.
    offset: f32,
    /// Earliest time to pick a row after the latest movement.
    due: f64,
}

/// Pick the nearest enabled row when a wheel gesture stops moving.
fn scrolled_time(
    ui: &Ui,
    id: Id,
    wheel: bool,
    opening: bool,
    rows: &[(u32, f32, Response)],
) -> Option<u32> {
    let (_, offset, _) = rows.first()?;
    let now = ui.input(|input| input.time);
    let previous = (!opening)
        .then(|| ui.data(|data| data.get_temp::<TimeScroll>(id)))
        .flatten();
    if wheel || previous.is_some_and(|previous| (previous.offset - offset).abs() > 0.25) {
        ui.data_mut(|data| {
            data.insert_temp(
                id,
                TimeScroll {
                    offset: *offset,
                    due: now + 0.3,
                },
            )
        });
        ui.ctx().request_repaint_after_secs(0.3);
        return None;
    }
    let pending = previous?;
    if now < pending.due {
        ui.ctx()
            .request_repaint_after_secs((pending.due - now) as f32);
        return None;
    }
    ui.data_mut(|data| data.remove::<TimeScroll>(id));
    rows.iter()
        .min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .map(|(candidate, _, response)| {
            response.scroll_to_me(Some(Align::Min));
            *candidate
        })
}

/// Move keyboard focus up or down within the current time column, wrapping past its ends.
fn focus_time_row(ui: &Ui, rows: &[(u32, f32, Response)]) {
    let Some(index) = rows
        .iter()
        .position(|(_, _, response)| response.has_focus())
    else {
        return;
    };
    let response = &rows[index].2;
    ui.memory_mut(|memory| {
        memory.set_focus_lock_filter(
            response.id,
            egui::EventFilter {
                vertical_arrows: true,
                ..Default::default()
            },
        )
    });
    let direction = ui.input_mut(|input| {
        if input.consume_key(egui::Modifiers::NONE, Key::ArrowDown) {
            1
        } else if input.consume_key(egui::Modifiers::NONE, Key::ArrowUp) {
            -1
        } else {
            0
        }
    });
    if direction != 0 {
        let next = (index as isize + direction).rem_euclid(rows.len() as isize) as usize;
        rows[next].2.request_focus();
        rows[next].2.scroll_to_me(None);
    }
}

/// Uncommitted time row selections and whether the OK button can consider them.
#[derive(Clone, Copy, Default)]
struct TimeDraft {
    /// Selected hour, minute and second.
    values: [u32; 3],
    /// A controlled value or user-selected field exists.
    is_chosen: bool,
}

impl TimeDraft {
    /// Seed a panel from its committed time. Example: 09:30:00 highlights 09, 30 and 00.
    fn from_time(time: Time) -> Self {
        Self {
            values: [time.hour(), time.minute(), time.second().min(59)],
            is_chosen: true,
        }
    }

    /// Convert the current rows to a time. Example: a two-column picker always uses second 0.
    fn time(self, show_seconds: bool) -> Option<Time> {
        let [hour, minute, second] = self.values;
        Time::from_hms_opt(hour, minute, if show_seconds { second } else { 0 })
    }
}

impl TimePickerOptions<'_> {
    /// Check inclusive bounds. Example: a minimum of 03:30 rejects 03:29.
    fn allows(self, time: Time) -> bool {
        self.min.is_none_or(|min| time >= min) && self.max.is_none_or(|max| time <= max)
    }
}

impl TimePickerBehavior<'_> {
    /// Check a caller's time restriction. Example: disabled lunch hours cannot be confirmed.
    fn allows(self, time: Time) -> bool {
        self.disabled_time.is_none_or(|disabled| !disabled(time))
    }
}

/// Test whether an option has a reachable permitted time. Example: a minimum of 03:30 disables Hour 02.
fn time_option_allowed(
    options: TimePickerOptions<'_>,
    behavior: TimePickerBehavior<'_>,
    choices: &[Vec<u32>; 3],
    draft: [u32; 3],
    column: usize,
    candidate: u32,
) -> bool {
    if options.min.is_none() && options.max.is_none() && behavior.disabled_time.is_none() {
        return true;
    }
    let [min_second, max_second] =
        if let Some((first, last)) = choices[2].first().zip(choices[2].last()) {
            [*first, *last]
        } else {
            return false;
        };
    let intersects = |hour, minute, low_second, high_second| {
        let low = Time::from_hms_opt(hour, minute, low_second);
        let high = Time::from_hms_opt(hour, minute, high_second);
        low.zip(high).is_some_and(|(low, high)| {
            let start = options.min.unwrap_or(low).max(low);
            let end = options.max.unwrap_or(high).min(high);
            if start > end {
                return false;
            }
            if low_second == high_second {
                return behavior.allows(low);
            }
            choices[2].iter().any(|&second| {
                Time::from_hms_opt(hour, minute, second)
                    .is_some_and(|time| time >= start && time <= end && behavior.allows(time))
            })
        })
    };
    match column {
        0 => choices[1]
            .iter()
            .any(|&minute| intersects(candidate, minute, min_second, max_second)),
        1 => intersects(draft[0], candidate, min_second, max_second),
        _ => intersects(draft[0], draft[1], candidate, candidate),
    }
}

/// Draw a centered hour, minute or second option. Example: Hour 07 displays as 07.
fn time_option(
    ui: &mut Ui,
    label: &str,
    width: f32,
    mut info: TimeCellInfo<'_>,
    render: Option<TimeCellRender<'_>>,
) -> Response {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let enabled = info.enabled && ui.is_enabled();
    info.enabled = enabled;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 28.0), sense);
    let target = rect.shrink2(vec2(4.0, 0.0));
    let radius = metrics.radius(Size::Small);
    if enabled && (info.selected || response.hovered()) {
        ui.painter().rect_filled(
            target,
            radius,
            if info.selected {
                theme.primary.background
            } else {
                theme.hover_fill
            },
        );
    }
    if metrics.focus_outline && response.has_focus() {
        ui.painter().rect_stroke(
            target,
            radius,
            Stroke::new(1.0, theme.primary.normal),
            StrokeKind::Inside,
        );
    }
    if let Some(render) = render {
        if ui.is_rect_visible(target) {
            // The option owns the selection hit target. The child only supplies clipped contents.
            let mut builder = egui::UiBuilder::new()
                .id_salt(response.id.with("content"))
                .max_rect(target)
                .layout(Layout::left_to_right(Align::Center));
            if !enabled {
                builder = builder.disabled();
            }
            let mut child = ui.new_child(builder);
            child.set_clip_rect(target.intersect(ui.clip_rect()));
            child.visuals_mut().disabled_alpha = 1.0;
            render(&mut child, info);
        }
    } else {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            info.label,
            metrics.font(Size::Middle),
            if enabled { theme.text } else { theme.muted },
        );
    }
    response
        .widget_info(|| WidgetInfo::selected(Role::ListBoxOption, enabled, info.selected, label));
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_selected(info.selected));
    if enabled {
        if response.clicked() && !response.has_focus() {
            response.request_focus();
        }
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Draw Today or Now beside the optional confirmation action.
fn confirm_footer<T: Copy>(
    ui: &mut Ui,
    width: f32,
    now_label: &str,
    now: Option<T>,
    pending: Option<T>,
    (show_now, show_ok): (bool, bool),
    (confirm_text, confirm_label): (&str, &str),
    on_ok: Option<&dyn Fn(T)>,
) -> Option<T> {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let (rule, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter().hline(
        rule.x_range(),
        rule.center().y,
        Stroke::new(1.0, theme.hover_fill),
    );
    ui.allocate_ui_with_layout(
        vec2(width, 42.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(12.0);
            let sense = if show_now && now.is_some() {
                Sense::click()
            } else {
                Sense::hover()
            };
            let (rect, instant) =
                ui.allocate_exact_size(vec2(36.0, metrics.height(Size::Small)), sense);
            if show_now {
                instant.widget_info(|| WidgetInfo::labeled(Role::Button, now.is_some(), now_label));
            }
            let color = if now.is_none() {
                theme.muted
            } else if instant.hovered() || instant.has_focus() {
                theme.primary.hover
            } else {
                theme.primary.normal
            };
            if show_now {
                ui.painter().text(
                    pos2(rect.left(), rect.center().y),
                    Align2::LEFT_CENTER,
                    now_label,
                    metrics.font(Size::Middle),
                    color,
                );
            }
            if !show_ok {
                return now.filter(|_| instant.clicked());
            }
            let remaining = Rect::from_min_max(
                pos2(ui.cursor().min.x, rect.top()),
                pos2(rule.right() - 12.0, rect.bottom()),
            );
            let confirm = ui
                .scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(remaining)
                        .layout(Layout::right_to_left(Align::Center)),
                    |ui| {
                        ui.add(
                            Button::primary(confirm_text)
                                .size(Size::Small)
                                .enabled(pending.is_some()),
                        )
                    },
                )
                .inner;
            confirm.widget_info(|| {
                let label = if confirm_text == "OK" {
                    confirm_label
                } else {
                    confirm_text
                };
                WidgetInfo::labeled(Role::Button, confirm.enabled(), label)
            });
            let confirmed = pending.filter(|_| confirm.clicked());
            if let Some(value) = confirmed
                && let Some(notify) = on_ok
            {
                notify(value);
            }
            now.filter(|_| instant.clicked()).or(confirmed)
        },
    )
    .inner
}

/// Accept typed times in the display format and any additional input formats.
/// Example: pass `"%I:%M%p"` to accept entry as 09:30PM.
pub fn time_picker_input(
    ui: &mut Ui,
    id: Id,
    label: &str,
    selected: &mut Option<Time>,
    options: TimePickerOptions<'_>,
    parse_formats: &[&str],
) -> Response {
    ui.horizontal_wrapped(|ui| {
        let field = temporal_input(
            ui,
            id.with("input"),
            label,
            selected,
            options.enabled,
            options.field,
            |time| format_temporal(time.format(options.format), || time.to_string()),
            |text| {
                std::iter::once(options.format)
                    .chain(parse_formats.iter().copied())
                    .find_map(|pattern| Time::parse_from_str(text, pattern).ok())
                    .filter(|time| {
                        options.min.is_none_or(|min| *time >= min)
                            && options.max.is_none_or(|max| *time <= max)
                    })
            },
        );
        let (trigger, _) = temporal_trigger(
            ui,
            options.field,
            "Open times",
            false,
            "clock-circle",
            options.enabled,
            None,
        );
        field
            | show_time_popup(
                ui,
                id,
                trigger,
                selected,
                options,
                TimePickerBehavior::default(),
            )
    })
    .inner
}

/// Text from an in-progress edit, separate from the committed value.
#[derive(Clone)]
struct TemporalDraft<T> {
    /// Last controlled value reflected in this field.
    source: Option<T>,
    /// Text typed so far or canonical display after a successful commit.
    text: String,
    /// Whether edits have occurred since the last commit.
    dirty: bool,
    /// Whether the last submitted edit failed validation.
    invalid: bool,
}

/// Preserve incomplete text until focus leaves or Enter commits it. Example: Escape restores the previous value.
fn temporal_input<T: Copy + PartialEq + Send + Sync + 'static>(
    ui: &mut Ui,
    id: Id,
    label: &str,
    selected: &mut Option<T>,
    enabled: bool,
    field: TemporalFieldOptions,
    format: impl Fn(T) -> String,
    parse: impl Fn(&str) -> Option<T>,
) -> Response {
    let draft_for = |source: Option<T>| TemporalDraft {
        source,
        text: source.map(&format).unwrap_or_default(),
        dirty: false,
        invalid: false,
    };
    let mut draft = ui
        .data(|data| data.get_temp::<TemporalDraft<T>>(id))
        .unwrap_or_else(|| draft_for(*selected));
    if draft.source != *selected {
        draft = draft_for(*selected);
    }
    let appearance = FieldAppearance::new(ui, field);
    let caption = typography(ui, TextKind::Body, label);
    let mut response = ui
        .push_id(id, |ui| {
            ui.add(
                Input::new(&mut draft.text)
                    .size(appearance.size)
                    .variant(appearance.variant)
                    .labelled_by(caption.id)
                    .status(if draft.invalid {
                        InputStatus::Error
                    } else {
                        appearance.status
                    })
                    .enabled(enabled)
                    .width(160.0),
            )
        })
        .inner;
    draft.dirty |= response.changed();
    let escape = ui.input(|input| input.key_pressed(Key::Escape));
    let enter = ui.input(|input| input.key_pressed(Key::Enter));
    let focused = response.has_focus() || response.lost_focus();
    let mut committed = false;
    if enabled && focused && escape {
        draft = draft_for(*selected);
    } else if enabled && draft.dirty && (response.lost_focus() || (focused && enter)) {
        let text = draft.text.trim();
        let parsed = if text.is_empty() {
            Some(None)
        } else {
            parse(text).map(Some)
        };
        if let Some(value) = parsed {
            committed = *selected != value;
            *selected = value;
            draft = draft_for(value);
        } else {
            draft.invalid = true;
            draft.dirty = false;
        }
    }
    if draft.invalid {
        let theme = Theme::current(ui);
        let font = ThemeMetrics::current(ui).font(Size::Middle);
        paint_text(ui, format!("Invalid {label}"), font, theme.error.normal);
    }
    // Changes to the draft are local; only a valid commit changes the model.
    response.flags.remove(egui::response::Flags::CHANGED);
    if committed {
        response.mark_changed();
    }
    ui.data_mut(|data| data.insert_temp(id, draft));
    response
}

/// Pick start and end times with the same format. Example: the second picker bounds its confirmation by the first.
pub fn time_range_picker(
    ui: &mut Ui,
    id: Id,
    labels: [&str; 2],
    selected: &mut [Option<Time>; 2],
    options: TimePickerOptions<'_>,
) -> Response {
    range::time_range(
        ui,
        id,
        labels,
        selected,
        options,
        TimeRangeBehavior::default(),
        true,
    )
}

/// Input behavior for a time range.
#[derive(Clone, Copy, Default)]
pub struct TimeRangeBehavior<'a> {
    /// Block typing while allowing keyboard focus and time panel interaction.
    pub input_read_only: bool,
    /// Lock each endpoint separately. Example: [false, true] keeps the end fixed.
    pub disabled: [bool; 2],
    /// Control popup visibility. Example: Some(true) keeps the panel open after an outside click.
    pub open: Option<bool>,
    /// Report user requests to open or close the panel.
    pub on_open_change: Option<&'a dyn Fn(bool)>,
    /// Report edited times and the active endpoint before confirmation.
    pub on_calendar_change: Option<&'a dyn Fn([Option<Time>; 2], DateRangeEndpoint)>,
    /// Report the provisional range when the user presses OK for either endpoint.
    pub on_ok: Option<&'a dyn Fn([Option<Time>; 2])>,
    /// Report the complete range or the values left after an explicit clear.
    pub on_change: Option<&'a dyn Fn([Option<Time>; 2])>,
    /// Report an explicit click on the clear action.
    pub on_clear: Option<&'a dyn Fn()>,
}

/// Choose times with a fixed endpoint or read-only input. Example: Clear preserves a fixed end.
pub fn time_range_picker_configured(
    ui: &mut Ui,
    id: Id,
    labels: [&str; 2],
    selected: &mut [Option<Time>; 2],
    options: TimePickerOptions<'_>,
    behavior: TimeRangeBehavior<'_>,
) -> Response {
    range::time_range(ui, id, labels, selected, options, behavior, false)
}

/// Format a temporal value and fall back when the pattern requests an incompatible specifier.
fn format_temporal(format: impl fmt::Display, fallback: impl FnOnce() -> String) -> String {
    let mut display = String::new();
    if fmt::write(&mut display, format_args!("{format}")).is_ok() {
        display
    } else {
        fallback()
    }
}
