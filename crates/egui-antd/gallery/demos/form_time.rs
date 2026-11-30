use egui::{Id, Response, Ui};
use egui_antd::{
    Button, Date, DatePanel, DatePanelPickerOptions, DatePickerBehavior, DatePickerOptions,
    DateTime, DateTimePickerOptions, DateTimeRangeOptions, FormAction, FormEvent, FormIssue,
    FormLayout, FormLayoutOptions, FormPathEditor, FormPathSegment, FormPathState, FormValue,
    InputStatus, TemporalFieldOptions, TextKind, Time, TimePickerBehavior, TimePickerOptions,
    date_picker_configured, date_picker_panel_configured, date_range_picker_configured,
    date_time_picker, date_time_range_picker, form_field_with, form_paths_with_actions,
    time_picker_configured, typography,
};

use FormPathSegment::Key;

/// Bind the six temporal fields and format their values on submit.
/// Example: selecting a November day in MonthPicker submits the month as `2026-11`.
pub(super) fn show(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<FormPathState>(id))
        .unwrap_or_else(|| FormPathState::new(FormValue::default()));
    let mut submitted = ui
        .data(|data| data.get_temp::<Option<String>>(id))
        .flatten();
    let initial = chrono::Local::now().date_naive();
    let layout = FormLayoutOptions {
        layout: FormLayout::Horizontal,
        label_width: 200.0,
        input_width: 400.0,
        ..Default::default()
    };
    ui.set_max_width(600.0);
    let (_, event) = form_paths_with_actions(
        ui,
        id,
        &mut state,
        layout,
        |ui, editor| {
            editor.submit_on_enter(false);
            field(
                ui,
                editor,
                id,
                "date-picker",
                "DatePicker",
                |ui, id, status, value| {
                    let mut date = read(value);
                    let response = date_picker_configured(
                        ui,
                        id,
                        "Select date",
                        initial,
                        &mut date,
                        date_options(status, 137.0),
                        DatePickerBehavior {
                            allow_clear: true,
                            ..Default::default()
                        },
                    );
                    let change = response.changed().then(|| store(date));
                    (response, change)
                },
            );
            field(
                ui,
                editor,
                id,
                "date-time-picker",
                "DatePicker[showTime]",
                |ui, id, status, value| {
                    let mut date_time = read(value);
                    let response = date_time_picker(
                        ui,
                        id,
                        "Select date",
                        initial,
                        &mut date_time,
                        date_time_options(status, 203.0),
                    )
                    .accessible_name("Select date and time");
                    let change = response.changed().then(|| store(date_time));
                    (response, change)
                },
            );
            field(
                ui,
                editor,
                id,
                "month-picker",
                "MonthPicker",
                |ui, id, status, value| {
                    let mut month: Option<Date> = read(value);
                    let response = date_picker_panel_configured(
                        ui,
                        id,
                        "Select month",
                        initial,
                        &mut month,
                        DatePanel::Month,
                        DatePanelPickerOptions {
                            field: temporal_field(status, 137.0),
                            allow_clear: true,
                            ..Default::default()
                        },
                    );
                    let change = response.changed().then(|| store(month));
                    (response, change)
                },
            );
            field(
                ui,
                editor,
                id,
                "range-picker",
                "RangePicker",
                |ui, id, status, value| {
                    let mut dates = read_range(value);
                    let response = date_range_picker_configured(
                        ui,
                        id,
                        ["Start date", "End date"],
                        initial,
                        &mut dates,
                        date_options(status, 264.0),
                        Default::default(),
                    );
                    let change = response.changed().then(|| store_range(dates));
                    (response, change)
                },
            );
            field(
                ui,
                editor,
                id,
                "range-time-picker",
                "RangePicker[showTime]",
                |ui, id, status, value| {
                    let mut date_times = read_range::<DateTime>(value);
                    let response = date_time_range_picker(
                        ui,
                        id,
                        ["Start date", "End date"],
                        initial,
                        &mut date_times,
                        DateTimeRangeOptions {
                            picker: date_time_options(status, 396.0),
                            ..Default::default()
                        },
                    );
                    let change = response.changed().then(|| store_range(date_times));
                    (response, change)
                },
            );
            field(
                ui,
                editor,
                id,
                "time-picker",
                "TimePicker",
                |ui, id, status, value| {
                    let mut time: Option<Time> = read(value);
                    let response = time_picker_configured(
                        ui,
                        id,
                        "Select time",
                        &mut time,
                        TimePickerOptions {
                            field: temporal_field(status, 123.0),
                            ..Default::default()
                        },
                        TimePickerBehavior {
                            allow_clear: true,
                            ..Default::default()
                        },
                    );
                    let change = response.changed().then(|| store(time));
                    (response, change)
                },
            );
        },
        |ui, enabled| {
            form_field_with(ui, "", false, None, layout, |ui, _, _| {
                ui.add(Button::primary("Submit").enabled(enabled))
                    .clicked()
                    .then_some(FormAction::Submit)
            })
        },
    );
    if let Some(event) = event {
        submitted = (event == FormEvent::Finish).then(|| submit_text(&state.registered_values()));
    }
    if let Some(message) = &submitted {
        typography(ui, TextKind::Body, message);
    }
    ui.data_mut(|data| {
        data.insert_temp(id, state);
        data.insert_temp(id, submitted);
    });
}

