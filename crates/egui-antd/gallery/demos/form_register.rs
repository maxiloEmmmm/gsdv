use egui::{Id, Response, Ui};
use egui_antd::{
    Branch, Button, CascaderOptions, CascaderValue, CompletionOption, CompletionOptions,
    FormAction, FormEvent, FormFeedback, FormIssue, FormLabelTooltip, FormLayout,
    FormLayoutOptions, FormPathEditor, FormPathFieldOptions, FormPathSegment, FormPathState,
    FormValue, Input, InputNumberFieldOptions, InputStatus, OptionItem, PasswordOptions,
    SelectMode, SelectOptions, SelectPresentation, SpaceCompactOptions, TextKind,
    auto_complete_with, cascader_with, checkbox, form_field_with, form_paths_with_actions,
    input_number_optional, input_password_with, select_with, space_compact, typography,
};

use FormPathSegment::Key;

/// Path used to revalidate the confirmation when the password changes.
const PASSWORD: &[FormPathSegment<'static>] = &[Key("password")];
/// Cascader path labels displayed to the user.
const RESIDENCES: &[Branch<'static>] = &[
    Branch {
        label: "Zhejiang",
        children: &[Branch {
            label: "Hangzhou",
            children: &[Branch {
                label: "West Lake",
                children: &[],
            }],
        }],
    },
    Branch {
        label: "Jiangsu",
        children: &[Branch {
            label: "Nanjing",
            children: &[Branch {
                label: "Zhong Hua Men",
                children: &[],
            }],
        }],
    },
];
/// Value arrays submitted for the two residence branches.
const RESIDENCE_VALUES: [[&str; 3]; 2] = [
    ["zhejiang", "hangzhou", "xihu"],
    ["jiangsu", "nanjing", "zhonghuamen"],
];

/// Render the official registration controls as one structured form.
/// Example: the confirmation error clears when Password and Confirm Password match.
pub(super) fn show(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<FormPathState>(id))
        .unwrap_or_else(|| {
            let mut initial = FormValue::default();
            initial.set(&[Key("residence")], text_array(&RESIDENCE_VALUES[0]));
            initial.set(&[Key("phone"), Key("prefix")], FormValue::Text("86".into()));
            initial.set(
                &[Key("donation"), Key("currency")],
                FormValue::Text("USD".into()),
            );
            FormPathState::new(initial)
        });
    let mut summary = ui
        .data(|data| data.get_temp::<Option<String>>(id))
        .flatten();
    ui.set_max_width(600.0);
    let layout = FormLayoutOptions {
        layout: FormLayout::Horizontal,
        label_width: 200.0,
        input_width: 400.0,
        ..Default::default()
    };
    let (_, event) = form_paths_with_actions(
        ui,
        id,
        &mut state,
        layout,
        |ui, editor| {
            editor.input(
                ui,
                super::field(id, "E-mail", &[Key("email")], &[email_rule]),
            );
            let password = super::field(id, "Password", PASSWORD, &[password_rule]);
            let mut repeat =
                super::field(id, "Confirm Password", &[Key("confirm")], &[confirm_rule]);
            repeat.dependencies = &[PASSWORD];
            for field in [password, repeat] {
                let name = field.label;
                let validated = editor.validation_visible(field.id);
                editor.field(ui, field, |ui, control_id, status, value| {
                    let mut text = text(value).to_owned();
                    let mut visible = ui
                        .data(|data| data.get_temp::<bool>(control_id))
                        .unwrap_or_default();
                    let response = input_password_with(
                        ui,
                        name,
                        &mut text,
                        &mut visible,
                        PasswordOptions {
                            width: layout.input_width,
                            status,
                            feedback: match status {
                                InputStatus::Error => FormFeedback::Error,
                                InputStatus::Warning => FormFeedback::Warning,
                                _ if validated => FormFeedback::Success,
                                _ => FormFeedback::None,
                            },
                            ..Default::default()
                        },
                    );
                    ui.data_mut(|data| data.insert_temp(control_id, visible));
                    let changed = response.changed().then_some(FormValue::Text(text));
                    (response, changed)
                });
            }
            editor.field_with(
                ui,
                super::field(id, "Nickname", &[Key("nickname")], &[nickname_rule]),
                FormPathFieldOptions {
                    tooltip: Some(FormLabelTooltip::new(
                        "What do you want others to call you?",
                    )),
                    ..Default::default()
                },
                |ui, label, status, value| {
                    let mut value = text(value).to_owned();
                    let response = ui.add(
                        Input::new(&mut value)
                            .labelled_by(label)
                            .status(status)
                            .width(layout.input_width),
                    );
                    let changed = response.changed().then_some(FormValue::Text(value));
                    (response, changed)
                },
            );
            editor.field(
                ui,
                super::field(
                    id,
                    "Habitual Residence",
                    &[Key("residence")],
                    &[residence_rule],
                ),
                |ui, picker, status, value| {
                    let mut path = RESIDENCE_VALUES
                        .iter()
                        .position(|branch| Some(text_array(branch)) == value.cloned())
                        .map_or_else(Vec::new, |index| vec![index, 0, 0]);
                    let response = cascader_with(
                        ui,
                        picker,
                        "Habitual Residence",
                        RESIDENCES,
                        CascaderValue::Path(&mut path),
                        CascaderOptions {
                            allow_clear: true,
                            presentation: SelectPresentation {
                                status,
                                field_width: Some(layout.input_width),
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                    );
                    let changed = response.changed().then(|| {
                        path.first().map_or(FormValue::Null, |index| {
                            text_array(&RESIDENCE_VALUES[*index])
                        })
                    });
                    (response, changed)
                },
            );
            phone(ui, editor, id, layout);
            donation(ui, editor, id, layout);
            editor.field(
                ui,
                super::field(id, "Website", &[Key("website")], &[website_rule]),
                |ui, _, status, value| {
                    let mut value = text(value).to_owned();
                    let domain_names =
                        [".com", ".org", ".net"].map(|domain| format!("{value}{domain}"));
                    let options = domain_names.each_ref().map(|name| CompletionOption {
                        label: name,
                        value: name,
                        enabled: true,
                    });
                    let width = layout.input_width;
                    let response = auto_complete_with(
                        ui,
                        "Website",
                        &mut value,
                        &options,
                        CompletionOptions {
                            placeholder: "website",
                            status,
                            input: Some(&|input| input.width(width)),
                            ..Default::default()
                        },
                    );
                    let changed = response.changed().then_some(FormValue::Text(value));
                    (response, changed)
                },
            );
            editor.field(
                ui,
                super::field(id, "Intro", &[Key("intro")], &[intro_rule]),
                |ui, label, status, value| {
                    let mut value = text(value).to_owned();
                    let response = ui
                        .add(
                            Input::new(&mut value)
                                .labelled_by(label)
                                .multiline(2)
                                .show_count(true)
                                .max_length(100)
                                .status(status)
                                .width(layout.input_width),
                        )
                        .accessible_name("Intro");
                    let changed = response.changed().then_some(FormValue::Text(value));
                    (response, changed)
                },
            );
            editor.field(
                ui,
                super::field(id, "Gender", &[Key("gender")], &[gender_rule]),
                |ui, id, status, value| {
                    choice(
                        ui,
                        id,
                        "select your gender",
                        &["Male", "Female", "Other"],
                        &["male", "female", "other"],
                        value,
                        status,
                        layout.input_width,
                    )
                },
            );
            form_field_with(ui, "Captcha", false, &[], layout, None, |ui, _, _| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    editor.field_with(
                        ui,
                        super::field(id, "", &[Key("captcha")], &[captcha_rule]),
                        FormPathFieldOptions {
                            layout: Some(FormLayoutOptions::default()),
                            ..Default::default()
                        },
                        |ui, _, status, value| {
                            let mut text = text(value).to_owned();
                            let response = ui
                                .add(Input::new(&mut text).status(status).width(196.0))
                                .accessible_name("Captcha");
                            let changed = response.changed().then_some(FormValue::Text(text));
                            (response, changed)
                        },
                    );
                    ui.add(Button::new("Get captcha"));
                });
                typography(
                    ui,
                    TextKind::Secondary,
                    "We must make sure that your are a human.",
                );
            });
            let mut agreement = super::field(
                id.with("agreement"),
                "",
                &[Key("agreement")],
                &[agreement_rule],
            );
            agreement.required = false;
            editor.field(ui, agreement, |ui, _, _, value| {
                let mut agreed = matches!(value, Some(FormValue::Boolean(true)));
                let response = checkbox(ui, "I have read the agreement", &mut agreed);
                let changed = response.changed().then_some(FormValue::Boolean(agreed));
                (response, changed)
            });
        },
        |ui, enabled| {
            form_field_with(ui, "", false, &[], layout, None, |ui, _, _| {
                ui.add(Button::primary("Register").enabled(enabled))
                    .clicked()
                    .then_some(FormAction::Submit)
            })
        },
    );
    if event == Some(FormEvent::Finish) {
        let values = state.registered_values();
        summary = Some(format!(
            "Registered {} · {} · {} · +{} {} · {}",
            text(values.get(&[Key("email")])),
            text(values.get(&[Key("nickname")])),
            text(values.get(&[Key("website")])),
            text(values.get(&[Key("phone"), Key("prefix")])),
            text(values.get(&[Key("phone"), Key("phone")])),
            text(values.get(&[Key("gender")])),
        ));
    }
    if let Some(summary) = &summary {
        typography(ui, TextKind::Body, summary);
    }
    ui.data_mut(|data| {
        data.insert_temp(id, state);
        data.insert_temp(id, summary);
    });
}

