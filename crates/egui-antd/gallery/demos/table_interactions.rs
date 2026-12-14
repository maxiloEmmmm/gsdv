use egui::{Id, Ui};
use egui_antd::{
    BadgeContent, BadgeOptions, BadgeStatus, Button, ButtonColor, ButtonVariant,
    DropdownMenuOptions, IconPlacement, IconStyle, MenuEntry, OfficialIcon, PopconfirmAction,
    PopconfirmOptions, PopupBehavior, PopupOptions, PopupTrigger, Table, TableBody, TableColumn,
    TableExpansion, TableOptions, TablePresentation, TableSelection, TableState, TableViewport,
    TableViewportExpansion, TableViewportFeatures, TextKind, badge_with, dropdown_menu,
    popconfirm_on, table_editable_text, typography,
};

/// Draw the example's shared column settings and a left-aligned Address override.
pub fn shared_columns(ui: &mut Ui, id: Id) {
    let rows = [
        Person {
            key: 1,
            name: "John Brown".into(),
            age: 32,
            address: "No. 1 Lake Park Road, Hangzhou, Zhejiang, China".into(),
        },
        Person {
            key: 2,
            name: "Jim Green".into(),
            age: 42,
            address: "No. 99 Garden Avenue, Pudong, Shanghai, China".into(),
        },
    ];
    let columns = [
        column("Name", 140.0, |_, _| {}),
        column("Description", 180.0, |_, _| {}),
        column("Address", 220.0, |_, _| {}),
    ];
    table(id, &rows, &columns).show_with(ui, &mut TableState::default(), TableOptions { selection: TableSelection::default(), body: TableBody::Paged(TablePresentation {
            column_align: Some(egui::Align::Center),
            column_align_overrides: &[None, None, Some(egui::Align::Min)],
            column_text: Some(|index, row| match index {
                0 => &row.name,
                1 if row.key == 1 => {
                    "Shared column props let repeated column settings live on the table."
                }
                1 => "Columns can still override the default alignment or other shared props.",
                _ => &row.address,
            }),
            column_ellipsis: true,
            ..Default::default()
        }) }).row_move;
}

/// Pending values for one editable row.
#[derive(Clone)]
struct RowDraft {
    /// Stable key of the edited record.
    key: usize,
    /// Pending name.
    name: String,
    /// Pending age, which may be empty until submitted.
    age: Option<f64>,
    /// Pending address.
    address: String,
    /// Whether the user attempted to save this draft.
    checked: bool,
}

