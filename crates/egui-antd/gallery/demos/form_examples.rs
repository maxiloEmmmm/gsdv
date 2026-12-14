use std::cell::Cell;

#[path = "form_collection.rs"]
mod form_collection;
#[path = "form_compound.rs"]
mod form_compound;
#[path = "form_global_state.rs"]
mod form_global_state;
#[path = "form_login.rs"]
mod form_login;
#[path = "form_nested_cards.rs"]
mod form_nested_cards;
#[path = "form_price.rs"]
mod form_price;
#[path = "form_register.rs"]
mod form_register;
#[path = "form_scroll.rs"]
mod form_scroll;
#[path = "form_search.rs"]
mod form_search;
#[path = "form_styles.rs"]
mod form_styles;
#[path = "form_time.rs"]
mod form_time;
#[path = "form_validate_controls.rs"]
mod form_validate_controls;
#[path = "form_validation_examples.rs"]
mod form_validation_examples;

use FormPathSegment::Key;
use egui::{Id, Ui};
use egui_antd::{
    Button, ComponentDefaults, ComponentTokens, ConfigProvider, Date, FormAction, FormEvent,
    FormIssue, FormLayout, FormLayoutOptions, FormPathField, FormPathRule, FormPathSegment,
    FormPathState, FormPresentation, FormTrigger, FormValue, Input, InputNumberFieldOptions,
    InputStatus, InputVariant, PasswordOptions, RadioButtonItem, RadioButtonOptions, Size,
    TextKind, Theme, ThemeMetrics, TransferRendering, UploadView, UploadViewOptions, checkbox,
    date_picker, divider, form_paths_with_actions, input_number_field, input_number_optional,
    input_password_with, radio_buttons, segmented, typography,
};

