use egui::{Id, Ui};
use egui_antd::{
    Button, FormIssue, FormLayout, FormLayoutOptions, FormPathSegment, FormPathState,
    FormPresentation, FormValue, Input, InputStatus, OptionItem, SelectMode, SelectOptions,
    SelectPresentation, form_paths_with_actions, select_with,
};

use FormPathSegment::Key;

/// Draw a form with explicit and validation-driven scrolling. Example: Scroll to Bio reveals its editor.
pub(super) fn show(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<FormPathState>(id))
        .unwrap_or_else(|| FormPathState::new(FormValue::default()));
    let mut occupation = ui.data(|data| data.get_temp::<Option<usize>>(id)).flatten();
    let bio = [Key("bio")];
    let layout = FormLayoutOptions {
        layout: FormLayout::Horizontal,
        label_width: ui.available_width() * 0.25,
        input_width: ui.available_width() * 14.0 / 24.0,
        ..Default::default()
    };
    ui.add_space(32.0);
    FormPresentation {
        focus_first_error: true,
        ..Default::default()
    }
    .show(ui, |ui| {
        form_paths_with_actions(
            ui,
            id,
            &mut state,
            layout,
            |ui, editor| {
                let scroll =
                    egui_antd::form_field_with(ui, "", false, &[], layout, None, |ui, _, _| {
                        ui.add(Button::new("Scroll to Bio")).clicked()
                    });
                editor.input(
                    ui,
                    super::field(id, "UserName", &[Key("username")], &[required_name]),
                );
                egui_antd::form_field_with(
                    ui,
                    "Occupation",
                    false,
                    &[],
                    layout,
                    None,
                    |ui, label, _| {
                        let options =
                            ["Designer", "Developer", "Product Manager"].map(|label| OptionItem {
                                label,
                                enabled: true,
                            });
                        select_with(
                            ui,
                            label.with("occupation"),
                            "Occupation",
                            &options,
                            SelectMode::Single(&mut occupation),
                            SelectOptions {
                                show_label: false,
                                presentation: SelectPresentation {
                                    field_width: Some(layout.input_width),
                                    ..Default::default()
                                },
                                placeholder: "",
                                ..Default::default()
                            },
                        );
                    },
                );
                for (label, path, rows) in [("Motto", &[Key("motto")][..], 4), ("Bio", &bio[..], 6)]
                {
                    let mut field = super::field(id, label, path, &[]);
                    if label == "Bio" {
                        field.required = true;
                        field.rules = &[required_bio];
                    }
                    editor.field(ui, field, |ui, label, status, value| {
                        let mut text = value
                            .and_then(FormValue::as_text)
                            .unwrap_or_default()
                            .to_owned();
                        let response = ui.add(
                            Input::new(&mut text)
                                .labelled_by(label)
                                .status(status)
                                .width(layout.input_width)
                                .multiline(rows),
                        );
                        let changed = response.changed().then_some(FormValue::Text(text));
                        (response, changed)
                    });
                }
                if scroll {
                    editor.scroll_to_field(&bio, None, false);
                }
            },
            |ui, enabled| {
                egui_antd::form_field_with(ui, "", false, &[], layout, None, |ui, _, _| {
                    egui_antd::form_actions(ui, enabled)
                })
            },
        );
    });
    ui.add_space(32.0);
    ui.data_mut(|data| {
        data.insert_temp(id, state);
        data.insert_temp(id, occupation);
    });
}

/// Report a missing username. Example: an empty field yields its required message.
fn required_name(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    required(value, "'username' is required")
}

/// Report missing biography text. Example: an empty biography keeps the form invalid.
fn required_bio(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    required(value, "'bio' is required")
}

/// Return the supplied message for an empty field. Example: `None` is invalid.
fn required(value: Option<&FormValue>, message: &str) -> Option<FormIssue> {
    value
        .and_then(FormValue::as_text)
        .is_none_or(str::is_empty)
        .then(|| FormIssue {
            status: InputStatus::Error,
            message: message.into(),
        })
}