/// Edit a whole row in place and commit the fields together. Example: Save applies all three fields.
pub fn editable_rows(ui: &mut Ui, id: Id) {
    let mut rows = ui
        .data_mut(|data| data.remove_temp::<Vec<Person>>(id))
        .unwrap_or_else(|| (0..15).map(Person::editable).collect());
    let draft_id = id.with("row draft");
    let mut draft = ui
        .data_mut(|data| data.remove_temp::<Option<RowDraft>>(draft_id))
        .flatten();
    let page_id = id.with("page");
    let mut state = ui
        .data_mut(|data| data.remove_temp::<TableState<usize>>(page_id))
        .unwrap_or_default();
    let previous_page = state.page;
    let width = ui.available_width().min(724.0);
    let columns = [
        column("name", width * 0.25, |ui, row| text(ui, &row.name)),
        column("age", width * 0.15, |ui, row| text(ui, row.age.to_string())),
        column("address", width * 0.39, |ui, row| text(ui, &row.address)),
        column("operation", width * 0.209, |_, _| {}),
    ];
    let mut apply = None;
    let mut grid = table(id.with("grid"), &rows, &columns);
    grid.page_size = Some(10);
    grid.show_with(
        ui,
        &mut state,
        TableOptions {
            selection: TableSelection::default(),
            body: TableBody::Paged(TablePresentation {
                bordered: true,
                render_cell: Some(&mut |ui, index, row| {
                    if let Some(edit) = draft.as_mut().filter(|edit| edit.key == row.key) {
                        let field_width = (columns[index].width.unwrap_or(100.0) - 32.0).max(48.0);
                        match index {
                            0 => row_text_input(
                                ui,
                                "name",
                                &mut edit.name,
                                field_width,
                                edit.checked,
                            ),
                            1 => {
                                let error = edit.checked && edit.age.is_none();
                                ui.vertical(|ui| {
                                    egui_antd::input_number_optional(
                                        ui,
                                        "age",
                                        &mut edit.age,
                                        0.0..=150.0,
                                        egui_antd::InputNumberFieldOptions {
                                            hide_label: true,
                                            width: field_width.min(90.0),
                                            status: if error {
                                                egui_antd::InputStatus::Error
                                            } else {
                                                egui_antd::InputStatus::Normal
                                            },
                                            ..Default::default()
                                        },
                                    );
                                    if error {
                                        row_input_error(ui, "age");
                                    }
                                });
                            }
                            2 => row_text_input(
                                ui,
                                "address",
                                &mut edit.address,
                                field_width,
                                edit.checked,
                            ),
                            _ => {
                                let (save, cancel) = ui
                                    .horizontal(|ui| {
                                        let save = ui.add(row_action("Save")).clicked();
                                        let trigger = ui.add(row_action("Cancel"));
                                        let cancel = popconfirm_on(
                                            ui,
                                            &trigger,
                                            "Sure to cancel?",
                                            PopconfirmOptions::default(),
                                            PopupOptions {
                                                trigger: PopupTrigger::Click,
                                                ..Default::default()
                                            },
                                            PopupBehavior::default(),
                                            None,
                                        ) == Some(PopconfirmAction::Confirm);
                                        (save, cancel)
                                    })
                                    .inner;
                                if save {
                                    edit.checked = true;
                                    if let Some(age) = edit.age
                                        && !edit.name.is_empty()
                                        && !edit.address.is_empty()
                                    {
                                        apply = Some(Person {
                                            key: row.key,
                                            name: edit.name.clone(),
                                            age: age as usize,
                                            address: edit.address.clone(),
                                        });
                                        draft = None;
                                    }
                                    ui.request_repaint();
                                }
                                if cancel {
                                    draft = None;
                                    ui.request_repaint();
                                }
                            }
                        }
                        true
                    } else if index == 3 {
                        if ui
                            .add(row_action("Edit").enabled(draft.is_none()))
                            .accessible_name(format!("Edit row {}", row.key))
                            .clicked()
                        {
                            draft = Some(RowDraft {
                                key: row.key,
                                name: row.name.clone(),
                                age: Some(row.age as f64),
                                address: row.address.clone(),
                                checked: false,
                            });
                            ui.request_repaint();
                        }
                        true
                    } else {
                        false
                    }
                }),
                ..Default::default()
            }),
        },
    )
    .row_move;
    if state.page != previous_page {
        draft = None;
    }
    if let Some(updated) = apply
        && let Some(position) = rows.iter().position(|row| row.key == updated.key)
    {
        rows[position] = updated;
    }
    ui.data_mut(|data| {
        data.insert_temp(id, rows);
        data.insert_temp(draft_id, draft);
        data.insert_temp(page_id, state);
    });
}

/// Draw a labeled text input and its validation message. Example: an empty name becomes invalid after Save.
fn row_text_input(ui: &mut Ui, title: &str, value: &mut String, width: f32, checked: bool) {
    let error = checked && value.is_empty();
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add(egui_antd::Input::new(value).width(width).status(if error {
            egui_antd::InputStatus::Error
        } else {
            egui_antd::InputStatus::Normal
        }))
        .accessible_name(title);
        if error {
            row_input_error(ui, title);
        }
    });
}

