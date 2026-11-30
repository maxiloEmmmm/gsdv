use std::ops::RangeInclusive;

use chrono::{Datelike, Days, Local, Months, Weekday};
use egui::{
    Align, Align2, Color32, CornerRadius, EventFilter, Id, Key, Layout, Modifiers, Popup, Rect,
    Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};

use super::{
    Date, DateEra, DatePickerOptions, TemporalFieldOptions, month_navigation, temporal_trigger,
};
use crate::{
    AntLocale, Button, ButtonColor, ButtonVariant, ComponentTokens, IconColors, IconStyle,
    OfficialIcon, Size, Theme, ThemeMetrics,
    selection::{PickerOption, picker_option, picker_popup_frame},
};

const CALENDAR_WIDTH: f32 = 320.0;
const COMPACT_CONTENT_HEIGHT: f32 = 256.0;
const COMPACT_BODY_PADDING: i8 = 8;
const COMPACT_MONTH_CELL_EXTRA_HEIGHT: f32 = 42.0;

/// Period a DatePicker panel chooses. Example: `DatePanel::Quarter` shows four cells.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DatePanel {
    /// A single calendar date.
    #[default]
    Date,
    /// A locale-defined calendar week.
    Week,
    /// One of the twelve months.
    Month,
    /// One of four three-month quarters.
    Quarter,
    /// A year in a decade.
    Year,
}

/// Calendar displays dates from a month or months from a year.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CalendarMode {
    /// Show dates in the visible month.
    #[default]
    Month,
    /// Show months in the visible year.
    Year,
}

/// Origin of a Calendar selection. Example: picking a day reports `Date`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CalendarSelectSource {
    /// The year selector in the default header.
    Year,
    /// The month selector or a month cell in Year mode.
    Month,
    /// A day cell in Month mode.
    Date,
    /// A date supplied by the custom header.
    Customize,
}

/// Date labels and first-week rules for the visible calendar.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CalendarLocale<'a> {
    /// Seven column labels ordered starting on Sunday.
    pub weekdays: [&'a str; 7],
    /// Twelve month labels ordered starting in January.
    pub months: [&'a str; 12],
    /// Compact month labels in the month panel.
    pub short_months: [&'a str; 12],
    /// First day of each week.
    pub week_start: Weekday,
    /// January day contained by week 1. Values outside 1 through 7 are clamped.
    pub first_week_contains: u32,
    /// Suffix appended to calendar years.
    pub year_suffix: &'a str,
    /// Year numbering in calendar headings and period labels.
    pub era: DateEra,
    /// Whether the month title starts with the year.
    pub year_first: bool,
    /// Text in the calendar mode switch for the month view.
    pub month_view: &'a str,
    /// Text in the calendar mode switch for the year view.
    pub year_view: &'a str,
    /// Heading above the calendar week numbers.
    pub week_column: &'a str,
    /// Prefix in the accessible names of week options.
    pub week_label: &'a str,
    /// Suffix appended to accessible week names.
    pub week_suffix: &'a str,
    /// Shortcut to select today's date.
    pub today: &'a str,
    /// Shortcut to select the current time.
    pub now: &'a str,
    /// Confirmation button label.
    pub confirm: &'a str,
    /// Accessible name of the clear button.
    pub clear: &'a str,
}

impl CalendarLocale<'_> {
    /// Inherit the nearest ConfigProvider language. Example: a Chinese scope gives Monday-first weeks.
    pub const INHERIT: Self = Self {
        weekdays: [""; 7],
        months: [""; 12],
        short_months: [""; 12],
        ..Self::EN_US
    };

    /// The US English calendar starts on Sundays and uses the week containing January 1.
    pub const EN_US: Self = Self {
        weekdays: ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"],
        months: [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ],
        short_months: [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ],
        week_start: Weekday::Sun,
        first_week_contains: 1,
        year_suffix: "",
        era: DateEra::Gregorian,
        year_first: false,
        month_view: "Month",
        year_view: "Year",
        week_column: "Wo",
        week_label: "Week ",
        week_suffix: "",
        today: "Today",
        now: "Now",
        confirm: "OK",
        clear: "Clear date",
    };

    /// Simplified Chinese month names and Monday-first ISO week numbering.
    pub const ZH_CN: Self = Self {
        weekdays: ["日", "一", "二", "三", "四", "五", "六"],
        months: [
            "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
        ],
        short_months: [
            "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
        ],
        week_start: Weekday::Mon,
        first_week_contains: 4,
        year_suffix: "年",
        era: DateEra::Gregorian,
        year_first: true,
        month_view: "月",
        year_view: "年",
        week_column: "周",
        week_label: "第",
        week_suffix: "周",
        today: "今天",
        now: "此刻",
        confirm: "确定",
        clear: "清除",
    };

    /// Japanese calendars use Sunday-first weeks. Example: October is 10月.
    pub const JA_JP: Self = Self {
        weekdays: ["日", "月", "火", "水", "木", "金", "土"],
        months: Self::ZH_CN.months,
        short_months: Self::ZH_CN.short_months,
        year_suffix: "年",
        year_first: true,
        month_view: "月",
        year_view: "年",
        week_column: "週",
        week_label: "第",
        week_suffix: "週",
        today: "今日",
        now: "現在時刻",
        confirm: "決定",
        clear: "クリア",
        ..Self::EN_US
    };

    /// Resolve inherited labels while retaining custom labels and year numbering.
    /// Example: explicit EN_US uses English inside a Chinese provider.
    pub(super) fn resolve(self, ui: &Ui) -> Self {
        if self != Self::INHERIT.with_era(self.era) {
            return self;
        }
        let locale = match AntLocale::current(ui) {
            AntLocale::EnUs => Self::EN_US,
            AntLocale::ZhCn => Self::ZH_CN,
            AntLocale::JaJp => Self::JA_JP,
        };
        locale.with_era(self.era)
    }

    /// Set the year numbering. Example: English labels with Buddhist year numbers.
    pub const fn with_era(self, era: DateEra) -> Self {
        Self { era, ..self }
    }

    /// Apply an explicit picker era, retaining a localized era when Gregorian is the default.
    pub(super) fn picker_era(self, era: DateEra) -> Self {
        if era == DateEra::Gregorian {
            self
        } else {
            self.with_era(era)
        }
    }

    /// Format a compact month heading. Example: Nov 2026 or 2026年11月.
    fn month_heading(self, date: Date) -> String {
        let month = self.short_months[date.month0() as usize];
        let year = self.year_heading(date.year());
        if self.year_first {
            format!("{year}{month}")
        } else {
            format!("{month} {year}")
        }
    }

    /// Localize the heading of a year panel. Example: 2026年.
    fn year_heading(self, year: i32) -> String {
        format!("{}{}", self.era.year(year), self.year_suffix)
    }
}

impl Default for CalendarLocale<'_> {
    /// Return the US English locale.
    fn default() -> Self {
        Self::EN_US
    }
}

/// Shared controls for DatePicker panels and Calendar.
#[derive(Clone, Copy)]
pub struct CalendarOptions<'a> {
    /// Month titles, weekday names and week numbering rules. Defaults to the provider language.
    pub locale: CalendarLocale<'a>,
    /// Inclusive first and last selectable dates.
    pub valid_range: Option<(Date, Date)>,
    /// Additional unavailable dates. The callback can be evaluated for visible period cells.
    pub disabled_date: Option<&'a dyn Fn(Date) -> bool>,
    /// Show a week number in the first column of the month view.
    pub show_week_numbers: bool,
}

impl Default for CalendarOptions<'_> {
    /// Use the current language without date restrictions. Example: English outside a provider.
    fn default() -> Self {
        Self {
            locale: CalendarLocale::INHERIT,
            valid_range: None,
            disabled_date: None,
            show_week_numbers: false,
        }
    }
}

impl CalendarOptions<'_> {
    /// Check the inclusive date range and optional disabled-date rule.
    pub(super) fn allows(self, date: Date) -> bool {
        self.valid_range
            .is_none_or(|(min, max)| date >= min && date <= max)
            && self
                .disabled_date
                .is_none_or(|disabled_date| !disabled_date(date))
    }

    /// Return the first available day in a period and respect date bounds.
    fn first_allowed(self, period: RangeInclusive<Date>) -> Option<Date> {
        let (mut start, mut end) = period.into_inner();
        if let Some((min, max)) = self.valid_range {
            start = start.max(min);
            end = end.min(max);
        }
        if start > end {
            return None;
        }
        let Some(is_disabled) = self.disabled_date else {
            return Some(start);
        };
        start
            .iter_days()
            .take_while(|date| *date <= end)
            .find(|date| !is_disabled(*date))
    }

    /// Test whether a panel intersects the configured date range.
    fn overlaps(self, period: RangeInclusive<Date>) -> bool {
        self.valid_range
            .is_none_or(|(min, max)| min <= max && min <= *period.end() && max >= *period.start())
    }

    /// Open a panel at a valid date when the caller's current viewport has fallen outside the configured range.
    fn clamp_view(self, date: Date) -> Date {
        if let Some((min, max)) = self.valid_range
            && min <= max
        {
            date.max(min).min(max)
        } else {
            date
        }
    }
}

/// Display a Calendar with mode switching and caller-controlled selection.
/// Example: with a valid range of November to February, navigation cannot leave those months.
pub fn calendar_with(
    ui: &mut Ui,
    id: Id,
    view: &mut Date,
    selected: &mut Option<Date>,
    mode: &mut CalendarMode,
    options: CalendarOptions<'_>,
) -> bool {
    calendar_configured(
        ui,
        id,
        view,
        selected,
        mode,
        options,
        CalendarPresentation::default(),
    )
}

/// Draw custom Calendar navigation and edit the caller's visible date or mode.
pub type CalendarHeader<'a> = &'a dyn Fn(&mut Ui, &mut Date, &mut CalendarMode);

/// Draw the contents of a particular Calendar date or month cell.
pub type CalendarCell<'a> = &'a dyn Fn(&mut Ui, CalendarCellInfo);

/// Visible DatePicker panel. Example: activating a year title opens the decade grid.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DatePanelMode {
    /// A day in the date grid.
    #[default]
    Day,
    /// A month in the selected year.
    Month,
    /// A year in the selected decade.
    Year,
    /// A decade in the selected century.
    Decade,
}

/// The mode containing a custom date cell. Example: a November cell has mode Month.
pub type DateCellMode = DatePanelMode;

/// The range field currently accepting a date.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DateRangeEndpoint {
    /// The start field.
    Start,
    /// The end field.
    End,
}

/// Data for drawing a DatePicker cell. Example: mark the 15th in the day panel.
#[derive(Clone, Copy, Debug)]
pub struct DateCellInfo<'a> {
    /// Day or first day of the represented month, year, or decade.
    pub date: Date,
    /// The panel displaying the cell.
    pub mode: DateCellMode,
    /// Range field currently active, when drawing a RangePicker.
    pub endpoint: Option<DateRangeEndpoint>,
    /// Text normally drawn in the cell.
    pub label: &'a str,
    /// Whether the visible draft selects the cell.
    pub selected: bool,
    /// Whether the cell accepts selection.
    pub enabled: bool,
    /// Whether this cell is outside the main month, decade, or century.
    pub spill: bool,
    /// Whether the day is today.
    pub today: bool,
    /// Default text color for this cell's state.
    pub color: Color32,
}

