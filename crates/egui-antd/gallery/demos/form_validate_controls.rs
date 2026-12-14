use egui::{Color32, Id, Response, Ui};
use egui_antd::{
    Button, CheckboxOption, ColorPickerOptions, FormAction, FormEvent, FormIssue, FormLayout,
    FormLayoutOptions, FormPathEditor, FormPathSegment, FormPathState, FormValue,
    InputNumberFieldOptions, InputStatus, OptionItem, RadioButtonItem, RadioButtonOptions,
    SelectMode, SelectOptions, SelectPresentation, SliderMark, SliderOptions, TextKind, Theme,
    Upload, UploadAction, UploadFile, UploadOptions, UploadPictureLayout, UploadStatus, UploadView,
    UploadViewOptions, checkbox_group, color_picker_optional, form_field_with,
    form_paths_with_actions, input_number_field, radio, radio_buttons, rate_with, select_with,
    slider_with, switch, typography,
};

use FormPathSegment::Key;

/// Render the mixed controls of the validation example.
/// Example: a country, two colors, a radio button and a swatch satisfy the required fields.
pub(super) fn show(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<FormPathState>(id))
        .unwrap_or_else(|| {
            let mut values = FormValue::default();
            values.set(&[Key("input-number")], FormValue::Number(3.0));
            values.set(&[Key("rate")], FormValue::Number(3.5));
            values.set(&[Key("checkbox-group")], text_list(["A", "B"]));
            FormPathState::new(values)
        });
    let mut submitted = ui
        .data(|data| data.get_temp::<bool>(id))
        .unwrap_or_default();
    ui.set_max_width(600.0);
    let layout = FormLayoutOptions {
        layout: FormLayout::Horizontal,
        label_width: 150.0,
        input_width: 350.0,
        ..Default::default()
    };
    let (_, event) = form_paths_with_actions(
        ui,
        id,
        &mut state,
        layout,
        |ui, editor| {
            form_field_with(ui, "Plain Text", false, None, layout, |ui, _, _| {
                typography(ui, TextKind::Body, "China");
            });
            editor.field_with(
                ui,
                super::field(id, "Select", &[Key("select")], &[require_country]),
                |ui, field, status, value| {
                    let countries = ["China", "U.S.A"].map(|label| OptionItem {
                        label,
                        enabled: true,
                    });
                    let mut picked = read_choice(value, &["china", "usa"]);
                    let response = select_with(
                        ui,
                        field,
                        "Please select a country",
                        &countries,
                        SelectMode::Single(&mut picked),
                        SelectOptions {
                            show_label: false,
                            presentation: SelectPresentation {
                                status,
                                field_width: Some(layout.input_width),
                                ..Default::default()
                            },
                            placeholder: "Please select a country",
                            ..Default::default()
                        },
                    );
                    choice_change(&response, picked, &["china", "usa"])
                },
            );
            editor.field_with(
                ui,
                super::field(
                    id,
                    "Select[multiple]",
                    &[Key("select-multiple")],
                    &[require_colors],
                ),
                |ui, field, status, value| {
                    let options = ["Red", "Green", "Blue"].map(|label| OptionItem {
                        label,
                        enabled: true,
                    });
                    let names = ["red", "green", "blue"];
                    let mut picked: Vec<_> = list(value)
                        .into_iter()
                        .filter_map(|entry| names.iter().position(|value| *value == entry))
                        .collect();
                    let response = select_with(
                        ui,
                        field,
                        "Please select favourite colors",
                        &options,
                        SelectMode::Multiple(&mut picked),
                        SelectOptions {
                            show_label: false,
                            presentation: SelectPresentation {
                                status,
                                field_width: Some(layout.input_width),
                                ..Default::default()
                            },
                            placeholder: "Please select favourite colors",
                            ..Default::default()
                        },
                    );
                    let change = response
                        .changed()
                        .then(|| text_list(picked.into_iter().map(|index| names[index])));
                    (response, change)
                },
            );
            editor.field_with(
                ui,
                super::field(id, "InputNumber", &[Key("input-number")], &[]),
                |ui, _, _, value| {
                    let mut value = number(value);
                    let response = ui
                        .horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let response = input_number_field(
                                ui,
                                "InputNumber",
                                &mut value,
                                1.0..=10.0,
                                InputNumberFieldOptions {
                                    width: 90.0,
                                    hide_label: true,
                                    ..Default::default()
                                },
                            );
                            typography(ui, TextKind::Body, "machines");
                            response
                        })
                        .inner;
                    let change = response.changed().then_some(FormValue::Number(value));
                    (response, change)
                },
            );
            editor.field_with(
                ui,
                super::field(id, "Switch", &[Key("switch")], &[]),
                |ui, _, _, value| {
                    let mut checked = matches!(value, Some(FormValue::Boolean(true)));
                    let response = switch(ui, "Switch", &mut checked);
                    let change = response.changed().then_some(FormValue::Boolean(checked));
                    (response, change)
                },
            );
            editor.field_with(
                ui,
                super::field(id, "Slider", &[Key("slider")], &[]),
                |ui, _, _, value| {
                    let mut value = number(value);
                    let marks = ["A", "B", "C", "D", "E", "F"]
                        .into_iter()
                        .enumerate()
                        .map(|(index, label)| SliderMark {
                            value: index as f64 * 20.0,
                            label,
                        })
                        .collect::<Vec<_>>();
                    let response = slider_with(
                        ui,
                        "Slider",
                        &mut value,
                        0.0..=100.0,
                        SliderOptions {
                            marks: &marks,
                            length: Some(layout.input_width),
                            ..Default::default()
                        },
                    );
                    let change = response.changed().then_some(FormValue::Number(value));
                    (response, change)
                },
            );
            for (path, label, buttons) in [
                ("radio-group", "Radio.Group", false),
                ("radio-button", "Radio.Button", true),
            ] {
                let path = [Key(path)];
                let mut field = super::field(id, label, &path, &[require_radio]);
                field.required = buttons;
                if !buttons {
                    field.rules = &[];
                }
                editor.field_with(ui, field, |ui, id, _, value| {
                    let values = ["a", "b", "c"];
                    let labels = ["item 1", "item 2", "item 3"];
                    let mut picked = read_choice(value, &values).unwrap_or(usize::MAX);
                    let response = if buttons {
                        radio_buttons(
                            ui,
                            id,
                            "Radio.Button",
                            &labels.map(|label| RadioButtonItem {
                                label,
                                disabled: false,
                            }),
                            &mut picked,
                            RadioButtonOptions::default(),
                        )
                    } else {
                        radio(ui, &labels, &mut picked)
                    };
                    choice_change(
                        &response,
                        (picked < values.len()).then_some(picked),
                        &values,
                    )
                });
            }
            editor.field_with(
                ui,
                super::field(id, "Checkbox.Group", &[Key("checkbox-group")], &[]),
                |ui, id, _, value| {
                    let mut values: Vec<String> =
                        list(value).into_iter().map(str::to_owned).collect();
                    let options = ["A", "B", "C", "D", "E", "F"].map(|label| CheckboxOption {
                        value: label.to_owned(),
                        label,
                        disabled: Some(label == "B"),
                        title: None,
                    });
                    let response = ui
                        .vertical(|ui| {
                            let response = checkbox_group(
                                ui,
                                id.with("top"),
                                "First choices",
                                &options[..3],
                                &mut values,
                                false,
                            );
                            response
                                | checkbox_group(
                                    ui,
                                    id.with("bottom"),
                                    "Other choices",
                                    &options[3..],
                                    &mut values,
                                    false,
                                )
                        })
                        .inner;
                    let change = response
                        .changed()
                        .then(|| text_list(values.iter().map(String::as_str)));
                    (response, change)
                },
            );
            editor.field_with(
                ui,
                super::field(id, "Rate", &[Key("rate")], &[]),
                |ui, _, _, value| {
                    let mut value = number(value);
                    let response = rate_with(ui, 5, &mut value, Default::default());
                    let change = response.changed().then_some(FormValue::Number(value));
                    (response, change)
                },
            );
            upload_field(ui, editor, id, "Upload", false);
            upload_field(ui, editor, id, "Dragger", true);
            editor.field_with(
                ui,
                super::field(id, "ColorPicker", &[Key("color-picker")], &[require_color]),
                |ui, _, _, value| {
                    let mut color = match value {
                        Some(FormValue::Number(value)) => Some(Color32::from_rgba_unmultiplied(
                            (*value as u32 >> 24) as u8,
                            (*value as u32 >> 16) as u8,
                            (*value as u32 >> 8) as u8,
                            *value as u8,
                        )),
                        _ => None,
                    };
                    let response = color_picker_optional(
                        ui,
                        "ColorPicker",
                        &mut color,
                        ColorPickerOptions::default(),
                    );
                    let change = response.changed().then(|| {
                        color.map_or(FormValue::Null, |color| {
                            FormValue::Number(f64::from(u32::from_be_bytes(
                                color.to_srgba_unmultiplied(),
                            )))
                        })
                    });
                    (response, change)
                },
            );
        },
        |ui, enabled| {
            form_field_with(ui, "", false, None, layout, |ui, _, _| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let submit = ui.add(Button::primary("Submit").enabled(enabled)).clicked();
                    let reset = ui.add(Button::new("reset").enabled(enabled)).clicked();
                    if submit {
                        Some(FormAction::Submit)
                    } else {
                        reset.then_some(FormAction::Reset)
                    }
                })
                .inner
            })
        },
    );
    if let Some(event) = event {
        submitted = event == FormEvent::Finish;
    }
    if submitted {
        let model = state.registered_values();
        let country = model
            .get(&[Key("select")])
            .and_then(FormValue::as_text)
            .unwrap_or_default();
        let colors = list(model.get(&[Key("select-multiple")])).join(", ");
        let attachments =
            list(model.get(&[Key("upload")])).len() + list(model.get(&[Key("dragger")])).len();
        typography(
            ui,
            TextKind::Body,
            format!("Submitted {country} · {colors} · {attachments} files"),
        );
    }
    ui.data_mut(|data| {
        data.insert_temp(id, state);
        data.insert_temp(id, submitted);
    });
}

