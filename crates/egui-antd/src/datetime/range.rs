use chrono::{Datelike, Months};
use egui::{
    Align2, Color32, CursorIcon, Id, Popup, PopupCloseBehavior, Rect, Response, Role, Sense,
    Stroke, Ui, WidgetInfo, pos2, vec2,
};

use super::{
    CalendarLocale, CalendarOptions, Date, DateEra, DatePickerOptions, DateRangeBehavior,
    DateRangeEndpoint, DateRangeOrder, DateRangePresetValue, DateRangeSeparator, FieldAppearance,
    TemporalFieldOptions, Time, TimeDraft, TimePickerBehavior, TimePickerOptions,
    TimeRangeBehavior,
    calendar::{
        DateNavigation, RangeSelection, date_month_width, navigable_date_panel, range_month,
    },
    draw_picker_popup, draw_time_panel,
    field::temporal_popup_frame,
    format_temporal,
    mask::{MaskText, MaskedValue, RangeMaskEdit, edit_range_mask},
    time_panel_width,
};
use crate::{
    IconColors, IconStyle, OfficialIcon, Size, Theme, ThemeMetrics,
    selection::{PickerOption, picker_option, picker_scroll},
};

const PRESET_WIDTH: f32 = 120.0;

/// Transient view for a shared calendar popup.
#[derive(Clone, Copy)]
struct RangeState {
    /// Whether the shared popup is visible.
    open: bool,
    /// Leftmost visible month.
    month: Date,
    /// Month or year view when the user opened a calendar title.
    navigation: DateNavigation,
    /// Date displayed after choosing a period without selecting an endpoint.
    period_preview: Option<Date>,
    /// Endpoint accepting the next date.
    active: usize,
    /// Hovered date used to preview a temporary range.
    hovered: Option<Date>,
    /// Candidate range under the pointer in the presets list.
    hovered_preset: Option<[Option<Date>; 2]>,
    /// Dates in the open picker, in field order until submission.
    draft: [Option<Date>; 2],
    /// Last controlled values seen by the picker.
    original: [Option<Date>; 2],
    /// Endpoints chosen in the current session.
    chosen: [bool; 2],
}