/// Draw the contents of a picker cell. Example: paint a dot next to `info.label`.
pub type DateCellRender<'a> = &'a dyn Fn(&mut Ui, DateCellInfo<'_>);

/// Information available to a Calendar cell renderer.
#[derive(Clone, Copy)]
pub struct CalendarCellInfo {
    /// Date displayed by the cell. Month cells provide the first day of the month.
    pub date: Date,
    /// Whether the cell represents a day or a month.
    pub panel: DatePanel,
    /// Whether the cell contains the chosen date.
    pub selected: bool,
    /// Whether the cell contains today's date.
    pub today: bool,
    /// Whether the cell can be selected.
    pub enabled: bool,
    /// Whether the date lies in an adjacent month.
    pub spill: bool,
}

/// Overrides shared by compact and fullscreen Ant Design Calendars.
#[derive(Clone, Copy, Debug, Default)]
pub struct CalendarTokens {
    /// Minimum year selector width, normally 80 points.
    pub year_control_width: Option<f32>,
    /// Minimum month selector width, normally 70 points.
    pub month_control_width: Option<f32>,
    /// Height reserved for weekdays and compact date rows, normally 256 points.
    pub mini_content_height: Option<f32>,
    /// Background behind the Calendar header and fullscreen panel.
    pub full_bg: Option<Color32>,
    /// Background behind the compact Calendar grid.
    pub full_panel_bg: Option<Color32>,
    /// Background of the selected fullscreen date or month.
    pub item_active_bg: Option<Color32>,
}

impl CalendarTokens {
    /// Merge provider overrides fieldwise. Example: use a local header width and inherit the panel color.
    pub(crate) fn merged(self, parent: Self) -> Self {
        Self {
            year_control_width: self.year_control_width.or(parent.year_control_width),
            month_control_width: self.month_control_width.or(parent.month_control_width),
            mini_content_height: self.mini_content_height.or(parent.mini_content_height),
            full_bg: self.full_bg.or(parent.full_bg),
            full_panel_bg: self.full_panel_bg.or(parent.full_panel_bg),
            item_active_bg: self.item_active_bg.or(parent.item_active_bg),
        }
    }

    /// Resolve the compact content height. Example: 300 points adds 44 points to the date table.
    fn compact_height(self) -> Option<f32> {
        self.mini_content_height
            .filter(|height| height.is_finite() && *height > 0.0)
    }
}

/// Customize the Calendar presentation without changing date constraints.
#[derive(Clone, Copy, Default)]
pub struct CalendarPresentation<'a> {
    /// Use the available width and show roomy date cells suitable for events.
    pub fullscreen: bool,
    /// Replace the default year and month controls.
    pub header: Option<CalendarHeader<'a>>,
    /// Add contents below each date or month label.
    pub cell: Option<CalendarCell<'a>>,
    /// Replace the standard cell contents while retaining the selection interaction.
    pub full_cell: Option<CalendarCell<'a>>,
    /// Let custom fullscreen cell contents extend horizontally across adjacent days.
    pub allow_cell_overflow: bool,
    /// Report a changed period or mode. Example: clicking Year reports the current date and Year mode.
    pub on_panel_change: Option<&'a dyn Fn(Date, CalendarMode)>,
    /// Report a changed date. Example: selecting November 16 reports that date once.
    pub on_change: Option<&'a dyn Fn(Date)>,
    /// Report selection and its source even if the date was already selected.
    pub on_select: Option<&'a dyn Fn(Date, CalendarSelectSource)>,
    /// Customize the outer Calendar surface with a painted frame.
    pub frame: Option<egui::Frame>,
    /// Set the width of the compact Calendar. Example: fit a 600-point card.
    pub compact_width: Option<f32>,
    /// Override individual Calendar theme tokens for this instance.
    pub tokens: CalendarTokens,
}

/// Draw a Calendar with caller-provided header or cells. Example: add event badges in fullscreen mode.
pub fn calendar_configured(
    ui: &mut Ui,
    id: Id,
    view: &mut Date,
    selected: &mut Option<Date>,
    mode: &mut CalendarMode,
    options: CalendarOptions<'_>,
    presentation: CalendarPresentation<'_>,
) -> bool {
    let options = CalendarOptions {
        locale: options.locale.resolve(ui),
        ..options
    };
    let theme = Theme::current(ui);
    let tokens = presentation
        .tokens
        .merged(ComponentTokens::current(ui).calendar.unwrap_or_default());
    let frame = presentation.frame.unwrap_or_else(|| {
        egui::Frame::new()
            .fill(tokens.full_bg.unwrap_or(theme.surface))
            .corner_radius(if presentation.fullscreen { 0 } else { 8 })
    });
    let width = if presentation.fullscreen {
        (ui.available_width() - frame.total_margin().sum().x).max(156.0)
    } else {
        presentation
            .compact_width
            .filter(|width| width.is_finite())
            .unwrap_or(CALENDAR_WIDTH)
            .max(156.0)
    };
    let grid = if presentation.fullscreen {
        PanelPresentation::Fullscreen {
            width,
            cell: presentation.cell,
            full_cell: presentation.full_cell,
            active_background: tokens.item_active_bg,
            allow_cell_overflow: presentation.allow_cell_overflow,
        }
    } else {
        PanelPresentation::Calendar {
            width,
            cell: presentation.cell,
            full_cell: presentation.full_cell,
            tokens,
        }
    };
    frame
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            *view = options.clamp_view(*view);
            let previous = (*view, *mode);
            let header_choice = if let Some(header) = presentation.header {
                header(ui, view, mode);
                *view = options.clamp_view(*view);
                (previous.0 != *view).then_some(CalendarSelectSource::Customize)
            } else {
                calendar_header(
                    ui,
                    id,
                    view,
                    mode,
                    options,
                    width,
                    presentation.fullscreen,
                    tokens,
                )
            };
            let mut selection = header_choice.map(|source| (*view, source));
            // Paint the new header selection immediately so adjacent cells update in the same frame.
            let grid_value = selection.map(|(date, _)| date).or(*selected);
            let chosen = match *mode {
                CalendarMode::Month => {
                    day_grid(ui, id, view, grid_value, DatePanel::Date, options, grid)
                        .map(|date| (date, CalendarSelectSource::Date))
                }
                CalendarMode::Year => period_grid(
                    ui,
                    id,
                    view,
                    grid_value.as_slice(),
                    DatePanel::Month,
                    options,
                    grid,
                    None,
                )
                .map(|date| (date, CalendarSelectSource::Month)),
            };
            if let Some(chosen) = chosen {
                selection = Some(chosen);
            }
            let changed = selection.is_some_and(|(date, _)| *selected != Some(date));
            if let Some((date, _)) = selection {
                *view = date;
                *selected = Some(date);
            }
            let period_changed = previous.0.year() != view.year()
                || *mode == CalendarMode::Month && previous.0.month() != view.month();
            if (previous.1 != *mode || period_changed)
                && let Some(notify) = presentation.on_panel_change
            {
                notify(*view, *mode);
            }
            if let Some((date, source)) = selection {
                if changed && let Some(notify) = presentation.on_change {
                    notify(date);
                }
                if let Some(notify) = presentation.on_select {
                    notify(date, source);
                }
            }
            changed
        })
        .inner
}

/// Draw the compact Calendar toolbar. Example: year and month in Month mode.
fn calendar_header(
    ui: &mut Ui,
    id: Id,
    view: &mut Date,
    mode: &mut CalendarMode,
    options: CalendarOptions<'_>,
    width: f32,
    fullscreen: bool,
    tokens: CalendarTokens,
) -> Option<CalendarSelectSource> {
    let locale = options.locale;
    let size = if fullscreen {
        Size::Middle
    } else {
        Size::Small
    };
    let horizontal_padding = if fullscreen { 0 } else { 8 };
    let content_width = width - 2.0 * f32::from(horizontal_padding);
    let control_width = |value: Option<f32>, default: f32| {
        value
            .filter(|width| width.is_finite() && *width > 0.0)
            .unwrap_or(default)
    };
    let year = view.year();
    let mut month = view.month() as i32;
    let mut source = None;
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(horizontal_padding, 12))
        .show(ui, |ui| {
            ui.set_width(content_width);
            ui.allocate_ui_with_layout(
                vec2(content_width, ThemeMetrics::current(ui).height(size)),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    calendar_mode_switch(ui, id, mode, locale, size);
                    if *mode == CalendarMode::Month {
                        let min_month = options
                            .valid_range
                            .filter(|(start, _)| start.year() == year)
                            .map_or(1, |(start, _)| start.month() as i32);
                        let max_month = options
                            .valid_range
                            .filter(|(_, end)| end.year() == year)
                            .map_or(12, |(_, end)| end.month() as i32);
                        if let Some(chosen) = calendar_select(
                            ui,
                            id.with("months"),
                            control_width(tokens.month_control_width, 70.0),
                            size,
                            month,
                            min_month..=max_month,
                            |number| locale.short_months[number as usize - 1].to_owned(),
                        ) {
                            month = chosen;
                        }
                    }
                    let years = options.valid_range.map_or_else(
                        || (year - 10).max(Date::MIN.year())..=(year + 9).min(Date::MAX.year()),
                        |(start, end)| start.year()..=end.year(),
                    );
                    let year = calendar_select(
                        ui,
                        id.with("years"),
                        control_width(tokens.year_control_width, 80.0),
                        size,
                        year,
                        years,
                        |year| locale.year_heading(year),
                    )
                    .unwrap_or(year);
                    source = if year != view.year() {
                        Some(CalendarSelectSource::Year)
                    } else if month != view.month() as i32 {
                        Some(CalendarSelectSource::Month)
                    } else {
                        None
                    };
                    if source.is_some() {
                        // Clamp the day first so switching away from a long month stays in the
                        // chosen month. Then apply the caller's exact day bounds.
                        if let Some(first) = Date::from_ymd_opt(year, month as u32, 1) {
                            let day = view.day().min(month_end(first).day());
                            *view = options.clamp_view(first.with_day(day).unwrap_or(first));
                        }
                    }
                },
            );
        });
    if !fullscreen {
        let (line, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
        ui.painter().hline(
            line.x_range(),
            line.center().y,
            Stroke::new(1.0, Theme::current(ui).hover_fill),
        );
    }
    source
}