/// Bind the prefix and local phone number within one compact row.
/// Example: selecting +87 and typing 555 keeps both parts under `phone`.
fn phone(ui: &mut Ui, editor: &mut FormPathEditor<'_>, id: Id, layout: FormLayoutOptions) {
    form_field_with(ui, "Phone Number", true, &[], layout, None, |ui, _, _| {
        space_compact(ui, 2, SpaceCompactOptions::default(), |index, ui| {
            let inner = FormLayoutOptions::default();
            if index == 0 {
                let field = super::field(
                    id.with("phone prefix"),
                    "",
                    &[Key("phone"), Key("prefix")],
                    &[],
                );
                editor.field_with(
                    ui,
                    field,
                    FormPathFieldOptions {
                        layout: Some(inner),
                        ..Default::default()
                    },
                    |ui, id, status, value| {
                        choice(
                            ui,
                            id,
                            "Prefix",
                            &["+86", "+87"],
                            &["86", "87"],
                            value,
                            status,
                            70.0,
                        )
                    },
                );
            } else {
                let field = super::field(
                    id.with("phone number"),
                    "",
                    &[Key("phone"), Key("phone")],
                    &[],
                );
                editor.field_with(
                    ui,
                    field,
                    FormPathFieldOptions {
                        layout: Some(inner),
                        ..Default::default()
                    },
                    |ui, _, status, value| {
                        let mut value = text(value).to_owned();
                        let response = ui
                            .add(Input::new(&mut value).status(status).width(331.0))
                            .accessible_name("Phone Number");
                        let changed = response.changed().then_some(FormValue::Text(value));
                        (response, changed)
                    },
                );
            }
        });
    });
}

