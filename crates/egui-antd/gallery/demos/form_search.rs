use egui::{Align, Frame, Id, Layout, Margin, Ui, vec2};
use egui_antd::{
    Button, ButtonVariant, FormAction, FormEvent, FormIssue, FormLayoutOptions, FormPathEditor,
    FormPathSegment, FormPathState, FormValue, Input, OptionItem, SelectMode, SelectOptions,
    SelectPresentation, TextKind, Theme, form_paths_with_actions, grid, select_with, typography,
};

use FormPathSegment::Key;

/// Render expandable search fields. Example: collapsing and expanding restores the edited Field 9.
pub(super) fn show(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<FormPathState>(id))
        .unwrap_or_else(|| {
            let mut initial = FormValue::default();
            for name in ["field-1", "field-4", "field-7"] {
                initial.set(&[Key(name)], FormValue::Text("1".into()));
            }
            FormPathState::new(initial)
        });
    let mut expanded = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
    let mut result = ui.data(|data| data.get_temp::<Option<usize>>(id)).flatten();
    let theme = Theme::current(ui);
    let surface = Frame::new()
        .fill(theme.disabled_fill)
        .corner_radius(8)
        .inner_margin(Margin::same(24));
    let count = if expanded { 10 } else { 6 };
    let event = surface
        .show(ui, |ui| {
            let width = ((ui.available_width() - 48.0) / 3.0).max(80.0);
            form_paths_with_actions(
                ui,
                id,
                &mut state,
                FormLayoutOptions {
                    input_width: width,
                    ..Default::default()
                },
                |ui, editor| {
                    ui.spacing_mut().item_spacing.x = 24.0;
                    for row in (0..count).step_by(3) {
                        grid(ui, 3, |columns| {
                            for (column, index) in columns.iter_mut().zip(row..count) {
                                draw_field(column, editor, id, index, width);
                            }
                        });
                    }
                },
                |ui, enabled| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(Button::new("Collapse").variant(ButtonVariant::Link))
                            .clicked()
                        {
                            expanded = !expanded;
                            ui.ctx().request_repaint();
                        }
                        let clear = ui.add(Button::new("Clear")).clicked();
                        let search = ui.add(Button::primary("Search").enabled(enabled)).clicked();
                        if clear {
                            Some(FormAction::Reset)
                        } else {
                            search.then_some(FormAction::Submit)
                        }
                    })
                    .inner
                },
            )
            .1
        })
        .inner;
    if let Some(event) = event {
        result = (event == FormEvent::Finish).then_some(count);
    }
    ui.add_space(16.0);
    surface.show(ui, |ui| {
        let width = ui.available_width();
        ui.allocate_ui_with_layout(
            vec2(width, 152.0),
            Layout::centered_and_justified(egui::Direction::TopDown),
            |ui| {
                let label = result.map_or_else(
                    || "Search Result List".to_owned(),
                    |count| format!("Search Result List · {count} fields submitted"),
                );
                typography(ui, TextKind::Body, label);
            },
        );
    });
    ui.data_mut(|data| {
        data.insert_temp(id, state);
        data.insert_temp(id, expanded);
        data.insert_temp(id, result);
    });
}

/// Bind one control at its own grid position. Example: Field 1 starts with the first Select option.
fn draw_field(ui: &mut Ui, editor: &mut FormPathEditor<'_>, id: Id, index: usize, width: f32) {
    let name = format!("field-{index}");
    let label = format!("Field {index}");
    let path = [Key(name.as_str())];
    if index % 3 == 1 {
        let mut field = super::field(id, &label, &path, &[]);
        field.required = true;
        editor.field_with(ui, field, |ui, _, status, value| {
            let mut selection = Some(usize::from(value.and_then(FormValue::as_text) == Some("2")));
            let long = "long".repeat(70);
            let choices = [long.as_str(), "222"].map(|label| OptionItem {
                label,
                enabled: true,
            });
            let response = select_with(
                ui,
                id.with(index),
                &label,
                &choices,
                SelectMode::Single(&mut selection),
                SelectOptions {
                    show_label: false,
                    presentation: SelectPresentation {
                        status,
                        field_width: Some(width),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            );
            let value = response
                .changed()
                .then(|| FormValue::Text((selection.unwrap_or(0) + 1).to_string()));
            (response, value)
        });
    } else {
        editor.field_with(
            ui,
            super::field(id, &label, &path, &[require_input]),
            |ui, label_id, status, value| {
                let mut text = value
                    .and_then(FormValue::as_text)
                    .unwrap_or_default()
                    .to_owned();
                let response = ui.add(
                    Input::new(&mut text)
                        .labelled_by(label_id)
                        .placeholder("placeholder")
                        .status(status)
                        .width(width),
                );
                let changed = response.changed().then_some(FormValue::Text(text));
                (response, changed)
            },
        );
    }
}

/// Require a search criterion. Example: a blank text field displays "Input something!".
fn require_input(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    super::required(value, "Input something!")
}