/// Draw joined radio-style controls. Example: 年 selects the year view.
fn calendar_mode_switch(
    ui: &mut Ui,
    id: Id,
    mode: &mut CalendarMode,
    locale: CalendarLocale<'_>,
    size: Size,
) {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let labels = [locale.month_view, locale.year_view];
    let padding = if size == Size::Small { 16.0 } else { 32.0 };
    let widths = labels.map(|label| {
        ui.painter()
            .layout_no_wrap(label.to_owned(), metrics.font(size), theme.text)
            .size()
            .x
            .ceil()
            + padding
    });
    let (rect, _) = ui.allocate_exact_size(
        vec2(widths[0] + widths[1] - 1.0, metrics.height(size)),
        Sense::hover(),
    );
    let radius = metrics.radius(size).nw;
    let active = usize::from(*mode == CalendarMode::Year);
    let choices = [CalendarMode::Month, CalendarMode::Year];
    let responses = [0, 1].map(|index| {
        let offset = if index == 0 { 0.0 } else { widths[0] - 1.0 };
        let area = Rect::from_min_size(
            rect.min + vec2(offset, 0.0),
            vec2(widths[index], rect.height()),
        );
        let response = ui.interact(area, id.with(("calendar-mode", index)), Sense::click());
        response.widget_info(|| {
            WidgetInfo::selected(
                Role::RadioButton,
                ui.is_enabled(),
                index == active,
                labels[index],
            )
        });
        response
    });
    for index in [1 - active, active] {
        let response = &responses[index];
        let area = response.rect;
        let corners = if index == 0 {
            CornerRadius {
                nw: radius,
                sw: radius,
                ..CornerRadius::ZERO
            }
        } else {
            CornerRadius {
                ne: radius,
                se: radius,
                ..CornerRadius::ZERO
            }
        };
        let selected = index == active;
        let highlighted =
            ui.is_enabled() && (selected || response.hovered() || response.has_focus());
        let accent = if highlighted {
            theme.primary.normal
        } else {
            theme.border
        };
        ui.painter().rect(
            area,
            corners,
            theme.surface,
            Stroke::new(1.0, accent),
            StrokeKind::Inside,
        );
        ui.painter().text(
            area.center(),
            Align2::CENTER_CENTER,
            labels[index],
            metrics.font(size),
            if highlighted { accent } else { theme.text },
        );
        if response.clicked() {
            *mode = choices[index];
            response.request_focus();
        }
        if ui.is_enabled() && response.has_focus() {
            ui.memory_mut(|memory| {
                memory.set_focus_lock_filter(
                    response.id,
                    EventFilter {
                        horizontal_arrows: true,
                        ..Default::default()
                    },
                );
            });
            if ui.input_mut(|input| {
                input.consume_key(Modifiers::NONE, Key::ArrowLeft)
                    || input.consume_key(Modifiers::NONE, Key::ArrowRight)
            }) {
                *mode = choices[1 - index];
                responses[1 - index].request_focus();
            }
        }
    }
}

/// Draw a compact numeric Select with caller-localized values. Example: 11月 opens 11月 and 12月.
fn calendar_select(
    ui: &mut Ui,
    id: Id,
    width: f32,
    size: Size,
    selected: i32,
    values: RangeInclusive<i32>,
    label: impl Fn(i32) -> String,
) -> Option<i32> {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let enabled = !values.is_empty() && ui.is_enabled();
    let display = label(selected);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (_, rect) = ui.allocate_space(vec2(width, metrics.height(size)));
    let response = ui.interact(rect, id.with("trigger"), sense);
    if enabled && response.clicked() {
        response.request_focus();
    }
    let border = if response.has_focus() || response.hovered() && enabled {
        theme.primary.hover
    } else {
        theme.border
    };
    ui.painter().rect(
        rect,
        metrics.radius(size),
        theme.surface,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    ui.painter().with_clip_rect(rect).text(
        pos2(
            rect.left() + if size == Size::Small { 8.0 } else { 12.0 },
            rect.center().y,
        ),
        Align2::LEFT_CENTER,
        &display,
        metrics.font(size),
        if enabled { theme.text } else { theme.muted },
    );
    if let Some(icon) = OfficialIcon::find("down", IconStyle::Outlined) {
        icon.paint(
            ui,
            Rect::from_center_size(pos2(rect.right() - 13.0, rect.center().y), vec2(10.0, 10.0)),
            IconColors {
                primary: theme.muted,
                secondary: Color32::TRANSPARENT,
            },
        );
    }
    response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, enabled, &display));
    if !enabled {
        return None;
    }
    let popup_id = id.with("popup");
    let cursor_id = id.with("cursor");
    let open = Popup::is_id_open(ui.ctx(), popup_id);
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_expanded(open));
    let mut cursor = if open {
        ui.data(|data| data.get_temp(cursor_id)).unwrap_or(selected)
    } else {
        selected
    };
    let mut moved = false;
    let mut chosen = None;
    if response.has_focus() {
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                response.id,
                EventFilter {
                    vertical_arrows: true,
                    ..Default::default()
                },
            );
        });
        let step = ui.input_mut(|input| {
            i32::from(input.consume_key(Modifiers::NONE, Key::ArrowDown))
                - i32::from(input.consume_key(Modifiers::NONE, Key::ArrowUp))
        });
        if step != 0 {
            if open {
                cursor = (cursor + step).clamp(*values.start(), *values.end());
                moved = true;
            } else {
                Popup::open_id(ui.ctx(), popup_id);
            }
        } else if open && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter)) {
            chosen = Some(cursor);
        }
    }
    let frame = picker_popup_frame(ui);
    Popup::menu(&response)
        .id(popup_id)
        .width(width)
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
                let row_height = metrics.height(Size::Middle);
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.spacing_mut().scroll.fade.strength = 0.0;
                let visible_rows = 8.0;
                let min = *values.start();
                let mut scroller = egui::ScrollArea::vertical()
                    .id_salt(id.with("scroll"))
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .max_height(visible_rows * row_height);
                if moved || !open {
                    scroller = scroller.vertical_scroll_offset(
                        ((cursor - min) as f32 - visible_rows / 2.0).max(0.0) * row_height,
                    );
                }
                // Explicit valid ranges can span the full Chrono domain. Render only visible years.
                scroller.show_rows(
                    ui,
                    row_height,
                    (*values.end() - min + 1) as usize,
                    |ui, rows| {
                        for index in rows {
                            let value = min + index as i32;
                            let name = label(value);
                            let response = picker_option(
                                ui,
                                PickerOption {
                                    label: &name,
                                    text: None,
                                    selected: value == selected,
                                    active: value == cursor,
                                    enabled: true,
                                    size: vec2(width - 8.0, row_height),
                                    padding: 8.0,
                                    role: Role::ListBoxOption,
                                    suffix: None,
                                },
                            );
                            if response.clicked() {
                                chosen = Some(value);
                            }
                        }
                    },
                );
                if chosen.is_some() {
                    ui.close();
                    response.request_focus();
                }
            })
        });
    ui.data_mut(|data| data.insert_temp(cursor_id, cursor));
    chosen
}

/// Drawing differences between the inline Calendar and the DatePicker popup.
#[derive(Clone, Copy)]
enum PanelPresentation<'a> {
    /// Compact standalone calendar with its own toolbar.
    Calendar {
        /// Width occupied by the compact seven- or eight-column display.
        width: f32,
        /// Content appended below the normal date or month.
        cell: Option<CalendarCell<'a>>,
        /// Content replacing the visible date or month.
        full_cell: Option<CalendarCell<'a>>,
        /// Theme values that affect the compact panel and grid height.
        tokens: CalendarTokens,
    },
    /// Full-width Calendar with optional cell content renderers.
    Fullscreen {
        /// Space reserved for the seven day columns and optional week number.
        width: f32,
        /// Content drawn below the date.
        cell: Option<CalendarCell<'a>>,
        /// Content replacing the complete cell.
        full_cell: Option<CalendarCell<'a>>,
        /// Background of the active date or month.
        active_background: Option<Color32>,
        /// Allow renderer output to cross the horizontal boundaries of the cell.
        allow_cell_overflow: bool,
    },
    /// DatePicker popup with adjacent-period navigation.
    Picker,
    /// Month or year grid opened from the date picker heading.
    Jump,
    /// Picker label customization for ordinary day rows or internal period navigation.
    CustomPicker {
        /// The custom cell painter.
        render: DateCellRender<'a>,
        /// Active input when displaying a range.
        endpoint: Option<DateRangeEndpoint>,
        /// Whether the panel is displaying periods for navigation.
        jump: bool,
    },
}

/// The painter and context for a custom picker label.
#[derive(Clone, Copy)]
struct PickerCell<'a> {
    /// User-supplied label drawing.
    render: DateCellRender<'a>,
    /// Day or first day of the displayed period.
    date: Date,
    /// Type of the containing panel.
    mode: DateCellMode,
    /// Active range field, if any.
    endpoint: Option<DateRangeEndpoint>,
}

impl<'a> PanelPresentation<'a> {
    /// Read the compact grid overrides. Example: the year grid inherits the panel background.
    fn compact_tokens(self) -> CalendarTokens {
        match self {
            Self::Calendar { tokens, .. } => tokens,
            _ => CalendarTokens::default(),
        }
    }

    /// Prepare the configured renderer for a particular cell. Example: November 15 in Day mode.
    fn picker_cell(self, date: Date, mode: DateCellMode) -> Option<PickerCell<'a>> {
        match self {
            Self::CustomPicker {
                render, endpoint, ..
            } => Some(PickerCell {
                render,
                date,
                mode,
                endpoint,
            }),
            _ => None,
        }
    }
}

pub(super) use DatePanelMode as DateNavigation;

impl DatePanelMode {
    /// Show the normal date grid and its confirmation footer.
    pub(super) fn shows_days(self) -> bool {
        matches!(self, Self::Day)
    }
}

/// Navigate between day, month and year panels. Only a day click returns a date to commit.
pub(super) fn navigable_date_panel(
    ui: &mut Ui,
    id: Id,
    view: &mut Date,
    selected: Option<Date>,
    navigation: &mut DateNavigation,
    options: CalendarOptions<'_>,
    period_preview: Option<&mut Option<Date>>,
    (render, endpoint): (Option<DateCellRender<'_>>, Option<DateRangeEndpoint>),
) -> Option<Date> {
    if navigation.shows_days() {
        let month = options.clamp_view(*view).with_day(1).unwrap_or(*view);
        // Keep the full anchor date in a controlled panel. The grid needs its month start,
        // while opening a higher panel should still report the caller's day.
        let mut rendered_month = month;
        if let Some(next) = date_header(
            ui,
            &mut rendered_month,
            month,
            options,
            date_month_width(ui),
            true,
        ) {
            *navigation = next;
            ui.ctx().request_repaint();
        }
        if rendered_month != month {
            *view = rendered_month
                .with_day((*view).day())
                .unwrap_or_else(|| month_end(rendered_month));
        }
        return day_grid_body(
            ui,
            id,
            rendered_month,
            DaySelection::Dates(selected.as_slice()),
            DatePanel::Date,
            options,
            render.map_or(PanelPresentation::Picker, |render| {
                PanelPresentation::CustomPicker {
                    render,
                    endpoint,
                    jump: false,
                }
            }),
        )
        .chosen;
    }
    let panel = match *navigation {
        DateNavigation::Month => DatePanel::Month,
        _ => DatePanel::Year,
    };
    let original_view = *view;
    let marked = if panel == DatePanel::Month {
        Some(*view)
    } else {
        selected
    };
    let source = *navigation;
    if let Some(date) = period_grid(
        ui,
        id.with("jump"),
        view,
        marked.as_slice(),
        panel,
        options,
        render.map_or(PanelPresentation::Jump, |render| {
            PanelPresentation::CustomPicker {
                render,
                endpoint,
                jump: true,
            }
        }),
        Some(navigation),
    ) {
        if matches!(source, DateNavigation::Year | DateNavigation::Decade) {
            let end = Date::from_ymd_opt(date.year(), 12, 31).unwrap_or(Date::MAX);
            let target = original_view.with_year(date.year()).unwrap_or(date);
            *view = options.clamp_view(target.clamp(date, end));
            *navigation = if matches!(source, DateNavigation::Decade) {
                DateNavigation::Year
            } else {
                DateNavigation::Month
            };
        } else {
            let target = date
                .with_day(original_view.day())
                .unwrap_or_else(|| month_end(date));
            *view = options.clamp_view(target);
            *navigation = DateNavigation::Day;
        }
        if let Some(preview) = period_preview {
            *preview = Some(*view);
        }
        ui.ctx().request_repaint();
    }
    None
}

/// Select a day, week, month, quarter or year from a popup.
/// The value is the first available day within the selected period.
pub fn date_picker_panel(
    ui: &mut Ui,
    id: Id,
    label: &str,
    initial_view: Date,
    selected: &mut Option<Date>,
    panel: DatePanel,
    options: CalendarOptions<'_>,
) -> Response {
    date_picker_panel_configured(
        ui,
        id,
        label,
        initial_view,
        selected,
        panel,
        DatePanelPickerOptions {
            calendar: options,
            ..Default::default()
        },
    )
}

/// Configure the calendar and visible field for a day or period picker.
#[derive(Clone, Copy)]
pub struct DatePanelPickerOptions<'a> {
    /// Language and date bounds for the panel.
    pub calendar: CalendarOptions<'a>,
    /// Size, width, and validation appearance for the field.
    pub field: TemporalFieldOptions,
    /// Show a clear action when a period is selected.
    pub allow_clear: bool,
    /// Let the field open its calendar panel. Example: false displays a fixed month.
    pub enabled: bool,
}

