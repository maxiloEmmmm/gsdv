use egui::{Id, Ui};
use egui_antd::{
    Button, ButtonVariant, FormAction, FormEvent, FormIssue, FormLayout, FormLayoutOptions,
    FormPathEditor, FormPathFieldOptions, FormPathRule, FormPathSegment, FormPathState, FormValue,
    Input, OptionItem, SelectMode, SelectOptions, SelectPresentation, SpaceCompactOptions,
    TextKind, form_field_with, form_paths_with_actions, select_with, space_compact, tooltip,
    typography,
};

use FormPathSegment::Key;

/// Render independent field bindings under shared visual labels.
/// Example: Zhejiang and Main Street submit under `address`.
pub(super) fn show(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<FormPathState>(id))
        .unwrap_or_else(|| FormPathState::new(FormValue::default()));
    let mut message = ui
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
            form_field_with(ui, "Username", false, &[], layout, None, |ui, _, _| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    text_field(
                        ui,
                        editor,
                        id.with("username"),
                        "Please input",
                        &[Key("username")],
                        160.0,
                        username_required,
                        true,
                    );
                    let help = ui.add(Button::new("Need Help?").variant(ButtonVariant::Link));
                    tooltip(help, "Useful information");
                });
            });
            let province_id = id.with("province");
            let street_id = id.with("street");
            let errors: Vec<_> = [province_id, street_id]
                .into_iter()
                .filter_map(|id| editor.issue(id.with("")).cloned())
                .collect();
            let messages: Vec<_> = errors
                .iter()
                .map(|issue| (issue.status, issue.message.as_str()))
                .collect();
            form_field_with(ui, "Address", false, &messages, layout, None, |ui, _, _| {
                space_compact(ui, 2, SpaceCompactOptions::default(), |index, ui| {
                    if index == 0 {
                        let path = [Key("address"), Key("province")];
                        let mut field = super::field(province_id, "", &path, &[province_required]);
                        field.required = false;
                        editor.field_with(
                            ui,
                            field,
                            FormPathFieldOptions {
                                item: false,
                                ..Default::default()
                            },
                            |ui, _, status, value| {
                                let choices = ["Zhejiang", "Jiangsu"].map(|label| OptionItem {
                                    label,
                                    enabled: true,
                                });
                                let mut selected = choices.iter().position(|item| {
                                    value.and_then(FormValue::as_text) == Some(item.label)
                                });
                                let response = select_with(
                                    ui,
                                    id.with("province select"),
                                    "Select province",
                                    &choices,
                                    SelectMode::Single(&mut selected),
                                    SelectOptions {
                                        show_label: false,
                                        presentation: SelectPresentation {
                                            status,
                                            field_width: Some(211.0),
                                            ..Default::default()
                                        },
                                        placeholder: "Select province",
                                        ..Default::default()
                                    },
                                );
                                let change = response.changed().then(|| {
                                    selected.map_or(FormValue::Null, |index| {
                                        FormValue::Text(choices[index].label.into())
                                    })
                                });
                                (response, change)
                            },
                        );
                    } else {
                        text_field(
                            ui,
                            editor,
                            street_id,
                            "Input street",
                            &[Key("address"), Key("street")],
                            110.0,
                            street_required,
                            false,
                        );
                    }
                });
            });
            form_field_with(ui, "BirthDate", false, &[], layout, None, |ui, _, _| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for (label, name, rule) in [
                        ("Input birth year", "year", year_required as FormPathRule),
                        ("Input birth month", "month", month_required as FormPathRule),
                    ] {
                        text_field(
                            ui,
                            editor,
                            id.with(name),
                            label,
                            &[Key(name)],
                            192.0,
                            rule,
                            true,
                        );
                    }
                });
            });
        },
        |ui, enabled| {
            form_field_with(ui, "", false, &[], layout, None, |ui, _, _| {
                ui.add(Button::primary("Submit").enabled(enabled))
                    .clicked()
                    .then_some(FormAction::Submit)
            })
        },
    );
    if let Some(event) = event {
        message = (event == FormEvent::Finish).then(|| {
            let values = state.registered_values();
            let get = |path: &[FormPathSegment<'_>]| {
                values
                    .get(path)
                    .and_then(FormValue::as_text)
                    .unwrap_or_default()
            };
            format!(
                "Submitted {} · {}, {} · {}-{}",
                get(&[Key("username")]),
                get(&[Key("address"), Key("province")]),
                get(&[Key("address"), Key("street")]),
                get(&[Key("year")]),
                get(&[Key("month")]),
            )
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

/// Bind a compact text field with no additional visible label.
/// Example: Input street belongs to Address and can display its own error.
fn text_field(
    ui: &mut Ui,
    editor: &mut FormPathEditor<'_>,
    id: Id,
    label: &str,
    path: &[FormPathSegment<'_>],
    width: f32,
    rule: FormPathRule,
    show_message: bool,
) {
    let rules = [rule];
    let mut field = super::field(id, "", path, &rules);
    field.required = false;
    let control = |ui: &mut Ui, _, status, value: Option<&FormValue>| {
        let mut value = value
            .and_then(FormValue::as_text)
            .unwrap_or_default()
            .to_owned();
        let response = ui
            .add(
                Input::new(&mut value)
                    .placeholder(label)
                    .status(status)
                    .width(width),
            )
            .accessible_name(label);
        let changed = response.changed().then_some(FormValue::Text(value));
        (response, changed)
    };
    if show_message {
        editor.field_with(
            ui,
            field,
            FormPathFieldOptions {
                layout: Some(FormLayoutOptions::default()),
                ..Default::default()
            },
            control,
        );
    } else {
        editor.field_with(
            ui,
            field,
            FormPathFieldOptions {
                item: false,
                ..Default::default()
            },
            control,
        );
    }
}

/// Require a username. Example: an empty input displays the required message.
fn username_required(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "Username is required")
}

/// Require a province. Example: a missing Select value blocks submission.
fn province_required(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "Province is required")
}

/// Require a street. Example: an empty street displays its own error.
fn street_required(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "Street is required")
}

/// Require a birth year. Example: blank year reports its field name.
fn year_required(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "'year' is required")
}

/// Require a birth month. Example: blank month reports its field name.
fn month_required(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "'month' is required")
}
