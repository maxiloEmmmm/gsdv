use egui::{Id, Ui};
use egui_antd::{
    Button, FormAction, FormEvent, FormIssue, FormLayoutOptions, FormPathSegment, FormPathState,
    FormValue, Input, InputStatus, Status, TextKind, alert, form_paths_with_actions, typography,
};

use FormPathSegment::Key;

/// Primary password path observed by the confirmation field.
const PASSWORD: &[FormPathSegment<'static>] = &[Key("password")];
/// Confirmation field path observed by the preview.
const CONFIRM: &[FormPathSegment<'static>] = &[Key("password2")];
/// URL field used by the warning and minimum length rules.
const URL: &[FormPathSegment<'static>] = &[Key("url")];

/// Observe validation and rendering dependencies independently.
/// Example: changing Password revalidates the confirmation and refreshes both preview values.
pub(super) fn dependencies(ui: &mut Ui, id: Id) {
    let mut state = load(ui, id);
    ui.set_max_width(600.0);
    alert(
        ui,
        Status::Info,
        " Try modify `Password2` and then modify `Password`",
        "",
        false,
    );
    ui.add_space(8.0);
    let mut confirm = super::field(id, "Confirm Password", CONFIRM, &[confirm_matches]);
    confirm.dependencies = &[PASSWORD];
    form_paths_with_actions(
        ui,
        id,
        &mut state,
        FormLayoutOptions {
            input_width: 600.0,
            ..Default::default()
        },
        |ui, editor| {
            editor.input(
                ui,
                super::field(id, "Password", PASSWORD, &[password_required]),
            );
            editor.input(ui, confirm);
        },
        |_, _| None,
    );
    ui.add_space(12.0);
    typography(ui, TextKind::Body, "Only Update when password2 updated:");
    let password2 = text_at(&state, CONFIRM);
    let value = if password2.is_empty() {
        "{}".to_owned()
    } else {
        format!(
            "{{\n  \"password\": {:?},\n  \"password2\": {:?}\n}}",
            text_at(&state, PASSWORD),
            password2
        )
    };
    egui::Frame::new()
        .fill(egui_antd::Theme::current(ui).disabled_fill)
        .inner_margin(9)
        .corner_radius(4)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            typography(ui, TextKind::Body, value);
        });
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Validate URL format as a warning while enforcing required and length rules.
/// Example: a six-letter value warns and submits, while a three-letter value fails.
pub(super) fn warning(ui: &mut Ui, id: Id) {
    let mut state = load(ui, id);
    let notice_id = id.with("notice");
    let mut feedback = ui
        .data(|data| data.get_temp::<egui_antd::Feedback>(notice_id))
        .unwrap_or_default();
    let mut fill = false;
    let (_, event) = form_paths_with_actions(
        ui,
        id,
        &mut state,
        FormLayoutOptions::default(),
        |ui, editor| {
            editor.field_with(
                ui,
                super::field(id, "URL", URL, &[url_required, url_warning, url_length]),
                |ui, label, status, value| {
                    let mut value = value
                        .and_then(FormValue::as_text)
                        .unwrap_or_default()
                        .to_owned();
                    let response = ui.add(
                        Input::new(&mut value)
                            .labelled_by(label)
                            .placeholder("input placeholder")
                            .status(status)
                            .width(ui.available_width()),
                    );
                    let change = response.changed().then_some(FormValue::Text(value));
                    (response, change)
                },
            );
        },
        |ui, _| {
            ui.horizontal(|ui| {
                let submit = ui.add(Button::primary("Submit")).clicked();
                fill = ui.add(Button::new("Fill")).clicked();
                submit.then_some(FormAction::Submit)
            })
            .inner
        },
    );
    if fill {
        state
            .values
            .set(URL, FormValue::Text("https://taobao.com/".into()));
        state.validate_field(&super::field(
            id,
            "URL",
            URL,
            &[url_required, url_warning, url_length],
        ));
    }
    match event {
        Some(FormEvent::Finish) => feedback.message(ui.ctx(), Status::Success, "Submit success!"),
        Some(FormEvent::Invalid) => feedback.message(ui.ctx(), Status::Error, "Submit failed!"),
        _ => {}
    }
    feedback.show(ui.ctx(), notice_id);
    ui.data_mut(|data| {
        data.insert_temp(id, state);
        data.insert_temp(notice_id, feedback);
    });
}

/// Retrieve the form or create the empty baseline. Example: a new form has no stored values.
fn load(ui: &Ui, id: Id) -> FormPathState {
    ui.data(|data| data.get_temp::<FormPathState>(id))
        .unwrap_or_else(|| FormPathState::new(FormValue::default()))
}

/// Read text through the named path. Example: the password path returns the current password.
fn text_at<'a>(state: &'a FormPathState, path: &[FormPathSegment<'_>]) -> &'a str {
    state
        .values
        .get(path)
        .and_then(FormValue::as_text)
        .unwrap_or_default()
}

/// Require a password. Example: blank input yields the field's required error.
fn password_required(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "'password' is required")
}

/// Require a matching confirmation. Example: x and y display the mismatch error.
fn confirm_matches(
    _: &FormValue,
    value: Option<&FormValue>,
    dependencies: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "'password2' is required").or_else(|| {
        let primary = dependencies
            .first()
            .copied()
            .flatten()
            .and_then(FormValue::as_text);
        (value.and_then(FormValue::as_text) != primary).then(|| FormIssue {
            status: InputStatus::Error,
            message: "The new password that you entered do not match!".into(),
        })
    })
}

/// Require a URL to be entered. Example: an empty value blocks submission.
fn url_required(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "'url' is required")
}

/// Keep URL formatting issues nonblocking. Example: abcdef warns without blocking submission.
fn url_warning(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    let value = value
        .and_then(FormValue::as_text)
        .filter(|value| !value.is_empty())?;
    let valid = value.split_once("://").is_some_and(|(scheme, host)| {
        matches!(scheme, "https" | "http" | "ftp")
            && !host.is_empty()
            && !host.contains(char::is_whitespace)
    });
    (!valid).then(|| FormIssue {
        status: InputStatus::Warning,
        message: "'url' is not a valid url".into(),
    })
}

/// Enforce the example's minimum length. Example: abc blocks submission.
fn url_length(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    let value = value
        .and_then(FormValue::as_text)
        .filter(|value| !value.is_empty())?;
    (value.chars().count() < 6).then(|| FormIssue {
        status: InputStatus::Error,
        message: "'url' must be at least 6 characters".into(),
    })
}