/// Draw the required field message. Example: title name displays Please Input name!.
fn row_input_error(ui: &mut Ui, title: &str) {
    egui_antd::paint_text(
        ui,
        format!("Please Input {title}!"),
        egui::FontId::proportional(12.0),
        egui_antd::Theme::current(ui).error.normal,
    );
}

/// Build an inline Table action. Example: Edit uses Ant's link color.
fn row_action(label: &str) -> Button<'_> {
    Button::new(label)
        .color(ButtonColor::Primary)
        .variant(ButtonVariant::Link)
        .size(egui_antd::Size::Small)
}

/// Compare the medium and small table density with identical records.
pub fn density(ui: &mut Ui, id: Id) {
    let rows = [
        Person::editable(0),
        Person::editable(1),
        Person::editable(2),
    ];
    let columns = [
        column("Name", 166.0, |ui, row| text(ui, &row.name)),
        column("Age", 100.0, |ui, row| text(ui, row.age.to_string())),
        column("Address", 300.0, |ui, row| text(ui, &row.address)),
    ];
    for (size, label) in [
        (egui_antd::Size::Middle, "Medium size table"),
        (egui_antd::Size::Small, "Small size table"),
    ] {
        typography(ui, TextKind::Strong, label);
        table(id.with(label), &rows, &columns)
            .show_with(
                ui,
                &mut TableState::default(),
                TableOptions {
                    selection: TableSelection::default(),
                    body: TableBody::Paged(TablePresentation {
                        size: Some(size),
                        ..Default::default()
                    }),
                },
            )
            .row_move;
        ui.add_space(12.0);
    }
}

/// Toggle source data from either the toolbar or the empty state itself.
pub fn custom_empty(ui: &mut Ui, id: Id) {
    let empty = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
    let mut toggle = !empty && ui.add(Button::primary("Toggle Data")).clicked();
    let rows = [
        Person::editable(0),
        Person::editable(1),
        Person::editable(2),
    ];
    let mut columns = [
        column("Name", 166.0, |ui, row| text(ui, &row.name)),
        column("Age", 100.0, |ui, row| text(ui, row.age.to_string())),
        column("Address", 300.0, |ui, row| text(ui, &row.address)),
    ];
    columns[1].filter = Some(egui_antd::TableFilter {
        options: &[],
        panel: if empty {
            egui_antd::TableFilterPanel::Custom(empty_filter)
        } else {
            egui_antd::TableFilterPanel::Menu
        },
        multiple: true,
        searchable: false,
        apply_on_close: true,
        matches: |row, value| match value {
            "gte35" => row.age >= 35,
            _ => row.age < 18,
        },
    });
    if !empty {
        columns[1].filter.as_mut().unwrap().options = &[
            egui_antd::TableFilterOption {
                label: ">=35",
                value: "gte35",
            },
            egui_antd::TableFilterOption {
                label: "<18",
                value: "lt18",
            },
        ];
    }
    let mut state = ui
        .data_mut(|data| data.remove_temp::<TableState<usize>>(id.with("filters")))
        .unwrap_or_default();
    table(id.with("grid"), if empty { &[] } else { &rows }, &columns)
        .show_with(
            ui,
            &mut state,
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Paged(TablePresentation {
                    bordered: true,
                    render_empty: Some(&mut |ui| {
                        ui.set_max_width(566.0);
                        egui_antd::empty_with(
                            ui,
                            Some("No Data"),
                            egui_antd::EmptyIllustration::Default,
                            |_, _| {},
                            Some(|ui: &mut Ui| {
                                toggle |= ui.add(Button::primary("Toggle Data")).clicked();
                            }),
                        );
                    }),
                    ..Default::default()
                }),
            },
        )
        .row_move;
    if toggle {
        state.clear_filters();
        ui.data_mut(|data| data.insert_temp(id, !empty));
        ui.request_repaint();
    }
    ui.data_mut(|data| data.insert_temp(id.with("filters"), state));
}