/// Path of the basic form's username.
const USERNAME: &[FormPathSegment<'static>] = &[Key("username")];
/// Path of the basic form's password.
const PASSWORD: &[FormPathSegment<'static>] = &[Key("password")];
/// Path of the basic form's Remember me flag.
const REMEMBER: &[FormPathSegment<'static>] = &[Key("remember")];

/// Route the gallery to a real form example. Example: index 1 draws mixed layouts.
pub(super) fn show(ui: &mut Ui, id: Id) {
    let mut page = ui
        .data(|data| data.get_temp::<usize>(id))
        .unwrap_or_default();
    let groups: &[&[&str]] = &[
        &["Basic", "Mixed layout", "Disabled", "Size", "Variant"],
        &[
            "Watch",
            "Field paths",
            "Validate only",
            "Dynamic rule",
            "Host validation",
        ],
        &[
            "Collection",
            "Scroll to field",
            "Nested cards",
            "Inline login",
            "Login",
            "Price control",
        ],
        &[
            "Global state",
            "Advanced search",
            "Compound fields",
            "Time-related controls",
            "Styles",
            "Registration",
        ],
        &["Validate controls", "Dependencies", "Warning only"],
    ];
    let mut start = 0;
    for choices in groups {
        let mut selected = page
            .checked_sub(start)
            .filter(|index| *index < choices.len())
            .unwrap_or(usize::MAX);
        if ui
            .push_id(start, |ui| segmented(ui, choices, &mut selected))
            .inner
            .changed()
        {
            page = start + selected;
        }
        start += choices.len();
    }
    ui.data_mut(|data| data.insert_temp(id, page));
    let id = id.with(page);
    match page {
        0 => basic(ui, id),
        1 => mixed_layout(ui, id),
        2 => disabled(ui, id),
        3 => appearance(ui, id, false),
        4 => appearance(ui, id, true),
        5 => watch(ui, id),
        6 => field_paths(ui, id),
        7 => validate_only(ui, id),
        8 => dynamic_rule(ui, id),
        9 => host_validation(ui, id),
        10 => form_collection::show(ui, id),
        11 => form_scroll::show(ui, id),
        12 => form_nested_cards::show(ui, id),
        13 => form_login::show(ui, id, true),
        14 => form_login::show(ui, id, false),
        15 => form_price::show(ui, id),
        16 => form_global_state::show(ui, id),
        17 => form_search::show(ui, id),
        18 => form_compound::show(ui, id),
        19 => form_time::show(ui, id),
        20 => form_styles::show(ui, id),
        21 => form_register::show(ui, id),
        22 => form_validate_controls::show(ui, id),
        23 => form_validation_examples::dependencies(ui, id),
        _ => form_validation_examples::warning(ui, id),
    }
}

/// Apply the form's size or variant to different control types.
/// Example: Small shrinks Input, InputNumber and DatePicker to 24 points.
fn appearance(ui: &mut Ui, id: Id, variants: bool) {
    let mut choice = ui.data(|data| data.get_temp::<usize>(id)).unwrap_or(1);
    let mut input = ui
        .data(|data| data.get_temp::<String>(id))
        .unwrap_or_default();
    let mut number = ui.data(|data| data.get_temp::<Option<f64>>(id)).flatten();
    let mut date = ui.data(|data| data.get_temp::<Option<Date>>(id)).flatten();
    let mut range = ui
        .data(|data| data.get_temp::<[Option<Date>; 2]>(id))
        .unwrap_or_default();
    let mut area = ui
        .data(|data| data.get_temp::<String>(id.with("area")))
        .unwrap_or_default();
    let mut mention = ui
        .data(|data| data.get_temp::<String>(id.with("mentions")))
        .unwrap_or_default();
    let mut switched = ui
        .data(|data| data.get_temp::<bool>(id))
        .unwrap_or_default();
    let mut invalid = ui
        .data(|data| data.get_temp::<bool>(id.with("invalid")))
        .unwrap_or_default();
    let initial_month = chrono::Local::now().date_naive();
    ui.set_max_width(600.0);
    let layout = FormLayoutOptions {
        layout: FormLayout::Horizontal,
        label_width: if variants { 150.0 } else { 100.0 },
        input_width: 350.0,
        ..Default::default()
    };
    egui_antd::form_with_layout(ui, id, layout, |ui| {
        let height = [Size::Small, Size::Middle, Size::Large];
        let appearances = [
            InputVariant::Outlined,
            InputVariant::Filled,
            InputVariant::Borderless,
            InputVariant::Underlined,
        ];
        let presentation = FormPresentation {
            size: if variants {
                Size::Middle
            } else {
                height[choice]
            },
            variant: if variants {
                appearances[choice]
            } else {
                InputVariant::Outlined
            },
            ..Default::default()
        };
        ConfigProvider::new(Theme::current(ui)).show_with(
            ui,
            ThemeMetrics::current(ui),
            ComponentTokens::default(),
            ComponentDefaults {
                size: Some(presentation.size),
                input_variant: Some(presentation.variant),
                ..Default::default()
            },
            |ui| {
                presentation.show(ui, |ui| {
                    egui_antd::form_field_with(
                        ui,
                        if variants {
                            "Form variant"
                        } else {
                            "Form Size"
                        },
                        false,
                        &[],
                        layout,
                        None,
                        |ui, _, _| {
                            if variants {
                                segmented(
                                    ui,
                                    &["outlined", "filled", "borderless", "underlined"],
                                    &mut choice,
                                );
                            } else {
                                let items =
                                    ["Small", "Medium", "Large"].map(|label| RadioButtonItem {
                                        label,
                                        disabled: false,
                                    });
                                radio_buttons(
                                    ui,
                                    id.with("size"),
                                    "Form size",
                                    &items,
                                    &mut choice,
                                    RadioButtonOptions::default(),
                                );
                            }
                        },
                    );
                    let error =
                        |empty| (invalid && empty).then_some((InputStatus::Error, "Please input!"));
                    let input_error = error(input.is_empty());
                    egui_antd::form_input_with(
                        ui,
                        "Input",
                        &mut input,
                        variants,
                        input_error,
                        layout,
                    );
                    if variants {
                        egui_antd::form_field_with(
                            ui,
                            "InputNumber",
                            variants,
                            error(number.is_none()).as_slice(),
                            layout,
                            None,
                            |ui, _, status| {
                                input_number_optional(
                                    ui,
                                    "InputNumber",
                                    &mut number,
                                    f64::NEG_INFINITY..=f64::INFINITY,
                                    InputNumberFieldOptions {
                                        hide_label: true,
                                        status,
                                        width: 350.0,
                                        ..Default::default()
                                    },
                                );
                            },
                        );
                        let area_error = error(area.is_empty());
                        egui_antd::form_field_with(
                            ui,
                            "TextArea",
                            true,
                            area_error.as_slice(),
                            layout,
                            None,
                            |ui, label, status| {
                                ui.add(
                                    Input::new(&mut area)
                                        .labelled_by(label)
                                        .multiline(2)
                                        .status(status)
                                        .width(350.0),
                                );
                            },
                        );
                        let mention_error = error(mention.is_empty());
                        mentions_field(ui, layout, &mut mention, mention_error, true);
                    }
                    let labels = if variants {
                        ["Select", "Cascader", "TreeSelect"]
                    } else {
                        ["Select", "TreeSelect", "Cascader"]
                    };
                    for label in labels {
                        choice_field(ui, id.with(label), label, layout, variants, invalid);
                    }
                    egui_antd::form_field_with(
                        ui,
                        "DatePicker",
                        variants,
                        error(date.is_none()).as_slice(),
                        layout,
                        None,
                        |ui, _, status| {
                            egui_antd::date_picker_with(
                                ui,
                                id.with("date"),
                                "Select date",
                                initial_month,
                                &mut date,
                                egui_antd::DatePickerOptions {
                                    field: egui_antd::TemporalFieldOptions {
                                        status,
                                        ..Default::default()
                                    },
                                    ..Default::default()
                                },
                                egui_antd::DatePickerBehavior::default(),
                            );
                        },
                    );
                    if variants {
                        let range_error = error(range.iter().any(Option::is_none));
                        range_field(ui, id.with("range"), layout, &mut range, range_error, true);
                        if egui_antd::form_field_with(
                            ui,
                            "",
                            false,
                            &[],
                            layout,
                            None,
                            |ui, _, _| ui.add(Button::primary("Submit")),
                        )
                        .clicked()
                        {
                            invalid = true;
                        }
                    } else {
                        number_field(ui, layout, &mut number);
                        egui_antd::form_field_with(
                            ui,
                            "Switch",
                            false,
                            &[],
                            layout,
                            None,
                            |ui, _, _| {
                                egui_antd::switch(ui, "", &mut switched).accessible_name("Switch")
                            },
                        );
                        egui_antd::form_field_with(
                            ui,
                            "Button",
                            false,
                            &[],
                            layout,
                            None,
                            |ui, _, _| ui.add(Button::new("Button")),
                        );
                    }
                })
            },
        );
    });
    ui.data_mut(|data| {
        data.insert_temp(id, choice);
        data.insert_temp(id, input);
        data.insert_temp(id, number);
        data.insert_temp(id, date);
        data.insert_temp(id, range);
        data.insert_temp(id, switched);
        data.insert_temp(id.with("area"), area);
        data.insert_temp(id.with("mentions"), mention);
        data.insert_temp(id.with("invalid"), invalid);
    });
}

/// Draw a form-scoped number control. Example: the size selector changes its height.
fn number_field(ui: &mut Ui, layout: FormLayoutOptions, number: &mut Option<f64>) {
    egui_antd::form_field_with(ui, "InputNumber", false, &[], layout, None, |ui, _, _| {
        input_number_optional(
            ui,
            "InputNumber",
            number,
            f64::NEG_INFINITY..=f64::INFINITY,
            InputNumberFieldOptions {
                hide_label: true,
                width: 90.0,
                ..Default::default()
            },
        );
    });
}

/// Draw the paired date fields. Example: the variant also applies to the joined range.
fn range_field(
    ui: &mut Ui,
    id: Id,
    layout: FormLayoutOptions,
    range: &mut [Option<Date>; 2],
    error: Option<(InputStatus, &str)>,
    required: bool,
) {
    egui_antd::form_field_with(
        ui,
        "RangePicker",
        required,
        error.as_slice(),
        layout,
        None,
        |ui, _, status| {
            egui_antd::date_range_picker_with(
                ui,
                id,
                ["Start date", "End date"],
                chrono::Local::now().date_naive(),
                range,
                egui_antd::DatePickerOptions {
                    field: egui_antd::TemporalFieldOptions {
                        status,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                Default::default(),
            );
        },
    );
}

/// Draw the Mentions editor within the form's control column. Example: disabled preserves @afc163.
fn mentions_field(
    ui: &mut Ui,
    layout: FormLayoutOptions,
    text: &mut String,
    error: Option<(InputStatus, &str)>,
    required: bool,
) {
    egui_antd::form_field_with(
        ui,
        "Mentions",
        required,
        error.as_slice(),
        layout,
        None,
        |ui, _, status| {
            egui_antd::mentions_with(
                ui,
                "",
                text,
                &[],
                egui_antd::MentionsOptions {
                    field: egui_antd::CompletionOptions {
                        placeholder: "",
                        status,
                        ..Default::default()
                    },
                    input: Some(&|input| input.width(350.0)),
                    ..Default::default()
                },
            )
            .accessible_name("Mentions");
        },
    );
}

/// Display one of the three scoped selection widgets. Example: the size page selects Demo.
fn choice_field(
    ui: &mut Ui,
    id: Id,
    label: &str,
    layout: FormLayoutOptions,
    empty_options: bool,
    invalid: bool,
) {
    let mut selected = ui.data(|data| data.get_temp::<Option<usize>>(id)).flatten();
    let mut path = ui
        .data(|data| data.get_temp::<Vec<usize>>(id))
        .unwrap_or_default();
    let error = (invalid && selected.is_none() && path.is_empty())
        .then_some((InputStatus::Error, "Please input!"));
    egui_antd::form_field_with(
        ui,
        label,
        empty_options,
        error.as_slice(),
        layout,
        None,
        |ui, _, status| {
            let appearance = egui_antd::SelectPresentation {
                status,
                field_width: Some(350.0),
                ..Default::default()
            };
            let branches = if empty_options {
                &[][..]
            } else if label == "TreeSelect" {
                &[egui_antd::Branch {
                    label: "Light",
                    children: &[egui_antd::Branch {
                        label: "Bamboo",
                        children: &[],
                    }],
                }]
            } else {
                &[egui_antd::Branch {
                    label: "Zhejiang",
                    children: &[egui_antd::Branch {
                        label: "Hangzhou",
                        children: &[],
                    }],
                }]
            };
            match label {
                "TreeSelect" => egui_antd::tree_select_with(
                    ui,
                    id,
                    label,
                    branches,
                    egui_antd::TreeSelectValue::One(&mut path),
                    egui_antd::TreeSelectOptions {
                        placeholder: Some(""),
                        presentation: appearance,
                        ..Default::default()
                    },
                ),
                "Cascader" => egui_antd::cascader_with(
                    ui,
                    id,
                    label,
                    branches,
                    egui_antd::CascaderValue::Path(&mut path),
                    egui_antd::CascaderOptions {
                        placeholder: Some(""),
                        presentation: appearance,
                        ..Default::default()
                    },
                ),
                _ => {
                    let options = [egui_antd::OptionItem {
                        label: "Demo",
                        enabled: true,
                    }];
                    let options = if empty_options { &[][..] } else { &options[..] };
                    egui_antd::select_with(
                        ui,
                        id,
                        label,
                        options,
                        egui_antd::SelectMode::Single(&mut selected),
                        egui_antd::SelectOptions {
                            show_label: false,
                            presentation: appearance,
                            placeholder: "",
                            ..Default::default()
                        },
                    )
                }
            }
        },
    );
    ui.data_mut(|data| {
        data.insert_temp(id, selected);
        data.insert_temp(id, path);
    });
}

/// Display host-computed validation for a number without registering named fields.
/// Example: replacing 11 with 10 shows the only valid prime.
fn host_validation(ui: &mut Ui, id: Id) {
    let mut number = ui.data(|data| data.get_temp::<f64>(id)).unwrap_or(11.0);
    let mut edited = ui
        .data(|data| data.get_temp::<bool>(id))
        .unwrap_or_default();
    let issue = if edited && number != 11.0 {
        (InputStatus::Error, "The prime between 8 and 12 is 11!")
    } else {
        (
            InputStatus::Normal,
            "A prime is a natural number greater than 1 that has no positive divisors other than 1 and itself.",
        )
    };
    ui.set_max_width(600.0);
    let layout = FormLayoutOptions {
        layout: FormLayout::Horizontal,
        label_width: 175.0,
        input_width: 300.0,
        ..Default::default()
    };
    egui_antd::form_with_layout(ui, id, layout, |ui| {
        egui_antd::form_field_with(
            ui,
            "Prime between 8 & 12",
            false,
            &[issue],
            layout,
            None,
            |ui, _, status| {
                let response = input_number_field(
                    ui,
                    "Prime between 8 & 12",
                    &mut number,
                    8.0..=12.0,
                    InputNumberFieldOptions {
                        hide_label: true,
                        status,
                        ..Default::default()
                    },
                );
                if response.changed() {
                    edited = true;
                    ui.ctx().request_repaint();
                }
            },
        );
    });
    ui.data_mut(|data| {
        data.insert_temp(id, number);
        data.insert_temp(id, edited);
    });
}

/// Watch a model leaf and a derived value. Example: editing Age keeps both name readings.
fn watch(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<FormPathState>(id))
        .unwrap_or_else(|| FormPathState::new(FormValue::default()));
    let name = &[Key("name")];
    form_paths_with_actions(
        ui,
        id,
        &mut state,
        Default::default(),
        |ui, editor| {
            editor.input(ui, field(id, "Name (Watch to trigger rerender)", name, &[]));
            editor.field(
                ui,
                field(id, "Age (Not Watch)", &[Key("age")], &[]),
                |ui, _, _, value| {
                    let mut age = match value {
                        Some(FormValue::Number(age)) => Some(*age),
                        _ => None,
                    };
                    let response = input_number_optional(
                        ui,
                        "Age (Not Watch)",
                        &mut age,
                        0.0..=120.0,
                        InputNumberFieldOptions {
                            hide_label: true,
                            ..Default::default()
                        },
                    );
                    let value = response
                        .changed()
                        .then(|| age.map_or(FormValue::Null, FormValue::Number));
                    (response, value)
                },
            );
        },
        |_, _| None,
    );
    let name = state
        .values
        .get(name)
        .and_then(FormValue::as_text)
        .unwrap_or_default();
    typography(ui, TextKind::Code, format!("Name Value: {name}"));
    typography(ui, TextKind::Code, format!("Custom Value: name: {name}"));
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Bind fields under two prefixes and prove their values remain distinct.
/// Example: First Name writes `user.name.firstName`, while Age writes `user.age`.
fn field_paths(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<FormPathState>(id))
        .unwrap_or_else(|| FormPathState::new(FormValue::default()));
    let mut finished = ui
        .data(|data| data.get_temp::<Option<String>>(id))
        .flatten();
    let first = &[Key("user"), Key("name"), Key("firstName")];
    let last = &[Key("user"), Key("name"), Key("lastName")];
    let age = &[Key("user"), Key("age")];
    let (_, event) = form_paths_with_actions(
        ui,
        id,
        &mut state,
        FormLayoutOptions {
            input_width: f32::INFINITY,
            ..Default::default()
        },
        |ui, editor| {
            for (label, path) in [
                ("First Name", &first[..]),
                ("Last Name", &last[..]),
                ("Age", &age[..]),
            ] {
                editor.input(ui, field(id, label, path, &[]));
            }
        },
        |ui, enabled| {
            ui.add(Button::primary("Submit").enabled(enabled))
                .clicked()
                .then_some(FormAction::Submit)
        },
    );
    if let Some(event) = event {
        finished = (event == FormEvent::Finish).then(|| {
            let values = state.registered_values();
            let text = |path: &[FormPathSegment<'_>]| {
                values
                    .get(path)
                    .and_then(FormValue::as_text)
                    .unwrap_or_default()
            };
            format!(
                "Submitted {} {}. Age: {}.",
                text(first),
                text(last),
                text(age)
            )
        });
    }
    if let Some(message) = &finished {
        typography(ui, TextKind::Body, message);
    }
    ui.data_mut(|data| {
        data.insert_temp(id, state);
        data.insert_temp(id, finished);
    });
}

/// Enable Submit after both required fields pass quiet validation.
/// Example: entering only Name keeps Submit disabled without painting an error.
fn validate_only(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<FormPathState>(id))
        .unwrap_or_else(|| FormPathState::new(FormValue::default()));
    let can_submit = Cell::new(false);
    let mut submitted = ui
        .data(|data| data.get_temp::<bool>(id))
        .unwrap_or_default();
    let (_, event) = form_paths_with_actions(
        ui,
        id,
        &mut state,
        FormLayoutOptions {
            input_width: f32::INFINITY,
            ..Default::default()
        },
        |ui, editor| {
            for (label, key) in [("Name", "name"), ("Age", "age")] {
                let path = [Key(key)];
                let mut field = field(id, label, &path, &[value_required]);
                field.trigger = FormTrigger::Submit;
                editor.input(ui, field);
            }
            can_submit.set(editor.can_submit());
            editor.submit_on_enter(can_submit.get());
        },
        |ui, enabled| {
            ui.horizontal(|ui| {
                if ui
                    .add(Button::primary("Submit").enabled(enabled && can_submit.get()))
                    .clicked()
                {
                    Some(FormAction::Submit)
                } else {
                    ui.add(Button::new("Reset").enabled(enabled))
                        .clicked()
                        .then_some(FormAction::Reset)
                }
            })
            .inner
        },
    );
    if let Some(event) = event {
        submitted = event == FormEvent::Finish;
    }
    if submitted {
        typography(ui, TextKind::Body, "Values submitted");
    }
    ui.data_mut(|data| {
        data.insert_temp(id, state);
        data.insert_temp(id, submitted);
    });
}

/// Revalidate only Nickname when its required flag changes.
/// Example: turning off the checkbox immediately clears the nickname error.
fn dynamic_rule(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<FormPathState>(id))
        .unwrap_or_else(|| FormPathState::new(FormValue::default()));
    let mut nickname_required = ui
        .data(|data| data.get_temp::<bool>(id))
        .unwrap_or_default();
    let name_path = [Key("username")];
    let nickname_path = [Key("nickname")];
    let nickname_rules: &[FormPathRule] = if nickname_required {
        &[require_nickname]
    } else {
        &[]
    };
    let nickname = field(id, "Nickname", &nickname_path, nickname_rules);
    let layout = FormLayoutOptions {
        layout: FormLayout::Horizontal,
        label_width: 100.0,
        input_width: 200.0,
        ..Default::default()
    };
    ui.set_max_width(600.0);
    let mut requirement_changed = false;
    form_paths_with_actions(
        ui,
        id,
        &mut state,
        layout,
        |ui, editor| {
            for field in [field(id, "Name", &name_path, &[require_name]), nickname] {
                editor.field(ui, field, |ui, label_id, status, value| {
                    let mut value = value
                        .and_then(FormValue::as_text)
                        .unwrap_or_default()
                        .to_owned();
                    let response = ui.add(
                        Input::new(&mut value)
                            .status(status)
                            .labelled_by(label_id)
                            .width(200.0),
                    );
                    let edited = response.changed().then_some(FormValue::Text(value));
                    (response, edited)
                });
            }
        },
        |ui, enabled| {
            requirement_changed =
                egui_antd::form_field_with(ui, "", false, &[], layout, None, |ui, _, _| {
                    checkbox(ui, "Nickname is required", &mut nickname_required).changed()
                });
            egui_antd::form_field_with(ui, "", false, &[], layout, None, |ui, _, _| {
                ui.add(Button::primary("Check").enabled(enabled))
                    .clicked()
                    .then_some(FormAction::Submit)
            })
        },
    );
    if requirement_changed {
        let rules: &[FormPathRule] = if nickname_required {
            &[require_nickname]
        } else {
            &[]
        };
        state.validate_field(&field(id, "Nickname", &nickname_path, rules));
        ui.ctx().request_repaint();
    }
    ui.data_mut(|data| {
        data.insert_temp(id, state);
        data.insert_temp(id, nickname_required);
    });
}

/// Validate any nonempty value in the quiet validation demo. Example: an empty age blocks Submit.
fn value_required(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    required(value, "Enter a value")
}

/// Require a display name. Example: an empty name displays the prompt to enter it.
fn require_name(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    required(value, "Please input your name")
}

/// Require a nickname when the rule is enabled. Example: an empty nickname displays its prompt.
fn require_nickname(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    required(value, "Please input your nickname")
}

/// Create a visible field bound to the supplied model path. Example: `Username` binds `USERNAME`.
fn field<'a>(
    id: Id,
    label: &'a str,
    path: &'a [FormPathSegment<'a>],
    rules: &'a [FormPathRule],
) -> FormPathField<'a> {
    FormPathField {
        id: id.with(label),
        path,
        label,
        required: !rules.is_empty(),
        rules,
        trigger: FormTrigger::Change,
        dependencies: &[],
        preserve: true,
    }
}

