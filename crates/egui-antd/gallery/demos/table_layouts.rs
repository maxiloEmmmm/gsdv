use std::{collections::BTreeSet, time::Duration};

use egui::{
    Align, Align2, Color32, Direction, FontId, Frame, Id, Role, Sense, Shadow, Shape, Ui,
    WidgetInfo, vec2,
};
use egui_antd::{
    PaginationMode, PaginationOptions, PaginationState, Size, SpinOptions, SwitchOptions, Table,
    TableBody, TableColumn, TableColumnPin, TableFilter, TableFilterOption, TableFilterPanel,
    TableOptions, TablePaginationPlacement, TablePresentation, TableSelection, TableState,
    TableSummary, TableSummaryCell, TableViewport, TableViewportFeatures, TextKind,
    pagination_with, spin_nested, switch_with, typography,
};

/// Values rendered by the table layout examples.
#[derive(Clone)]
struct Record {
    /// Stable row ID shared between screens of the same example.
    key: usize,
    /// Display name.
    name: String,
    /// Displayed age in years.
    age: usize,
    /// Displayed street address.
    address: String,
    /// Value used by the mock remote filter.
    gender: &'static str,
    /// Email address returned by the mock data source.
    email: String,
}

/// Describe a leaf using an explicit width. Example: `column("Age", 80.0, age)`.
fn column(title: &str, width: f32, cell: fn(&mut Ui, &Record)) -> TableColumn<'_, Record> {
    TableColumn {
        title,
        width: Some(width),
        cell,
        sort: None,
        sort_priority: None,
        filter: None,
    }
}

/// Draw a person’s name. Example: John Brown → John Brown.
fn name(ui: &mut Ui, row: &Record) {
    typography(ui, TextKind::Body, &row.name);
}

/// Draw an age without adding numeric controls. Example: 32 → “32”.
fn age(ui: &mut Ui, row: &Record) {
    typography(ui, TextKind::Body, row.age.to_string());
}

/// Draw a street address. Example: London Park → London Park.
fn address(ui: &mut Ui, row: &Record) {
    typography(ui, TextKind::Body, &row.address);
}

/// Draw the filterable gender value. Example: female → female.
fn gender(ui: &mut Ui, row: &Record) {
    typography(ui, TextKind::Body, row.gender);
}

/// Draw the mock email address. Example: john@example.com remains plain text.
fn email(ui: &mut Ui, row: &Record) {
    typography(ui, TextKind::Body, &row.email);
}

/// Build a table with stable record identities. Example: each page can reuse key 2's layout.
fn table<'a>(
    id: Id,
    rows: &'a [Record],
    columns: &'a [TableColumn<'a, Record>],
) -> Table<'a, Record, usize> {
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

/// Make the four people shared by the column and semantic examples. Example: index 0 is John Brown.
fn people() -> [Record; 4] {
    [
        (
            "John Brown",
            "male",
            32,
            "John Brown@example.com",
            "London No. 1 Lake Park",
        ),
        (
            "Jim Green",
            "female",
            42,
            "jimGreen@example.com",
            "London No. 1 Lake Park",
        ),
        (
            "Joe Black",
            "female",
            32,
            "JoeBlack@example.com",
            "Sidney No. 1 Lake Park",
        ),
        (
            "George Hcc",
            "male",
            20,
            "george@example.com",
            "Sidney No. 1 Lake Park",
        ),
    ]
    .map(|(name, gender, age, email, address)| Record {
        key: usize::from(age) * 2 + usize::from(gender == "female"),
        name: name.into(),
        age,
        address: address.into(),
        gender,
        email: email.into(),
    })
}

/// Make the repeated rows used by the fixed-table examples. Example: row 7 is Edward King 7.
fn edwards(count: usize) -> Vec<Record> {
    (0..count)
        .map(|key| Record {
            key,
            name: format!("Edward King {key}"),
            age: 32,
            address: format!("London, Park Lane no. {key}"),
            gender: "",
            email: String::new(),
        })
        .collect()
}