/// Draw and operate the joined date range. Example: selecting the start advances to the end input.
pub(super) fn date_range(
    ui: &mut Ui,
    id: Id,
    labels: [&str; 2],
    initial_month: Date,
    selected: &mut [Option<Date>; 2],
    options: DatePickerOptions<'_>,
    behavior: DateRangeBehavior<'_>,
    external: Option<&Response>,
) -> Response {
    let before = *selected;
    let order = behavior.order;
    let input = if let Some(trigger) = external {
        RangeInput::from_trigger(ui, id, options, behavior, trigger)
    } else {
        RangeInput::with_disabled(
            ui,
            id,
            options.enabled,
            264.0,
            options.field,
            behavior.disabled,
            behavior.separator,
        )
    };
    let enabled = input.enabled;
    let edit_text = behavior.masked_input && !behavior.input_read_only;
    let text_input = behavior.masked_input || behavior.input_read_only;
    let state_id = id.with("state");
    let mut state = ui
        .data(|data| data.get_temp::<RangeState>(state_id))
        .unwrap_or(RangeState {
            open: false,
            month: initial_month,
            navigation: DateNavigation::Day,
            period_preview: None,
            active: 0,
            hovered: None,
            hovered_preset: None,
            draft: *selected,
            original: *selected,
            chosen: [false; 2],
        });
    let was_open = state.open;
    let baseline = behavior.open.unwrap_or(was_open);
    state.open = baseline && enabled && input.endpoint_enabled[state.active];
    if state.open && !was_open {
        state.month = left_month(
            behavior.default_picker_months[state.active]
                .or(selected[state.active])
                .unwrap_or(initial_month),
            options,
        );
    }
    if !state.open || state.original != *selected {
        state.navigation = DateNavigation::Day;
        state.period_preview = None;
        state.draft = *selected;
        state.original = *selected;
        state.chosen = [false; 2];
    }
    let requested = external.map_or_else(
        || input.activated_or_focused(text_input, state.open.then_some(state.active)),
        |trigger| (trigger.clicked() && enabled).then_some(state.active),
    );
    if let Some(index) = requested
        && behavior.open != Some(false)
    {
        if state.active != index {
            state.navigation = DateNavigation::Day;
            state.period_preview = None;
        }
        if !state.open {
            state.month = left_month(
                behavior.default_picker_months[index]
                    .or(selected[index])
                    .or(selected[0])
                    .unwrap_or(initial_month),
                options,
            );
        } else if state.active != index
            && let Some(month) = behavior.default_picker_months[index]
        {
            state.month = left_month(month, options);
        }
        state.open = true;
        state.active = index;
        state.hovered = None;
        state.hovered_preset = None;
    }
    let escape = enabled && state.open && ui.input(|input| input.key_pressed(egui::Key::Escape));
    if escape {
        state.open = false;
        state.hovered = None;
        if text_input {
            input.endpoints[state.active].surrender_focus();
        }
    }
    let mut masked = None;
    if state.open && edit_text {
        let active = state.active;
        let other = state.draft[1 - active];
        masked = input.edit_mask(
            ui,
            active,
            state.draft[active],
            options.format,
            "%Y-%m-%d",
            options.era,
            |date| {
                options.min.is_none_or(|min| date >= min)
                    && options.max.is_none_or(|max| date <= max)
                    && behavior
                        .disabled_date
                        .is_none_or(|disabled| !disabled(date, other))
                    && (order != DateRangeOrder::Constrained && !behavior.disabled[1 - active]
                        || other.is_none_or(|value| {
                            if active == 0 {
                                date <= value
                            } else {
                                date >= value
                            }
                        }))
            },
        );
        if let Some(edit) = &masked {
            if let Some(date) = edit.preview {
                state.draft[active] = Some(date);
                state.month = left_month(date, options);
                state.navigation = DateNavigation::Day;
                state.period_preview = None;
                state.hovered = None;
            }
            if let Some(date) = edit.submitted {
                accept_range_date(ui, &input, &mut state, selected, options, behavior, date);
                masked = None;
            }
        }
    }
    let draft_visible =
        state.open && (order != DateRangeOrder::Constrained || behavior.masked_input);
    let clearable = input.has_clear(if draft_visible {
        state.draft
    } else {
        *selected
    });
    let cleared = external.is_none() && input.clear(ui, clearable, "Clear date range");
    if cleared {
        input.clear_values(selected);
        state.open = false;
        state.hovered = None;
        if text_input {
            input.endpoints[state.active].surrender_focus();
            masked = None;
        }
    }
    let mut values = if draft_visible && state.open {
        state.draft
    } else {
        *selected
    };
    if let Some(date) = state.period_preview.filter(|_| state.open) {
        values[state.active] = Some(date);
    }
    let dates = values.map(|date| date.map(|date| options.era.format_date(date, options.format)));
    let hover = state
        .hovered
        .filter(|_| {
            state.open
                && (order != DateRangeOrder::Constrained || selected[1 - state.active].is_some())
        })
        .filter(|_| behavior.preview);
    let preview = state
        .hovered_preset
        .filter(|_| behavior.preview && state.open)
        .unwrap_or_else(|| {
            let mut values = [None; 2];
            values[state.active] = hover;
            values
        })
        .map(|date| date.map(|date| options.era.format_date(date, options.format)));
    if external.is_none() {
        input.paint_with_clear(
            ui,
            labels,
            &dates,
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
    }
    if state.open {
        show_date_range_popup(ui, id, &input, selected, options, behavior, &mut state);
    }
    let request = if behavior.open == Some(false) && requested.is_some() {
        true
    } else {
        state.open
    };
    if before != *selected
        && let Some(notify) = behavior.on_change
    {
        notify(*selected);
    }
    if enabled
        && request != baseline
        && let Some(notify) = behavior.on_open_change
    {
        notify(request);
    }
    if cleared && let Some(notify) = behavior.on_clear {
        notify();
    }
    state.open = enabled && behavior.open.unwrap_or(state.open);
    ui.data_mut(|data| data.insert_temp(state_id, state));
    if let Some(trigger) = external {
        let mut response = trigger.clone();
        if before != *selected {
            response.mark_changed();
        }
        response
    } else {
        input.response(before != *selected)
    }
}

/// Keep both months visible while applying inclusive date constraints.
fn left_month(date: Date, options: DatePickerOptions<'_>) -> Date {
    let month = date.with_day(1).unwrap_or(date);
    let minimum = options
        .min
        .and_then(|date| date.with_day(1))
        .unwrap_or(Date::MIN);
    let maximum = options
        .max
        .and_then(|date| date.with_day(1))
        .unwrap_or(Date::MAX);
    if minimum > maximum {
        return month;
    }
    let left_limit = maximum
        .checked_sub_months(Months::new(1))
        .unwrap_or(minimum)
        .max(minimum);
    month
        .max(minimum)
        .min(left_limit)
        .with_day(1)
        .unwrap_or(month)
}

/// Draw consecutive date panels in one surface. Example: November 30 and December 1 share a range.
fn show_date_range_popup(
    ui: &mut Ui,
    id: Id,
    input: &RangeInput,
    selected: &mut [Option<Date>; 2],
    options: DatePickerOptions<'_>,
    behavior: DateRangeBehavior<'_>,
    state: &mut RangeState,
) {
    let width = date_month_width(ui);
    let order = behavior.order;
    let active = state.active;
    let endpoint = [DateRangeEndpoint::Start, DateRangeEndpoint::End][active];
    let previous_mode = behavior.mode[active].unwrap_or(state.navigation);
    let controlled_view = behavior.picker_value[active];
    let anchor = controlled_view.unwrap_or(state.month);
    let left = left_month(anchor, options);
    let right = left.checked_add_months(Months::new(1)).unwrap_or(left);
    let shows_days = previous_mode.shows_days();
    let previous_view = if shows_days {
        controlled_view.unwrap_or(left)
    } else {
        anchor
    };
    let mut view = previous_view;
    let mut jump_navigation = previous_mode;
    let mut period_preview = state.period_preview;
    let jump = |months, following| {
        let offset = Months::new(months);
        let next = if following {
            left.checked_add_months(offset)
        } else {
            left.checked_sub_months(offset)
        };
        next.map(|date| left_month(date, options))
            .filter(|date| *date != left)
            .map(|date| {
                if controlled_view.is_some() {
                    date.with_day(anchor.day()).unwrap_or_else(|| {
                        date.checked_add_months(Months::new(1))
                            .and_then(|next| next.pred_opt())
                            .unwrap_or(Date::MAX)
                    })
                } else {
                    date
                }
            })
    };
    let navigation = [
        jump(12, false),
        jump(1, false),
        jump(1, true),
        jump(12, true),
    ];
    let values = if order != DateRangeOrder::Constrained || behavior.masked_input {
        state.draft
    } else {
        *selected
    };
    let other = values[1 - active];
    let constrained = order == DateRangeOrder::Constrained;
    let bounded = constrained || behavior.disabled[1 - active];
    let minimum = options
        .min
        .into_iter()
        .chain(other.filter(|_| bounded && active == 1))
        .max();
    let maximum = options
        .max
        .into_iter()
        .chain(other.filter(|_| bounded && active == 0))
        .min();
    let from = state.chosen[1 - active].then_some(other).flatten();
    let disabled = |date| {
        behavior
            .disabled_date
            .is_some_and(|disabled| disabled(date, from))
    };
    let calendar = CalendarOptions {
        locale: CalendarLocale::INHERIT.resolve(ui).with_era(options.era),
        valid_range: Some((minimum.unwrap_or(Date::MIN), maximum.unwrap_or(Date::MAX))),
        disabled_date: Some(&disabled),
        ..Default::default()
    };
    let selection = RangeSelection {
        endpoints: state.hovered_preset.unwrap_or(values),
        hovered_date: if behavior.preview && state.hovered_preset.is_none() {
            state.hovered
        } else {
            None
        },
        active,
        short_labels: true,
    };
    let frame = temporal_popup_frame(ui, options.field);
    let inner = Popup::from_response(&input.endpoints[active])
        .id(id.with("popup"))
        .anchor(input.global_rect(ui))
        .align(behavior.placement)
        .open_bool(&mut state.open)
        .close_behavior(PopupCloseBehavior::IgnoreClicks)
        .gap(14.0)
        .width(
            width * if shows_days { 2.0 } else { 1.0 }
                + if behavior.presets.is_empty() {
                    0.0
                } else {
                    PRESET_WIDTH
                },
        )
        .frame(egui::Frame::NONE)
        .show(|ui| {
            crate::stacking::register(
                ui.ctx(),
                ui.layer_id(),
                Some(input.endpoints[active].layer_id),
                crate::stacking::PopupType::DatePicker,
            );
            crate::surface::popup_surface(ui, frame, |ui| {
                draw_picker_popup(ui, behavior.panel_render, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    ui.horizontal_top(|ui| {
                        let presets =
                            preset_rows(ui, id.with("presets"), options, behavior, state.original);
                        if !shows_days {
                            ui.vertical(|ui| {
                                navigable_date_panel(
                                    ui,
                                    id.with("jump"),
                                    &mut view,
                                    values[active],
                                    &mut jump_navigation,
                                    calendar,
                                    Some(&mut period_preview),
                                    (behavior.cell_render, Some(endpoint)),
                                );
                            });
                            return (None, presets);
                        }
                        let first = ui.vertical(|ui| {
                            range_month(
                                ui,
                                id.with("first-month"),
                                left,
                                left,
                                calendar,
                                selection,
                                navigation,
                                (behavior.cell_render, endpoint),
                            )
                        });
                        let second = ui.vertical(|ui| {
                            range_month(
                                ui,
                                id.with("second-month"),
                                right,
                                left,
                                calendar,
                                RangeSelection {
                                    short_labels: false,
                                    ..selection
                                },
                                navigation,
                                (behavior.cell_render, endpoint),
                            )
                        });
                        (Some((first.inner, second.inner)), presets)
                    })
                    .inner
                })
            })
        });
    let Some(inner) = inner else { return };
    let Some((days, presets)) = inner.inner else {
        if input.clicked_outside(ui, &inner.response) || inner.response.should_close() {
            state.open = false;
        }
        return;
    };
    if state.hovered_preset != presets.hovered {
        state.hovered_preset = presets.hovered;
        ui.ctx().request_repaint();
    }
    if let Some(dates) = presets.chosen {
        state.open = !commit_dates(dates, selected, options, behavior);
    }
    let mut picked_date = None;
    if let Some(((first, backward, first_heading), (second, forward, second_heading))) = days {
        if let Some(mode) = first_heading.or(second_heading) {
            // Both titles switch the active endpoint to the shared period panel.
            jump_navigation = mode;
            state.hovered = None;
        } else if let Some(month) = backward.or(forward) {
            view = month;
            state.hovered = None;
        } else {
            let hovered = first.hovered.or(second.hovered);
            if state.hovered != hovered {
                state.hovered = hovered;
                ui.ctx().request_repaint();
            }
        }
        picked_date = first.chosen.or(second.chosen);
    }
    if view != previous_view || jump_navigation != previous_mode {
        if let Some(notify) = behavior.on_panel_change {
            notify(endpoint, view, jump_navigation);
        }
        ui.ctx().request_repaint();
    }
    state.month = controlled_view.unwrap_or(view);
    state.navigation = behavior.mode[active].unwrap_or(jump_navigation);
    // A rejected controlled transition cannot leak its proposed period into the input.
    state.period_preview = if controlled_view.is_some() {
        None
    } else {
        period_preview
    };
    if let Some(date) = picked_date {
        accept_range_date(ui, input, state, selected, options, behavior, date);
    }
    if input.clicked_outside(ui, &inner.response) {
        if (!constrained || behavior.masked_input)
            && (state.chosen.contains(&true)
                || behavior.masked_input && state.draft != state.original)
        {
            commit_dates(state.draft, selected, options, behavior);
        }
        state.open = false;
    }
    if state.open {
        input.paint_arrow(ui, state.active, &inner.response);
    } else if !constrained {
        for endpoint in &input.endpoints {
            endpoint.surrender_focus();
        }
    }
}

