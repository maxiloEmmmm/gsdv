use egui::{Id, Ui};
use egui_antd::{
    Button, ControlledForm, DialogOptions, FormField, FormIssue, FormLayoutOptions, FormProvider,
    FormProviderEvent, FormState, FormTrigger, InputStatus, Size, TextKind, Theme, ThemeMetrics,
    avatar, modal_with, paint_text, typography,
};

/// Settings and users saved by the group form.
#[derive(Clone, Default)]
struct Group {
    /// Editable group name.
    name: String,
    /// Users submitted by the modal form.
    users: Vec<User>,
}

/// A user drafted in the modal form.
#[derive(Clone, Default)]
struct User {
    /// Person's name.
    name: String,
    /// Age in years as entered by the user.
    age: String,
}

/// State shared by the group form and its modal editor.
#[derive(Clone)]
struct Demo {
    /// Outer form and its saved users.
    group: FormState<Group>,
    /// Form mounted when adding a user.
    user: FormState<User>,
    /// Whether the user editor is visible.
    open: bool,
    /// Last edit shown outside the modal.
    edit: Option<String>,
    /// Whether the group has just been submitted successfully.
    saved: bool,
}

impl Default for Demo {
    /// Begin with an empty group and a closed user editor.
    fn default() -> Self {
        Self {
            group: FormState::new(Group::default()),
            user: FormState::new(User::default()),
            open: false,
            edit: None,
            saved: false,
        }
    }
}

/// Render two forms sharing one provider. Submitting the modal adds a user to the group.
pub(super) fn show(ui: &mut Ui, id: Id) {
    let mut demo = ui
        .data_mut(|data| data.remove_temp::<Demo>(id))
        .unwrap_or_default();
    let group_fields = [FormField {
        name: "group",
        label: "Group name",
        required: true,
        value: |group: &mut Group| &mut group.name,
        rules: &[|group| required(&group.name, "Enter a group name")],
        trigger: FormTrigger::Submit,
        dependencies: &[],
    }];
    let user_fields = [
        FormField {
            name: "name",
            label: "User name",
            required: true,
            value: |user: &mut User| &mut user.name,
            rules: &[|user| required(&user.name, "Enter a user name")],
            trigger: FormTrigger::Submit,
            dependencies: &[],
        },
        FormField {
            name: "age",
            label: "User age",
            required: true,
            value: |user: &mut User| &mut user.age,
            rules: &[|user| {
                (user
                    .age
                    .trim()
                    .parse::<u8>()
                    .ok()
                    .filter(|age| *age > 0)
                    .is_none())
                .then(|| FormIssue {
                    status: InputStatus::Error,
                    message: "Enter an age in years".into(),
                })
            }],
            trigger: FormTrigger::Submit,
            dependencies: &[],
        },
    ];
    {
        let mut forms = FormProvider::default();
        forms.register("basicForm", &mut demo.group);
        let group_form = ControlledForm {
            id: id.with("group"),
            fields: &group_fields,
            enabled: true,
        };
        let user_form = ControlledForm {
            id: id.with("user"),
            fields: &user_fields,
            enabled: true,
        };
        let options = FormLayoutOptions::default();
        forms.show(ui, "basicForm", &group_form, options);
        if ui.add(Button::new("Add user")).clicked() {
            demo.open = true;
        }
        if let Some(group) = forms.state::<FormState<Group>>("basicForm") {
            ui.add_space(12.0);
            typography(ui, TextKind::Body, "User list");
            if group.values.users.is_empty() {
                typography(ui, TextKind::Secondary, "No user yet.");
            }
            for user in &group.values.users {
                ui.horizontal(|ui| {
                    let initials: String = user.name.chars().take(1).collect();
                    avatar(ui, &initials, 24.0);
                    typography(ui, TextKind::Body, format!("{} - {}", user.name, user.age));
                });
            }
        }
        if demo.saved {
            paint_text(
                ui,
                "Group saved",
                ThemeMetrics::current(ui).font(Size::Middle),
                Theme::current(ui).success.normal,
            );
        }
        if let Some(edit) = &demo.edit {
            typography(ui, TextKind::Secondary, edit);
        }

        let was_open = demo.open;
        if demo.open {
            forms.register("userForm", &mut demo.user);
        }
        modal_with(
            ui.ctx(),
            id.with("user dialog"),
            &mut demo.open,
            "Add user",
            DialogOptions {
                footer: None,
                ..Default::default()
            },
            |ui| forms.show(ui, "userForm", &user_form, options),
            None,
        );

        for event in forms.take_events() {
            match event {
                FormProviderEvent::Change { name, fields } => {
                    if let Some(change) = fields.last() {
                        demo.edit = Some(format!("{name} · {} updated", change.field));
                    }
                    if name == "basicForm" {
                        demo.saved = false;
                    }
                }
                FormProviderEvent::Finish { name: "userForm" } => {
                    if let Some(user) = forms.state::<FormState<User>>("userForm") {
                        let user = user.values.clone();
                        if let Some(group) = forms.state_mut::<FormState<Group>>("basicForm") {
                            group.values.users.push(user);
                            demo.saved = false;
                        }
                        demo.open = false;
                    }
                }
                FormProviderEvent::Finish { name: "basicForm" } => demo.saved = true,
                FormProviderEvent::Finish { .. } => {}
            }
        }
        if was_open && !demo.open {
            if let Some(user) = forms.state_mut::<FormState<User>>("userForm") {
                user.reset();
            }
            forms.unregister("userForm");
        }
    }
    ui.data_mut(|data| data.insert_temp(id, demo));
}

/// Report a missing entry. Example: whitespace-only names produce the required message.
fn required(value: &str, message: &str) -> Option<FormIssue> {
    value.trim().is_empty().then(|| FormIssue {
        status: InputStatus::Error,
        message: message.into(),
    })
}