/// Scroll the fixed header independently and paginate 50 records at a time.
pub fn fixed_header(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<TableState<usize>>(id))
        .unwrap_or_default();
    // The official example controls pageSize at 50, including after selecting another size.
    let mut pager = PaginationState {
        current: state.page + 1,
        page_size: 50,
    };
    let rows = ui.data_mut(|data| {
        data.get_temp_mut_or_insert_with(id.with("records"), || std::sync::Arc::new(edwards(100)))
            .clone()
    });
    let columns = [
        column("Name", 150.0, name),
        column("Age", 150.0, age),
        column(
            "Address",
            (ui.available_width() - 302.0).max(160.0),
            address,
        ),
    ];
    Table {
        page_size: Some(50),
        ..table(id.with("table"), &rows, &columns)
    }
    .show_with(
        ui,
        &mut state,
        TableOptions {
            selection: TableSelection::default(),
            body: TableBody::Virtual {
                viewport: &TableViewport {
                    height: 275.0,
                    row_height: 55.0,
                    pins: &[],
                    row_numbers: false,
                    span: None,
                    max_row_span: 1,
                    scroll_to_row: None,
                },
                features: TableViewportFeatures {
                    pagination: Some(TablePaginationPlacement {
                        top: None,
                        bottom: Some(Align::Max),
                    }),
                    pagination_state: Some(&mut pager),
                    ..Default::default()
                },
                tree: None,
            },
        },
    )
    .viewport;
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Scroll twenty address columns while preserving both left headings and the right action.
pub fn fixed_columns(ui: &mut Ui, id: Id, fixed_header: bool) {
    let (mut state, mut pager) = ui
        .data(|data| data.get_temp::<(TableState<usize>, PaginationState)>(id))
        .unwrap_or_default();
    let rows = ui.data_mut(|data| {
        data.get_temp_mut_or_insert_with(id.with("records"), || {
            let records = if fixed_header {
                edwards(100)
            } else {
                [
                    ("Olivia", 32, "New York Park"),
                    ("Ethan", 40, "London Park"),
                ]
                .into_iter()
                .enumerate()
                .map(|(key, (name, age, address))| Record {
                    key,
                    name: name.to_owned(),
                    age,
                    address: address.to_owned(),
                    gender: "",
                    email: String::new(),
                })
                .collect()
            };
            std::sync::Arc::new(records)
        })
        .clone()
    });
    let mut age_column = column("Age", 100.0, age);
    if !fixed_header {
        age_column.sort = Some(|left, right| left.age.cmp(&right.age));
    }
    const LABELS: &[&str] = &[
        "Column 1",
        "Column 2",
        "Column 3",
        "Column 4",
        "Column 5",
        "Column 6",
        "Column 7",
        "Column 8",
        "Column 9",
        "Column 10",
        "Column 11",
        "Column 12",
        "Column 13",
        "Column 14",
        "Column 15",
        "Column 16",
        "Column 17",
        "Column 18",
        "Column 19",
        "Column 20",
    ];
    let mut columns = vec![column("Full Name", 100.0, name), age_column];
    let address_width = if fixed_header { 150.0 } else { 124.0 };
    columns.extend(
        LABELS
            .iter()
            .map(|label| column(label, address_width, address)),
    );
    columns.push(column("Action", 100.0, |ui, _| {
        egui_antd::typography_link(ui, "action", "", false);
    }));
    let mut pins = [TableColumnPin::Scroll; 23];
    pins[..2].fill(TableColumnPin::Start);
    pins[22] = TableColumnPin::End;
    Table {
        page_size: fixed_header.then_some(10),
        ..table(id.with("table"), &rows, &columns)
    }
    .show_with(
        ui,
        &mut state,
        TableOptions {
            selection: TableSelection::default(),
            body: TableBody::Virtual {
                viewport: &TableViewport {
                    height: if fixed_header { 275.0 } else { 110.0 },
                    row_height: 55.0,
                    pins: &pins,
                    row_numbers: false,
                    span: None,
                    max_row_span: 1,
                    scroll_to_row: None,
                },
                features: TableViewportFeatures {
                    pagination: fixed_header.then_some(TablePaginationPlacement {
                        top: None,
                        bottom: Some(Align::Max),
                    }),
                    pagination_state: fixed_header.then_some(&mut pager),
                    ..Default::default()
                },
                tree: None,
            },
        },
    )
    .viewport;
    ui.data_mut(|data| data.insert_temp(id, (state, pager)));
}