/// Accept a day from the keyboard or calendar and advance to the other input.
fn accept_range_date(
    ui: &Ui,
    input: &RangeInput,
    state: &mut RangeState,
    selected: &mut [Option<Date>; 2],
    options: DatePickerOptions<'_>,
    behavior: DateRangeBehavior<'_>,
    date: Date,
) {
    let active = state.active;
    state.hovered = None;
    state.period_preview = None;
    let changed = state.draft[active] != Some(date);
    state.draft[active] = Some(date);
    if changed && let Some(notify) = behavior.on_calendar_change {
        notify(
            state.draft,
            [DateRangeEndpoint::Start, DateRangeEndpoint::End][active],
        );
    }
    if behavior.disabled[1 - active] {
        state.open = !commit_dates(state.draft, selected, options, behavior);
        if !state.open {
            input.endpoints[active].surrender_focus();
        }
        return;
    }
    if behavior.order == DateRangeOrder::Constrained && !behavior.masked_input {
        selected[active] = Some(date);
        state.open = selected[1 - active].is_none();
    } else {
        state.chosen[active] = true;
        if state.chosen == [true; 2] && commit_dates(state.draft, selected, options, behavior) {
            state.open = false;
        }
    }
    if state.open {
        state.active = 1 - active;
        if let Some(month) = behavior.default_picker_months[state.active] {
            state.month = left_month(month, options);
        }
        input.endpoints[state.active].request_focus();
        ui.ctx().request_repaint();
    } else if !behavior.masked_input {
        input.endpoints[active].request_focus();
    } else {
        input.endpoints[active].surrender_focus();
    }
}