/// Draw the custom no-options message in a filter. Example: Age with no data shows its empty illustration.
fn empty_filter(
    ui: &mut Ui,
    _: &mut std::collections::BTreeSet<String>,
    _: &mut String,
) -> egui_antd::TableFilterAction {
    egui_antd::empty(ui, "No Filter(Custom)");
    egui_antd::TableFilterAction::None
}

/// A record in the editable or sortable Table example.
#[derive(Clone)]
struct Person {
    /// Stable ID used by edits and drag operations.
    key: usize,
    /// Editable name.
    name: String,
    /// Age displayed in the second column.
    age: usize,
    /// Address displayed in the third column.
    address: String,
}

impl Person {
    /// Create a record for the editing demo. Example: ID 1 becomes Edward King 1.
    fn editable(key: usize) -> Self {
        Self {
            key,
            name: format!("Edward King {key}"),
            age: 32,
            address: format!("London, Park Lane no. {key}"),
        }
    }
}

/// Data owned by the example and updated after Table rendering completes.
#[derive(Clone, Default)]
struct Editable {
    /// Current records in display order.
    rows: Vec<Person>,
    /// Next ID, kept monotonic when rows are deleted.
    next: usize,
}

/// Render the official editable cell example. Example: change a name and press Enter to save.
pub fn editable(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data_mut(|data| data.remove_temp::<Editable>(id))
        .unwrap_or_else(|| Editable {
            rows: vec![Person::editable(0), Person::editable(1)],
            next: 2,
        });
    if ui.add(Button::primary("Add a row")).clicked() {
        state.rows.push(Person::editable(state.next));
        state.next += 1;
    }
    ui.add_space(12.0);
    let width = ui.available_width().min(724.0);
    let columns = [
        column("name", width * 0.30, |ui, row| text(ui, &row.name)),
        column("age", width * 0.117, |ui, row| {
            text(ui, row.age.to_string())
        }),
        column("address", width * 0.383, |ui, row| text(ui, &row.address)),
        column("operation", width * 0.199, |_, _| {}),
    ];
    let mut edit = None;
    let mut delete = None;
    table(id.with("grid"), &state.rows, &columns)
        .show_with(
            ui,
            &mut TableState::default(),
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Paged(TablePresentation {
                    bordered: true,
                    render_cell: Some(&mut |ui, column_index, row| match column_index {
                        0 => {
                            let label = format!("Edit {}", row.key);
                            let cell_id = ui.make_persistent_id("editable name");
                            let top = ui.next_widget_position();
                            let hit = egui::Rect::from_min_size(
                                top - egui::vec2(16.0, 16.0),
                                egui::vec2(width, 64.0),
                            );
                            if let Some(text) = table_editable_text(
                                ui,
                                cell_id,
                                &label,
                                &row.name,
                                (columns[0].width.unwrap_or(0.0) - 32.0).max(56.0),
                                ui.rect_contains_pointer(hit),
                                |text| text.is_empty().then(|| "name is required.".to_owned()),
                            ) {
                                edit = Some((row.key, text));
                            }
                            true
                        }
                        3 => {
                            let trigger = ui
                                .add(
                                    Button::new("Delete")
                                        .color(ButtonColor::Primary)
                                        .variant(ButtonVariant::Link),
                                )
                                .accessible_name(format!("Delete {}", row.key));
                            let action = popconfirm_on(
                                ui,
                                &trigger,
                                "Sure to delete?",
                                PopconfirmOptions::default(),
                                PopupOptions {
                                    trigger: PopupTrigger::Click,
                                    ..Default::default()
                                },
                                PopupBehavior::default(),
                                None,
                            );
                            if action == Some(PopconfirmAction::Confirm) {
                                delete = Some(row.key);
                            }
                            true
                        }
                        _ => false,
                    }),
                    ..Default::default()
                }),
            },
        )
        .row_move;
    if let Some((key, name)) = edit
        && let Some(row) = state.rows.iter_mut().find(|row| row.key == key)
    {
        row.name = name;
        ui.request_repaint();
    }
    if let Some(key) = delete {
        state.rows.retain(|row| row.key != key);
        ui.request_repaint();
    }
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Render the vertical drag example. Example: dragging John Brown over Joe Black moves John below Joe.
pub fn sortable(ui: &mut Ui, id: Id) {
    sortable_with_handle(ui, id, false);
}

