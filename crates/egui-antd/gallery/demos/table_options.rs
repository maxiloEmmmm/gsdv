use std::collections::BTreeSet;

use egui::{Align, Color32, Id, Layout, Ui};
use egui_antd::{
    Button, ButtonColor, ButtonVariant, IconPlacement, IconStyle, Input, OfficialIcon,
    PaginationOptions, PaginationState, PresetColor, RadioButtonItem, RadioGroupOptions, Table,
    TableBody, TableColumn, TableExpansion, TableFilter, TableFilterAction, TableFilterPanel,
    TableHeaderGroup, TableOptions, TablePaginationPlacement, TablePresentation, TableSelection,
    TableSpan, TableState, TableTree, TableUtilityColumns, TableViewport, TableViewportExpansion,
    TableViewportFeatures, TagOptions, TagPresentation, TagVariant, TextKind, checkbox, divider,
    pagination_with, radio_group, switch, table_cell_ellipsis, table_header_ellipsis,
    tag_presented, typography,
};

/// Shared records for the table presentation examples.
#[derive(Clone, Copy)]
struct Person {
    /// Stable row identity.
    key: usize,
    /// Human-readable name.
    name: &'static str,
    /// Age in years.
    age: &'static str,
    /// Street address.
    address: &'static str,
    /// Currency amount rendered in the bordered table.
    cash: &'static str,
    /// Visible tag labels.
    tags: &'static [&'static str],
    /// Details rendered below an expanded row.
    details: &'static str,
}

/// Construct the sample order used by the pagination and bordered fixtures.
const PEOPLE: [Person; 3] = [
    Person {
        key: 1,
        name: "John Brown",
        age: "32",
        address: "New York No. 1 Lake Park",
        cash: "¥300,000.00",
        tags: &["NICE", "DEVELOPER"],
        details: "My name is John Brown, I am 32 years old, living in New York.",
    },
    Person {
        key: 2,
        name: "Jim Green",
        age: "42",
        address: "London No. 1 Lake Park",
        cash: "¥1,256,000.00",
        tags: &["KAWAII"],
        details: "My name is Jim Green, I am 42 years old, living in London.",
    },
    Person {
        key: 4,
        name: "Joe Black",
        age: "32",
        address: "Sydney No. 1 Lake Park",
        cash: "¥120,000.00",
        tags: &["COOL", "TEACHER"],
        details: "My name is Joe Black, I am 32 years old, living in Sydney.",
    },
];

/// Map a titled column to the displayed record fields.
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

/// Construct an ordinary table with a stable row-ID callback.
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
        row_label: |row| row.name.to_owned(),
        selectable: false,
        page_size: None,
    }
}

/// Draw the name as a restrained link action.
fn name_link(ui: &mut Ui, row: &Person) {
    link(ui, row.name);
}

/// Draw the age as a number without controls.
fn age(ui: &mut Ui, row: &Person) {
    typography(ui, TextKind::Body, row.age);
}

/// Draw the location as an ordinary table cell.
fn address(ui: &mut Ui, row: &Person) {
    typography(ui, TextKind::Body, row.address);
}

/// Draw a small link-styled action with zero horizontal padding.
fn link(ui: &mut Ui, message: &str) -> bool {
    ui.add(
        Button::new(message)
            .color(ButtonColor::Primary)
            .variant(ButtonVariant::Link)
            .style(egui_antd::ButtonStyle {
                padding_x: Some(0.0),
                padding_y: Some(1.0),
                ..Default::default()
            }),
    )
    .clicked()
}

/// Render a pair of colored tags. Example: DEVELOPER uses Ant Geekblue.
fn tags(ui: &mut Ui, row: &Person) {
    ui.horizontal(|ui| {
        for &name in row.tags {
            let preset = match name {
                "KAWAII" => PresetColor::Volcano,
                "DEVELOPER" | "TEACHER" => PresetColor::Geekblue,
                _ => PresetColor::Green,
            };
            tag_presented(
                ui,
                name,
                TagOptions {
                    variant: TagVariant::Filled,
                    ..Default::default()
                },
                TagPresentation {
                    preset: Some(preset),
                    ..Default::default()
                },
            );
        }
    });
}