/// Render the basic form and verify its submission. Example: an unchecked Remember me submits false.
fn basic(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<FormPathState>(id))
        .unwrap_or_else(|| {
            let mut initial = FormValue::default();
            initial.set(REMEMBER, FormValue::Boolean(true));
            FormPathState::new(initial)
        });
    let mut visible = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
    let mut finished = ui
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
            editor.input(ui, field(id, "Username", USERNAME, &[username_required]));
            editor.field(
                ui,
                field(id, "Password", PASSWORD, &[password_required]),
                |ui, _, status, value| {
                    let mut value = value
                        .and_then(FormValue::as_text)
                        .unwrap_or_default()
                        .to_owned();
                    let response = input_password_with(
                        ui,
                        "Password",
                        &mut value,
                        &mut visible,
                        PasswordOptions {
                            width: ui.available_width().min(400.0),
                            status,
                            ..Default::default()
                        },
                    );
                    let change = response.changed().then_some(FormValue::Text(value));
                    (response, change)
                },
            );
            editor.field(ui, field(id, "", REMEMBER, &[]), |ui, _, _, value| {
                let mut remember = matches!(value, Some(FormValue::Boolean(true)));
                let response = checkbox(ui, "Remember me", &mut remember);
                let change = response.changed().then_some(FormValue::Boolean(remember));
                (response, change)
            });
        },
        |ui, enabled| {
            egui_antd::form_field_with(ui, "", false, &[], layout, None, |ui, _, _| {
                ui.add(Button::primary("Submit").enabled(enabled))
                    .clicked()
                    .then_some(FormAction::Submit)
            })
        },
    );
    match event {
        Some(FormEvent::Finish) => {
            let name = state
                .values
                .get(USERNAME)
                .and_then(FormValue::as_text)
                .unwrap_or_default();
            let remember = matches!(state.values.get(REMEMBER), Some(FormValue::Boolean(true)));
            finished = Some(format!("Submitted {name}. Remember me: {remember}."));
        }
        Some(_) => finished = None,
        None => {}
    }
    if let Some(message) = &finished {
        typography(ui, TextKind::Body, message);
    }
    ui.data_mut(|data| {
        data.insert_temp(id, state);
        data.insert_temp(id, visible);
        data.insert_temp(id, finished);
    });
}