/// Submit two in-bounds dates in calendar order. Example: December 10 and December 8 become December 8–10.
fn commit_dates(
    draft: [Option<Date>; 2],
    selected: &mut [Option<Date>; 2],
    options: DatePickerOptions<'_>,
    behavior: DateRangeBehavior<'_>,
) -> bool {
    if let Some(value) = valid_range(draft, options, behavior) {
        *selected = value;
        true
    } else {
        false
    }
}

/// Check both endpoints and apply requested ordering before allowing a commit.
fn valid_range(
    mut dates: [Option<Date>; 2],
    options: DatePickerOptions<'_>,
    behavior: DateRangeBehavior<'_>,
) -> Option<[Option<Date>; 2]> {
    if let [Some(first), Some(second)] = dates
        && first > second
    {
        if behavior.disabled.contains(&true) {
            return None;
        }
        match behavior.order {
            DateRangeOrder::AutoSort => dates.swap(0, 1),
            DateRangeOrder::Constrained => return None,
            DateRangeOrder::Preserve => {}
        }
    }
    for (index, date) in dates.into_iter().enumerate() {
        let Some(date) = date else {
            if behavior.allow_empty[index] {
                continue;
            }
            return None;
        };
        if !behavior.disabled[index]
            && (options.min.is_some_and(|min| date < min)
                || options.max.is_some_and(|max| date > max)
                || behavior.disabled_date.is_some_and(|disabled| {
                    disabled(date, (index == 1).then_some(dates[0]).flatten())
                }))
        {
            return None;
        }
    }
    Some(dates)
}

/// Pointer and activation state from the preset column.
pub(super) struct PresetInteraction<T> {
    /// Temporarily previewed preset.
    pub(super) hovered: Option<T>,
    /// Selected preset.
    pub(super) chosen: Option<T>,
}

/// Paint the quick-range list to the left of the date panels.
fn preset_rows(
    ui: &mut Ui,
    id: Id,
    options: DatePickerOptions<'_>,
    behavior: DateRangeBehavior<'_>,
    original: [Option<Date>; 2],
) -> PresetInteraction<[Option<Date>; 2]> {
    if behavior.presets.is_empty() {
        return PresetInteraction {
            hovered: None,
            chosen: None,
        };
    }
    let rows = behavior.presets.iter().map(|preset| {
        let dates = match preset.value {
            DateRangePresetValue::Dates(dates) => dates,
            DateRangePresetValue::Dynamic(resolve) => resolve(),
        };
        let dates = [0, 1].map(|index| {
            if behavior.disabled[index] {
                original[index]
            } else {
                dates[index]
            }
        });
        (preset.label, valid_range(dates, options, behavior))
    });
    draw_range_presets(ui, id, PRESET_WIDTH, 309.0, behavior.preview, rows)
}

/// Draw a shared presets column. Each row carries its valid submission value.
pub(super) fn draw_range_presets<'a, T: Copy>(
    ui: &mut Ui,
    id: Id,
    width: f32,
    height: f32,
    preview: bool,
    rows: impl IntoIterator<Item = (&'a str, Option<T>)>,
) -> PresetInteraction<T> {
    let mut interaction = PresetInteraction {
        hovered: None,
        chosen: None,
    };
    draw_preset_column(
        ui,
        id,
        width,
        height,
        rows,
        Option::is_some,
        |response, value| {
            if response.hovered() && preview {
                interaction.hovered = value;
            }
            if response.clicked() {
                interaction.chosen = value;
            }
        },
    );
    interaction
}

