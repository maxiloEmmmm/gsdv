use egui::{Id, Ui};
use egui_antd::{
    Button, DialogOptions, FormAction, FormEvent, FormIssue, FormLayoutOptions, FormPathField,
    FormPathRule, FormPathSegment, FormPathState, FormTrigger, FormValue, InputStatus, TextKind,
    form_paths_with_actions, modal_with, radio, typography,
};

use FormPathSegment::Key;

/// Path for the collection title.
const TITLE: &[FormPathSegment<'static>] = &[Key("title")];
/// Path for the optional description.
const DESCRIPTION: &[FormPathSegment<'static>] = &[Key("description")];
/// Path for the collection's sharing preference.
const MODIFIER: &[FormPathSegment<'static>] = &[Key("modifier")];

/// Render a form mounted inside a modal. Example: cancelling discards an unsubmitted title.
pub(super) fn show(ui: &mut Ui, id: Id) {
    let mut draft = ui
        .data(|data| data.get_temp::<Option<FormPathState>>(id))
        .flatten();
    let mut saved = ui
        .data(|data| data.get_temp::<Option<FormValue>>(id))
        .flatten();
    if ui.add(Button::primary("New Collection")).clicked() {
        let mut initial = FormValue::default();
        initial.set(MODIFIER, FormValue::Text("public".into()));
        draft = Some(FormPathState::new(initial));
    }
    if let Some(values) = &saved {
        let title = text(values, TITLE);
        let description = text(values, DESCRIPTION);
        let modifier = text(values, MODIFIER);
        typography(
            ui,
            TextKind::Body,
            format!("Created {title}. Description: {description}. Visibility: {modifier}."),
        );
    }

    if let Some(state) = &mut draft {
        let mut open = true;
        let result = modal_with(
            ui.ctx(),
            id.with("collection modal"),
            &mut open,
            "Create a new collection",
            DialogOptions {
                modal_top: Some(100.0),
                ..Default::default()
            },
            |ui| {
                form_paths_with_actions(
                    ui,
                    id,
                    state,
                    FormLayoutOptions {
                        input_width: f32::INFINITY,
                        ..Default::default()
                    },
                    |ui, editor| {
                        editor.input(ui, field(id, "Title", TITLE, &[required_title]));
                        editor.input(ui, field(id, "Description", DESCRIPTION, &[]));
                        editor.field_with(ui, field(id, "", MODIFIER, &[]), |ui, _, _, value| {
                            let mut index =
                                usize::from(value.and_then(FormValue::as_text) == Some("private"));
                            let response = radio(ui, &["Public", "Private"], &mut index);
                            let changed = response
                                .changed()
                                .then(|| FormValue::Text(["public", "private"][index].into()));
                            (response, changed)
                        });
                    },
                    |ui, enabled| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(Button::primary("Create").enabled(enabled)).clicked() {
                                Some(FormAction::Submit)
                            } else {
                                if ui.add(Button::new("Cancel")).clicked() {
                                    ui.close();
                                }
                                None
                            }
                        })
                        .inner
                    },
                )
                .1
            },
            None,
        );
        if result.is_some_and(|result| result.inner == Some(FormEvent::Finish)) {
            saved = Some(state.registered_values());
            open = false;
        }
        if !open {
            draft = None;
            ui.ctx().request_repaint();
        }
    }
    ui.data_mut(|data| {
        data.insert_temp(id, draft);
        data.insert_temp(id, saved);
    });
}

/// Look up a text field in the saved model. Example: an absent description renders empty text.
fn text<'a>(values: &'a FormValue, path: &[FormPathSegment<'_>]) -> &'a str {
    values
        .get(path)
        .and_then(FormValue::as_text)
        .unwrap_or_default()
}

/// Describe one collection field. Example: rules on Title produce the required marker.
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

/// Require a collection title. Example: an empty title blocks Create.
fn required_title(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    value
        .and_then(FormValue::as_text)
        .is_none_or(str::is_empty)
        .then(|| FormIssue {
            status: InputStatus::Error,
            message: "Please input the title of collection!".into(),
        })
}
