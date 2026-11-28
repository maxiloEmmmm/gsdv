use egui::{Id, Ui};
use egui_antd::{
    FormEvent, FormIssue, FormLayoutOptions, FormList, FormListAction, FormListRow, FormPathField,
    FormPathSegment::{Index, Key},
    FormPathState, FormTrigger, FormValue, InputStatus, TextKind, checkbox, form_paths, typography,
};

/// A structured form and the independent identities of its repeated editors.
#[derive(Clone)]
struct Demo {
    /// Current structure and baseline.
    form: FormPathState,
    /// Stable rendering keys in the order of the model's users array.
    rows: Vec<FormListRow<()>>,
    /// Next identity to use for an appended row.
    next: usize,
    /// Latest submitted users in model order.
    submitted: Option<String>,
}

impl Demo {
    /// Create a nested model with one empty user and an unchecked invitation option.
    fn new(id: Id) -> Self {
        let mut initial = FormValue::default();
        initial.set(&[Key("users")], FormValue::Array(vec![FormValue::Null]));
        initial.set(&[Key("settings"), Key("invite")], FormValue::Boolean(false));
        Self {
            form: FormPathState::new(initial),
            rows: vec![FormListRow {
                id: id.with(0),
                value: (),
            }],
            next: 1,
            submitted: None,
        }
    }
}

/// Draw the same list bindings after every edit. Example: moving row two changes its path to users[0].
pub(super) fn show(ui: &mut Ui, id: Id) {
    let mut demo = ui
        .data(|data| data.get_temp::<Demo>(id))
        .unwrap_or_else(|| Demo::new(id));
    let (action, event) = form_paths(
        ui,
        id,
        &mut demo.form,
        FormLayoutOptions {
            input_width: 150.0,
            ..Default::default()
        },
        |ui, editor| {
            editor.field_with(
                ui,
                FormPathField {
                    id: id.with("invite"),
                    path: &[Key("settings"), Key("invite")],
                    label: "",
                    required: false,
                    rules: &[],
                    trigger: FormTrigger::Change,
                    dependencies: &[],
                    preserve: true,
                },
                |ui, _, _, value| {
                    let mut invite = matches!(value, Some(FormValue::Boolean(true)));
                    let response = checkbox(ui, "Send invitations", &mut invite);
                    let changed = response.changed().then_some(FormValue::Boolean(invite));
                    (response, changed)
                },
            );
            FormList {
                id: id.with("users"),
                label: "Users",
                add_label: "Add user row",
                prepend_label: None,
                error: None,
                min_rows: 1,
                max_rows: None,
                movable: true,
                enabled: true,
            }
            .show_sortable(ui, &mut demo.rows, |ui, index, row| {
                let name = [Key("users"), Index(index), Key("name")];
                let confirmation = [Key("users"), Index(index), Key("confirmation")];
                ui.vertical(|ui| {
                    editor.input(
                        ui,
                        FormPathField {
                            id: row.id.with("name"),
                            path: &name,
                            label: "User name",
                            required: true,
                            rules: &[required_name],
                            trigger: FormTrigger::Submit,
                            dependencies: &[],
                            preserve: true,
                        },
                    );
                });
                ui.vertical(|ui| {
                    editor.input(
                        ui,
                        FormPathField {
                            id: row.id.with("confirmation"),
                            path: &confirmation,
                            label: "Confirm name",
                            required: true,
                            rules: &[matching_name],
                            trigger: FormTrigger::Change,
                            dependencies: &[&name],
                            preserve: true,
                        },
                    );
                });
            })
        },
    );
    match event {
        Some(FormEvent::Finish) => {
            let names = (0..demo.rows.len())
                .filter_map(|index| {
                    demo.form
                        .values
                        .get(&[Key("users"), Index(index), Key("name")])?
                        .as_text()
                })
                .collect::<Vec<_>>()
                .join(", ");
            let invite = matches!(
                demo.form.values.get(&[Key("settings"), Key("invite")]),
                Some(FormValue::Boolean(true))
            );
            demo.submitted = Some(format!(
                "Users saved: {names}. Invitations: {}.",
                if invite { "on" } else { "off" }
            ));
        }
        Some(FormEvent::Reset) => demo = Demo::new(id),
        Some(_) => demo.submitted = None,
        None => {}
    }
    if let Some(action) = action {
        update_rows(id, &mut demo, action);
        demo.submitted = None;
        ui.ctx().request_repaint();
    }
    if let Some(result) = &demo.submitted {
        typography(ui, TextKind::Body, result);
    }
    ui.data_mut(|data| data.insert_temp(id, demo));
}

/// Mirror structural edits in the data and in stable row IDs.
fn update_rows(id: Id, demo: &mut Demo, action: FormListAction) {
    let Some(FormValue::Array(users)) = demo.form.values.get_mut(&[Key("users")]) else {
        return;
    };
    match action {
        FormListAction::Append | FormListAction::Prepend => {
            let position = if action == FormListAction::Append {
                demo.rows.len()
            } else {
                0
            };
            demo.rows.insert(
                position,
                FormListRow {
                    id: id.with(demo.next),
                    value: (),
                },
            );
            users.insert(position, FormValue::Null);
            demo.next += 1;
        }
        FormListAction::Remove(source) => {
            if let Some(index) = demo.rows.iter().position(|row| row.id == source) {
                demo.rows.remove(index);
                users.remove(index);
            }
        }
        FormListAction::Move(source, target) => {
            if let (Some(from), Some(to)) = (
                demo.rows.iter().position(|row| row.id == source),
                demo.rows.iter().position(|row| row.id == target),
            ) {
                let user = users.remove(from);
                users.insert(to, user);
                let row = demo.rows.remove(from);
                demo.rows.insert(to, row);
            }
        }
    }
}

/// Require a visible name. Example: whitespace produces an error.
fn required_name(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    value
        .and_then(FormValue::as_text)
        .is_none_or(|text| text.trim().is_empty())
        .then(|| FormIssue {
            status: InputStatus::Error,
            message: "Enter a user name".into(),
        })
}

/// Compare the confirmation with the name at the same current array position.
fn matching_name(
    _: &FormValue,
    value: Option<&FormValue>,
    dependencies: &[Option<&FormValue>],
) -> Option<FormIssue> {
    let confirmation = value.and_then(FormValue::as_text).unwrap_or_default();
    let name = dependencies
        .first()
        .copied()
        .flatten()
        .and_then(FormValue::as_text);
    (confirmation.is_empty() || name != Some(confirmation)).then(|| FormIssue {
        status: InputStatus::Error,
        message: "Names must match".into(),
    })
}