/// Paint the shared date presets surface and report each row's response.
/// Example: a range supplies disabled rows for endpoints outside its bounds.
pub(super) fn draw_preset_column<'a, T>(
    ui: &mut Ui,
    id: Id,
    width: f32,
    height: f32,
    rows: impl IntoIterator<Item = (&'a str, T)>,
    enabled: impl Fn(&T) -> bool,
    mut row: impl FnMut(Response, T),
) {
    let panel = ui
        .vertical(|ui| {
            ui.set_width(width);
            ui.spacing_mut().scroll.fade.strength = 0.0;
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(8, 0))
                .show(ui, |ui| {
                    picker_scroll(ui, id, height - 17.0, |ui| {
                        ui.add_space(8.0);
                        ui.spacing_mut().item_spacing.y = 8.0;
                        for (label, value) in rows {
                            let response = picker_option(
                                ui,
                                PickerOption {
                                    label,
                                    text: None,
                                    selected: false,
                                    active: false,
                                    enabled: enabled(&value),
                                    size: vec2(width - 16.0, 24.0),
                                    padding: 8.0,
                                    role: Role::Button,
                                    suffix: None,
                                },
                            );
                            row(response, value);
                        }
                    });
                });
        })
        .response
        .rect;
    ui.painter().vline(
        panel.right(),
        panel.top()..=panel.top() + height,
        Stroke::new(1.0, Theme::current(ui).hover_fill),
    );
}

/// Shared time popup with separately confirmed endpoint drafts.
#[derive(Clone, Copy, Default)]
struct TimeRangeState {
    /// Whether either endpoint currently owns the panel.
    open: bool,
    /// Start at index 0 or end at index 1.
    active: usize,
    /// Time being edited before confirmation.
    draft: TimeDraft,
    /// Confirmed endpoints waiting for the full range to be submitted.
    pending: [Option<Time>; 2],
    /// Last observed value from the caller.
    source: [Option<Time>; 2],
}