/// Two values included in the summary calculation.
struct Borrowing {
    /// Record identity and display name.
    name: &'static str,
    /// Amount borrowed.
    borrow: i32,
    /// Amount repaid.
    repayment: i32,
}

/// Render page totals and a second table whose summary remains fixed while scrolling.
pub fn summary(ui: &mut Ui, id: Id) {
    let rows = [
        Borrowing {
            name: "John Brown",
            borrow: 10,
            repayment: 33,
        },
        Borrowing {
            name: "Jim Green",
            borrow: 100,
            repayment: 0,
        },
        Borrowing {
            name: "Joe Black",
            borrow: 10,
            repayment: 10,
        },
        Borrowing {
            name: "Jim Red",
            borrow: 75,
            repayment: 45,
        },
    ];
    let width = ui.available_width() - 2.0;
    let columns = [
        (
            "Name",
            0.35,
            (|ui: &mut Ui, row: &Borrowing| {
                typography(ui, TextKind::Body, row.name);
            }) as fn(&mut Ui, &Borrowing),
        ),
        ("Borrow", 0.29, |ui: &mut Ui, row: &Borrowing| {
            typography(ui, TextKind::Body, row.borrow.to_string());
        }),
        ("Repayment", 0.36, |ui: &mut Ui, row: &Borrowing| {
            typography(ui, TextKind::Body, row.repayment.to_string());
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
    let totals = [
        TableSummaryCell {
            column: 0,
            span: 1,
            draw: &|ui, _| {
                typography(ui, TextKind::Body, "Total");
            },
        },
        TableSummaryCell {
            column: 1,
            span: 1,
            draw: &|ui, rows: &egui_antd::TableSummaryRows<'_, Borrowing>| {
                typography(
                    ui,
                    TextKind::Danger,
                    rows.iter().map(|row| row.borrow).sum::<i32>().to_string(),
                );
            },
        },
        TableSummaryCell {
            column: 2,
            span: 1,
            draw: &|ui, rows: &egui_antd::TableSummaryRows<'_, Borrowing>| {
                typography(
                    ui,
                    TextKind::Body,
                    rows.iter()
                        .map(|row| row.repayment)
                        .sum::<i32>()
                        .to_string(),
                );
            },
        },
    ];
    let balance = [
        TableSummaryCell {
            column: 0,
            span: 1,
            draw: &|ui, _| {
                typography(ui, TextKind::Body, "Balance");
            },
        },
        TableSummaryCell {
            column: 1,
            span: 2,
            draw: &|ui, rows: &egui_antd::TableSummaryRows<'_, Borrowing>| {
                typography(
                    ui,
                    TextKind::Danger,
                    rows.iter()
                        .map(|row| row.borrow - row.repayment)
                        .sum::<i32>()
                        .to_string(),
                );
            },
        },
    ];
    Table {
        id: id.with("totals"),
        rows: &rows,
        columns: &columns,
        row_key: |row| row.name,
        row_label: |row| row.name.to_owned(),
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
                    height: 220.0,
                    row_height: 55.0,
                    pins: &[],
                    row_numbers: false,
                    span: None,
                    max_row_span: 1,
                    scroll_to_row: None,
                },
                features: TableViewportFeatures {
                    bordered: true,
                    summary: Some(&TableSummary {
                        placement: Default::default(),
                        row_height: 55.0,
                        rows: &[&totals, &balance],
                    }),
                    ..Default::default()
                },
                tree: None,
            },
        },
    )
    .viewport;
    ui.add_space(4.0);
    let mut state = ui
        .data(|data| data.get_temp::<TableState<usize>>(id))
        .unwrap_or_default();
    let rows: Vec<_> = (0..20)
        .map(|key| Record {
            key,
            name: ["Light", "Bamboo", "Little"][key % 3].to_owned(),
            age: 0,
            address: "Everything that has a beginning, has an end.".to_owned(),
            gender: "",
            email: String::new(),
        })
        .collect();
    let columns = [
        column("Name", 100.0, name),
        column("Description", 1900.0, address),
    ];
    let fixed = [
        TableSummaryCell {
            column: 0,
            span: 1,
            draw: &|ui, _| {
                typography(ui, TextKind::Body, "Summary");
            },
        },
        TableSummaryCell {
            column: 1,
            span: 1,
            draw: &|ui, _| {
                typography(ui, TextKind::Body, "This is a summary content");
            },
        },
    ];
    table(id.with("fixed summary"), &rows, &columns)
        .show_with(
            ui,
            &mut state,
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Virtual {
                    viewport: &TableViewport {
                        height: 500.0,
                        row_height: 55.0,
                        pins: &[TableColumnPin::Start],
                        row_numbers: false,
                        span: None,
                        max_row_span: 1,
                        scroll_to_row: None,
                    },
                    features: TableViewportFeatures {
                        bordered: true,
                        summary: Some(&TableSummary {
                            placement: Default::default(),
                            row_height: 55.0,
                            rows: &[&fixed],
                        }),
                        ..Default::default()
                    },
                    tree: None,
                },
            },
        )
        .viewport;
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Drag a header and move its descriptor and cell renderer together. Example: put Name after Age.
pub fn draggable_columns(ui: &mut Ui, id: Id) {
    let mut order = ui
        .data(|data| data.get_temp::<[usize; 5]>(id))
        .unwrap_or([0, 1, 2, 3, 4]);
    let width = ui.available_width().max(640.0);
    let columns = order.map(|index| match index {
        0 => column("Name", width * 0.17, name),
        1 => column("Gender", width * 0.125, gender),
        2 => column("Age", width * 0.09, age),
        3 => column("Email", width * 0.322, email),
        _ => column("Address", width * 0.285, address),
    });
    table(id.with("grid"), &people(), &columns)
        .show_with(
            ui,
            &mut TableState::default(),
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Paged(TablePresentation {
                    row_dividers: true,
                    on_column_move: Some(&mut |source, target| {
                        if source < target {
                            order[source..=target].rotate_left(1);
                        } else {
                            order[target..=source].rotate_right(1);
                        }
                    }),
                    ..Default::default()
                }),
            },
        )
        .row_move;
    ui.add_space(13.0);
    pagination_with(
        ui,
        id.with("pages"),
        4,
        &mut PaginationState::default(),
        PaginationOptions {
            align: Align::Max,
            ..Default::default()
        },
    );
    ui.data_mut(|data| data.insert_temp(id, order));
}

