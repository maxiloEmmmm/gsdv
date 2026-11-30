use std::cell::Cell;

use egui::{Align, Id, Layout, Ui};
use egui_antd::{
    Button, ButtonVariant, FormAction, FormEvent, FormIssue, FormLayout, FormLayoutOptions,
    FormPathSegment, FormPathState, FormValue, IconStyle, Input, InputStatus, OfficialIcon,
    TextKind, checkbox, form_paths_with_actions, typography,
};

use FormPathSegment::Key;

/// Draw a login form. Example: Inline login requires valid credentials before enabling its action.
pub(super) fn show(ui: &mut Ui, id: Id, inline: bool) {
    let username = [Key("username")];
    let password = [Key("password")];
    let remember = [Key("remember")];
    let mut state = ui
        .data(|data| data.get_temp::<FormPathState>(id))
        .unwrap_or_else(|| {
            let mut initial = FormValue::default();
            if !inline {
                initial.set(&remember, FormValue::Boolean(true));
            }
            FormPathState::new(initial)
        });
    let mut message = ui
        .data(|data| data.get_temp::<Option<String>>(id))
        .flatten();
    let valid = Cell::new(false);
    if !inline {
        ui.set_max_width(360.0);
    }
    let width = if inline { 184.0 } else { 360.0 };
    let layout = FormLayoutOptions {
        layout: if inline {
            FormLayout::Inline
        } else {
            FormLayout::Vertical
        },
        input_width: width,
        ..Default::default()
    };
    let (_, event) = form_paths_with_actions(
        ui,
        id,
        &mut state,
        layout,
        |ui, editor| {
            for (label, path, icon, hidden) in [
                ("Username", &username, "user", false),
                ("Password", &password, "lock", true),
            ] {
                let rules: &[egui_antd::FormPathRule] = match (inline, hidden) {
                    (true, false) => &[super::username_required],
                    (true, true) => &[super::password_required],
                    (false, false) => &[username_required],
                    (false, true) => &[password_required],
                };
                editor.field_with(
                    ui,
                    super::field(id.with(label), "", path, rules),
                    |ui, _, status, value| {
                        let mut value = value
                            .and_then(FormValue::as_text)
                            .unwrap_or_default()
                            .to_owned();
                        let mut input = Input::new(&mut value)
                            .status(status)
                            .width(width)
                            .placeholder(label)
                            .password(hidden);
                        if let Some(icon) = OfficialIcon::find(icon, IconStyle::Outlined) {
                            input = input.prefix_icon(icon);
                        }
                        let response = ui.add(input).accessible_name(label);
                        let change = response.changed().then_some(FormValue::Text(value));
                        (response, change)
                    },
                );
            }
            if inline {
                valid.set(editor.can_submit());
                editor.submit_on_enter(valid.get());
            } else {
                ui.horizontal(|ui| {
                    editor.field_with(
                        ui,
                        super::field(id, "", &remember, &[]),
                        |ui, _, _, value| {
                            let mut checked = matches!(value, Some(FormValue::Boolean(true)));
                            let response = checkbox(ui, "Remember me", &mut checked);
                            let change = response.changed().then_some(FormValue::Boolean(checked));
                            (response, change)
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add(Button::new("Forgot password").variant(ButtonVariant::Link))
                    });
                });
            }
        },
        |ui, enabled| {
            let submit = ui
                .add(
                    Button::primary("Log in")
                        .enabled(enabled && (!inline || valid.get()))
                        .block(!inline),
                )
                .clicked();
            if !inline {
                ui.horizontal(|ui| {
                    typography(ui, TextKind::Body, "or");
                    ui.add(Button::new("Register now!").variant(ButtonVariant::Link));
                });
            }
            submit.then_some(FormAction::Submit)
        },
    );
    if let Some(event) = event {
        message = (event == FormEvent::Finish).then(|| {
            let name = state
                .values
                .get(&username)
                .and_then(FormValue::as_text)
                .unwrap_or_default();
            format!("Signed in as {name}.")
        });
    }
    if let Some(message) = &message {
        typography(ui, TextKind::Body, message);
    }
    ui.data_mut(|data| {
        data.insert_temp(id, state);
        data.insert_temp(id, message);
    });
}

/// Require an account name. Example: an empty username yields the prompt.
fn username_required(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "Please input your Username!")
}

/// Require a password. Example: an empty password yields the prompt.
fn password_required(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "Please input your Password!")
}
