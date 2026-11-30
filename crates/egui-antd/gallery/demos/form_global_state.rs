use egui::{Id, Ui};
use egui_antd::{
    FormLayout, FormLayoutOptions, FormPathSegment, FormPathState, FormValue, TextKind,
    form_paths_with_actions, typography,
};

use FormPathSegment::Key;

/// Edit fields in a caller-owned model and show their current metadata.
/// Example: clearing Username retains Email and reports a required error in the parent view.
pub(super) fn show(ui: &mut Ui, id: Id) {
    let username = [Key("username")];
    let email = [Key("profile"), Key("email")];
    let mut model = ui
        .data(|data| data.get_temp::<FormPathState>(id))
        .unwrap_or_else(|| {
            let mut initial = FormValue::default();
            initial.set(&username, FormValue::Text("Ant Design".into()));
            initial.set(&email, FormValue::Text("antd@example.com".into()));
            FormPathState::new(initial)
        });
    let username_rules: &[egui_antd::FormPathRule] = &[required_username];
    let username_field = super::field(id, "Username", &username, username_rules);
    let email_field = super::field(id, "Email", &email, &[]);
    form_paths_with_actions(
        ui,
        id,
        &mut model,
        FormLayoutOptions {
            layout: FormLayout::Inline,
            input_width: 184.0,
            ..Default::default()
        },
        |ui, editor| {
            editor.submit_on_enter(false);
            editor.input(ui, username_field);
            editor.input(ui, email_field);
        },
        |_, _| None,
    );
    ui.add_space(16.0);
    for (name, label, path) in [
        ("username", "Username", &username[..]),
        ("profile.email", "Email", &email[..]),
    ] {
        let field = id.with(label);
        let value = model
            .values
            .get(path)
            .and_then(FormValue::as_text)
            .unwrap_or_default();
        typography(
            ui,
            TextKind::Code,
            format!("{name}: \"{value}\" · touched: {}", model.is_touched(field)),
        );
        if let Some(issue) = model.issue(field) {
            typography(ui, TextKind::Code, &issue.message);
        }
    }
    ui.data_mut(|data| data.insert_temp(id, model));
}

/// Require a username in the shared model. Example: an empty value yields "Username is required!".
fn required_username(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<egui_antd::FormIssue> {
    super::required(value, "Username is required!")
}
