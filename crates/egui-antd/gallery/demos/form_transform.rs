use chrono::{DateTime, Utc};
use egui::{Id, Ui};
use egui_antd::{
    Date, DatePickerBehavior, DatePickerOptions, FormEvent, FormIssue, FormLayout,
    FormLayoutOptions, FormPathField, FormPathSegment, FormPathState, FormTrigger, FormValue,
    InputStatus, TemporalFieldOptions, TextKind, date_picker_configured, form_paths, typography,
};

/// The stored value of the date picker.
const DATE: &[FormPathSegment<'static>] = &[FormPathSegment::Key("date")];

/// Date field and its last submission message.
#[derive(Clone)]
struct Demo {
    /// Date stored as either an initial number or a normalized timestamp string.
    form: FormPathState,
    /// Latest submitted value and its type.
    submitted: Option<String>,
}

/// Round-trip a stored timestamp through a typed date control.
/// Example: the selected January 15 date submits the string `"1705276800000"`.
pub(super) fn show(ui: &mut Ui, id: Id) {
    let initial_date = Date::from_ymd_opt(2024, 1, 1).expect("January 1, 2024 is a valid date");
    let mut demo = ui
        .data(|data| data.get_temp::<Demo>(id))
        .unwrap_or_else(|| {
            let mut initial = FormValue::default();
            initial.set(DATE, FormValue::Number(timestamp(initial_date) as f64));
            Demo {
                form: FormPathState::new(initial),
                submitted: None,
            }
        });
    let (_, event) = form_paths(
        ui,
        id,
        &mut demo.form,
        FormLayoutOptions {
            layout: FormLayout::Horizontal,
            label_width: 200.0,
            ..Default::default()
        },
        |ui, editor| {
            editor.field_with_transform(
                ui,
                FormPathField {
                    id: id.with("date"),
                    path: DATE,
                    label: "Date",
                    required: true,
                    rules: &[required_date],
                    trigger: FormTrigger::Change,
                    dependencies: &[],
                    preserve: true,
                },
                stored_date,
                |ui, label_id, status, mut selected| {
                    let response = date_picker_configured(
                        ui,
                        label_id.with("picker"),
                        "Select date",
                        initial_date,
                        &mut selected,
                        DatePickerOptions {
                            field: TemporalFieldOptions {
                                status,
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                        DatePickerBehavior {
                            allow_clear: true,
                            ..Default::default()
                        },
                    );
                    let event = response
                        .changed()
                        .then(|| (selected, selected.map(|date| date.to_string())));
                    (response, event)
                },
                |(date, _date_text)| {
                    date.map_or(FormValue::Null, |date| {
                        FormValue::Number(timestamp(date) as f64)
                    })
                },
                |value, _, _| match value {
                    FormValue::Number(value) => FormValue::Text(format!("{value:.0}")),
                    value => value,
                },
            );
        },
    );
    match event {
        Some(FormEvent::Finish) => {
            demo.submitted = match demo.form.registered_values().get(DATE) {
                Some(FormValue::Text(value)) => {
                    Some(format!("Submitted timestamp: {value} (string)"))
                }
                Some(FormValue::Number(value)) => {
                    Some(format!("Submitted timestamp: {value:.0} (number)"))
                }
                _ => None,
            };
        }
        Some(_) => demo.submitted = None,
        None => {}
    }
    if let Some(message) = &demo.submitted {
        typography(ui, TextKind::Body, message);
    }
    ui.data_mut(|data| data.insert_temp(id, demo));
}

/// Convert either timestamp representation to a UTC calendar date.
/// Example: the string `"1704067200000"` becomes 2024-01-01.
fn stored_date(value: Option<&FormValue>) -> Option<Date> {
    let millis = match value? {
        FormValue::Number(value) if value.is_finite() && value.fract() == 0.0 => *value as i64,
        FormValue::Text(value) => value.parse().ok()?,
        _ => return None,
    };
    DateTime::<Utc>::from_timestamp_millis(millis).map(|date| date.date_naive())
}

/// Convert a calendar date to milliseconds at UTC midnight. Example: 1970-01-01 becomes zero.
fn timestamp(date: Date) -> i64 {
    date.and_time(chrono::NaiveTime::MIN)
        .and_utc()
        .timestamp_millis()
}

/// Require a valid stored date. Example: clearing the picker yields "Select a date".
fn required_date(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    stored_date(value).is_none().then(|| FormIssue {
        status: InputStatus::Error,
        message: "Select a date".into(),
    })
}