/// Build the official numbered Edward King records. Example: index 2 has age 34.
fn numbered_people(count: usize) -> Vec<Record> {
    (0..count)
        .map(|index| Record {
            key: index,
            name: format!("Edward King {index}"),
            age: 32 + index,
            address: format!("London, Park Lane no. {index}"),
            gender: "",
            email: String::new(),
        })
        .collect()
}

/// Hold the table section at its container height while switching between 30 and 2 rows.
pub fn auto_height(ui: &mut Ui, id: Id) {
    let mut more = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(true);
    let switch = switch_with(
        ui,
        "",
        &mut more,
        SwitchOptions {
            checked_label: "More Data",
            unchecked_label: "More Data",
            ..Default::default()
        },
    );
    switch.widget_info(|| WidgetInfo::selected(Role::Switch, switch.enabled(), more, "More Data"));
    ui.data_mut(|data| data.insert_temp(id, more));
    ui.add_space(12.0);
    Frame::new()
        .fill(Color32::from_rgb(251, 251, 251))
        .inner_margin(16)
        .show(ui, |ui| {
            let rows = numbered_people(if more { 30 } else { 2 });
            let width = ui.available_width();
            let columns = [
                column("Name", width * 0.2, name),
                column("Age", width * 0.2, age),
                column("Address", width * 0.6, address),
            ];
            let mut pager = ui
                .data(|data| data.get_temp::<PaginationState>(id.with("pager")))
                .unwrap_or(PaginationState {
                    current: 1,
                    page_size: 10,
                });
            pager.current = pager.current.clamp(1, rows.len().div_ceil(pager.page_size));
            let start = (pager.current - 1) * pager.page_size;
            let end = (start + pager.page_size).min(rows.len());
            let row_height = 55.0;
            let pager_height = 64.0;
            let gap = ui.spacing().item_spacing.y;
            table(
                id.with(("grid", more, pager.current)),
                &rows[start..end],
                &columns,
            )
            .show_with(
                ui,
                &mut TableState::default(),
                TableOptions {
                    selection: TableSelection::default(),
                    body: TableBody::Virtual {
                        viewport: &TableViewport {
                            height: 400.0 - 32.0 - row_height - pager_height - gap,
                            row_height,
                            pins: &[],
                            row_numbers: false,
                            span: None,
                            max_row_span: 1,
                            scroll_to_row: None,
                        },
                        features: Default::default(),
                        tree: None,
                    },
                },
            )
            .viewport;
            ui.add_space(16.0 - gap);
            pagination_with(
                ui,
                id.with("pages"),
                rows.len(),
                &mut pager,
                PaginationOptions {
                    align: Align::Max,
                    ..Default::default()
                },
            );
            ui.add_space(16.0 - gap);
            ui.data_mut(|data| data.insert_temp(id.with("pager"), pager));
        });
}