/// Right-align a single-page control below a static data set. Example: `‹ 1 ›`.
fn single_page(ui: &mut Ui, id: Id) {
    ui.add_space(12.0);
    pagination_with(
        ui,
        id.with("pager"),
        1,
        &mut PaginationState::default(),
        PaginationOptions {
            align: Align::Max,
            ..Default::default()
        },
    );
}

/// Group First Name and Last Name under Name, with wrapped tags at narrow widths.
pub fn grouped_names(ui: &mut Ui, id: Id) {
    let width = ui.available_width();
    let columns = [
        column("First Name", width * 0.135, |ui, row| {
            typography(ui, TextKind::Body, row.name.split(' ').next().unwrap_or(""));
        }),
        column("Last Name", width * 0.13, |ui, row| {
            typography(
                ui,
                TextKind::Body,
                row.name.rsplit(' ').next().unwrap_or(""),
            );
        }),
        column("Age", width * 0.09, age),
        column("Address", width * 0.24, address),
        column("Tags", width * 0.16, tags),
        column("Action", width * 0.24, |ui, row| {
            ui.horizontal(|ui| {
                link(
                    ui,
                    &format!("Invite {}", row.name.rsplit(' ').next().unwrap_or("")),
                );
                link(ui, "Delete");
            });
        }),
    ];
    table(id, &PEOPLE, &columns).show_with(
        ui,
        &mut TableState::default(),
        TableOptions {
            selection: TableSelection::default(),
            body: TableBody::Paged(TablePresentation {
                headers: &[TableHeaderGroup {
                    title: "Name",
                    columns: 0..2,
                    children: &[],
                }],
                summary: None,
                ..Default::default()
            }),
        },
    );
    single_page(ui, id);
}

/// Truncate each repeated address independently according to its column width.
pub fn ellipsis(ui: &mut Ui, id: Id) {
    /// Draw an address using the cell's measured inner width. Example: `New York No. 1…`.
    fn abbreviated(ui: &mut Ui, row: &Person) {
        table_cell_ellipsis(ui, row.address, ui.min_rect().width(), true);
    }
    let rows = [
        Person {
            address: "New York No. 1 Lake Park, New York No. 1 Lake Park",
            ..PEOPLE[0]
        },
        Person {
            address: "London No. 2 Lake Park, London No. 2 Lake Park",
            ..PEOPLE[1]
        },
        Person {
            address: "Sydney No. 1 Lake Park, Sydney No. 1 Lake Park",
            ..PEOPLE[2]
        },
    ];
    let width = ((ui.available_width() - 232.0) / 4.0).max(45.0);
    let columns = [
        column("Name", 150.0, name_link),
        column("Age", 80.0, age),
        column("Address", width, abbreviated),
        column("Long Column Long Column Long Column", width, abbreviated),
        column("Long Column Long Column", width, abbreviated),
        column("Long Column", width, abbreviated),
    ];
    table(id, &rows, &columns)
        .show_with(
            ui,
            &mut TableState::default(),
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Paged(TablePresentation {
                    row_dividers: true,
                    render_header: Some(|ui, label| {
                        table_header_ellipsis(ui, label, ui.min_rect().width());
                    }),
                    ..Default::default()
                }),
            },
        )
        .row_move;
    single_page(ui, id);
}

/// A row in the family table.
struct FamilyMember {
    /// Stable key used for expansion and selection.
    key: usize,
    /// Display name.
    name: &'static str,
    /// Age in years.
    age: usize,
    /// Street address.
    address: &'static str,
    /// Nested family members.
    children: &'static [Self],
}

impl FamilyMember {
    /// Carry a family row and its children. Example: Joe Black has an empty child list.
    const fn new(
        key: usize,
        name: &'static str,
        age: usize,
        address: &'static str,
        children: &'static [Self],
    ) -> Self {
        Self {
            key,
            name,
            age,
            address,
            children,
        }
    }
}