/// Reorder only by the holder icon. Example: dragging the name leaves its row in place.
pub fn sortable_handle(ui: &mut Ui, id: Id) {
    sortable_with_handle(ui, id, true);
}

/// Draw the sortable table with the selected activation region.
fn sortable_with_handle(ui: &mut Ui, id: Id, handle: bool) {
    let mut rows = ui
        .data_mut(|data| data.remove_temp::<Vec<Person>>(id))
        .unwrap_or_else(|| {
            [
                (
                    1,
                    "John Brown",
                    32,
                    if handle {
                        "Long text Long".into()
                    } else {
                        "Long text ".repeat(36).trim_end().to_owned()
                    },
                ),
                (2, "Jim Green", 42, "London No. 1 Lake Park".to_owned()),
                (3, "Joe Black", 32, "Sidney No. 1 Lake Park".to_owned()),
            ]
            .into_iter()
            .map(|(key, name, age, address)| Person {
                key,
                name: name.to_owned(),
                age,
                address,
            })
            .collect()
        });
    let width = ui.available_width().min(724.0);
    let width = if handle { width - 80.0 } else { width };
    let mut columns = vec![
        column("Name", width * 0.11, |ui, row| text(ui, &row.name)),
        column("Age", width * 0.081, |ui, row| {
            text(ui, row.age.to_string())
        }),
        column("Address", width * 0.808, |ui, row| text(ui, &row.address)),
    ];
    if handle {
        columns.insert(0, column("", 80.0, |_, _| {}));
        columns[1].width = Some(145.0);
        columns[2].width = Some(85.0);
        columns[3].width = Some((width - 230.0).max(120.0));
    }
    let moved = table(id.with("grid"), &rows, &columns)
        .show_with(
            ui,
            &mut TableState::default(),
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Paged(TablePresentation {
                    drag_rows: true,
                    drag_handle_column: handle.then_some(0),
                    render_cell: Some(&mut |ui, index, row| {
                        if handle {
                            return false;
                        }
                        if index == 1 {
                            return false;
                        }
                        ui.set_max_width(columns[index].width.unwrap_or(0.0) - 32.0);
                        if index == 0 {
                            text(ui, &row.name);
                        } else {
                            text(ui, &row.address);
                        }
                        true
                    }),
                    ..Default::default()
                }),
            },
        )
        .row_move;
    if let Some(moved) = moved
        && let Some(source) = rows.iter().position(|row| row.key == moved.source)
        && let Some(target) = rows.iter().position(|row| row.key == moved.target)
    {
        let row = rows.remove(source);
        rows.insert(target, row);
        ui.request_repaint();
    }
    ui.data_mut(|data| data.insert_temp(id, rows));
}

/// Define one example column. Example: `column("Name", 150.0, draw_name)`.
fn column(title: &str, width: f32, cell: fn(&mut Ui, &Person)) -> TableColumn<'_, Person> {
    TableColumn {
        title,
        width: Some(width),
        cell,
        sort: None,
        sort_priority: None,
        filter: None,
    }
}

/// Draw the example's cell using the crate's body typography.
fn text(ui: &mut Ui, text: impl AsRef<str>) {
    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
        typography(ui, TextKind::Body, text)
    });
}

/// Assemble a table for one immutable snapshot of the example's records.
fn table<'a>(
    id: Id,
    rows: &'a [Person],
    columns: &'a [TableColumn<'a, Person>],
) -> Table<'a, Person, usize> {
    Table {
        id,
        rows,
        columns,
        row_key: |row| row.key,
        row_label: |row| row.name.clone(),
        selectable: false,
        page_size: None,
    }
}

