use egui::{Id, Ui};
use egui_antd::{
    Button, ButtonVariant, CardAction, CardActivation, CardOptions, CardPresentation, FormLayout,
    FormLayoutOptions, FormList, FormListAction, FormListRow, FormPathEditor, FormPathSegment,
    FormPathState, FormValue, IconStyle, Input, OfficialIcon, TextKind, card_presented,
    form_field_with, form_paths_with_actions, typography,
};

use FormPathSegment::{Index, Key};

/// Keeps the row keys and live values of the two nested lists.
#[derive(Clone)]
struct Demo {
    /// Values indexed by the current item and subitem positions.
    form: FormPathState,
    /// Stable outer item IDs and each item's stable child IDs.
    items: Vec<FormListRow<Vec<FormListRow<()>>>>,
    /// Monotonically increasing identity for a new item or subitem.
    next: usize,
}

impl Demo {
    /// Start with one card and an empty child list.
    fn new(id: Id) -> Self {
        let mut values = FormValue::default();
        values.set(
            &[Key("items"), Index(0), Key("list")],
            FormValue::Array(Vec::new()),
        );
        Self {
            form: FormPathState::new(values),
            items: vec![FormListRow {
                id: id.with(0),
                value: Vec::new(),
            }],
            next: 1,
        }
    }
}

/// The selected structural edit, carrying the stable identity of an existing card.
enum Edit {
    /// Append a card after the last item.
    AddItem,
    /// Delete a card and its child values.
    RemoveItem(Id),
    /// Append or remove a row within the identified item.
    Child(Id, FormListAction),
}

/// Draw editable cards backed by a two-level array. Example: removing item 1 leaves item 2's children.
pub(super) fn show(ui: &mut Ui, id: Id) {
    let mut demo = ui
        .data(|data| data.get_temp::<Demo>(id))
        .unwrap_or_else(|| Demo::new(id));
    ui.set_max_width(600.0);
    let layout = FormLayoutOptions {
        layout: FormLayout::Horizontal,
        label_width: 132.0,
        input_width: f32::INFINITY,
        ..Default::default()
    };
    let (edit, _) = form_paths_with_actions(
        ui,
        id,
        &mut demo.form,
        layout,
        |ui, editor| {
            editor.submit_on_enter(false);
            ui.spacing_mut().item_spacing.y = 16.0;
            let mut edit = None;
            for (index, item) in demo.items.iter_mut().enumerate() {
                let number = index + 1;
                let title = format!("Item {number}");
                let close = format!("Remove item {number}");
                let result = card_presented(
                    ui,
                    &title,
                    CardOptions {
                        small: true,
                        width: Some(600.0),
                        ..Default::default()
                    },
                    CardPresentation {
                        extra: Some(CardAction {
                            label: &close,
                            icon: OfficialIcon::find("close", IconStyle::Outlined),
                            enabled: true,
                        }),
                        ..Default::default()
                    },
                    |ui| draw_item(ui, editor, layout, index, item),
                );
                if result.activation == Some(CardActivation::Extra) {
                    edit = Some(Edit::RemoveItem(item.id));
                } else if let Some(Some(action)) = result.inner {
                    edit = Some(Edit::Child(item.id, action));
                }
            }
            if ui
                .add(
                    Button::new("+ Add Item")
                        .variant(ButtonVariant::Dashed)
                        .block(true),
                )
                .clicked()
            {
                edit = Some(Edit::AddItem);
            }
            edit
        },
        |_, _| None,
    );
    if let Some(edit) = edit {
        apply_edit(id, &mut demo, edit);
        ui.ctx().request_repaint();
    }
    show_values(ui, &demo);
    ui.data_mut(|data| data.insert_temp(id, demo));
}