/// Toggle linked family selection. Example: checking John Brown sr. also checks his grandchild.
pub fn family_tree(ui: &mut Ui, id: Id) {
    const ROWS: &[FamilyMember] = &[
        FamilyMember::new(
            1,
            "John Brown sr.",
            60,
            "New York No. 1 Lake Park",
            &[
                FamilyMember::new(11, "John Brown", 42, "New York No. 2 Lake Park", &[]),
                FamilyMember::new(
                    12,
                    "John Brown jr.",
                    30,
                    "New York No. 3 Lake Park",
                    &[FamilyMember::new(
                        121,
                        "Jimmy Brown",
                        16,
                        "New York No. 3 Lake Park",
                        &[],
                    )],
                ),
                FamilyMember::new(
                    13,
                    "Jim Green sr.",
                    72,
                    "London No. 1 Lake Park",
                    &[FamilyMember::new(
                        131,
                        "Jim Green",
                        42,
                        "London No. 2 Lake Park",
                        &[
                            FamilyMember::new(
                                1311,
                                "Jim Green jr.",
                                25,
                                "London No. 3 Lake Park",
                                &[],
                            ),
                            FamilyMember::new(
                                1312,
                                "Jimmy Green sr.",
                                18,
                                "London No. 4 Lake Park",
                                &[],
                            ),
                        ],
                    )],
                ),
            ],
        ),
        FamilyMember::new(2, "Joe Black", 32, "Sydney No. 1 Lake Park", &[]),
    ];
    let (mut strictly, mut state, mut expanded) = ui
        .data(|data| data.get_temp::<(bool, TableState<usize>, BTreeSet<usize>)>(id))
        .unwrap_or_default();
    ui.horizontal(|ui| {
        typography(ui, TextKind::Body, "CheckStrictly:");
        switch(ui, "", &mut strictly).accessible_name("CheckStrictly");
    });
    ui.add_space(12.0);
    let width = ui.available_width() - 50.0;
    let columns = [
        (
            "Name",
            0.58,
            (|ui: &mut Ui, row: &FamilyMember| {
                typography(ui, TextKind::Body, row.name);
            }) as fn(&mut Ui, &FamilyMember),
        ),
        ("Age", 0.12, |ui: &mut Ui, row: &FamilyMember| {
            typography(ui, TextKind::Body, row.age.to_string());
        }),
        ("Address", 0.30, |ui: &mut Ui, row: &FamilyMember| {
            typography(ui, TextKind::Body, row.address);
        }),
    ]
    .map(|(title, ratio, cell)| TableColumn {
        title,
        width: Some(width * ratio),
        cell,
        sort: None,
        sort_priority: None,
        filter: None,
    });
    let table = Table {
        id: id.with("tree table"),
        rows: ROWS,
        columns: &columns,
        row_key: |row| row.key,
        row_label: |row| row.name.to_owned(),
        selectable: true,
        page_size: None,
    };
    let selection = TableSelection::default();
    let tree = TableTree {
        children: |row: &FamilyMember| row.children,
        expanded: &mut expanded,
        column: 0,
        indent: 15.0,
        linked: !strictly,
    };
    table.show_with(
        ui,
        &mut state,
        TableOptions {
            selection,
            body: TableBody::Tree(tree),
        },
    );
    single_page(ui, id);
    ui.data_mut(|data| data.insert_temp(id, (strictly, state, expanded)));
}

/// Control top and bottom pager placement independently.
pub fn pagers(ui: &mut Ui, id: Id) {
    let (mut top, mut bottom, mut state) = ui
        .data(|data| data.get_temp::<(usize, usize, TableState<usize>)>(id))
        .unwrap_or((0, 2, TableState::default()));
    for (label, choices, selected) in [
        (
            "Top pager",
            ["topStart", "topCenter", "topEnd", "none"],
            &mut top,
        ),
        (
            "Bottom pager",
            ["bottomStart", "bottomCenter", "bottomEnd", "none"],
            &mut bottom,
        ),
    ] {
        radio_group(
            ui,
            id.with(label),
            label,
            &choices.map(RadioButtonItem::new),
            selected,
            RadioGroupOptions::default(),
        );
        ui.add_space(6.0);
    }
    let position = [
        Some(Align::Min),
        Some(Align::Center),
        Some(Align::Max),
        None,
    ];
    let width = ui.available_width().max(680.0);
    let columns = [
        column("Name", width * 0.15, name_link),
        column("Age", width * 0.08, age),
        column("Address", width * 0.27, address),
        column("Tags", width * 0.20, tags),
        column("Action", width * 0.27, |ui, row| {
            ui.horizontal(|ui| {
                link(ui, &format!("Invite {}", row.name));
                link(ui, "Delete");
            });
        }),
    ];
    table(id.with("table"), &PEOPLE, &columns)
        .show_with(
            ui,
            &mut state,
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Paged(TablePresentation {
                    row_dividers: true,
                    pagination: Some(TablePaginationPlacement {
                        top: position[top],
                        bottom: position[bottom],
                    }),
                    ..Default::default()
                }),
            },
        )
        .row_move;
    ui.data_mut(|data| data.insert_temp(id, (top, bottom, state)));
}