/// Show a child table in a record detail. Example: expanding Project 0 shows Upgrade 0.1.
pub fn nested(ui: &mut Ui, id: Id) {
    let mut expanded = ui
        .data_mut(|data| data.remove_temp::<std::collections::BTreeSet<usize>>(id))
        .unwrap_or_else(|| [0].into());
    let rows = [0, 1];
    let columns = [TableColumn {
        title: "Project",
        width: Some(240.0),
        cell: |ui, row: &usize| text(ui, format!("Project {row}")),
        sort: None,
        sort_priority: None,
        filter: None,
    }];
    Table {
        id: id.with("parent"),
        rows: &rows,
        columns: &columns,
        row_key: |row| *row,
        row_label: |row| format!("Project {row}"),
        selectable: false,
        page_size: None,
    }
    .show_with(
        ui,
        &mut TableState::default(),
        TableOptions {
            selection: TableSelection::default(),
            body: TableBody::Expandable {
                expanded: &mut expanded,
                expansion: TableExpansion::new(&|ui, parent: &usize| {
                    let mut state = ui
                        .data_mut(|data| {
                            data.remove_temp::<TableState<usize>>(id.with(("child sort", parent)))
                        })
                        .unwrap_or_default();
                    let children = [parent * 10 + 1, parent * 10 + 2];
                    let columns = [TableColumn {
                        title: "Upgrade",
                        width: Some(200.0),
                        cell: |ui, row: &usize| {
                            text(ui, format!("Upgrade {}.{}", row / 10, row % 10))
                        },
                        sort: Some(usize::cmp),
                        sort_priority: None,
                        filter: None,
                    }];
                    Table {
                        id: id.with(("child table", parent)),
                        rows: &children,
                        columns: &columns,
                        row_key: |row| *row,
                        row_label: |row| format!("Upgrade {}.{}", row / 10, row % 10),
                        selectable: false,
                        page_size: None,
                    }
                    .show(ui, &mut state);
                    ui.data_mut(|data| data.insert_temp(id.with(("child sort", parent)), state));
                }),
                behavior: Default::default(),
            },
        },
    )
    .expansion_changed;
    ui.data_mut(|data| data.insert_temp(id, expanded));
}

/// Show the documented nested status tables at all three parent densities.
pub fn nested_production(ui: &mut Ui, id: Id) {
    for (index, row_height) in [55.0, 47.0, 39.0].into_iter().enumerate() {
        let table_id = id.with(index);
        let mut initial = std::collections::BTreeSet::from([0]);
        let mut expanded = ui
            .data_mut(|data| data.remove_temp(table_id))
            .unwrap_or_else(|| std::mem::take(&mut initial));
        let width = ui.available_width() - 50.0;
        let columns = [
            ("Name", 0.11, "Screen"),
            ("Platform", 0.12, "iOS"),
            ("Version", 0.16, "10.3.4.5654"),
            ("Upgraded", 0.14, "500"),
            ("Creator", 0.12, "Jack"),
            ("Date", 0.22, "2014-12-24 23:12:00"),
            ("Action", 0.13, "Publish"),
        ]
        .map(|(title, fraction, value)| TableColumn {
            title,
            width: Some(width * fraction),
            cell: match value {
                "Screen" => |ui, _| text(ui, "Screen"),
                "iOS" => |ui, _| text(ui, "iOS"),
                "10.3.4.5654" => |ui, _| text(ui, "10.3.4.5654"),
                "500" => |ui, _| text(ui, "500"),
                "Jack" => |ui, _| text(ui, "Jack"),
                "Publish" => |ui, _| nested_link(ui, "Publish"),
                _ => |ui, _| text(ui, "2014-12-24 23:12:00"),
            },
            sort: None,
            sort_priority: None,
            filter: None,
        });
        let detail_height = 235.0;
        Table {
            id: table_id.with("parent"),
            rows: &[0, 1, 2],
            columns: &columns,
            row_key: |row: &usize| *row,
            row_label: |row| format!("Screen {row}"),
            selectable: false,
            page_size: None,
        }
        .show_with(
            ui,
            &mut TableState::default(),
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Virtual {
                    viewport: &TableViewport {
                        height: row_height * 3.0 + detail_height * expanded.len() as f32,
                        row_height,
                        pins: &[],
                        row_numbers: false,
                        span: None,
                        max_row_span: 1,
                        scroll_to_row: None,
                    },
                    features: TableViewportFeatures {
                        cell_padding: (index > 0).then_some(8.0),
                        expansion: Some(TableViewportExpansion {
                            expanded: &mut expanded,
                            detail_height,
                            options: TableExpansion::new(&|ui, row| {
                                production_detail(ui, table_id.with(row))
                            }),
                        }),
                        pagination: Some(egui_antd::TablePaginationPlacement {
                            top: None,
                            bottom: Some(egui::Align::Max),
                        }),
                        ..Default::default()
                    },
                    tree: None,
                },
            },
        )
        .viewport;
        ui.data_mut(|data| data.insert_temp(table_id, expanded));
    }
}