/// Bind the optional amount and currency in a compact donation row.
/// Example: USD is the initial currency and amount starts empty.
fn donation(ui: &mut Ui, editor: &mut FormPathEditor<'_>, id: Id, layout: FormLayoutOptions) {
    form_field_with(ui, "Donation", true, &[], layout, None, |ui, _, _| {
        space_compact(ui, 2, SpaceCompactOptions::default(), |index, ui| {
            let inner = FormLayoutOptions::default();
            if index == 0 {
                let field = super::field(
                    id.with("amount"),
                    "",
                    &[Key("donation"), Key("amount")],
                    &[],
                );
                editor.field_with(
                    ui,
                    field,
                    FormPathFieldOptions {
                        layout: Some(inner),
                        ..Default::default()
                    },
                    |ui, _, status, value| {
                        let mut amount = match value {
                            Some(FormValue::Number(value)) => Some(*value),
                            _ => None,
                        };
                        let response = input_number_optional(
                            ui,
                            "Donation",
                            &mut amount,
                            f64::NEG_INFINITY..=f64::INFINITY,
                            InputNumberFieldOptions {
                                status,
                                width: 331.0,
                                hide_label: true,
                                ..Default::default()
                            },
                        );
                        let changed = response
                            .changed()
                            .then(|| amount.map_or(FormValue::Null, FormValue::Number));
                        (response, changed)
                    },
                );
            } else {
                let field = super::field(
                    id.with("currency"),
                    "",
                    &[Key("donation"), Key("currency")],
                    &[],
                );
                editor.field_with(
                    ui,
                    field,
                    FormPathFieldOptions {
                        layout: Some(inner),
                        ..Default::default()
                    },
                    |ui, id, status, value| {
                        choice(
                            ui,
                            id,
                            "Currency",
                            &["$", "¥"],
                            &["USD", "CNY"],
                            value,
                            status,
                            70.0,
                        )
                    },
                );
            }
        });
    });
}