/// Open a common panel for both time inputs. Example: OK on the start advances to the end.
pub(super) fn time_range(
    ui: &mut Ui,
    id: Id,
    labels: [&str; 2],
    selected: &mut [Option<Time>; 2],
    options: TimePickerOptions<'_>,
    behavior: TimeRangeBehavior<'_>,
    commit_partial: bool,
) -> Response {
    let before = *selected;
    let width = if options.show_seconds { 264.0 } else { 236.0 };
    let input = RangeInput::with_disabled(
        ui,
        id,
        options.enabled,
        width,
        options.field,
        behavior.disabled,
        None,
    );
    let state_id = id.with("state");
    let mut state = ui
        .data(|data| data.get_temp::<TimeRangeState>(state_id))
        .unwrap_or_default();
    state.open &= input.endpoint_enabled[state.active];
    let was_open = state.open;
    let baseline = input.enabled && behavior.open.unwrap_or(was_open);
    let mut requested = baseline;
    if !input.endpoint_enabled[state.active] {
        state.active = usize::from(!input.endpoint_enabled[0]);
    }
    let focus_opens = behavior.input_read_only && (baseline || behavior.open.is_none());
    if let Some(index) = input.activated_or_focused(focus_opens, None) {
        requested = true;
        if index != state.active {
            state.active = index;
            state.draft = state.pending[index]
                .map(TimeDraft::from_time)
                .unwrap_or_default();
        }
    }
    state.open = input.enabled && behavior.open.unwrap_or(requested);
    let opening = state.open && !was_open;
    if opening || state.source != *selected {
        state.source = *selected;
        state.pending = *selected;
        state.draft = selected[state.active]
            .map(TimeDraft::from_time)
            .unwrap_or_default();
    }
    let escape = state.open && ui.input(|events| events.key_pressed(egui::Key::Escape));
    if escape {
        requested = false;
        input.endpoints[state.active].surrender_focus();
        state.pending = *selected;
        state.draft = selected[state.active]
            .map(TimeDraft::from_time)
            .unwrap_or_default();
    }
    let clearable = input.has_clear(if state.open { state.pending } else { *selected });
    let cleared = input.clear(ui, clearable, "Clear time range");
    if cleared {
        let pending = state.pending;
        input.clear_values(selected);
        if pending != *selected
            && let Some(notify) = behavior.on_calendar_change
        {
            let source = if pending[0] != selected[0] {
                DateRangeEndpoint::Start
            } else {
                DateRangeEndpoint::End
            };
            notify(*selected, source);
        }
        requested = false;
        input.endpoints[state.active].surrender_focus();
        state.pending = *selected;
        state.draft = selected[state.active]
            .map(TimeDraft::from_time)
            .unwrap_or_default();
    }
    state.open = input.enabled && behavior.open.unwrap_or(requested);
    let values = if state.open { state.pending } else { *selected };
    let times = values.map(|time| {
        time.map(|time| format_temporal(time.format(options.format), || time.to_string()))
    });
    input.paint_with_clear(
        ui,
        labels,
        &times,
        state.open,
        state.active,
        [None; 2],
        "clock-circle",
        clearable,
        behavior.input_read_only,
        behavior.input_read_only,
        None,
        None,
    );
    if state.open {
        let active = state.active;
        let other = state.pending[1 - active];
        let locked = behavior.disabled[1 - active];
        let notify_draft = |time| {
            let mut values = state.pending;
            values[active] = Some(time);
            if let Some(notify) = behavior.on_calendar_change {
                notify(
                    values,
                    [DateRangeEndpoint::Start, DateRangeEndpoint::End][active],
                );
            }
        };
        let notify_ok = |time| {
            let mut values = state.pending;
            values[active] = Some(time);
            if let Some(notify) = behavior.on_ok {
                notify(values);
            }
        };
        // The fixed field constrains submission. The web panel still previews other clock rows.
        let opposite_bound = other.filter(|_| !locked);
        let limits = TimePickerOptions {
            min: options
                .min
                .into_iter()
                .chain(opposite_bound.filter(|_| active == 1))
                .max(),
            max: options
                .max
                .into_iter()
                .chain(opposite_bound.filter(|_| active == 0))
                .min(),
            ..options
        };
        let width = time_panel_width(ui, options.show_seconds);
        let frame = temporal_popup_frame(ui, options.field);
        if let Some(popup) = Popup::from_response(&input.endpoints[active])
            .id(id.with("popup"))
            .anchor(input.global_rect(ui))
            .align(egui::RectAlign::BOTTOM_START)
            .open(true)
            .close_behavior(PopupCloseBehavior::IgnoreClicks)
            .gap(14.0)
            .width(width)
            .frame(egui::Frame::NONE)
            .show(|ui| {
                crate::stacking::register(
                    ui.ctx(),
                    ui.layer_id(),
                    Some(input.endpoints[active].layer_id),
                    crate::stacking::PopupType::DatePicker,
                );
                crate::surface::popup_surface(ui, frame, |ui| {
                    draw_time_panel(
                        ui,
                        id.with(active),
                        &mut state.draft,
                        limits,
                        opening,
                        TimePickerBehavior {
                            show_now: false,
                            preview_on_hover: false,
                            on_calendar_change: Some(&notify_draft),
                            on_ok: Some(&notify_ok),
                            ..Default::default()
                        },
                        0.0,
                    )
                    .0
                })
            })
        {
            if let Some(time) = popup.inner {
                if !locked
                    || other.is_none_or(|fixed| {
                        if active == 0 {
                            time <= fixed
                        } else {
                            time >= fixed
                        }
                    })
                {
                    state.pending[active] = Some(time);
                    if commit_partial {
                        selected[active] = Some(time);
                    } else if locked || other.is_some() {
                        *selected = state.pending;
                    }
                }
                if locked || other.is_some() {
                    requested = false;
                    input.endpoints[active].surrender_focus();
                } else {
                    state.active = 1 - active;
                    // Configured ranges inherit the confirmed clock for the empty endpoint.
                    // The partial-commit entry point gives each endpoint its own zeroed clock.
                    state.draft = if commit_partial {
                        TimeDraft::default()
                    } else {
                        TimeDraft {
                            is_chosen: false,
                            ..TimeDraft::from_time(time)
                        }
                    };
                    input.endpoints[state.active].request_focus();
                }
            }
            requested &=
                !input.clicked_outside(ui, &popup.response) && !popup.response.should_close();
            state.open = input.enabled && behavior.open.unwrap_or(requested);
            if state.open {
                input.paint_arrow(ui, state.active, &popup.response);
            }
        }
    }
    if before != *selected
        && let Some(notify) = behavior.on_change
    {
        notify(*selected);
    }
    if requested != baseline
        && let Some(notify) = behavior.on_open_change
    {
        notify(requested);
    }
    if cleared && let Some(notify) = behavior.on_clear {
        notify();
    }
    state.source = *selected;
    ui.data_mut(|data| data.insert_temp(state_id, state));
    input.response(before != *selected)
}

/// Shared input geometry and hit targets for temporal ranges.
pub(super) struct RangeInput {
    /// Resolved control size and variant.
    appearance: FieldAppearance,
    /// Combined outline and background.
    rect: Rect,
    /// Bounds of each formatted value.
    fields: [Rect; 2],
    /// Independent focus and open actions for the two endpoints.
    pub(super) endpoints: [Response; 2],
    /// Pointer response for the custom separator and its surrounding gap.
    separator_hit: Option<Response>,
    /// Suffix holds the default icon or clear action.
    suffix: Rect,
    /// Whether the two fields can be used.
    enabled: bool,
    /// Whether each endpoint can accept focus and selection.
    pub(super) endpoint_enabled: [bool; 2],
    /// Identifier for an optional clear action.
    id: Id,
}

impl RangeInput {
    /// Reuse an external trigger as the range anchor. Example: the Customize action opens two panels.
    fn from_trigger(
        ui: &Ui,
        id: Id,
        options: DatePickerOptions<'_>,
        behavior: DateRangeBehavior<'_>,
        trigger: &Response,
    ) -> Self {
        let endpoint_enabled = behavior
            .disabled
            .map(|disabled| options.enabled && ui.is_enabled() && !disabled);
        Self {
            appearance: FieldAppearance::new(ui, options.field),
            rect: trigger.rect,
            fields: [trigger.rect; 2],
            endpoints: [trigger.clone(), trigger.clone()],
            separator_hit: None,
            suffix: Rect::NOTHING,
            enabled: endpoint_enabled.contains(&true),
            endpoint_enabled,
            id,
        }
    }