impl Default for DatePanelPickerOptions<'_> {
    /// Use an enabled picker with inherited Calendar and field settings.
    fn default() -> Self {
        Self {
            calendar: CalendarOptions::default(),
            field: TemporalFieldOptions::default(),
            allow_clear: false,
            enabled: true,
        }
    }
}

/// Select a calendar period with field overrides. Example: a required month can be cleared.
pub fn date_picker_panel_configured(
    ui: &mut Ui,
    id: Id,
    label: &str,
    initial_view: Date,
    selected: &mut Option<Date>,
    panel: DatePanel,
    configuration: DatePanelPickerOptions<'_>,
) -> Response {
    let options = CalendarOptions {
        locale: configuration.calendar.locale.resolve(ui),
        ..configuration.calendar
    };
    let display = selected.map(|value| panel_label(panel, value, options.locale));
    let (mut response, clear) = temporal_trigger(
        ui,
        configuration.field,
        display.as_deref().unwrap_or(label),
        display.is_none(),
        "calendar",
        configuration.enabled,
        (configuration.allow_clear && selected.is_some()).then_some(options.locale.clear),
    );
    let popup_id = id.with("period-popup");
    if !configuration.enabled || !ui.is_enabled() {
        Popup::close_id(ui.ctx(), popup_id);
        return response;
    }
    if clear {
        *selected = None;
        Popup::close_id(ui.ctx(), popup_id);
        response.mark_changed();
        return response;
    }
    let state_id = id.with("date-panel-view");
    let fallback = || options.clamp_view(selected.unwrap_or(initial_view));
    let mut view = if response.clicked() {
        fallback()
    } else {
        ui.data(|data| data.get_temp::<Date>(state_id))
            .unwrap_or_else(fallback)
    };
    let frame = picker_popup_frame(ui).inner_margin(if panel == DatePanel::Date { 0 } else { 8 });
    Popup::menu(&response)
        .id(popup_id)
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
                if panel == DatePanel::Date {
                    ui.spacing_mut().item_spacing.y = 0.0;
                }
                let picked = match panel {
                    DatePanel::Date | DatePanel::Week => day_grid(
                        ui,
                        id,
                        &mut view,
                        *selected,
                        panel,
                        options,
                        PanelPresentation::Picker,
                    ),
                    DatePanel::Month | DatePanel::Quarter | DatePanel::Year => period_grid(
                        ui,
                        id,
                        &mut view,
                        selected.as_slice(),
                        panel,
                        options,
                        PanelPresentation::Picker,
                        None,
                    ),
                };
                let today = Local::now().date_naive();
                let picked = picked.or_else(|| {
                    (panel == DatePanel::Date)
                        .then(|| {
                            today_footer(ui, today, options.allows(today), options.locale.today)
                        })
                        .flatten()
                });
                if let Some(date) = picked {
                    view = date;
                    if *selected != Some(date) {
                        *selected = Some(date);
                        response.mark_changed();
                    }
                    ui.close();
                }
            })
        });
    ui.data_mut(|data| data.insert_temp(state_id, view));
    response
}

/// Render the compact date view with its supplied bounds and provider language.
pub(super) fn choose_day(
    ui: &mut Ui,
    id: Id,
    view: &mut Date,
    selected: Option<Date>,
    options: DatePickerOptions<'_>,
) -> Option<Date> {
    date_panel(
        ui,
        id,
        view,
        selected,
        CalendarOptions {
            locale: CalendarLocale::INHERIT.resolve(ui).with_era(options.era),
            valid_range: Some((
                options.min.unwrap_or(Date::MIN),
                options.max.unwrap_or(Date::MAX),
            )),
            ..Default::default()
        },
    )
}

/// Render a single day picker using custom locale and date restrictions.
pub(super) fn date_panel(
    ui: &mut Ui,
    id: Id,
    view: &mut Date,
    selected: Option<Date>,
    calendar: CalendarOptions<'_>,
) -> Option<Date> {
    day_grid(
        ui,
        id,
        view,
        selected,
        DatePanel::Date,
        calendar,
        PanelPresentation::Picker,
    )
}

/// Draw a date-time range preview on a single month. Adjacent days stay interactive.
pub(super) fn date_panel_range(
    ui: &mut Ui,
    id: Id,
    view: &mut Date,
    selection: RangeSelection,
    options: CalendarOptions<'_>,
) -> DayInteraction {
    picker_day_grid(
        ui,
        id,
        view,
        DaySelection::Range(selection, false),
        DatePanel::Date,
        options,
    )
}

/// Render a calendar with several selected values. Example: selecting June a second time removes it.
pub(super) fn multiple_picker_panel(
    ui: &mut Ui,
    id: Id,
    view: &mut Date,
    selected: &[Date],
    panel: DatePanel,
    options: CalendarOptions<'_>,
) -> Option<Date> {
    if matches!(
        panel,
        DatePanel::Month | DatePanel::Quarter | DatePanel::Year
    ) {
        return egui::Frame::new()
            .inner_margin(8)
            .show(ui, |ui| {
                period_grid(
                    ui,
                    id,
                    view,
                    selected,
                    panel,
                    options,
                    PanelPresentation::Picker,
                    None,
                )
            })
            .inner;
    }
    picker_day_grid(ui, id, view, DaySelection::Dates(selected), panel, options).chosen
}

/// Draw a navigable single month for several selected days or a range preview.
fn picker_day_grid(
    ui: &mut Ui,
    id: Id,
    view: &mut Date,
    selection: DaySelection<'_>,
    panel: DatePanel,
    options: CalendarOptions<'_>,
) -> DayInteraction {
    let month = view.with_day(1).unwrap_or(*view);
    let month = options.clamp_view(month).with_day(1).unwrap_or(month);
    *view = month;
    let width = date_month_width(ui);
    date_header(ui, view, month, options, width, false);
    day_grid_body(
        ui,
        id,
        *view,
        selection,
        panel,
        options,
        PanelPresentation::Picker,
    )
}