/// Connect a temporal control to the required form field. Example: a cleared range displays an error.
fn field(
    ui: &mut Ui,
    editor: &mut FormPathEditor<'_>,
    id: Id,
    name: &str,
    label: &str,
    control: impl FnOnce(&mut Ui, Id, InputStatus, Option<&FormValue>) -> (Response, Option<FormValue>),
) {
    editor.field_with(
        ui,
        super::field(id.with(name), label, &[Key(name)], &[required]),
        control,
    );
}

/// Require a single value or both range endpoints. Example: a range with an empty end fails validation.
fn required(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    let valid = match value {
        Some(FormValue::Array(values)) => {
            values.len() == 2 && values.iter().all(|value| value.as_text().is_some())
        }
        Some(value) => value.as_text().is_some(),
        None => false,
    };
    (!valid).then(|| FormIssue {
        status: InputStatus::Error,
        message: "Please select time!".into(),
    })
}

/// Match the web control width and apply its error status. Example: a day picker is 137 points wide.
fn temporal_field(status: InputStatus, width: f32) -> TemporalFieldOptions {
    TemporalFieldOptions {
        status,
        width: Some(width),
        ..Default::default()
    }
}

/// Use the ISO day format shared by both date controls. Example: November 13 displays as 2026-11-13.
fn date_options(status: InputStatus, width: f32) -> DatePickerOptions<'static> {
    DatePickerOptions {
        field: temporal_field(status, width),
        ..Default::default()
    }
}

/// Use the ISO date and time style with the form field's status. Example: 2026-11-13 00:00:00.
fn date_time_options(status: InputStatus, width: f32) -> DateTimePickerOptions<'static> {
    DateTimePickerOptions {
        date: date_options(status, width),
        calendar: DatePickerBehavior {
            allow_clear: true,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Parse a value kept in the model as ISO text. Example: `2026-11-13` becomes a date.
fn read<T: std::str::FromStr>(value: Option<&FormValue>) -> Option<T> {
    value.and_then(FormValue::as_text)?.parse().ok()
}

/// Keep a value without losing precision. Example: a cleared field becomes Null.
fn store(value: Option<impl std::fmt::Debug>) -> FormValue {
    // Chrono parses its Debug representation, which separates a date and time with T.
    value.map_or(FormValue::Null, |value| {
        FormValue::Text(format!("{value:?}"))
    })
}

/// Read each endpoint independently. Example: a missing range yields `[None, None]`.
fn read_range<T: std::str::FromStr>(value: Option<&FormValue>) -> [Option<T>; 2] {
    match value {
        Some(FormValue::Array(values)) => [0, 1].map(|index| read(values.get(index))),
        _ => [None, None],
    }
}

/// Store both endpoint values in order. Example: the date range produces a two-item array.
fn store_range(values: [Option<impl std::fmt::Debug>; 2]) -> FormValue {
    FormValue::Array(values.into_iter().map(store).collect())
}

/// Format the submitted values as the original demo does. Example: a month loses its day.
fn submit_text(values: &FormValue) -> String {
    let date: Date = read(values.get(&[Key("date-picker")])).expect("validated date");
    let date_time: DateTime =
        read(values.get(&[Key("date-time-picker")])).expect("validated date and time");
    let month: Date = read(values.get(&[Key("month-picker")])).expect("validated month");
    let [start, end] = read_range::<Date>(values.get(&[Key("range-picker")]))
        .map(|value| value.expect("validated date range"));
    let [start_time, end_time] = read_range::<DateTime>(values.get(&[Key("range-time-picker")]))
        .map(|value| value.expect("validated date and time range"));
    let time: Time = read(values.get(&[Key("time-picker")])).expect("validated time");
    format!(
        "Submitted {date} · {date_time} · {} · {start} / {end} · {start_time} / {end_time} · {time}",
        month.format("%Y-%m"),
    )
}