/// Bind each upload's emitted file list. Example: dropping an attachment stores it on Dragger.
fn upload_field(ui: &mut Ui, editor: &mut FormPathEditor<'_>, id: Id, label: &str, dragger: bool) {
    let path = [Key(if dragger { "dragger" } else { "upload" })];
    editor.field_with(
        ui,
        super::field(id, label, &path, &[]),
        |ui, id, _, value| {
            let mut files: Vec<_> = list(value)
                .into_iter()
                .enumerate()
                .map(|(index, name)| UploadFile {
                    id: id.with(index),
                    name: name.to_owned(),
                    status: UploadStatus::Done,
                })
                .collect();
            let surface = ui.vertical(|ui| {
                ui.set_width(350.0);
                let upload = Upload {
                    id,
                    files: &files,
                    enabled: true,
                    options: UploadOptions {
                        multiple: true,
                        ..Default::default()
                    },
                };
                let view = if dragger {
                    UploadView::Dragger
                } else {
                    UploadView::Pictures {
                        label: "Click to upload",
                        layout: UploadPictureLayout::Picture,
                        image: &|_| None,
                    }
                };
                let action = upload
                    .show_with(ui, view, UploadViewOptions::default())
                    .action;
                if !dragger {
                    typography(
                        ui,
                        TextKind::Secondary,
                        "longgggggggggggggggggggggggggggggggggg",
                    );
                }
                action
            });
            let change = match surface.inner {
                Some(UploadAction::Browse) => {
                    files.push(UploadFile {
                        id: Id::NULL,
                        name: "sample.txt".to_owned(),
                        status: UploadStatus::Done,
                    });
                    true
                }
                Some(UploadAction::Dropped(files_added)) => {
                    files.extend(files_added.accepted.into_iter().map(|file| UploadFile {
                        id: Id::NULL,
                        name: file.name,
                        status: UploadStatus::Done,
                    }));
                    true
                }
                Some(UploadAction::Remove(id)) => {
                    files.retain(|file| file.id != id);
                    true
                }
                None => false,
            };
            (
                surface.response,
                change.then(|| text_list(files.iter().map(|file| file.name.as_str()))),
            )
        },
    );
}