/// Pick a visible choice while saving its independent value. Example: Female saves `female`.
#[allow(clippy::too_many_arguments)]
fn choice(
    ui: &mut Ui,
    id: Id,
    name: &str,
    labels: &[&str],
    values: &[&str],
    value: Option<&FormValue>,
    status: InputStatus,
    width: f32,
) -> (Response, Option<FormValue>) {
    let options: Vec<_> = labels
        .iter()
        .map(|label| OptionItem {
            label,
            enabled: true,
        })
        .collect();
    let mut selected = values.iter().position(|entry| *entry == text(value));
    let response = select_with(
        ui,
        id,
        name,
        &options,
        SelectMode::Single(&mut selected),
        SelectOptions {
            show_label: false,
            presentation: SelectPresentation {
                status,
                field_width: Some(width),
                ..Default::default()
            },
            placeholder: name,
            ..Default::default()
        },
    );
    let changed = response.changed().then(|| {
        selected.map_or(FormValue::Null, |index| {
            FormValue::Text(values[index].into())
        })
    });
    (response, changed)
}

/// Extract editable text. Example: a missing field yields the empty string.
fn text(value: Option<&FormValue>) -> &str {
    value.and_then(FormValue::as_text).unwrap_or_default()
}

/// Map fixed choices to a stored array. Example: a Cascader path stores three strings.
fn text_array(values: &[&str]) -> FormValue {
    FormValue::Array(
        values
            .iter()
            .map(|value| FormValue::Text((*value).into()))
            .collect(),
    )
}

/// Check email structure and required state. Example: `avery` is rejected.
fn email_rule(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "Please input your E-mail!").or_else(|| {
        (!text(value).split_once('@').is_some_and(|(name, host)| {
            !name.is_empty() && host.contains('.') && !host.contains('@')
        }))
        .then(|| issue("The input is not valid E-mail!"))
    })
}

/// Require a password. Example: an empty Password reports an error on submission.
fn password_rule(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "Please input your password!")
}

/// Match the current password. Example: changing a previously matching Password invalidates Confirm Password.
fn confirm_rule(
    _: &FormValue,
    value: Option<&FormValue>,
    dependencies: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "Please confirm your password!").or_else(|| {
        (text(value) != text(dependencies.first().copied().flatten()))
            .then(|| issue("The new password that you entered do not match!"))
    })
}

/// Reject blank nicknames. Example: spaces alone yield the same feedback as an empty field.
fn nickname_rule(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    text(value)
        .trim()
        .is_empty()
        .then(|| issue("Please input your nickname!"))
}

/// Require a Cascader leaf. Example: clearing the residence triggers its required feedback.
fn residence_rule(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    (!matches!(value, Some(FormValue::Array(parts)) if parts.len() == 3))
        .then(|| issue("Please select your habitual residence!"))
}

/// Require a website. Example: choosing an AutoComplete domain clears its feedback.
fn website_rule(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "Please input website!")
}

/// Require Intro. Example: an empty text area blocks registration.
fn intro_rule(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "Please input Intro")
}

/// Require the controlled gender value. Example: the placeholder alone is not a selection.
fn gender_rule(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "Please select gender!")
}

/// Require the code. Example: Get captcha leaves the editable value empty.
fn captcha_rule(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "Please input the captcha you got!")
}

/// Require explicit consent. Example: an unchecked box blocks submission.
fn agreement_rule(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    (!matches!(value, Some(FormValue::Boolean(true)))).then(|| issue("Should accept agreement"))
}

/// Display a blocking error. Example: a mismatched password paints error feedback.
fn issue(message: &str) -> FormIssue {
    FormIssue {
        status: InputStatus::Error,
        message: message.to_owned(),
    }
}
