use egui::{Align, Id, Layout, Ui, vec2};
use egui_antd::{
    Button, FormEvent, FormIssue, FormLayoutOptions, FormPathField, FormPathSegment, FormPathState,
    FormTrigger, FormValue, InputStatus, Size, TextKind, ThemeMetrics, checkbox, form_paths,
    typography,
};

use FormPathSegment::Key;

/// Model paths used by the form controls and by its own reset and preview actions.
const NOTE: &[FormPathSegment<'static>] = &[Key("profile"), Key("note")];
const NICKNAME: &[FormPathSegment<'static>] = &[Key("profile"), Key("nickname")];
const DETAILS: &[FormPathSegment<'static>] = &[Key("profile"), Key("details")];

/// Conditional fields and the latest normal form submission.
#[derive(Clone)]
struct Demo {
    /// Form model with its reset baseline.
    form: FormPathState,
    /// Whether to register the two optional editors.
    show_details: bool,
    /// Summary of the mounted fields that were submitted.
    submitted: Option<String>,
}

/// Compare selective reset and value preservation in a conditional form.
/// Example: hiding fields keeps the nickname and restores the default details.
pub(super) fn show(ui: &mut Ui, id: Id) {
    let mut demo = ui
        .data(|data| data.get_temp::<Demo>(id))
        .unwrap_or_else(|| {
            let mut initial = FormValue::default();
            initial.set(NOTE, FormValue::Text("Welcome".into()));
            initial.set(DETAILS, FormValue::Text("Default details".into()));
            Demo {
                form: FormPathState::new(initial),
                show_details: true,
                submitted: None,
            }
        });
    let height = ThemeMetrics::current(ui).height(Size::Middle);
    ui.allocate_ui_with_layout(
        vec2(0.0, height),
        Layout::left_to_right(Align::Center),
        |ui| {
            if checkbox(ui, "Show additional fields", &mut demo.show_details).changed() {
                demo.submitted = None;
            }
            if ui.add(Button::new("Reset note")).clicked() {
                demo.form.reset_fields(&[NOTE]);
                demo.submitted = None;
            }
        },
    );

    let (_, event) = form_paths(
        ui,
        id,
        &mut demo.form,
        FormLayoutOptions {
            input_width: 260.0,
            ..Default::default()
        },
        |ui, editor| {
            editor.input(
                ui,
                FormPathField {
                    id: id.with("note"),
                    path: NOTE,
                    label: "Note",
                    required: true,
                    rules: &[required_note],
                    trigger: FormTrigger::Change,
                    dependencies: &[],
                    preserve: true,
                },
            );
            if demo.show_details {
                for (label, path, preserve) in
                    [("Nickname", NICKNAME, true), ("Details", DETAILS, false)]
                {
                    editor.input(
                        ui,
                        FormPathField {
                            id: id.with(label),
                            path,
                            label,
                            required: false,
                            rules: &[],
                            trigger: FormTrigger::Change,
                            dependencies: &[],
                            preserve,
                        },
                    );
                }
            }
        },
    );
    match event {
        Some(FormEvent::Finish) => {
            let values = demo.form.registered_values();
            let note = values.get(NOTE).and_then(FormValue::as_text).unwrap_or("");
            let nickname = values
                .get(NICKNAME)
                .and_then(FormValue::as_text)
                .unwrap_or("—");
            let details = values
                .get(DETAILS)
                .and_then(FormValue::as_text)
                .unwrap_or("—");
            demo.submitted = Some(format!(
                "Saved note: {note}. Nickname: {nickname}. Details: {details}."
            ));
        }
        Some(_) => demo.submitted = None,
        None => {}
    }
    if let Some(result) = &demo.submitted {
        typography(ui, TextKind::Body, result);
    }
    ui.data_mut(|data| data.insert_temp(id, demo));
}

/// Require note text. Example: clearing the note displays "Enter a note".
fn required_note(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    value
        .and_then(FormValue::as_text)
        .is_none_or(|text| text.trim().is_empty())
        .then(|| FormIssue {
            status: InputStatus::Error,
            message: "Enter a note".into(),
        })
}