/// Render horizontal and vertical fields in opposite parent layouts. Example: `vertical2` stays stacked.
fn mixed_layout(ui: &mut Ui, id: Id) {
    let mut states = ui
        .data(|data| data.get_temp::<[FormPathState; 2]>(id))
        .unwrap_or_else(|| std::array::from_fn(|_| FormPathState::new(FormValue::default())));
    for (index, state) in states.iter_mut().enumerate() {
        if index == 1 {
            divider(ui, None);
        }
        let parent = if index == 0 {
            FormLayout::Horizontal
        } else {
            FormLayout::Vertical
        };
        let horizontal = ("horizontal", FormLayout::Horizontal);
        let vertical = ("vertical", FormLayout::Vertical);
        let vertical2 = ("vertical2", FormLayout::Vertical);
        let fields = if index == 0 {
            [horizontal, vertical, vertical2]
        } else {
            [vertical, vertical2, horizontal]
        };
        form_paths_with_actions(
            ui,
            id.with(index),
            state,
            FormLayoutOptions {
                layout: parent,
                ..Default::default()
            },
            |ui, editor| {
                for (label, layout) in fields {
                    editor.input_with_layout(
                        ui,
                        field(id.with(index), label, &[Key(label)], &[|_, _, _| None]),
                        FormLayoutOptions {
                            layout,
                            label_width: ui.available_width() / 6.0,
                            input_width: f32::INFINITY,
                            ..Default::default()
                        },
                    );
                }
            },
            |_, _| None,
        );
    }
    ui.data_mut(|data| data.insert_temp(id, states));
}