    /// Allocate a joined field with independently disabled endpoints.
    pub(super) fn with_disabled(
        ui: &mut Ui,
        id: Id,
        enabled: bool,
        width: f32,
        options: TemporalFieldOptions,
        disabled: [bool; 2],
        separator: Option<DateRangeSeparator<'_>>,
    ) -> Self {
        let endpoint_enabled = disabled.map(|disabled| enabled && ui.is_enabled() && !disabled);
        let enabled = endpoint_enabled.contains(&true);
        let appearance = FieldAppearance::new(ui, options);
        let height = appearance.height(ThemeMetrics::current(ui));
        let inset = appearance.inset();
        let width = width + appearance.prefix_width() + appearance.suffix_width() - 14.0
            + match appearance.size {
                Size::Small => -8.0,
                Size::Middle => 0.0,
                Size::Large => 24.0,
            };
        let width = appearance.width.unwrap_or(width).max(100.0);
        let (_, rect) = ui.allocate_space(vec2(width.min(ui.available_width().max(100.0)), height));
        let suffix_extra = appearance.suffix_width() - 14.0;
        let field_width =
            ((rect.width() - 50.0 - inset * 2.0 - appearance.prefix_width() - suffix_extra) * 0.5)
                .max(0.0);
        let fields = [0, 1].map(|index| {
            let left = rect.left()
                + inset
                + appearance.prefix_width()
                + index as f32 * (field_width + 32.0);
            Rect::from_min_size(pos2(left, rect.top()), vec2(field_width, height))
        });
        let endpoints = [0, 1].map(|index| {
            let mut target = fields[index];
            if index == 0 {
                target.min.x = rect.left();
            }
            let sense = if endpoint_enabled[index] {
                Sense::click()
            } else {
                Sense::hover()
            };
            ui.interact(target, id.with(("endpoint", index)), sense)
                .on_hover_cursor(if endpoint_enabled[index] {
                    CursorIcon::PointingHand
                } else {
                    CursorIcon::NotAllowed
                })
        });
        let separator_hit = separator.map(|_| {
            let gap = Rect::from_min_max(fields[0].right_top(), fields[1].left_bottom());
            ui.interact(
                gap,
                id.with("separator-hit"),
                if enabled {
                    Sense::CLICK
                } else {
                    Sense::hover()
                },
            )
        });
        let suffix = Rect::from_center_size(
            pos2(
                rect.right() - inset - 5.0 - suffix_extra * 0.5,
                rect.center().y,
            ),
            vec2(24.0 + suffix_extra, height),
        );
        Self {
            appearance,
            rect,
            fields,
            endpoints,
            separator_hit,
            suffix,
            enabled,
            endpoint_enabled,
            id,
        }
    }

    /// Return the clicked endpoint and keep keyboard focus on it. Example: “to” keeps the end active.
    fn activated(&self, open_endpoint: Option<usize>) -> Option<usize> {
        let index = self
            .endpoints
            .iter()
            .position(Response::clicked)
            .or_else(|| {
                if !self.separator_hit.as_ref().is_some_and(Response::clicked) {
                    return None;
                }
                // egui can surrender the field's focus on a click outside the field itself.
                self.endpoints
                    .iter()
                    .zip(self.endpoint_enabled)
                    .position(|(endpoint, enabled)| {
                        enabled && (endpoint.has_focus() || endpoint.lost_focus())
                    })
                    .or(open_endpoint.filter(|&index| self.endpoint_enabled[index]))
                    .or_else(|| self.endpoint_enabled.iter().position(|enabled| *enabled))
            })?;
        self.endpoints[index].request_focus();
        Some(index)
    }

    /// Open a masked endpoint when navigated to with the keyboard. Example: Tab advances to the end.
    pub(super) fn activated_or_focused(
        &self,
        masked: bool,
        open_endpoint: Option<usize>,
    ) -> Option<usize> {
        self.activated(open_endpoint).or_else(|| {
            (masked && self.enabled)
                .then(|| self.endpoints.iter().position(Response::gained_focus))
                .flatten()
        })
    }

    /// Register a clear action only when the range has values and is enabled.
    pub(super) fn clear(&self, ui: &mut Ui, has_value: bool, label: &str) -> bool {
        if !has_value || !self.enabled {
            return false;
        }
        let clear = ui.interact(self.suffix, self.id.with("clear"), Sense::click());
        clear.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        clear.clicked()
    }

    /// Show Clear only when it can remove a value from an enabled endpoint.
    pub(super) fn has_clear<T>(&self, values: [Option<T>; 2]) -> bool {
        values
            .into_iter()
            .zip(self.endpoint_enabled)
            .any(|(value, enabled)| enabled && value.is_some())
    }

    /// Clear only enabled endpoints. A locked end stays in the range.
    pub(super) fn clear_values<T>(&self, values: &mut [Option<T>; 2]) {
        for (value, enabled) in values.iter_mut().zip(self.endpoint_enabled) {
            if enabled {
                *value = None;
            }
        }
    }

    /// Edit the selected field without introducing another set of range hit targets.
    pub(super) fn edit_mask<T: MaskedValue>(
        &self,
        ui: &Ui,
        index: usize,
        value: Option<T>,
        format: &str,
        fallback: &str,
        era: DateEra,
        allowed: impl Fn(T) -> bool,
    ) -> Option<RangeMaskEdit<T>> {
        edit_range_mask(
            ui,
            &self.endpoints[index],
            self.fields[index],
            ThemeMetrics::current(ui).font(self.appearance.size),
            value,
            format,
            fallback,
            era,
            allowed,
        )
    }