/// Read the selected index from a stored text field. Example: usa maps to option 1.
fn read_choice(value: Option<&FormValue>, names: &[&str]) -> Option<usize> {
    let value = value.and_then(FormValue::as_text)?;
    names.iter().position(|name| *name == value)
}

/// Return the changed selection for a single-choice widget. Example: choosing index 0 stores its key.
fn choice_change(
    response: &Response,
    picked: Option<usize>,
    names: &[&str],
) -> (Response, Option<FormValue>) {
    let change = response.changed().then(|| {
        picked.map_or(FormValue::Null, |index| {
            FormValue::Text(names[index].into())
        })
    });
    (response.clone(), change)
}

/// Read a number, using zero for an untouched optional widget.
fn number(value: Option<&FormValue>) -> f64 {
    match value {
        Some(FormValue::Number(value)) => *value,
        _ => 0.0,
    }
}

/// Read text items from a form array. Example: two checkbox selections return two names.
fn list(value: Option<&FormValue>) -> Vec<&str> {
    match value {
        Some(FormValue::Array(values)) => values.iter().filter_map(FormValue::as_text).collect(),
        _ => Vec::new(),
    }
}

/// Store a selection as text items. Example: two files submit as a two-element array.
fn text_list<'a>(values: impl IntoIterator<Item = &'a str>) -> FormValue {
    FormValue::Array(
        values
            .into_iter()
            .map(|value| FormValue::Text(value.to_owned()))
            .collect(),
    )
}

/// Require the single select's country. Example: submitting before choosing a country shows an error.
fn require_country(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "Please select your country!")
}

/// Require a nonempty multi-selection. Example: removing the last color restores the error.
fn require_colors(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    list(value)
        .is_empty()
        .then(|| issue("Please select your favourite colors!"))
}

/// Require a radio button to be checked. Example: item 2 satisfies the rule.
fn require_radio(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "Please pick an item!")
}

/// Require a swatch value. Example: an untouched swatch shows the required message.
fn require_color(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    (!matches!(value, Some(FormValue::Number(_)))).then(|| issue("color is required!"))
}

/// Create a blocking issue with its official message.
fn issue(message: &str) -> FormIssue {
    FormIssue {
        status: InputStatus::Error,
        message: message.to_owned(),
    }
}