/// Show two fixed columns separated by scrolling columns on either edge. Example: Age scrolls away before Column 1 sticks.
pub fn gapped_pins(ui: &mut Ui, id: Id) {
    let mut rows = people();
    rows[0].name = "Olivia".into();
    rows[0].address = "New York Park".into();
    rows[1].name = "Ethan".into();
    rows[1].age = 40;
    rows[1].address = "London Park".into();
    let titles = (1..=20)
        .map(|index| format!("Column {index}"))
        .collect::<Vec<_>>();
    let mut columns = vec![column("Full Name", 100.0, name), column("Age", 100.0, age)];
    columns.extend(titles.iter().map(|title| column(title, 124.0, address)));
    columns.extend(["Action 1", "Action 2", "Action 3"].map(|title| {
        column(title, 90.0, |ui, _| {
            ui.add(
                egui_antd::Button::new("action")
                    .variant(egui_antd::ButtonVariant::Link)
                    .size(Size::Small),
            );
        })
    }));
    let mut pins = [TableColumnPin::Scroll; 25];
    pins[0] = TableColumnPin::Start;
    pins[2] = TableColumnPin::Start;
    pins[22] = TableColumnPin::End;
    pins[24] = TableColumnPin::End;
    table(id, &rows[..2], &columns)
        .show_with(
            ui,
            &mut TableState::default(),
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Virtual {
                    viewport: &TableViewport {
                        height: 110.0,
                        row_height: 55.0,
                        pins: &pins,
                        row_numbers: false,
                        span: None,
                        max_row_span: 1,
                        scroll_to_row: None,
                    },
                    features: TableViewportFeatures {
                        preserve_pin_gaps: true,
                        bordered: true,
                        ..Default::default()
                    },
                    tree: None,
                },
            },
        )
        .viewport;
}