/// Toggle any of eight columns while leaving data-column identity intact.
pub fn hidden(ui: &mut Ui, id: Id) {
    let labels = [
        "Column 1", "Column 2", "Column 3", "Column 4", "Column 5", "Column 6", "Column 7",
        "Column 8",
    ];
    let (mut visible, mut state) = ui
        .data(|data| data.get_temp::<([bool; 8], TableState<usize>)>(id))
        .unwrap_or(([true; 8], TableState::default()));
    divider(ui, Some("Columns displayed"));
    ui.horizontal_wrapped(|ui| {
        for (index, title) in labels.iter().enumerate() {
            checkbox(ui, title, &mut visible[index]);
        }
    });
    ui.add_space(18.0);
    let width = (ui.available_width()
        / visible.iter().filter(|&&value| value).count().max(1) as f32)
        .floor()
        .max(117.0);
    let columns = labels.map(|title| column(title, width, address));
    let rows = [
        Person {
            address: "New York Park",
            ..PEOPLE[0]
        },
        Person {
            address: "London Park",
            ..PEOPLE[1]
        },
    ];
    table(id.with("table"), &rows, &columns)
        .show_with(
            ui,
            &mut state,
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Paged(TablePresentation {
                    visible_columns: &visible,
                    row_dividers: true,
                    pagination: Some(TablePaginationPlacement {
                        bottom: Some(Align::Max),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
            },
        )
        .row_move;
    ui.data_mut(|data| data.insert_temp(id, (visible, state)));
}

/// A bordered table with right-aligned cash values and title and footer bands.
pub fn bordered(ui: &mut Ui, id: Id) {
    let width = ui.available_width();
    let columns = [
        column("Name", width * 0.25, name_link),
        column("Cash Assets", width * 0.25, |_, _| {}),
        column("Address", width * 0.49, address),
    ];
    table(id, &PEOPLE, &columns)
        .show_with(
            ui,
            &mut TableState::default(),
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Paged(TablePresentation {
                    bordered: true,
                    title: Some(|ui| {
                        typography(ui, TextKind::Body, "Header");
                    }),
                    footer: Some(|ui| {
                        typography(ui, TextKind::Body, "Footer");
                    }),
                    column_align_overrides: &[None, Some(Align::Max), None],
                    render_cell: Some(&mut |ui, index, row| {
                        if index != 1 {
                            return false;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            typography(ui, TextKind::Body, row.cash);
                        });
                        true
                    }),
                    pagination: Some(TablePaginationPlacement {
                        bottom: Some(Align::Max),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
            },
        )
        .row_move;
}

/// Expand and collapse every eligible detail in one operation.
pub fn expand_all(ui: &mut Ui, id: Id) {
    let mut expanded = ui
        .data(|data| data.get_temp::<BTreeSet<usize>>(id))
        .unwrap_or_default();
    let rows = [
        Person { ..PEOPLE[0] },
        Person { ..PEOPLE[1] },
        Person {
            key: 3,
            name: "Not Expandable",
            age: "29",
            address: "Jiangsu No. 1 Lake Park",
            cash: "",
            tags: &[],
            details: "This row is not expandable.",
        },
        Person { ..PEOPLE[2] },
    ];
    let width = ui.available_width() - 48.0;
    let columns = [
        column("Name", width * 0.26, |ui, row| {
            typography(ui, TextKind::Body, row.name);
        }),
        column("Age", width * 0.13, age),
        column("Address", width * 0.60, address),
    ];
    table(id.with("table"), &rows, &columns)
        .show_with(
            ui,
            &mut TableState::default(),
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Expandable {
                    expanded: &mut expanded,
                    expansion: TableExpansion {
                        render: &|ui, row| {
                            typography(ui, TextKind::Body, row.details);
                        },
                        row_expandable: Some(|row| row.key != 3),
                        show_expand_all: true,
                        column_width: None,
                    },
                    behavior: Default::default(),
                },
            },
        )
        .expansion_changed;
    single_page(ui, id);
    ui.data_mut(|data| data.insert_temp(id, expanded));
}

/// Put Name, expansion, Age, selection and Address in distinct positions.
pub fn ordered_utilities(ui: &mut Ui, id: Id) {
    let (mut state, mut expanded) = ui
        .data(|data| data.get_temp::<(TableState<usize>, BTreeSet<usize>)>(id))
        .unwrap_or_default();
    let rows = [
        Person {
            details: "My name is John Brown, I am 32 years old, living in New York No. 1 Lake Park.",
            ..PEOPLE[0]
        },
        Person {
            details: "My name is Jim Green, I am 42 years old, living in London No. 1 Lake Park.",
            ..PEOPLE[1]
        },
        Person {
            key: 3,
            name: "Not Expandable",
            age: "29",
            address: "Jiangsu No. 1 Lake Park",
            cash: "",
            tags: &[],
            details: "This not expandable",
        },
        Person {
            details: "My name is Joe Black, I am 32 years old, living in Sydney No. 1 Lake Park.",
            ..PEOPLE[2]
        },
    ];
    let width = (ui.available_width() - 100.0).max(300.0);
    let columns = [
        column("Name", width * 0.32, |ui, row| {
            typography(ui, TextKind::Body, row.name);
        }),
        column("Age", width * 0.15, age),
        column("Address", width * 0.53, address),
    ];
    Table {
        selectable: true,
        ..table(id, &rows, &columns)
    }
    .show_with(
        ui,
        &mut state,
        TableOptions {
            selection: TableSelection::default(),
            body: TableBody::Virtual {
                viewport: &TableViewport {
                    height: 55.0 * (rows.len() + expanded.len()) as f32,
                    row_height: 55.0,
                    pins: &[],
                    row_numbers: false,
                    span: None,
                    max_row_span: 1,
                    scroll_to_row: None,
                },
                features: TableViewportFeatures {
                    utility_columns: TableUtilityColumns {
                        expand_before: Some(1),
                        select_before: Some(2),
                    },
                    expansion: Some(TableViewportExpansion {
                        expanded: &mut expanded,
                        options: TableExpansion::new(&|ui, row: &Person| {
                            typography(ui, TextKind::Body, row.details);
                        }),
                        detail_height: 55.0,
                    }),
                    pagination: Some(TablePaginationPlacement {
                        top: None,
                        bottom: Some(Align::Max),
                    }),
                    ..Default::default()
                },
                tree: None,
            },
        },
    )
    .viewport;
    ui.data_mut(|data| data.insert_temp(id, (state, expanded)));
}

/// Contact information used by the merged-table example.
struct Contact {
    /// Identity assigned to the row header.
    key: usize,
    /// Contact's name and address.
    person: Person,
    /// Displayed home telephone.
    telephone: &'static str,
    /// Displayed mobile telephone.
    mobile: &'static str,
}

/// Merge the Jim Green row and share the last two home telephone cells.
fn contact_span(_: &Contact, index: usize, column: usize) -> TableSpan {
    match (index, column) {
        (1, 1) => TableSpan {
            rows: 1,
            columns: 5,
        },
        (1, 2..=5) => TableSpan {
            rows: 1,
            columns: 0,
        },
        (3, 3) => TableSpan {
            rows: 2,
            columns: 1,
        },
        (4, 3) => TableSpan {
            rows: 0,
            columns: 1,
        },
        _ => TableSpan::default(),
    }
}

/// Draw a shared telephone heading and merged cells across records and columns.
pub fn merged_contacts(ui: &mut Ui, id: Id) {
    let rows = [
        (PEOPLE[0], "0571-22098909", "18889898989"),
        (PEOPLE[1], "0571-22098333", "18889898888"),
        (PEOPLE[2], "0575-22098909", "18900010002"),
        (
            Person {
                name: "Jim Red",
                age: "18",
                address: "London No. 2 Lake Park",
                ..PEOPLE[1]
            },
            "0575-22098909",
            "18900010002",
        ),
        (
            Person {
                name: "Jake White",
                age: "18",
                address: "Dublin No. 2 Lake Park",
                ..PEOPLE[1]
            },
            "0575-22098909",
            "18900010002",
        ),
    ];
    let rows = rows
        .into_iter()
        .enumerate()
        .map(|(index, (person, telephone, mobile))| Contact {
            key: index + 1,
            person,
            telephone,
            mobile,
        })
        .collect::<Vec<_>>();
    let width = (ui.available_width() - 2.0).max(680.0);
    let columns = [
        (
            "RowHead",
            0.12,
            (|ui: &mut Ui, row: &Contact| {
                let label = row.key.to_string();
                let response = typography(ui, TextKind::Body, &label);
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::RowHeader, ui.is_enabled(), &label)
                });
            }) as fn(&mut Ui, &Contact),
        ),
        ("Name", 0.16, |ui: &mut Ui, row: &Contact| {
            name_link(ui, &row.person)
        }),
        ("Age", 0.09, |ui: &mut Ui, row: &Contact| {
            age(ui, &row.person)
        }),
        ("Home phone", 0.19, |ui: &mut Ui, row: &Contact| {
            typography(ui, TextKind::Body, row.telephone);
        }),
        ("Phone", 0.16, |ui: &mut Ui, row: &Contact| {
            typography(ui, TextKind::Body, row.mobile);
        }),
        ("Address", 0.28, |ui: &mut Ui, row: &Contact| {
            address(ui, &row.person)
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
        rows: &rows,
        columns: &columns,
        row_key: |row| row.key,
        row_label: |row| row.person.name.to_owned(),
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
                    height: 275.0,
                    row_height: 55.0,
                    pins: &[],
                    row_numbers: false,
                    span: Some(contact_span),
                    max_row_span: 2,
                    scroll_to_row: None,
                },
                features: TableViewportFeatures {
                    bordered: true,
                    header_spans: &[1, 1, 1, 2, 0, 1],
                    pagination: Some(TablePaginationPlacement {
                        top: None,
                        bottom: Some(Align::Max),
                    }),
                    ..Default::default()
                },
                tree: None,
            },
        },
    )
    .viewport;
}

