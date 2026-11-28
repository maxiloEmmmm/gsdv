use egui::{Color32, Frame, Id, Margin, Stroke, Ui, epaint::Shadow};
use egui_antd::{
    Button, FormAction, FormIssue, FormLayout, FormLayoutOptions, FormPathSegment, FormPathState,
    FormPresentation, FormValue, Input, InputVariant, Theme, form_field_with,
    form_paths_with_actions,
};

use FormPathSegment::Key;

/// Draw the object- and variant-resolved presentation examples together.
/// Example: the filled variant uses a primary border and primary labels.
pub(super) fn show(ui: &mut Ui, id: Id) {
    ui.set_max_width(800.0);
    for filled in [false, true] {
        ui.add_space(32.0);
        example(ui, id.with(filled), filled);
    }
}

/// Style an independent form and bind both required fields. Example: Reset restores just this form.
fn example(ui: &mut Ui, id: Id, filled: bool) {
    let mut state = ui
        .data(|data| data.get_temp::<FormPathState>(id))
        .unwrap_or_else(|| FormPathState::new(FormValue::default()));
    let theme = Theme::current(ui);
    let label_color = if filled {
        theme.primary.normal
    } else {
        Color32::from_gray(51)
    };
    let frame = Frame::new()
        .fill(theme.surface)
        .stroke(if filled {
            Stroke::new(1.0, theme.primary.normal)
        } else {
            Stroke::NONE
        })
        .corner_radius(6)
        .inner_margin(Margin::same(16))
        .shadow(Shadow {
            offset: [0, 2],
            blur: 8,
            spread: 0,
            color: Color32::from_black_alpha(26),
        });
    let variant = if filled {
        InputVariant::Filled
    } else {
        InputVariant::Outlined
    };
    let presentation = FormPresentation {
        label_color: Some(label_color),
        content_indent: 12.0,
        variant,
        ..Default::default()
    };
    frame.show(ui, |ui| {
        let width = ui.available_width();
        let layout = FormLayoutOptions {
            layout: FormLayout::Horizontal,
            label_width: width / 6.0,
            input_width: width * 5.0 / 6.0 - 12.0,
            ..Default::default()
        };
        presentation.show(ui, |ui| {
            form_paths_with_actions(
                ui,
                id,
                &mut state,
                layout,
                |ui, editor| {
                    for (name, label, placeholder, rule) in [
                        (
                            "username",
                            "Username",
                            "Please enter username",
                            required_username as egui_antd::FormPathRule,
                        ),
                        (
                            "email",
                            "Email",
                            "Please enter email",
                            required_email as egui_antd::FormPathRule,
                        ),
                    ] {
                        editor.field_with(
                            ui,
                            super::field(id, label, &[Key(name)], &[rule]),
                            |ui, label, status, value| {
                                let mut value = value
                                    .and_then(FormValue::as_text)
                                    .unwrap_or_default()
                                    .to_owned();
                                let response = ui
                                    .add(
                                        Input::new(&mut value)
                                            .labelled_by(label)
                                            .placeholder(placeholder)
                                            .variant(variant)
                                            .status(status)
                                            .width(layout.input_width),
                                    )
                                    .accessible_name(placeholder);
                                let change = response.changed().then_some(FormValue::Text(value));
                                (response, change)
                            },
                        );
                    }
                },
                |ui, enabled| {
                    form_field_with(ui, "", false, None, layout, |ui, _, _| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let submit =
                                ui.add(Button::primary("Submit").enabled(enabled)).clicked();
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
        });
        ui.add_space(24.0);
    });
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Require a username. Example: an empty Username displays its own error.
fn required_username(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "Please enter username!")
}

/// Require an email. Example: a blank Email displays its own error.
fn required_email(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "Please enter email!")
}