/// Commit today's date from a DatePicker footer. Example: an excluded date disables the link.
pub(super) fn today_footer(ui: &mut Ui, today: Date, enabled: bool, label: &str) -> Option<Date> {
    let metrics = ThemeMetrics::current(ui);
    let theme = Theme::current(ui);
    let width = metrics.height(Size::Small) * 10.5 + 36.0;
    let (rule, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter().hline(
        rule.x_range(),
        rule.center().y,
        Stroke::new(1.0, theme.hover_fill),
    );
    ui.allocate_ui_with_layout(
        vec2(width, metrics.height(Size::Large) - 1.0),
        Layout::centered_and_justified(egui::Direction::LeftToRight),
        |ui| {
            ui.add(
                Button::new(label)
                    .color(ButtonColor::Primary)
                    .variant(ButtonVariant::Link)
                    .enabled(enabled),
            )
            .clicked()
            .then_some(today)
        },
    )
    .inner
}

/// Render a month grid with localized days and optional week selection.
fn day_grid(
    ui: &mut Ui,
    id: Id,
    view: &mut Date,
    selected: Option<Date>,
    panel: DatePanel,
    options: CalendarOptions<'_>,
    presentation: PanelPresentation<'_>,
) -> Option<Date> {
    let month = view.with_day(1).unwrap_or(*view);
    let month = options.clamp_view(month).with_day(1).unwrap_or(month);
    if matches!(presentation, PanelPresentation::Picker) {
        *view = month;
        let width = date_month_width(ui);
        date_header(ui, view, month, options, width, false);
    }
    day_grid_body(
        ui,
        id,
        *view,
        DaySelection::Dates(selected.as_slice()),
        panel,
        options,
        presentation,
    )
    .chosen
}

/// Width of one picker month. Example: 24-point date cells use a 288-point panel.
pub(super) fn date_month_width(ui: &Ui) -> f32 {
    ThemeMetrics::current(ui).height(Size::Small) * 10.5 + 36.0
}

/// Date selection when one month is rendered in a shared range popup.
#[derive(Clone, Copy)]
pub(super) struct RangeSelection {
    /// Controlled starting and ending dates.
    pub(super) endpoints: [Option<Date>; 2],
    /// Optional opposing date during pointer preview.
    pub(super) hovered_date: Option<Date>,
    /// Input currently accepting the selection, either start or end.
    pub(super) active: usize,
    /// Left pane keeps the familiar short date labels.
    pub(super) short_labels: bool,
}

/// Draw one month of the range popup with navigation on its outer edge.
pub(super) fn range_month(
    ui: &mut Ui,
    id: Id,
    month: Date,
    leftmost: Date,
    options: CalendarOptions<'_>,
    selection: RangeSelection,
    navigation: [Option<Date>; 4],
    (render, endpoint): (Option<DateCellRender<'_>>, DateRangeEndpoint),
) -> (DayInteraction, Option<Date>, Option<DateNavigation>) {
    // Even on the right panel, the arrows change the leftmost month.
    let mut target = leftmost;
    let side = if selection.short_labels {
        HeaderSide::Left
    } else {
        HeaderSide::Right
    };
    let width = date_month_width(ui);
    let heading = draw_date_header(
        ui,
        &mut target,
        options.locale.month_heading(month),
        navigation,
        side,
        width,
        Some((options.locale, month)),
    );
    let interactions = day_grid_body(
        ui,
        id,
        month,
        DaySelection::Range(selection, true),
        DatePanel::Date,
        options,
        render.map_or(PanelPresentation::Picker, |render| {
            PanelPresentation::CustomPicker {
                render,
                endpoint: Some(endpoint),
                jump: false,
            }
        }),
    );
    (
        interactions,
        (target != leftmost).then_some(target),
        heading,
    )
}

/// Selection mode of a shared date grid.
#[derive(Clone, Copy)]
enum DaySelection<'a> {
    /// Selected dates in a single or multiple picker.
    Dates(&'a [Date]),
    /// Range endpoints and whether another pane already owns the spill cells.
    Range(RangeSelection, bool),
}

/// Pointer and activation results from the rendered date cells.
#[derive(Default)]
pub(super) struct DayInteraction {
    /// Day just clicked or keyboard-activated.
    pub(super) chosen: Option<Date>,
    /// In-bounds day currently beneath the pointer.
    pub(super) hovered: Option<Date>,
}

/// Paint date cells and report the hovered and activated days.
fn day_grid_body(
    ui: &mut Ui,
    id: Id,
    month: Date,
    selection: DaySelection<'_>,
    panel: DatePanel,
    options: CalendarOptions<'_>,
    presentation: PanelPresentation<'_>,
) -> DayInteraction {
    let month = month.with_day(1).unwrap_or(month);
    let first_weekday = options.locale.week_start.num_days_from_sunday() as usize;
    let show_weeks = panel == DatePanel::Week || options.show_week_numbers;
    let metrics = ThemeMetrics::current(ui);
    let columns = if show_weeks { 8 } else { 7 };
    let compact = matches!(presentation, PanelPresentation::Calendar { .. });
    let fullscreen = matches!(presentation, PanelPresentation::Fullscreen { .. });
    let tokens = presentation.compact_tokens();
    let inner_size = metrics.height(Size::Small);
    let compact_heading_height = inner_size * 0.75;
    let heading_height = if fullscreen {
        compact_heading_height + 4.0
    } else if compact {
        compact_heading_height
    } else {
        inner_size + 12.0
    };
    let cell = vec2(
        if let PanelPresentation::Fullscreen { width, .. } = presentation {
            width / columns as f32
        } else if let PanelPresentation::Calendar { width, .. } = presentation {
            width / columns as f32
        } else {
            inner_size * 10.5 / columns as f32
        },
        if fullscreen {
            fullscreen_cell_height(metrics)
        } else if compact {
            // The Calendar table reserves 18 points for weekdays and divides
            // the rest of its 256-point content height across six date rows.
            ((tokens.compact_height().unwrap_or(COMPACT_CONTENT_HEIGHT) - compact_heading_height)
                / 6.0)
                .max(inner_size)
        } else {
            inner_size + 12.0
        },
    );
    let today = Local::now().date_naive();
    let mut interaction = DayInteraction::default();
    let (selected, range, duplicate_spill) = match selection {
        DaySelection::Dates(dates) => (dates, None, false),
        DaySelection::Range(range, duplicate_spill) => (&[][..], Some(range), duplicate_spill),
    };
    let offset = (month.weekday().num_days_from_sunday() as usize + 7 - first_weekday) % 7;
    let mut keyboard = CalendarKeyboard::new(columns);
    egui::Frame::new()
        .fill(tokens.full_panel_bg.unwrap_or(Color32::TRANSPARENT))
        .corner_radius(CornerRadius {
            sw: 8,
            se: 8,
            ..CornerRadius::ZERO
        })
        .inner_margin(if compact || fullscreen {
            egui::Margin::symmetric(0, COMPACT_BODY_PADDING)
        } else {
            egui::Margin::symmetric(18, 8)
        })
        .show(ui, |ui| {
            egui::Grid::new(id.with("month-grid"))
                .num_columns(columns)
                .min_col_width(cell.x)
                .min_row_height(heading_height)
                .spacing(egui::Vec2::ZERO)
                .show(ui, |ui| {
                    let heading = vec2(cell.x, heading_height);
                    if show_weeks {
                        calendar_heading(ui, options.locale.week_column, heading, fullscreen);
                    }
                    for index in 0..7 {
                        calendar_heading(
                            ui,
                            options.locale.weekdays[(first_weekday + index) % 7],
                            heading,
                            fullscreen,
                        );
                    }
                    ui.end_row();
                    for row in 0..6 {
                        let start_index = row * 7 - offset as i32;
                        let week_start = add_days(month, start_index);
                        let active_week = week_start.is_some_and(|start| {
                            let week = start..=add_days(start, 6).unwrap_or(Date::MAX);
                            selected.iter().any(|date| week.contains(date))
                        });
                        let week_value = week_start.and_then(|start| {
                            options.first_allowed(start..=add_days(start, 6).unwrap_or(Date::MAX))
                        });
                        if show_weeks {
                            let week = week_start.map(|date| locale_week(date, options.locale).1);
                            let label = week.map_or_else(String::new, |week| format!("{week:02}"));
                            if panel == DatePanel::Week {
                                let name = format!(
                                    "{}{label}{}",
                                    options.locale.week_label, options.locale.week_suffix
                                );
                                let response = calendar_cell(
                                    ui,
                                    &label,
                                    &name,
                                    cell,
                                    CellStyle {
                                        selected: active_week,
                                        enabled: week_value.is_some(),
                                        inner_width: cell.x,
                                        ..Default::default()
                                    },
                                    None,
                                );
                                if week_value.is_some() {
                                    keyboard.record(&response, row as usize * columns);
                                }
                                if response.clicked() {
                                    interaction.chosen = week_value;
                                }
                            } else {
                                if fullscreen {
                                    full_calendar_week(ui, &label, cell);
                                } else if compact {
                                    calendar_week_heading(ui, &label, cell, week_value.is_none());
                                } else {
                                    calendar_heading(ui, &label, cell, false);
                                }
                            }
                        }
                        for day in 0..7 {
                            if let Some(date) = add_days(month, start_index + day) {
                                let current_month = date.month() == month.month();
                                if duplicate_spill && !current_month {
                                    // Adjacent dates still appear in both grids, while their
                                    // in-month instance owns all range interaction.
                                    range_spill(
                                        ui,
                                        date,
                                        cell,
                                        options.allows(date),
                                        presentation.picker_cell(date, DateCellMode::Day),
                                    );
                                    continue;
                                }
                                let day_value = if panel == DatePanel::Week {
                                    week_value
                                } else {
                                    options.allows(date).then_some(date)
                                };
                                let band = range.map_or_else(DateBand::default, |range| {
                                    range_band(range, date)
                                });
                                let active = if range.is_some() {
                                    band.endpoint
                                } else if panel == DatePanel::Week {
                                    active_week
                                } else {
                                    selected.contains(&date)
                                };
                                let label = date.day().to_string();
                                let accessible = if current_month
                                    && range.is_none_or(|range| range.short_labels)
                                {
                                    label.clone()
                                } else {
                                    date.to_string()
                                };
                                let display = if compact || fullscreen {
                                    format!("{:02}", date.day())
                                } else {
                                    label
                                };
                                let style = CellStyle {
                                    selected: active,
                                    enabled: day_value.is_some(),
                                    spill: !current_month,
                                    today: current_month && date == today,
                                    inner_width: inner_size,
                                    band,
                                    ..Default::default()
                                };
                                let response = if let PanelPresentation::Fullscreen {
                                    cell: render_cell,
                                    full_cell,
                                    active_background,
                                    allow_cell_overflow,
                                    ..
                                } = presentation
                                {
                                    full_calendar_cell(
                                        ui,
                                        &display,
                                        &accessible,
                                        cell,
                                        date,
                                        panel,
                                        style,
                                        render_cell,
                                        full_cell,
                                        active_background,
                                        allow_cell_overflow,
                                    )
                                } else if let PanelPresentation::Calendar {
                                    cell: render_cell,
                                    full_cell,
                                    ..
                                } = presentation
                                    && (render_cell.is_some() || full_cell.is_some())
                                {
                                    compact_calendar_cell(
                                        ui,
                                        id,
                                        &display,
                                        &accessible,
                                        cell,
                                        date,
                                        panel,
                                        style,
                                        render_cell,
                                        full_cell,
                                    )
                                } else {
                                    calendar_cell(
                                        ui,
                                        &display,
                                        &accessible,
                                        cell,
                                        style,
                                        presentation.picker_cell(date, DateCellMode::Day),
                                    )
                                };
                                if day_value.is_some() {
                                    keyboard.record(
                                        &response,
                                        row as usize * columns
                                            + day as usize
                                            + usize::from(show_weeks),
                                    );
                                }
                                if response.hovered() {
                                    interaction.hovered = day_value;
                                }
                                if response.clicked() {
                                    interaction.chosen = day_value;
                                }
                            } else {
                                ui.allocate_space(cell);
                            }
                        }
                        ui.end_row();
                    }
                })
        });
    keyboard.navigate(ui);
    interaction
}

/// Fill carried by the date cell in an ordered range. Example: the start opens toward the right.
#[derive(Clone, Copy, Default)]
struct DateBand {
    /// Paint the band from the left cell edge through the center.
    left: bool,
    /// Paint the band from the center to the right cell edge.
    right: bool,
    /// Whether this day is a committed endpoint.
    endpoint: bool,
}

/// Resolve a cell's committed and preview state. Example: 16 is inside a range from 15 to 20.
fn range_band(selection: RangeSelection, date: Date) -> DateBand {
    let [start, end] = selection.endpoints;
    let pending = selection
        .hovered_date
        .zip(selection.endpoints[1 - selection.active])
        .map(|(hover, fixed)| (hover.min(fixed), hover.max(fixed)));
    let display = pending.map_or([start, end], |(start, end)| [Some(start), Some(end)]);
    let mut band = DateBand {
        endpoint: display.contains(&Some(date)),
        ..Default::default()
    };
    let Some((start, end)) = pending.or(start.zip(end)) else {
        return band;
    };
    let (start, end) = (start.min(end), start.max(end));
    band.left = start < date && date <= end;
    band.right = start <= date && date < end;
    band
}

/// Paint a spill cell in a range pane without introducing a duplicate focus target.
fn range_spill(
    ui: &mut Ui,
    date: Date,
    size: egui::Vec2,
    allowed: bool,
    custom: Option<PickerCell<'_>>,
) {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    if !allowed {
        let inner = Rect::from_center_size(
            rect.center(),
            vec2(rect.width(), metrics.height(Size::Small)),
        );
        ui.painter().rect_filled(inner, 0, theme.disabled_fill);
    }
    if let Some(custom) = custom {
        let size = metrics.height(Size::Small);
        let target = Rect::from_center_size(rect.center(), vec2(size, size));
        paint_picker_cell(
            ui,
            &response,
            target,
            custom,
            &date.day().to_string(),
            CellStyle {
                spill: true,
                enabled: allowed,
                ..Default::default()
            },
            theme.muted,
        );
    } else {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            date.day(),
            metrics.font(Size::Middle),
            theme.muted,
        );
    }
}

/// Render the year, month or quarter grid and allow navigation to adjacent panels.
fn period_grid(
    ui: &mut Ui,
    id: Id,
    view: &mut Date,
    selected: &[Date],
    panel: DatePanel,
    options: CalendarOptions<'_>,
    presentation: PanelPresentation<'_>,
    jump_navigation: Option<&mut DateNavigation>,
) -> Option<Date> {
    *view = options.clamp_view(*view);
    let decades = jump_navigation
        .as_deref()
        .is_some_and(|mode| matches!(mode, DateNavigation::Decade));
    let step = if decades {
        100
    } else if panel == DatePanel::Year {
        10
    } else {
        1
    };
    let year = view.year();
    let first_year = year.div_euclid(step) * step;
    let period = |year| {
        let start = Date::from_ymd_opt(year, 1, 1)?;
        let end = Date::from_ymd_opt(year + step - 1, 12, 31).unwrap_or(Date::MAX);
        options.overlaps(start..=end).then_some(start)
    };
    let title = if panel == DatePanel::Year {
        format!(
            "{}-{}",
            options.locale.year_heading(first_year),
            options.locale.year_heading(first_year + step - 1)
        )
    } else {
        options.locale.year_heading(first_year)
    };
    let unit = match step {
        100 => "century",
        10 => "decade",
        _ => "year",
    };
    let metrics = ThemeMetrics::current(ui);
    let compact = matches!(presentation, PanelPresentation::Calendar { .. });
    let fullscreen = matches!(presentation, PanelPresentation::Fullscreen { .. });
    let tokens = presentation.compact_tokens();
    let jumping = matches!(
        presentation,
        PanelPresentation::Jump | PanelPresentation::CustomPicker { jump: true, .. }
    );
    let width = if let PanelPresentation::Fullscreen { width, .. } = presentation {
        width
    } else if let PanelPresentation::Calendar { width, .. } = presentation {
        width
    } else if jumping {
        date_month_width(ui)
    } else {
        metrics.height(Size::Middle) * 8.5
    };
    if !compact && !fullscreen {
        if let Some(navigation) = jump_navigation {
            if let Some(next) = jump_header(
                ui,
                view,
                [-step, step].map(|offset| {
                    period(first_year + offset)?;
                    let months = Months::new(offset.unsigned_abs() * 12);
                    if offset < 0 {
                        view.checked_sub_months(months)
                    } else {
                        view.checked_add_months(months)
                    }
                }),
                title,
                width,
                unit,
                *navigation,
            ) {
                *navigation = next;
                ui.ctx().request_repaint();
            }
        } else {
            period_header(
                ui,
                view,
                period(first_year - step),
                period(first_year + step),
                unit,
                title,
                width,
            );
        }
    }
    let year = view.year();
    let first_year = year.div_euclid(step) * step;
    let columns = if panel == DatePanel::Quarter { 4 } else { 3 };
    let count = if panel == DatePanel::Quarter { 4 } else { 12 };
    let spacing = if fullscreen || jumping || compact {
        egui::Vec2::ZERO
    } else {
        vec2(4.0, 12.0)
    };
    // The decade table spans the panel. The month and year tables use eight-point side padding.
    let padding = if jumping && !decades { 8 } else { 0 };
    let cell = vec2(
        (width - 2.0 * f32::from(padding) - (columns - 1) as f32 * spacing.x) / columns as f32,
        if fullscreen {
            fullscreen_cell_height(metrics)
        } else if jumping {
            metrics.height(Size::Large) * 1.65
        } else if compact {
            // Each month row gains the picker cell's 21-point top and bottom padding.
            (metrics.height(Size::Small) + COMPACT_MONTH_CELL_EXTRA_HEIGHT)
                .max(tokens.compact_height().unwrap_or(COMPACT_CONTENT_HEIGHT) / 4.0)
        } else {
            metrics.height(Size::Middle)
        },
    );
    let mut chosen = None;
    let today = Local::now().date_naive();
    let mut keyboard = CalendarKeyboard::new(columns);
    egui::Frame::new()
        .fill(tokens.full_panel_bg.unwrap_or(Color32::TRANSPARENT))
        .corner_radius(CornerRadius {
            sw: 8,
            se: 8,
            ..CornerRadius::ZERO
        })
        .inner_margin(egui::Margin::symmetric(
            padding,
            if compact || fullscreen {
                COMPACT_BODY_PADDING
            } else {
                0
            },
        ))
        .show(ui, |ui| {
            egui::Grid::new(id.with("period-grid"))
                .num_columns(columns)
                .min_col_width(cell.x)
                .min_row_height(cell.y)
                .spacing(spacing)
                .show(ui, |ui| {
                    for index in 0..count {
                        let (year, month, months, spill) = match panel {
                            DatePanel::Year if decades => (
                                first_year + (index as i32 - 1) * 10,
                                1,
                                120,
                                index == 0 || index == 11,
                            ),
                            DatePanel::Year => (
                                first_year + index as i32 - 1,
                                1,
                                12,
                                index == 0 || index == 11,
                            ),
                            DatePanel::Quarter => (first_year, 1 + index as u32 * 3, 3, false),
                            _ => (first_year, 1 + index as u32, 1, false),
                        };
                        if let Some(start) = Date::from_ymd_opt(year, month, 1) {
                            let end = start
                                .checked_add_months(Months::new(months))
                                .and_then(|next| next.pred_opt())
                                .unwrap_or(Date::MAX);
                            let period = start..=end;
                            let active = selected.iter().any(|date| period.contains(date));
                            let current = (compact || fullscreen) && period.contains(&today);
                            let pick = if compact || fullscreen {
                                // Calendar month cells keep the active day where the target month
                                // permits it. Fall back to an enabled day at constrained edges.
                                let day = view.day().min(end.day());
                                start
                                    .with_day(day)
                                    .filter(|date| options.allows(*date))
                                    .or_else(|| options.first_allowed(period))
                            } else {
                                options.first_allowed(period)
                            };
                            let label = match panel {
                                DatePanel::Year if decades => format!(
                                    "{}-{}",
                                    options.locale.year_heading(year),
                                    options.locale.year_heading(year + 9),
                                ),
                                DatePanel::Year => options.locale.year_heading(year),
                                DatePanel::Quarter => format!("Q{}", index + 1),
                                _ => options.locale.months[index].to_owned(),
                            };
                            let display = if panel == DatePanel::Month {
                                options.locale.short_months[index]
                            } else {
                                &label
                            };
                            let style = CellStyle {
                                selected: active,
                                enabled: pick.is_some(),
                                spill,
                                today: current,
                                inner_width: if decades {
                                    heading_button_width(ui, &label) + 8.0
                                } else {
                                    metrics.height(Size::Large) * 1.5
                                },
                                band: DateBand::default(),
                                suppress_disabled_band: decades,
                            };
                            let response = if let PanelPresentation::Fullscreen {
                                cell: render_cell,
                                full_cell,
                                active_background,
                                allow_cell_overflow,
                                ..
                            } = presentation
                            {
                                full_calendar_cell(
                                    ui,
                                    display,
                                    &label,
                                    cell,
                                    start,
                                    panel,
                                    style,
                                    render_cell,
                                    full_cell,
                                    active_background,
                                    allow_cell_overflow,
                                )
                            } else if let PanelPresentation::Calendar {
                                cell: render_cell,
                                full_cell,
                                ..
                            } = presentation
                                && (render_cell.is_some() || full_cell.is_some())
                            {
                                compact_calendar_cell(
                                    ui,
                                    id,
                                    display,
                                    &label,
                                    cell,
                                    start,
                                    panel,
                                    style,
                                    render_cell,
                                    full_cell,
                                )
                            } else {
                                let mode = if decades {
                                    DateCellMode::Decade
                                } else if panel == DatePanel::Year {
                                    DateCellMode::Year
                                } else {
                                    DateCellMode::Month
                                };
                                calendar_cell(
                                    ui,
                                    display,
                                    &label,
                                    cell,
                                    style,
                                    presentation.picker_cell(start, mode),
                                )
                            };
                            if pick.is_some() {
                                keyboard.record(&response, index);
                            }
                            if response.clicked() {
                                chosen = pick;
                            }
                        } else {
                            ui.allocate_space(cell);
                        }
                        if index % columns == columns - 1 {
                            ui.end_row();
                        }
                    }
                });
        });
    keyboard.navigate(ui);
    chosen
}

/// Draw DatePicker's month and year navigation. Example: Next year advances November 2026 to November 2027.
fn date_header(
    ui: &mut Ui,
    view: &mut Date,
    month: Date,
    options: CalendarOptions<'_>,
    width: f32,
    selectable: bool,
) -> Option<DateNavigation> {
    let year_target = |next: Option<Date>| {
        next.map(|date| options.clamp_view(date))
            .filter(|date| date.year() != month.year())
            .and_then(|date| date.with_day(1))
    };
    let month_target =
        |next: Option<Date>| next.filter(|date| options.overlaps(*date..=month_end(*date)));
    let previous_year = year_target(month.checked_sub_months(Months::new(12)));
    let next_year = year_target(month.checked_add_months(Months::new(12)));
    let previous_month = month_target(month.checked_sub_months(Months::new(1)));
    let next_month = month_target(month.checked_add_months(Months::new(1)));
    draw_date_header(
        ui,
        view,
        options.locale.month_heading(month),
        [previous_year, previous_month, next_month, next_year],
        HeaderSide::Both,
        width,
        selectable.then_some((options.locale, month)),
    )
}

/// Visible navigation controls in a month header.
#[derive(Clone, Copy)]
enum HeaderSide {
    /// Single panel with all controls.
    Both,
    /// Left side of a paired popup with backward controls.
    Left,
    /// Right side of a paired popup with forward controls.
    Right,
}

/// Draw month navigation, retaining symmetric title alignment in a shared popup.
fn draw_date_header(
    ui: &mut Ui,
    view: &mut Date,
    title: String,
    navigation: [Option<Date>; 4],
    side: HeaderSide,
    width: f32,
    heading_parts: Option<(CalendarLocale<'_>, Date)>,
) -> Option<DateNavigation> {
    let metrics = ThemeMetrics::current(ui);
    let theme = Theme::current(ui);
    let mut navigation_request = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(8.0);
        if matches!(side, HeaderSide::Both | HeaderSide::Left) {
            date_header_arrow(ui, view, "Previous year", "double-left", navigation[0]);
            date_header_arrow(ui, view, "Previous month", "left", navigation[1]);
        } else {
            ui.add_space(44.0);
        }
        let (rect, heading) = ui.allocate_exact_size(
            vec2((width - 104.0).max(1.0), metrics.height(Size::Large)),
            Sense::hover(),
        );
        let mut format = egui::text::TextFormat::simple(metrics.font(Size::Middle), theme.text);
        format.coords.push("wght", 600.0);
        let mut job = egui::text::LayoutJob::default();
        job.append(&title, 0.0, format);
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        heading.widget_info(|| WidgetInfo::labeled(Role::Label, true, &title));
        if let Some((locale, month)) = heading_parts {
            let year = locale.year_heading(month.year());
            let month = locale.short_months[month.month0() as usize];
            let items = [
                (month, DateNavigation::Month),
                (year.as_str(), DateNavigation::Year),
            ];
            let items = if locale.year_first {
                [items[1], items[0]]
            } else {
                items
            };
            let mut left = rect.center().x - galley.size().x * 0.5;
            for (index, (label, mode)) in items.into_iter().enumerate() {
                let width = heading_button_width(ui, label);
                if heading_button(ui, heading.id.with(index), rect, left, width, label, mode) {
                    navigation_request = Some(mode);
                }
                left += width + if locale.year_first { 0.0 } else { 6.0 };
            }
        } else {
            ui.painter()
                .galley(rect.center() - galley.size() * 0.5, galley, theme.text);
        }
        if matches!(side, HeaderSide::Both | HeaderSide::Right) {
            date_header_arrow(ui, view, "Next month", "right", navigation[2]);
            date_header_arrow(ui, view, "Next year", "double-right", navigation[3]);
        } else {
            ui.add_space(44.0);
        }
        ui.add_space(8.0);
    });
    let (border, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter().hline(
        border.x_range(),
        border.center().y,
        Stroke::new(1.0, theme.hover_fill),
    );
    navigation_request
}

/// Measure bold heading text for hit testing. Example: both year and month have distinct targets.
fn heading_button_width(ui: &Ui, label: &str) -> f32 {
    heading_galley(ui, label, Theme::current(ui).text).size().x
}

/// Lay out one heading label using the popup's font and weight.
fn heading_galley(ui: &Ui, label: &str, color: Color32) -> std::sync::Arc<egui::Galley> {
    let mut style =
        egui::text::TextFormat::simple(ThemeMetrics::current(ui).font(Size::Middle), color);
    style.coords.push("wght", 600.0);
    let mut job = egui::text::LayoutJob::default();
    job.append(label, 0.0, style);
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

/// Draw an interactive heading segment and answer whether it was activated.
fn heading_button(
    ui: &Ui,
    id: Id,
    title: Rect,
    left: f32,
    width: f32,
    label: &str,
    mode: DateNavigation,
) -> bool {
    let theme = Theme::current(ui);
    let target = Rect::from_min_max(pos2(left, title.top()), pos2(left + width, title.bottom()));
    let response = ui
        .interact(target, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let name = match mode {
        DateNavigation::Month => "Choose month",
        DateNavigation::Decade => "Choose decade",
        _ => "Choose year",
    };
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    let color = if response.hovered() || response.has_focus() {
        theme.primary.normal
    } else {
        theme.text
    };
    let galley = heading_galley(ui, label, color);
    ui.painter()
        .galley(target.center() - galley.size() * 0.5, galley, color);
    response.clicked()
}

/// Draw the jump panel header. Example: activate 2020-2029 to open the decade grid.
fn jump_header(
    ui: &mut Ui,
    view: &mut Date,
    adjacent: [Option<Date>; 2],
    title: String,
    width: f32,
    unit: &str,
    mode: DateNavigation,
) -> Option<DateNavigation> {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let next = match mode {
        DateNavigation::Month => Some(DateNavigation::Year),
        DateNavigation::Year => Some(DateNavigation::Decade),
        _ => None,
    };
    let mut requested = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(8.0);
        date_header_arrow(
            ui,
            view,
            &format!("Previous {unit}"),
            "double-left",
            adjacent[0],
        );
        let (rect, response) = ui.allocate_exact_size(
            vec2(width - 60.0, metrics.height(Size::Large)),
            Sense::hover(),
        );
        if let Some(next) = next {
            let text_width = heading_button_width(ui, &title);
            if heading_button(
                ui,
                response.id.with("year"),
                rect,
                rect.center().x - text_width * 0.5,
                text_width,
                &title,
                next,
            ) {
                requested = Some(next);
            }
        } else {
            let galley = heading_galley(ui, &title, theme.text);
            ui.painter()
                .galley(rect.center() - galley.size() * 0.5, galley, theme.text);
        }
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &title));
        date_header_arrow(
            ui,
            view,
            &format!("Next {unit}"),
            "double-right",
            adjacent[1],
        );
        ui.add_space(8.0);
    });
    let (border, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter().hline(
        border.x_range(),
        border.center().y,
        Stroke::new(1.0, theme.hover_fill),
    );
    requested
}