/// Draw a literal substring filter and highlight the last applied search column.
pub fn text_filter(ui: &mut Ui, id: Id) {
    let (mut state, mut highlighted) = ui
        .data(|data| data.get_temp::<(TableState<usize>, Option<usize>)>(id))
        .unwrap_or_default();
    let applied = state.filters.clone();
    let width = ui.available_width();
    let rows = [
        Person { ..PEOPLE[0] },
        Person {
            key: 2,
            name: "Joe Black",
            age: "42",
            address: "London No. 1 Lake Park",
            ..PEOPLE[1]
        },
        Person {
            key: 3,
            name: "Jim Green",
            ..PEOPLE[2]
        },
        Person {
            key: 4,
            name: "Jim Red",
            address: "London No. 2 Lake Park",
            ..PEOPLE[2]
        },
    ];
    let columns = [
        TableColumn {
            filter: Some(text_filter_option(
                |ui, keys, query| filter_panel(ui, keys, query, "Search name"),
                |row, value| row.name.to_lowercase().contains(&value.to_lowercase()),
            )),
            ..column("Name", width * 0.30, |_, _| {})
        },
        TableColumn {
            filter: Some(text_filter_option(
                |ui, keys, query| filter_panel(ui, keys, query, "Search age"),
                |row, value| row.age.contains(value),
            )),
            ..column("Age", width * 0.20, age)
        },
        TableColumn {
            sort: Some(|left, right| left.address.len().cmp(&right.address.len())),
            filter: Some(text_filter_option(
                |ui, keys, query| filter_panel(ui, keys, query, "Search address"),
                |row, value| row.address.to_lowercase().contains(&value.to_lowercase()),
            )),
            ..column("Address", width * 0.495, address)
        },
    ];
    table(id.with("table"), &rows, &columns)
        .show_with(
            ui,
            &mut state,
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Paged(TablePresentation {
                    row_dividers: true,
                    render_cell: Some(&mut |ui, index, row| {
                        let value = match index {
                            0 => row.name,
                            1 => row.age,
                            _ => row.address,
                        };
                        let query = highlighted
                            .filter(|&column| column == index)
                            .and_then(|column| applied.get(&column))
                            .and_then(|keys| keys.first());
                        if let Some(query) = query {
                            highlight(ui, value, query);
                        } else {
                            typography(ui, TextKind::Body, value);
                        }
                        true
                    }),
                    pagination: Some(TablePaginationPlacement {
                        bottom: Some(Align::Max),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
            },
        )
        .row_move;
    if let Some(index) =
        (0..columns.len()).find(|index| applied.get(index) != state.filters.get(index))
    {
        highlighted = state.filters.contains_key(&index).then_some(index);
    }
    ui.data_mut(|data| data.insert_temp(id, (state, highlighted)));
}

/// Construct a column filter that applies only through the custom controls.
fn text_filter_option(
    panel: fn(&mut Ui, &mut BTreeSet<String>, &mut String) -> TableFilterAction,
    matches: fn(&Person, &str) -> bool,
) -> TableFilter<'static, Person> {
    TableFilter {
        options: &[],
        panel: OfficialIcon::find("search", IconStyle::Outlined).map_or(
            TableFilterPanel::Custom(panel),
            |icon| TableFilterPanel::CustomWithIcon {
                render: panel,
                icon,
            },
        ),
        multiple: false,
        searchable: false,
        apply_on_close: false,
        matches,
    }
}

/// Separate apply-and-close, keep-open apply, reset and dismiss commands.
fn filter_panel(
    ui: &mut Ui,
    keys: &mut BTreeSet<String>,
    _: &mut String,
    name: &str,
) -> TableFilterAction {
    let mut search = keys.first().cloned().unwrap_or_default();
    let response = ui.add(Input::new(&mut search).placeholder(name).width(263.0));
    if response.changed() {
        keys.clear();
        if !search.is_empty() {
            keys.insert(search);
        }
    }
    let submitted = response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    ui.horizontal(|ui| {
        let mut search_button = Button::primary("Search").size(egui_antd::Size::Small);
        if let Some(icon) = OfficialIcon::find("search", IconStyle::Outlined) {
            search_button = search_button.icon(icon, IconPlacement::Start);
        }
        if ui.add(search_button).clicked() || submitted {
            TableFilterAction::Confirm { close: true }
        } else if ui
            .add(Button::new("Reset").size(egui_antd::Size::Small))
            .clicked()
        {
            TableFilterAction::Reset {
                confirm: false,
                close: false,
            }
        } else if link(ui, "Filter") {
            TableFilterAction::Confirm { close: false }
        } else if link(ui, "close") {
            TableFilterAction::Close
        } else {
            TableFilterAction::None
        }
    })
    .inner
}

/// Paint matched characters using Ant's orange highlight while retaining accessible text.
fn highlight(ui: &mut Ui, text: &str, needle: &str) {
    if needle.is_empty() {
        typography(ui, TextKind::Body, text);
        return;
    }
    let theme = egui_antd::Theme::current(ui);
    let metrics = egui_antd::ThemeMetrics::current(ui);
    let mut normal =
        egui::text::TextFormat::simple(metrics.font(egui_antd::Size::Middle), theme.text);
    normal.line_height = Some(metrics.font_size + 8.0);
    let mut matched = normal.clone();
    matched.background = Color32::from_rgb(255, 192, 105);
    let mut job = egui::text::LayoutJob::default();
    let lower = text.to_ascii_lowercase();
    let search = needle.to_ascii_lowercase();
    let mut position = 0;
    for (start, value) in lower.match_indices(&search) {
        job.append(&text[position..start], 0.0, normal.clone());
        position = start + value.len();
        job.append(&text[start..position], 0.0, matched.clone());
    }
    job.append(&text[position..], 0.0, normal);
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let (rect, response) = ui.allocate_exact_size(galley.size(), egui::Sense::hover());
    ui.painter().galley(rect.min, galley, Color32::PLACEHOLDER);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
}