/// Draw native Ant text actions with no external destination. Example: Publish opens no URL.
fn nested_link(ui: &mut Ui, label: &str) {
    ui.add(
        Button::new(label)
            .color(ButtonColor::Primary)
            .variant(ButtonVariant::Link)
            .style(egui_antd::ButtonStyle {
                padding_x: Some(0.0),
                padding_y: Some(1.0),
                ..Default::default()
            }),
    );
}

/// Render an expanded Screen's child table and its More menu per record.
fn production_detail(ui: &mut Ui, id: Id) {
    let width = ui.available_width() - 2.0;
    let columns = [
        (
            "Date",
            0.24,
            (|ui: &mut Ui, _: &usize| text(ui, "2014-12-24 23:12:00")) as fn(&mut Ui, &usize),
        ),
        ("Name", 0.25, |ui, _| text(ui, "This is production name")),
        ("Status", 0.13, |ui, _| {
            badge_with(
                ui,
                "Finished",
                BadgeContent::Status(BadgeStatus::Success),
                BadgeOptions::default(),
            );
        }),
        ("Upgrade Status", 0.17, |ui, _| text(ui, "Upgraded: 56")),
        ("Action", 0.21, |ui, row| {
            ui.horizontal(|ui| {
                nested_link(ui, "Pause");
                nested_link(ui, "Stop");
                let mut button = Button::new("More")
                    .color(ButtonColor::Primary)
                    .variant(ButtonVariant::Link)
                    .style(egui_antd::ButtonStyle {
                        padding_x: Some(0.0),
                        padding_y: Some(1.0),
                        ..Default::default()
                    });
                if let Some(icon) = OfficialIcon::find("down", IconStyle::Outlined) {
                    button = button.icon(icon, IconPlacement::End);
                }
                let trigger = ui
                    .add(button)
                    .accessible_name(format!("More actions for row {row}"));
                dropdown_menu(
                    ui,
                    &trigger,
                    &[
                        MenuEntry::item("1", "Action 1"),
                        MenuEntry::item("2", "Action 2"),
                    ],
                    DropdownMenuOptions::default(),
                );
            });
        }),
    ]
    .map(|(title, fraction, cell)| TableColumn {
        title,
        width: Some(width * fraction),
        cell,
        sort: None,
        sort_priority: None,
        filter: None,
    });
    Table {
        id,
        rows: &[0, 1, 2],
        columns: &columns,
        row_key: |row: &usize| *row,
        row_label: |row| format!("Production {row}"),
        selectable: false,
        page_size: None,
    }
    .show_with(
        ui,
        &mut TableState::default(),
        TableOptions {
            selection: TableSelection::default(),
            body: TableBody::Paged(TablePresentation {
                row_dividers: true,
                ..Default::default()
            }),
        },
    )
    .row_move;
}