/// A remote table query derived from application-owned controls.
#[derive(Clone, Default, PartialEq)]
struct Request {
    /// One-based page number sent to the mock source.
    page: usize,
    /// Record limit requested by the pager.
    limit: usize,
    /// Values selected in the gender popup.
    gender: BTreeSet<String>,
    /// Optional sort direction for the name field.
    descending: Option<bool>,
}

/// Resolve a reproducible mock response. Example: `limit=10, page=2` returns records 10 through 19.
fn fetch(request: &Request) -> Vec<Record> {
    let mut data = (0..100)
        .filter_map(|key| {
            let gender = if key % 2 == 0 { "male" } else { "female" };
            (request.gender.is_empty() || request.gender.contains(gender)).then(|| Record {
                key,
                name: format!("Person {key:02}"),
                age: 0,
                address: String::new(),
                gender,
                email: format!("person{key:02}@example.com"),
            })
        })
        .collect::<Vec<_>>();
    if request.descending == Some(true) {
        data.reverse();
    }
    data.into_iter()
        .skip(request.page.saturating_sub(1) * request.limit)
        .take(request.limit)
        .collect()
}

/// A pending mock response with a render-time deadline.
#[derive(Clone)]
struct Pending {
    /// Controls included in this request.
    request: Request,
    /// UI time when the deterministic response is available.
    finish: f64,
}

/// Demo state retaining the previous response while a new query loads.
#[derive(Clone, Default)]
struct Ajax {
    /// Header sort and gender filter choices.
    table: TableState<usize>,
    /// Pager state, initialized on first draw to match the official limit of 10.
    pager: PaginationState,
    /// Most recent query sent by the table.
    sent: Request,
    /// Pending request and its deadline, when in flight.
    pending: Option<Pending>,
    /// Records from the last completed response.
    rows: Vec<Record>,
}

/// Load a page on a controlled page, sort or filter change. Example: selecting Female requests only female records.
pub fn ajax(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data_mut(|data| data.remove_temp::<Ajax>(id))
        .unwrap_or_default();
    let now = ui.input(|input| input.time);
    let request = Request {
        page: state.pager.current,
        limit: state.pager.page_size,
        gender: state.table.filters.get(&1).cloned().unwrap_or_default(),
        descending: state.table.sort.map(|(_, descending)| descending),
    };
    if request != state.sent {
        if request.limit != state.sent.limit {
            state.rows.clear();
        }
        state.sent = request.clone();
        state.pending = Some(Pending {
            request,
            finish: now + 0.4,
        });
    }
    if let Some(pending) = &state.pending {
        if now >= pending.finish {
            state.rows = fetch(&pending.request);
            state.pending = None;
        } else {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(pending.finish - now));
        }
    }
    let loading = state.pending.is_some();
    let width = ui.available_width();
    let gender_options = [
        TableFilterOption {
            label: "Male",
            value: "male",
        },
        TableFilterOption {
            label: "Female",
            value: "female",
        },
    ];
    let columns = [
        TableColumn {
            sort: Some(|_, _| std::cmp::Ordering::Equal),
            ..column("Name", width * 0.2, name)
        },
        TableColumn {
            filter: Some(TableFilter {
                options: &gender_options,
                panel: TableFilterPanel::Menu,
                multiple: true,
                searchable: false,
                apply_on_close: true,
                matches: |_, _| true,
            }),
            ..column("Gender", width * 0.2, gender)
        },
        column("Email", width * 0.599, email),
    ];
    spin_nested(
        ui,
        id.with("loading"),
        SpinOptions {
            spinning: loading,
            ..Default::default()
        },
        |ui| {
            table(id.with("grid"), &state.rows, &columns)
                .show_with(
                    ui,
                    &mut state.table,
                    TableOptions {
                        selection: TableSelection::default(),
                        body: TableBody::Paged(TablePresentation {
                            row_dividers: true,
                            ..Default::default()
                        }),
                    },
                )
                .row_move;
            if state
                .table
                .filters
                .get(&1)
                .is_some_and(|gender| *gender != state.sent.gender)
                || state.table.filters.get(&1).is_none() && !state.sent.gender.is_empty()
            {
                state.pager.current = 1;
            }
            ui.add_space(14.0);
            pagination_with(
                ui,
                id.with("pages"),
                100,
                &mut state.pager,
                PaginationOptions {
                    align: Align::Max,
                    ..Default::default()
                },
            );
        },
    );
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Compare object styling on the small virtual table with size-dependent styles on the medium table.
pub fn semantic_styles(ui: &mut Ui, id: Id) {
    let mut rows = people();
    rows[0].address = "New York No. 1 Lake Park".into();
    rows[2].address = "Sydney No. 1 Lake Park".into();
    rows[3].name = "Disabled User".into();
    rows[3].address = "Sydney No. 2 Lake Park".into();
    rows[3].age = 99;
    semantic_table(ui, id.with("object"), &rows, Size::Small);
    ui.add_space(12.0);
    semantic_table(ui, id.with("function"), &rows, Size::Middle);
}