    /// Paint the range with an explicitly configured clear affordance.
    pub(super) fn paint_with_clear(
        &self,
        ui: &mut Ui,
        labels: [&str; 2],
        values: &[Option<String>; 2],
        open: bool,
        active: usize,
        preview: [Option<&str>; 2],
        suffix_icon: &str,
        allow_clear: bool,
        masked: bool,
        read_only: bool,
        mask_display: Option<&MaskText>,
        separator: Option<DateRangeSeparator<'_>>,
    ) {
        let rect = self.rect;
        let theme = Theme::current(ui);
        let metrics = ThemeMetrics::current(ui);
        let focused = self.enabled && (open || self.endpoints.iter().any(Response::has_focus));
        let hovered = ui.rect_contains_pointer(rect);
        let affix = self.appearance.affix(theme, self.enabled);
        self.appearance.paint(ui, rect, self.enabled, focused);
        self.appearance.paint_prefix(ui, rect, self.enabled);
        for (index, field) in self.fields.into_iter().enumerate() {
            let value = values[index].as_deref().unwrap_or(labels[index]);
            let pending = preview[index];
            let edit = mask_display.filter(|_| index == active && pending.is_none());
            let enabled = self.endpoint_enabled[index];
            let color =
                if enabled && (edit.is_some() || values[index].is_some() && pending.is_none()) {
                    theme.text
                } else {
                    theme.muted
                };
            let painter = ui.painter().with_clip_rect(field);
            let display = pending
                .or_else(|| edit.map(|edit| edit.text.as_str()))
                .unwrap_or(value);
            let font = metrics.font(self.appearance.size);
            if edit.is_some() || self.appearance.italic {
                let galley = self.appearance.layout_text(ui, display, font, color);
                let origin = pos2(field.left(), field.center().y - galley.size().y * 0.5);
                if let Some(edit) = edit {
                    edit.paint_selection(ui, &painter, &galley, origin);
                }
                painter.galley(origin, galley, color);
            } else {
                painter.text(
                    field.left_center(),
                    Align2::LEFT_CENTER,
                    display,
                    font,
                    color,
                );
            }
            let endpoint = &self.endpoints[index];
            let (role, label) = if masked {
                (Role::TextInput, labels[index])
            } else {
                (Role::ComboBox, value)
            };
            endpoint.widget_info(|| WidgetInfo::labeled(role, enabled, label));
            ui.ctx().accesskit_node_builder(endpoint.id, |node| {
                node.set_expanded(open && index == active);
                if read_only {
                    node.set_read_only();
                }
                if pending.is_some() || edit.is_some() || values[index].is_some() {
                    node.set_value(display);
                }
            });
        }
        let middle = pos2(
            (self.fields[0].right() + self.fields[1].left()) * 0.5,
            rect.center().y,
        );
        if let Some(separator) = separator {
            let slot = Rect::from_center_size(middle, vec2(16.0, 16.0));
            // Standard text line boxes are taller than the slot. Center them in the field before clipping.
            let layout = Rect::from_center_size(middle, vec2(slot.width(), rect.height()));
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(self.id.with("separator"))
                    .max_rect(layout)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            child.set_clip_rect(slot.intersect(ui.clip_rect()));
            separator(&mut child);
        } else {
            range_icon(ui, "swap-right", IconStyle::Outlined, middle, 14.0, affix);
        }
        let clearing = allow_clear && self.enabled && hovered && values.iter().any(Option::is_some);
        self.appearance.paint_suffix(
            ui,
            self.suffix.center(),
            suffix_icon,
            clearing,
            self.enabled,
        );
        if open {
            let field = self.fields[active];
            let underline = Rect::from_min_size(
                pos2(field.left(), rect.bottom() - 2.0),
                vec2(field.width(), 2.0),
            );
            ui.painter()
                .rect_filled(underline, 0, self.appearance.accent(theme).normal);
        }
    }

    /// Return the combined input in the same coordinates as its popup.
    pub(super) fn global_rect(&self, ui: &Ui) -> Rect {
        ui.ctx()
            .layer_transform_to_global(ui.layer_id())
            .map_or(self.rect, |transform| transform * self.rect)
    }

    /// Detect a click outside both the input fields and the popup.
    pub(super) fn clicked_outside(&self, ui: &Ui, popup: &Response) -> bool {
        let input_rect = self.global_rect(ui);
        ui.input(|input| {
            input.pointer.any_click()
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|point| !input_rect.contains(point) && !popup.rect.contains(point))
        })
    }

    /// Point the popup arrow toward the active field's leading edge.
    pub(super) fn paint_arrow(&self, ui: &Ui, active: usize, popup: &Response) {
        let mut marker = self.endpoints[active].clone();
        marker.rect = Rect::from_center_size(
            self.fields[active].left_center() + vec2(21.0, 0.0),
            vec2(18.0, self.rect.height()),
        );
        crate::overlays::popup_arrow(&marker, popup, Theme::current(ui).surface);
    }

    /// Combine both hit targets into the public widget response.
    pub(super) fn response(self, changed: bool) -> Response {
        let [first, second] = self.endpoints;
        let mut response = first.union(second);
        if changed {
            response.mark_changed();
        }
        response
    }
}

/// Paint an official range affix icon. Example: swap-right separates the date inputs.
fn range_icon(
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