/// Apply a disabled scope to a mixed selection of ordinary controls. Example: the checkbox enables Input.
fn disabled(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<(bool, bool, String, bool)>(id))
        .unwrap_or((true, false, String::new(), false));
    checkbox(ui, "Form disabled", &mut state.0);
    ui.set_max_width(600.0);
    let mut radio = ui
        .data(|data| data.get_temp::<usize>(id))
        .unwrap_or(usize::MAX);
    let mut date = ui.data(|data| data.get_temp::<Option<Date>>(id)).flatten();
    let mut range = ui
        .data(|data| data.get_temp::<[Option<Date>; 2]>(id))
        .unwrap_or_default();
    let mut number = ui.data(|data| data.get_temp::<Option<f64>>(id)).flatten();
    let mut slider = ui.data(|data| data.get_temp::<f64>(id)).unwrap_or_default();
    let mut rate = ui
        .data(|data| data.get_temp::<usize>(id.with("rate")))
        .unwrap_or_default();
    let mut color = ui
        .data(|data| data.get_temp::<egui::Color32>(id))
        .unwrap_or(egui::Color32::BLACK);
    let mut mention = ui
        .data(|data| data.get_temp::<String>(id.with("mentions")))
        .unwrap_or_else(|| "@afc163".into());
    let layout = FormLayoutOptions {
        layout: FormLayout::Horizontal,
        label_width: 100.0,
        ..Default::default()
    };
    egui_antd::form_with_layout(ui, id, layout, |ui| {
        ui.add_enabled_ui(!state.0, |ui| {
            egui_antd::form_field_with(ui, "Checkbox", false, &[], layout, None, |ui, _, _| {
                checkbox(ui, "Checkbox", &mut state.1)
            });
            egui_antd::form_field_with(ui, "Radio", false, &[], layout, None, |ui, _, _| {
                egui_antd::radio(ui, &["Apple", "Pear"], &mut radio);
            });
            egui_antd::form_input_with(ui, "Input", &mut state.2, false, None, layout);
            for label in ["Select", "TreeSelect", "Cascader"] {
                choice_field(ui, id.with(label), label, layout, false, false);
            }
            egui_antd::form_field_with(ui, "DatePicker", false, &[], layout, None, |ui, _, _| {
                date_picker(
                    ui,
                    id.with("date"),
                    "Select date",
                    chrono::Local::now().date_naive(),
                    &mut date,
                );
            });
            range_field(ui, id.with("range"), layout, &mut range, None, false);
            number_field(ui, layout, &mut number);
            egui_antd::form_field_with(ui, "TextArea", false, &[], layout, None, |ui, label, _| {
                let mut text = ui
                    .data(|data| data.get_temp::<String>(id.with("area")))
                    .unwrap_or_default();
                ui.add(
                    Input::new(&mut text)
                        .labelled_by(label)
                        .multiline(4)
                        .width(320.0),
                );
                ui.data_mut(|data| data.insert_temp(id.with("area"), text));
            });
            egui_antd::form_field_with(ui, "Switch", false, &[], layout, None, |ui, _, _| {
                egui_antd::switch(ui, "", &mut state.3).accessible_name("Switch")
            });
            egui_antd::form_field_with(ui, "Upload", false, &[], layout, None, |ui, _, _| {
                egui_antd::Upload {
                    id: id.with("upload"),
                    files: &[],
                    enabled: ui.is_enabled(),
                    options: Default::default(),
                }
                .show_with(
                    ui,
                    UploadView::Pictures {
                        label: "Upload",
                        layout: egui_antd::UploadPictureLayout::PictureCard,
                        image: &|_| None,
                    },
                    UploadViewOptions::default(),
                )
                .action;
            });
            egui_antd::form_field_with(ui, "Button", false, &[], layout, None, |ui, _, _| {
                ui.add(Button::new("Button"))
            });
            egui_antd::form_field_with(ui, "Slider", false, &[], layout, None, |ui, _, _| {
                egui_antd::slider_with(
                    ui,
                    "Slider",
                    &mut slider,
                    0.0..=100.0,
                    egui_antd::SliderOptions {
                        length: Some(350.0),
                        ..Default::default()
                    },
                );
            });
            egui_antd::form_field_with(ui, "ColorPicker", false, &[], layout, None, |ui, _, _| {
                egui_antd::color_picker(ui, "ColorPicker", &mut color);
            });
            egui_antd::form_field_with(ui, "Rate", false, &[], layout, None, |ui, _, _| {
                egui_antd::rate(ui, 5, &mut rate);
            });
            mentions_field(ui, layout, &mut mention, None, false);
            disabled_transfer(ui, id.with("transfer"), layout);
            disabled_tree(ui, id.with("tree"), layout);
        });
    });
    ui.data_mut(|data| {
        data.insert_temp(id, state);
        data.insert_temp(id, radio);
        data.insert_temp(id, date);
        data.insert_temp(id, range);
        data.insert_temp(id, number);
        data.insert_temp(id, slider);
        data.insert_temp(id, color);
        data.insert_temp(id.with("rate"), rate);
        data.insert_temp(id.with("mentions"), mention);
    });
}

