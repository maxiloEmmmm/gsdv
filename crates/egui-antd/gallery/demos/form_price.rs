use egui::{Id, Ui};
use egui_antd::{
    Button, FormAction, FormEvent, FormIssue, FormLayout, FormLayoutOptions, FormPathSegment,
    FormPathState, FormValue, Input, InputStatus, OptionItem, SelectMode, SelectOptions,
    SelectPresentation, TextKind, form_paths_with_actions, select_with, typography,
};

use FormPathSegment::Key;

/// Draw two controls bound to one structured price. Example: typing 24 and selecting Dollar submits 24 dollars.
pub(super) fn show(ui: &mut Ui, id: Id) {
    let price = [Key("price")];
    let number = [Key("number")];
    let currency = [Key("currency")];
    let mut state = ui
        .data(|data| data.get_temp::<FormPathState>(id))
        .unwrap_or_else(|| {
            let mut initial = FormValue::default();
            initial.set(&[Key("price"), Key("number")], FormValue::Number(0.0));
            initial.set(
                &[Key("price"), Key("currency")],
                FormValue::Text("rmb".into()),
            );
            FormPathState::new(initial)
        });
    let mut message = ui
        .data(|data| data.get_temp::<Option<String>>(id))
        .flatten();
    let layout = FormLayoutOptions {
        layout: FormLayout::Inline,
        input_width: 220.0,
        ..Default::default()
    };
    let (_, event) = form_paths_with_actions(
        ui,
        id,
        &mut state,
        layout,
        |ui, editor| {
            let mut field = super::field(id, "Price", &price, &[positive_price]);
            field.required = false;
            editor.field_with(ui, field, |ui, label, status, value| {
                let mut value = value.cloned().unwrap_or_default();
                let mut amount = match value.get(&number) {
                    Some(FormValue::Number(amount)) => format!("{amount:.0}"),
                    _ => String::new(),
                };
                let mut selection = Some(usize::from(
                    value.get(&currency).and_then(FormValue::as_text) == Some("dollar"),
                ));
                let (number_response, currency_response) = ui
                    .horizontal(|ui| {
                        let number_response = ui.add(
                            Input::new(&mut amount)
                                .width(100.0)
                                .status(status)
                                .labelled_by(label),
                        );
                        let choices = ["RMB", "Dollar"].map(|label| OptionItem {
                            label,
                            enabled: true,
                        });
                        let currency_response = select_with(
                            ui,
                            id.with("currency"),
                            "Currency",
                            &choices,
                            SelectMode::Single(&mut selection),
                            SelectOptions {
                                show_label: false,
                                presentation: SelectPresentation {
                                    status,
                                    field_width: Some(80.0),
                                    ..Default::default()
                                },
                                ..Default::default()
                            },
                        );
                        (number_response, currency_response)
                    })
                    .inner;
                let mut changed = false;
                if number_response.changed()
                    && let Ok(amount) = amount.parse::<i32>()
                {
                    changed |= value.set(&number, FormValue::Number(f64::from(amount)));
                }
                if currency_response.changed() {
                    changed |= value.set(
                        &currency,
                        FormValue::Text(["rmb", "dollar"][selection.unwrap_or(0)].into()),
                    );
                }
                (number_response, changed.then_some(value))
            });
        },
        |ui, enabled| {
            ui.add(Button::primary("Submit").enabled(enabled))
                .clicked()
                .then_some(FormAction::Submit)
        },
    );
    if let Some(event) = event {
        message = (event == FormEvent::Finish).then(|| {
            let value = state.values.get(&price);
            let amount = match value.and_then(|value| value.get(&number)) {
                Some(FormValue::Number(amount)) => *amount as i32,
                _ => 0,
            };
            let currency = value
                .and_then(|value| value.get(&currency))
                .and_then(FormValue::as_text)
                .unwrap_or_default();
            format!("Submitted price: {amount} {currency}.")
        });
    }
    if let Some(message) = &message {
        typography(ui, TextKind::Body, message);
    }
    ui.data_mut(|data| {
        data.insert_temp(id, state);
        data.insert_temp(id, message);
    });
}

/// Validate the amount inside the structured value. Example: zero fails for either currency.
fn positive_price(
    _: &FormValue,
    value: Option<&FormValue>,
    _: &[Option<&FormValue>],
) -> Option<FormIssue> {
    (!matches!(value.and_then(|value| value.get(&[Key("number")])), Some(FormValue::Number(amount)) if *amount > 0.0))
        .then(|| FormIssue { status: InputStatus::Error, message: "Price must be greater than zero!".into() })
}