/// Draw a DatePicker header arrow. Example: a missing target keeps the arrow visible and disabled.
fn date_header_arrow(ui: &mut Ui, view: &mut Date, label: &str, glyph: &str, target: Option<Date>) {
    let metrics = ThemeMetrics::current(ui);
    let theme = Theme::current(ui);
    let enabled = target.is_some() && ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(22.0, metrics.height(Size::Large)), sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    if let Some(icon) = OfficialIcon::find(glyph, IconStyle::Outlined) {
        let primary = if !enabled {
            theme.disabled_fill
        } else if response.hovered() || response.has_focus() {
            theme.text
        } else {
            theme.secondary_text()
        };
        icon.paint(
            ui,
            Rect::from_center_size(rect.center(), vec2(10.0, 10.0)),
            IconColors {
                primary,
                secondary: Color32::TRANSPARENT,
            },
        );
    }
    if response.has_focus() && metrics.focus_outline {
        ui.painter().rect_stroke(
            rect.shrink(4.0),
            metrics.radius(Size::Small),
            Stroke::new(1.0, theme.primary.normal),
            StrokeKind::Inside,
        );
    }
    if let Some(date) = target.filter(|_| response.clicked()) {
        *view = date;
    }
}

/// Draw previous and next period arrows with the localized heading.
fn period_header(
    ui: &mut Ui,
    view: &mut Date,
    previous: Option<Date>,
    next: Option<Date>,
    unit: &str,
    title: String,
    width: f32,
) {
    let metrics = ThemeMetrics::current(ui);
    let theme = Theme::current(ui);
    let icon_size = if unit == "month" {
        ("left", "right")
    } else {
        ("double-left", "double-right")
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if month_navigation(
            ui,
            &format!("Previous {unit}"),
            icon_size.0,
            previous.is_some(),
        )
        .clicked()
            && let Some(date) = previous
        {
            *view = date;
        }
        let title_width = width - metrics.height(Size::Small) * 2.0;
        let (rect, response) = ui.allocate_exact_size(
            vec2(title_width.max(1.0), metrics.height(Size::Middle)),
            Sense::hover(),
        );
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            &title,
            metrics.font(Size::Middle),
            theme.text,
        );
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &title));
        if month_navigation(ui, &format!("Next {unit}"), icon_size.1, next.is_some()).clicked()
            && let Some(date) = next
        {
            *view = date;
        }
    });
    let (border, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter().hline(
        border.x_range(),
        border.center().y,
        Stroke::new(1.0, theme.border),
    );
}