/// Draw the official disabled Transfer's source and target rows together.
fn disabled_transfer(ui: &mut Ui, id: Id, layout: FormLayoutOptions) {
    let mut state = ui
        .data(|data| data.get_temp::<egui_antd::TransferState<u8>>(id))
        .unwrap_or_else(|| {
            let mut state = egui_antd::TransferState::default();
            state.set_target_keys([1, 3, 5]);
            state
        });
    let names: Vec<_> = (1..=20).map(|index| format!("Content {index}")).collect();
    let items: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(index, name)| egui_antd::TransferItem {
            key: index as u8,
            label: name,
            description: "",
            disabled: false,
        })
        .collect();
    egui_antd::form_field_with(ui, "Transfer", false, &[], layout, None, |ui, _, _| {
        egui_antd::Transfer {
            id,
            items: &items,
            source_title: "",
            target_title: "",
            searchable: false,
            show_select_all: true,
            filter_option: None,
            one_way: false,
            page_size: None,
        }
        .show_with(
            ui,
            &mut state,
            egui_antd::TransferPresentation {
                disabled: !ui.is_enabled(),
                ..Default::default()
            },
            TransferRendering::default(),
            None,
            [None, None],
        )
        .movement;
    });
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Draw the official disabled example's checkable tree with two expanded parents.
fn disabled_tree(ui: &mut Ui, id: Id, layout: FormLayoutOptions) {
    let mut checked = ui
        .data(|data| data.get_temp::<std::collections::BTreeSet<Vec<usize>>>(id))
        .unwrap_or_else(|| [vec![0, 0, 0], vec![1, 0]].into_iter().collect());
    let branches = [
        egui_antd::Branch {
            label: "Parent 1",
            children: &[
                egui_antd::Branch {
                    label: "Child 1-1",
                    children: &[egui_antd::Branch {
                        label: "Grandchild 1-1-1",
                        children: &[],
                    }],
                },
                egui_antd::Branch {
                    label: "Child 1-2",
                    children: &[],
                },
            ],
        },
        egui_antd::Branch {
            label: "Parent 2",
            children: &[egui_antd::Branch {
                label: "Child 2-1",
                children: &[],
            }],
        },
    ];
    egui_antd::form_field_with(ui, "Tree", false, &[], layout, None, |ui, _, _| {
        egui_antd::tree_checkable_presented(
            ui,
            id,
            &branches,
            &mut checked,
            Default::default(),
            egui_antd::TreeCheckPresentation {
                default_expanded: Some(&[&[0], &[1]]),
                // Tree's default single-selection mode displays the first supplied key.
                default_selected: Some(&[&[0, 0]]),
                ..Default::default()
            },
        );
    });
    ui.data_mut(|data| data.insert_temp(id, checked));
}

/// Return an error for an empty required field. Example: `None` returns the supplied message.
fn required(value: Option<&FormValue>, message: &str) -> Option<FormIssue> {
    value
        .and_then(FormValue::as_text)
        .is_none_or(str::is_empty)
        .then(|| FormIssue {
            status: InputStatus::Error,
            message: message.into(),
        })
}

/// Validate a basic username. Example: an empty name asks the user for their username.
fn username_required(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    required(value, "Please input your username!")
}

/// Validate a basic password. Example: an empty password asks the user to enter it.
fn password_required(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    required(value, "Please input your password!")
}