/// Render a card and its child inputs. Example: editing first writes items[i].list[j].first.
fn draw_item(
    ui: &mut Ui,
    editor: &mut FormPathEditor<'_>,
    layout: FormLayoutOptions,
    index: usize,
    item: &mut FormListRow<Vec<FormListRow<()>>>,
) -> Option<FormListAction> {
    let id = item.id;
    editor.input(
        ui,
        super::field(id, "Name", &[Key("items"), Index(index), Key("name")], &[]),
    );
    form_field_with(ui, "List", false, None, layout, |ui, _, _| {
        FormList {
            id,
            label: "",
            add_label: "Add Sub Item",
            prepend_label: None,
            error: None,
            min_rows: 0,
            max_rows: None,
            movable: false,
            enabled: true,
        }
        .show_indexed(ui, &mut item.value, |ui, child, row| {
            for (label, key) in [("first", "first"), ("second", "second")] {
                let path = [
                    Key("items"),
                    Index(index),
                    Key("list"),
                    Index(child),
                    Key(key),
                ];
                editor.field_with(
                    ui,
                    super::field(row.id.with(key), "", &path, &[]),
                    |ui, _, status, value| {
                        let mut text = value
                            .and_then(FormValue::as_text)
                            .unwrap_or_default()
                            .to_owned();
                        let response = ui
                            .add(
                                Input::new(&mut text)
                                    .placeholder(label)
                                    .status(status)
                                    .width(145.0),
                            )
                            .accessible_name(label);
                        let changed = response.changed().then_some(FormValue::Text(text));
                        (response, changed)
                    },
                );
            }
        })
    })
}

/// Apply one edit to both the row keys and corresponding values. Example: removing child 0 preserves child 1.
fn apply_edit(id: Id, demo: &mut Demo, edit: Edit) {
    let Some(FormValue::Array(values)) = demo.form.values.get_mut(&[Key("items")]) else {
        return;
    };
    match edit {
        Edit::AddItem => {
            let mut value = FormValue::default();
            value.set(&[Key("list")], FormValue::Array(Vec::new()));
            values.push(value);
            demo.items.push(FormListRow {
                id: id.with(demo.next),
                value: Vec::new(),
            });
            demo.next += 1;
        }
        Edit::RemoveItem(item) => {
            if let Some(index) = demo.items.iter().position(|row| row.id == item) {
                values.remove(index);
                demo.items.remove(index);
            }
        }
        Edit::Child(item, action) => {
            let Some(index) = demo.items.iter().position(|row| row.id == item) else {
                return;
            };
            let Some(FormValue::Array(children)) = values[index].get_mut(&[Key("list")]) else {
                return;
            };
            let rows = &mut demo.items[index].value;
            match action {
                FormListAction::Append => {
                    children.push(FormValue::Null);
                    rows.push(FormListRow {
                        id: id.with(demo.next),
                        value: (),
                    });
                    demo.next += 1;
                }
                FormListAction::Remove(child) => {
                    if let Some(index) = rows.iter().position(|row| row.id == child) {
                        children.remove(index);
                        rows.remove(index);
                    }
                }
                _ => {}
            }
        }
    }
}

/// Show retained values after each edit. Example: a remaining named row shows its two children.
fn show_values(ui: &mut Ui, demo: &Demo) {
    let values = &demo.form.values;
    for (index, item) in demo.items.iter().enumerate() {
        let title = values
            .get(&[Key("items"), Index(index), Key("name")])
            .and_then(FormValue::as_text)
            .unwrap_or_default();
        let children = (0..item.value.len())
            .map(|child| {
                let read = |key| {
                    values
                        .get(&[
                            Key("items"),
                            Index(index),
                            Key("list"),
                            Index(child),
                            Key(key),
                        ])
                        .and_then(FormValue::as_text)
                        .unwrap_or_default()
                };
                format!("{} / {}", read("first"), read("second"))
            })
            .collect::<Vec<_>>()
            .join(", ");
        typography(ui, TextKind::Code, format!("{title}: [{children}]"));
    }
}