/// Draw and page one semantic example. Example: the small table's second page shows Disabled User.
fn semantic_table(ui: &mut Ui, id: Id, rows: &[Record], size: Size) {
    let mut pager = ui
        .data(|data| data.get_temp::<PaginationState>(id))
        .unwrap_or(PaginationState {
            current: 1,
            page_size: 3,
        });
    let middle = size == Size::Middle;
    let shadow = Shadow {
        offset: [0, 4],
        blur: 20,
        spread: 0,
        color: Color32::from_black_alpha(76),
    };
    Frame::new()
        .fill(Color32::WHITE)
        .corner_radius(if middle { 8.0 } else { 12.0 })
        .inner_margin(if middle { 0 } else { 10 })
        .shadow(shadow)
        .show(ui, |ui| {
            let width = ui.available_width();
            let widths = if middle {
                [0.12, 0.085, 0.22, 0.575]
            } else {
                [0.25; 4]
            };
            let [name_width, age_width, address_width, description_width] =
                widths.map(|ratio| (width * ratio).floor());
            let columns = [
                column("Name", name_width, name),
                column("Age", age_width, age),
                column("Address", address_width, address),
                column("Description", description_width, description),
            ];
            let title = if middle {
                "Table Function Styles"
            } else {
                "Table Object Styles"
            };
            if middle {
                let (_, rect) = ui.allocate_space(vec2(width, 55.0));
                ui.painter().add(Shape::gradient_rect(
                    rect,
                    Direction::LeftToRight,
                    [
                        Color32::from_rgb(106, 90, 205),
                        Color32::from_rgb(131, 111, 255),
                    ],
                ));
                let title = semantic_text(ui, title, 20.0, Color32::WHITE, true, f32::INFINITY);
                ui.painter().galley(
                    Align2::LEFT_CENTER
                        .align_size_within_rect(title.size(), rect.shrink2(vec2(16.0, 0.0)))
                        .min,
                    title,
                    Color32::WHITE,
                );
            } else {
                Frame::new().inner_margin(8).show(ui, |ui| {
                    typography(ui, TextKind::Body, title);
                });
            }
            let from = (pager.current - 1) * pager.page_size;
            let page = &rows[from..(from + pager.page_size).min(rows.len())];
            let grid = table(id.with(("grid", pager.current)), page, &columns);
            if middle {
                grid.show_with(
                    ui,
                    &mut TableState::default(),
                    TableOptions {
                        selection: TableSelection::default(),
                        body: TableBody::Paged(TablePresentation {
                            size: Some(size),
                            row_dividers: true,
                            render_header: Some(semantic_heading),
                            render_cell: Some(&mut |ui, index, row| {
                                let width =
                                    [name_width, age_width, address_width, description_width]
                                        [index]
                                        - 16.0;
                                let value = match index {
                                    0 => row.name.clone(),
                                    1 => row.age.to_string(),
                                    2 => row.address.clone(),
                                    _ => description_text(row),
                                };
                                wrapped_cell(ui, &value, width);
                                true
                            }),
                            ..Default::default()
                        }),
                    },
                )
                .row_move;
            } else {
                let height = if page.len() > 1 { 105.0 } else { 39.0 };
                let virtual_columns = [
                    column("Name", name_width, name),
                    column("Age", age_width, age),
                    column("Address", address_width, |ui, row| {
                        wrapped_cell(ui, &row.address, ui.available_width())
                    }),
                    column("Description", description_width, description),
                ];
                table(
                    id.with(("object table", pager.current)),
                    page,
                    &virtual_columns,
                )
                .show_with(
                    ui,
                    &mut TableState::default(),
                    TableOptions {
                        selection: TableSelection::default(),
                        body: TableBody::Virtual {
                            viewport: &TableViewport {
                                height: (height * page.len() as f32).min(300.0),
                                row_height: height,
                                pins: &[],
                                row_numbers: false,
                                span: None,
                                max_row_span: 1,
                                scroll_to_row: None,
                            },
                            features: TableViewportFeatures {
                                header_height: Some(39.0),
                                cell_padding: Some(8.0),
                                ..Default::default()
                            },
                            tree: None,
                        },
                    },
                )
                .viewport;
            }
            Frame::new()
                .fill(Color32::from_gray(250))
                .inner_margin(if middle { 12 } else { 8 })
                .show(ui, |ui| {
                    let footer = if middle { title } else { "Table Object Footer" };
                    ui.set_min_width(ui.available_width());
                    typography(
                        ui,
                        if middle {
                            TextKind::Secondary
                        } else {
                            TextKind::Body
                        },
                        footer,
                    );
                });
            Frame::new().inner_margin(10).show(ui, |ui| {
                ui.add_space(12.0);
                pagination_with(
                    ui,
                    id.with("pagination"),
                    rows.len(),
                    &mut pager,
                    PaginationOptions {
                        mode: PaginationMode::Simple,
                        align: Align::Max,
                        size: Some(size),
                        ..Default::default()
                    },
                );
                ui.add_space(12.0);
            });
        });
    ui.data_mut(|data| data.insert_temp(id, pager));
}

