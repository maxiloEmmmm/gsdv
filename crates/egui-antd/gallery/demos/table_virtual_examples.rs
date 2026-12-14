use std::{collections::BTreeSet, sync::OnceLock};

use egui::{Id, Ui};
use egui_antd::{
    Button, SwitchOptions, Table, TableBody, TableColumn, TableColumnPin, TableExpansion,
    TableOptions, TableRowIndex, TableScrollAlignment, TableScrollTo, TableSelection,
    TableSelectionMode, TableSpan, TableState, TableViewport, TableViewportExpansion,
    TableViewportFeatures, TextKind, segmented, switch_with, typography,
};

/// Record for the Ant Design virtual table example.
struct Record {
    /// Stable ID and position in the input.
    id: usize,
    /// Given name generated from the hexadecimal ID.
    first: String,
    /// Surname generated from the hexadecimal ID.
    last: String,
    /// Age in years.
    age: usize,
    /// New York, London, and Sydney addresses.
    addresses: [String; 3],
}

/// Build a reusable set of rows. Example: record 999 has a first name of First_3e7.
fn records(count: usize) -> Vec<Record> {
    (0..count)
        .map(|id| Record {
            id,
            first: format!("First_{id:x}"),
            last: format!("Last_{id:x}"),
            age: 25 + id % 10,
            addresses: ["New York", "London", "Sydney"]
                .map(|city| format!("{city} No. {id} Lake Park")),
        })
        .collect()
}

/// Return the stable key shared by the table and its reusable row index.
fn record_key(row: &Record) -> usize {
    row.id
}

/// Share the example's immutable 10,000-row data and key index across frames.
fn long_dataset() -> (
    &'static [Record],
    &'static TableRowIndex<'static, Record, usize>,
) {
    static ROWS: OnceLock<Vec<Record>> = OnceLock::new();
    static INDEX: OnceLock<TableRowIndex<'static, Record, usize>> = OnceLock::new();
    let rows = ROWS.get_or_init(|| records(10_000));
    (
        rows,
        INDEX.get_or_init(|| TableRowIndex::new(rows, record_key)),
    )
}

/// Draw a column in the deterministic virtual table fixture.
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

/// Merge every four records within Group and two cells on each group's first record.
fn span(_: &Record, index: usize, column: usize) -> TableSpan {
    match (index % 4, column) {
        (0, 3) => TableSpan {
            rows: 4,
            columns: 1,
        },
        (_, 3) => TableSpan {
            rows: 0,
            columns: 1,
        },
        (0, 4) => TableSpan {
            rows: 1,
            columns: 2,
        },
        (0, 5) => TableSpan {
            rows: 1,
            columns: 0,
        },
        _ => TableSpan::default(),
    }
}

/// Keep table options and expanded records together across frames.
#[derive(Clone)]
struct Demo {
    /// Draw the outer and cell borders.
    bordered: bool,
    /// Show fixed columns and merged cells.
    fixed: bool,
    /// Add expandable details in place of radio selection.
    expandable: bool,
    /// Draw the empty table while retaining the cached rows.
    empty: bool,
    /// Index into the three record count options.
    count: usize,
    /// Current row selection.
    table: TableState<usize>,
    /// Open details keyed by record ID.
    expanded: BTreeSet<usize>,
}

impl Default for Demo {
    /// Show the 10,000-row table with pinned and merged columns.
    fn default() -> Self {
        Self {
            bordered: true,
            fixed: true,
            expandable: false,
            empty: false,
            count: 2,
            table: TableState::default(),
            expanded: BTreeSet::new(),
        }
    }
}