/// Paint a column heading. Example: a fullscreen weekday aligns with its day numbers.
fn calendar_heading(ui: &mut Ui, label: &str, size: egui::Vec2, fullscreen: bool) {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let (position, alignment) = if fullscreen {
        (rect.right_top() + vec2(-12.0, 9.0), Align2::RIGHT_CENTER)
    } else {
        (rect.center(), Align2::CENTER_CENTER)
    };
    ui.painter().text(
        position,
        alignment,
        label,
        metrics.font(Size::Middle),
        theme.text,
    );
}

/// Draw a quiet week label. Example: an unavailable week joins the disabled row's background.
fn calendar_week_heading(ui: &mut Ui, label: &str, size: egui::Vec2, disabled: bool) {
    let theme = Theme::current(ui);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if disabled {
        ui.painter().rect_filled(rect, 0, theme.disabled_fill);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        ThemeMetrics::current(ui).font(Size::Middle),
        theme.muted,
    );
}

/// State and inner geometry of a date or period cell.
#[derive(Clone, Copy, Default)]
struct CellStyle {
    /// Whether the controlled date matches this cell.
    selected: bool,
    /// Whether the cell can be activated.
    enabled: bool,
    /// Whether the date is in an adjacent month or year.
    spill: bool,
    /// Whether this cell represents the local date or month.
    today: bool,
    /// Width of the highlight behind the display text.
    inner_width: f32,
    /// Committed or temporary connecting band behind the day.
    band: DateBand,
    /// Decade rows use the disabled text color alone, without a full-cell background.
    suppress_disabled_band: bool,
}

/// Derive the Calendar card height from the date label and three event lines.
fn fullscreen_cell_height(metrics: ThemeMetrics) -> f32 {
    metrics.height(Size::Small) + 6.0 + ((20.0 + 8.0) * 3.0 + 2.0)
}

/// Draw the full Calendar week number aligned with the date labels.
fn full_calendar_week(ui: &mut Ui, label: &str, size: egui::Vec2) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let theme = Theme::current(ui);
    ui.painter().hline(
        rect.x_range(),
        rect.top() + 1.0,
        Stroke::new(2.0, theme.hover_fill),
    );
    ui.painter().text(
        rect.right_top() + vec2(-12.0, 6.0),
        Align2::RIGHT_TOP,
        label,
        ThemeMetrics::current(ui).font(Size::Middle),
        theme.muted,
    );
}

/// Draw compact date contents while preserving the cell's selection and focus target.
fn compact_calendar_cell(
    ui: &mut Ui,
    grid: Id,
    text: &str,
    label: &str,
    size: egui::Vec2,
    date: Date,
    panel: DatePanel,
    style: CellStyle,
    cell: Option<CalendarCell<'_>>,
    full_cell: Option<CalendarCell<'_>>,
) -> Response {
    let enabled = style.enabled && ui.is_enabled();
    let info = CalendarCellInfo {
        date,
        panel,
        selected: style.selected,
        today: style.today,
        enabled,
        spill: style.spill,
    };
    let metrics = ThemeMetrics::current(ui);
    let label_height = metrics.height(Size::Small);
    let clip = ui.clip_rect();
    let bounds = Rect::from_min_size(ui.cursor().min, size);
    let child_id = grid.with(("compact-cell", panel == DatePanel::Month, date));
    let body = if full_cell.is_some() {
        bounds
    } else {
        let label_bottom = bounds.center().y + label_height * 0.5;
        Rect::from_min_size(
            pos2(bounds.left(), label_bottom),
            vec2(size.x, label_height),
        )
    };
    let mut builder = egui::UiBuilder::new()
        .id_salt(child_id)
        .max_rect(body)
        .layout(Layout::top_down(Align::Center));
    if !enabled {
        builder = builder.disabled();
    }
    let mut child = ui.new_child(builder);
    child.spacing_mut().item_spacing.y = 0.0;
    child.visuals_mut().disabled_alpha = 1.0;
    child.set_clip_rect(body.intersect(clip));
    if let Some(render) = full_cell.or(cell) {
        render(&mut child, info);
    }
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = if full_cell.is_some() {
        let (rect, response) = ui.allocate_exact_size(size, sense);
        if response.has_focus() && metrics.focus_outline {
            ui.painter().rect_stroke(
                rect,
                metrics.radius(Size::Small),
                Stroke::new(1.0, Theme::current(ui).primary.normal),
                StrokeKind::Inside,
            );
        }
        register_calendar_cell(ui, response, label, style.selected, style.today, enabled)
    } else {
        let added = child.min_size().y.min(body.height());
        // Ordinary rows already have room below the centered day. Grow only
        // when custom content extends beyond that room, as a table cell does.
        let height = size.y.max(body.top() + added - bounds.top());
        let (rect, response) = ui.allocate_exact_size(vec2(size.x, height), sense);
        let label_rect = Rect::from_min_size(rect.min, size);
        paint_calendar_cell(ui, text, label, label_rect, response, style, None)
    };
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_selected(info.selected);
    });
    response
}