/// Paint header text in the medium table's lavender accent. Example: “Name” uses #b8bdfd.
fn semantic_heading(ui: &mut Ui, title: &str) {
    let galley = semantic_text(
        ui,
        title,
        15.2,
        Color32::from_rgb(184, 189, 253),
        true,
        f32::INFINITY,
    );
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, Color32::PLACEHOLDER);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColumnHeader, true, title));
}

/// Paint one row's supporting text. Example: Disabled User receives the short description.
fn description(ui: &mut Ui, row: &Record) {
    wrapped_cell(ui, &description_text(row), ui.available_width());
}

/// Format the official description. Example: the disabled row gets a short sentence.
fn description_text(row: &Record) -> String {
    if row.age == 99 {
        return "This user is disabled.".into();
    }
    format!(
        "My name is {}, I am {} years old, living in {}.",
        row.name, row.age, row.address
    )
}

/// Wrap text inside the measured cell width. Example: a 40-point name wraps at whitespace.
fn wrapped_cell(ui: &mut Ui, value: &str, width: f32) {
    let galley = semantic_text(ui, value, 14.0, Color32::from_gray(31), false, width);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, Color32::PLACEHOLDER);
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, value));
}

/// Lay out semantic text with explicit weight and wrapping. Example: section titles use 600 weight.
fn semantic_text(
    ui: &mut Ui,
    value: &str,
    size: f32,
    color: Color32,
    strong: bool,
    width: f32,
) -> std::sync::Arc<egui::text::Galley> {
    let mut format = egui::text::TextFormat::simple(FontId::proportional(size), color);
    format.line_height = Some(size + 8.0);
    if strong {
        format.coords.push("wght", 600.0);
    }
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    job.append(value, 0.0, format);
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}