/// Jump to record 999, change row count and swap radio selection for expandable details.
pub fn virtual_list(ui: &mut Ui, id: Id) {
    let mut demo = ui
        .data_mut(|data| data.remove_temp::<Demo>(id))
        .unwrap_or_default();
    let mut go_to = None;
    ui.horizontal_wrapped(|ui| {
        for (label, value) in [
            ("Bordered", &mut demo.bordered),
            ("Fixed", &mut demo.fixed),
            ("Expandable", &mut demo.expandable),
            ("Empty", &mut demo.empty),
        ] {
            switch_with(
                ui,
                "",
                value,
                SwitchOptions {
                    checked_label: label,
                    unchecked_label: label,
                    ..Default::default()
                },
            )
            .accessible_name(label);
        }
        let old_count = demo.count;
        segmented(ui, &["None", "Less", "Lot"], &mut demo.count);
        if old_count != demo.count {
            go_to = Some(TableScrollTo::Top(0.0));
        }
        if demo.count == 2 && ui.add(Button::new("Scroll To index 999")).clicked() {
            go_to = Some(TableScrollTo::Index(999, TableScrollAlignment::Start));
        }
    });
    let (rows, index) = match (demo.empty, demo.count) {
        (true, _) | (_, 0) => (&[][..], None),
        (false, 1) => {
            static SHORT: OnceLock<Vec<Record>> = OnceLock::new();
            (SHORT.get_or_init(|| records(4)).as_slice(), None)
        }
        _ => {
            let (rows, index) = long_dataset();
            (rows, Some(index))
        }
    };
    ui.add_space(4.0);
    let columns = [
        column("ID", 100.0, |ui, row| {
            typography(ui, TextKind::Body, row.id.to_string());
        }),
        column("FistName", 120.0, |ui, row| {
            typography(ui, TextKind::Body, &row.first);
        }),
        column("LastName", 120.0, |ui, row| {
            typography(ui, TextKind::Body, &row.last);
        }),
        column("Group", 120.0, |ui, row| {
            typography(ui, TextKind::Body, format!("Group {}", row.id / 4));
        }),
        column("Age", 100.0, |ui, row| {
            typography(ui, TextKind::Body, row.age.to_string());
        }),
        column("Address 1", 430.0, |ui, row| {
            typography(ui, TextKind::Body, &row.addresses[0]);
        }),
        column("Address 2", 430.0, |ui, row| {
            typography(ui, TextKind::Body, &row.addresses[1]);
        }),
        column("Address 3", 430.0, |ui, row| {
            typography(ui, TextKind::Body, &row.addresses[2]);
        }),
        column("Action", 150.0, |ui, _| {
            ui.horizontal(|ui| {
                egui_antd::typography_link(ui, "Action1", "", false);
                egui_antd::typography_link(ui, "Action2", "", false);
            });
        }),
    ];
    let merged = demo.fixed && !demo.expandable;
    let expandable = demo.expandable.then_some(TableViewportExpansion {
        expanded: &mut demo.expanded,
        options: TableExpansion {
            render: &|ui, row: &Record| {
                typography(ui, TextKind::Body, format!("Expanded {}", row.addresses[0]));
            },
            row_expandable: Some(|row| row.id % 2 == 0),
            show_expand_all: false,
            column_width: Some(48.0),
        },
        detail_height: 55.0,
    });
    use TableColumnPin::{End, Scroll, Start};
    Table {
        id: id.with("virtual rows"),
        rows,
        columns: if demo.fixed { &columns } else { &columns[..3] },
        row_key: record_key,
        row_label: |row| row.id.to_string(),
        selectable: !demo.expandable,
        page_size: None,
    }
    .show_with(
        ui,
        &mut demo.table,
        TableOptions {
            selection: TableSelection {
                mode: TableSelectionMode::Radio,
                ..Default::default()
            },
            body: TableBody::Virtual {
                viewport: &TableViewport {
                    height: 400.0,
                    row_height: 55.0,
                    pins: if demo.fixed {
                        &[
                            Start, Start, Start, Scroll, Scroll, Scroll, Scroll, Scroll, End,
                        ]
                    } else {
                        &[]
                    },
                    row_numbers: false,
                    span: merged.then_some(span as fn(&Record, usize, usize) -> TableSpan),
                    max_row_span: if merged { 4 } else { 1 },
                    scroll_to_row: None,
                },
                features: TableViewportFeatures {
                    bordered: demo.bordered,
                    expansion: expandable,
                    index,
                    scroll_to: go_to,
                    ..Default::default()
                },
                tree: None,
            },
        },
    )
    .viewport;
    ui.data_mut(|data| data.insert_temp(id, demo));
}