/// Paint a fullscreen date card and allow additional or replacement content.
fn full_calendar_cell(
    ui: &mut Ui,
    text: &str,
    label: &str,
    size: egui::Vec2,
    date: Date,
    panel: DatePanel,
    style: CellStyle,
    cell: Option<CalendarCell<'_>>,
    full_cell: Option<CalendarCell<'_>>,
    active_background: Option<Color32>,
    allow_cell_overflow: bool,
) -> Response {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let enabled = style.enabled && ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let card = rect.shrink2(vec2(4.0, 0.0));
    if ui.is_rect_visible(card) {
        let info = CalendarCellInfo {
            date,
            panel,
            selected: style.selected,
            today: style.today,
            enabled,
            spill: style.spill,
        };
        let body = if full_cell.is_some() {
            card
        } else {
            let fill = if enabled && style.selected && !style.spill {
                active_background.unwrap_or(theme.primary.background)
            } else if enabled && response.hovered() {
                theme.hover_fill
            } else {
                Color32::TRANSPARENT
            };
            ui.painter().rect_filled(card, 0, fill);
            let line = if style.today {
                theme.primary.normal
            } else {
                theme.hover_fill
            };
            ui.painter()
                .hline(card.x_range(), card.top() + 1.0, Stroke::new(2.0, line));
            let color = if !enabled || style.spill {
                theme.muted
            } else if style.selected {
                theme.primary.normal
            } else {
                theme.text
            };
            ui.painter().text(
                card.right_top() + vec2(-8.0, 6.0),
                Align2::RIGHT_TOP,
                text,
                metrics.font(Size::Middle),
                color,
            );
            Rect::from_min_max(
                card.min + vec2(8.0, metrics.height(Size::Small) + 6.0),
                card.max - vec2(8.0, 0.0),
            )
        };
        if let Some(render) = full_cell.or(cell) {
            let mut child =
                ui.new_child(egui::UiBuilder::new().id_salt(response.id).max_rect(body));
            let parent_clip = ui.clip_rect();
            let content_clip = if allow_cell_overflow {
                // Keep event bars clipped to their row while allowing them to bridge the side gutters.
                Rect::from_x_y_ranges(parent_clip.x_range(), body.y_range())
            } else {
                body
            };
            child.set_clip_rect(content_clip.intersect(parent_clip));
            render(&mut child, info);
        }
        if response.has_focus() && metrics.focus_outline {
            ui.painter().rect_stroke(
                card,
                0,
                Stroke::new(1.0, theme.primary.normal),
                StrokeKind::Inside,
            );
        }
    }
    register_calendar_cell(ui, response, label, style.selected, style.today, enabled)
}

/// Paint a calendar cell and register its keyboard and accessibility interaction.
fn calendar_cell(
    ui: &mut Ui,
    text: &str,
    label: &str,
    size: egui::Vec2,
    style: CellStyle,
    custom: Option<PickerCell<'_>>,
) -> Response {
    let enabled = style.enabled && ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    paint_calendar_cell(ui, text, label, rect, response, style, custom)
}

/// Paint a standard calendar label inside an existing selection target.
fn paint_calendar_cell(
    ui: &mut Ui,
    text: &str,
    label: &str,
    rect: Rect,
    response: Response,
    style: CellStyle,
    custom: Option<PickerCell<'_>>,
) -> Response {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let enabled = style.enabled && ui.is_enabled();
    let inner_height = metrics.height(Size::Small);
    let target = Rect::from_center_size(rect.center(), vec2(style.inner_width, inner_height));
    let foreground = if !enabled {
        theme.muted
    } else if style.selected && !style.spill {
        theme.on_accent
    } else if style.spill {
        theme.muted
    } else {
        theme.text
    };
    let radius = metrics.radius(Size::Small);
    if enabled && (style.band.left || style.band.right) {
        let left = if style.band.left {
            rect.left()
        } else {
            rect.center().x
        };
        let right = if style.band.right {
            rect.right()
        } else {
            rect.center().x
        };
        let strip = Rect::from_min_max(pos2(left, target.top()), pos2(right, target.bottom()));
        ui.painter().rect_filled(strip, 0, theme.primary.background);
    }
    if enabled && style.selected && !style.spill {
        let corners = CornerRadius {
            nw: if style.band.left { 0 } else { radius.nw },
            sw: if style.band.left { 0 } else { radius.sw },
            ne: if style.band.right { 0 } else { radius.ne },
            se: if style.band.right { 0 } else { radius.se },
        };
        ui.painter()
            .rect_filled(target, corners, theme.primary.normal);
    } else if enabled && response.hovered() {
        ui.painter()
            .rect_filled(target, radius, theme.disabled_fill);
    } else if !enabled && !style.suppress_disabled_band {
        let disabled = Rect::from_center_size(rect.center(), vec2(rect.width(), inner_height));
        ui.painter().rect_filled(disabled, 0, theme.disabled_fill);
    }
    if style.today || metrics.focus_outline && response.has_focus() {
        ui.painter().rect_stroke(
            target,
            radius,
            Stroke::new(
                1.0,
                if enabled {
                    theme.primary.normal
                } else {
                    theme.muted
                },
            ),
            StrokeKind::Inside,
        );
    }
    if let Some(custom) = custom {
        paint_picker_cell(ui, &response, target, custom, text, style, foreground);
    } else {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            metrics.font(Size::Middle),
            foreground,
        );
    }
    let response =
        register_calendar_cell(ui, response, label, style.selected, style.today, enabled);
    if custom.is_some() {
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_selected(style.selected));
    }
    response
}

/// Render a custom label in the original inner rect. Example: overlay a marker on day 15.
fn paint_picker_cell(
    ui: &mut Ui,
    response: &Response,
    target: Rect,
    custom: PickerCell<'_>,
    label: &str,
    style: CellStyle,
    color: Color32,
) {
    if !ui.is_rect_visible(target) {
        return;
    }
    let enabled = style.enabled && ui.is_enabled();
    let mut builder = egui::UiBuilder::new()
        .id_salt(response.id.with("picker-cell-contents"))
        .max_rect(target)
        .layout(Layout::left_to_right(Align::Center));
    if !enabled {
        builder = builder.disabled();
    }
    // Keep the picker cell's hit target and grid footprint independent of its visible contents.
    let mut child = ui.new_child(builder);
    child.set_clip_rect(target.intersect(ui.clip_rect()));
    child.visuals_mut().disabled_alpha = 1.0;
    (custom.render)(
        &mut child,
        DateCellInfo {
            date: custom.date,
            mode: custom.mode,
            endpoint: custom.endpoint,
            label,
            selected: style.selected,
            enabled,
            spill: style.spill,
            today: style.today,
            color,
        },
    );
}

/// Register calendar focus, selection and today semantics for either cell layout.
fn register_calendar_cell(
    ui: &Ui,
    response: Response,
    label: &str,
    selected: bool,
    today: bool,
    enabled: bool,
) -> Response {
    response.widget_info(|| WidgetInfo::selected(Role::Button, enabled, selected, label));
    if today {
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_aria_current(egui::accesskit::AriaCurrent::Date);
        });
    }
    if enabled && response.has_focus() {
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                response.id,
                EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            );
        });
    }
    response
}

/// Directional navigation among enabled calendar cells.
struct CalendarKeyboard {
    /// Number of cells in each row, including the optional week number column.
    columns: usize,
    /// Focusable elements and their slot indices in the current grid.
    cells: Vec<(usize, Id)>,
    /// Grid slot currently holding focus.
    focused: Option<usize>,
}

impl CalendarKeyboard {
    /// Start collecting focusable calendar cells.
    fn new(columns: usize) -> Self {
        Self {
            columns,
            cells: Vec::new(),
            focused: None,
        }
    }

    /// Register one available grid cell and remember its focus state.
    fn record(&mut self, response: &Response, position: usize) {
        self.cells.push((position, response.id));
        if response.has_focus() {
            self.focused = Some(position);
        }
    }

    /// Move focus to the next available cell, skipping disabled dates.
    fn navigate(self, ui: &Ui) {
        let Some(focused) = self.focused else { return };
        let delta = ui.input_mut(|input| {
            if input.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                -1
            } else if input.consume_key(Modifiers::NONE, Key::ArrowRight) {
                1
            } else if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                -(self.columns as isize)
            } else if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                self.columns as isize
            } else {
                0
            }
        });
        if delta == 0 {
            return;
        }
        let steps = |position: usize| {
            let distance = position as isize - focused as isize;
            (distance % delta == 0 && distance / delta > 0).then_some(distance / delta)
        };
        if let Some((_, id)) = self
            .cells
            .into_iter()
            .filter_map(|(position, id)| steps(position).map(|count| (count, id)))
            .min_by_key(|(count, _)| *count)
        {
            ui.memory_mut(|memory| memory.request_focus(id));
            ui.ctx().request_repaint();
        }
    }
}

/// Format the closed picker label for its selected period.
pub(super) fn panel_label(panel: DatePanel, date: Date, locale: CalendarLocale<'_>) -> String {
    match panel {
        DatePanel::Date => locale.era.format_date(date, "%Y-%m-%d"),
        DatePanel::Week => {
            let (year, week) = locale_week(date, locale);
            format!("{}-{week:02}", locale.era.year(year))
        }
        DatePanel::Month => locale.era.format_date(date, "%Y-%m"),
        DatePanel::Quarter => format!(
            "{}-Q{}",
            locale.era.year(date.year()),
            date.month0() / 3 + 1
        ),
        DatePanel::Year => locale.era.year(date.year()).to_string(),
    }
}

/// Check whether two dates represent one picker value. Example: June 1 and June 21 are the same month.
pub(super) fn same_picker_period(
    panel: DatePanel,
    locale: CalendarLocale<'_>,
    first: Date,
    second: Date,
) -> bool {
    match panel {
        DatePanel::Date => first == second,
        DatePanel::Week => locale_week(first, locale) == locale_week(second, locale),
        DatePanel::Month => first.year() == second.year() && first.month() == second.month(),
        DatePanel::Quarter => {
            first.year() == second.year() && first.month0() / 3 == second.month0() / 3
        }
        DatePanel::Year => first.year() == second.year(),
    }
}

/// Add a signed calendar-day offset without crossing Chrono's supported limits.
fn add_days(date: Date, days: i32) -> Option<Date> {
    if days >= 0 {
        date.checked_add_days(Days::new(days as u64))
    } else {
        date.checked_sub_days(Days::new(days.unsigned_abs().into()))
    }
}

/// Return the last calendar day of the given month.
fn month_end(date: Date) -> Date {
    date.with_day(1)
        .and_then(|start| start.checked_add_months(Months::new(1)))
        .and_then(|next| next.pred_opt())
        .unwrap_or(Date::MAX)
}

/// Return the first day of week one for this locale's year.
fn first_week(year: i32, locale: CalendarLocale<'_>) -> Option<Date> {
    let anchor = Date::from_ymd_opt(year, 1, locale.first_week_contains.clamp(1, 7))?;
    let offset = (anchor.weekday().num_days_from_sunday() + 7
        - locale.week_start.num_days_from_sunday())
        % 7;
    anchor.checked_sub_days(Days::new(offset.into()))
}

/// Return a locale's week-year and week number. Example: Monday-first week 1 contains January 4.
fn locale_week(date: Date, locale: CalendarLocale<'_>) -> (i32, i64) {
    let year = date.year();
    let start = first_week(year, locale).unwrap_or(Date::MIN);
    let (year, start) = if date < start {
        (year - 1, first_week(year - 1, locale).unwrap_or(Date::MIN))
    } else if let Some(next) = first_week(year + 1, locale)
        && date >= next
    {
        (year + 1, next)
    } else {
        (year, start)
    };
    (year, (date - start).num_days() / 7 + 1)
}
