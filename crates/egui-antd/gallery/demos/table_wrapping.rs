use egui::{Id, Ui};
use egui_antd::{
    Button, Table, TableBody, TableColumn, TableOptions, TableRowHeights, TableScrollAlignment,
    TableScrollTo, TableSelection, TableState, TableVariableRows, TableViewport,
    TableViewportFeatures, TextKind, table_text_height, typography, typography_inline,
};

/// Records and stable viewport geometry for the gallery's variable row height table.
pub struct WrappingTable {
    /// Allocated when this example is first opened.
    keys: Vec<usize>,
    /// Current sort, pagination and selection.
    table: TableState<usize>,
    /// Estimates and measured heights for this table.
    heights: TableRowHeights<usize>,
    /// Changes whenever the sample source order changes.
    revision: u64,
    /// Constrain the notes column to illustrate wrapping.
    narrow: bool,
}

impl Default for WrappingTable {
    /// Keep the gallery lightweight until the table opens. Example: an empty source at startup.
    fn default() -> Self {
        Self {
            keys: Vec::new(),
            table: TableState::default(),
            heights: TableRowHeights::new(55.0),
            revision: 0,
            narrow: false,
        }
    }
}

/// Return a short or multi-line note. Example: record 0 has the longest content.
fn note(key: usize) -> &'static str {
    match key % 3 {
        0 => {
            "Review the updated layout at both desktop and mobile widths before publishing the release notes."
        }
        1 => "Ready for review.",
        _ => "Confirm the translated labels with the design team.",
    }
}

impl WrappingTable {
    /// Show 100,000 records with actual text wrapping. Example: prepend a record while scrolled to key 50,000.
    pub fn show(&mut self, ui: &mut Ui) {
        if self.keys.is_empty() {
            self.keys.extend(0..100_000);
        }
        let mut jump = None;
        ui.horizontal_wrapped(|ui| {
            if ui.add(Button::new("Jump to #50000")).clicked() {
                jump = Some(TableScrollTo::Key(50_000, TableScrollAlignment::Start));
            }
            if ui.add(Button::new("Prepend row")).clicked() {
                self.keys.insert(0, self.keys.len());
                self.revision += 1;
            }
            if ui
                .add(Button::new(if self.narrow {
                    "Widen notes"
                } else {
                    "Narrow notes"
                }))
                .clicked()
            {
                self.narrow = !self.narrow;
            }
        });
        let notes_width =
            (ui.available_width() - 98.0).clamp(80.0, if self.narrow { 168.0 } else { 560.0 });
        let columns = [
            TableColumn {
                title: "Record",
                width: Some(98.0),
                cell: |ui, key: &usize| {
                    typography(ui, TextKind::Body, format!("#{key}"));
                },
                sort: None,
                sort_priority: None,
                filter: None,
            },
            TableColumn {
                title: "Notes",
                width: Some(notes_width),
                cell: |ui, key| {
                    typography_inline(ui, &[(TextKind::Body, note(*key))]);
                },
                sort: None,
                sort_priority: None,
                filter: None,
            },
        ];
        Table {
            id: Id::unique("variable row height example"),
            rows: &self.keys,
            columns: &columns,
            row_key: |key| *key,
            row_label: |key| format!("Record {key}"),
            selectable: false,
            page_size: None,
        }
        .show_with(
            ui,
            &mut self.table,
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Virtual {
                    viewport: &TableViewport {
                        height: 340.0,
                        row_height: 55.0,
                        pins: &[],
                        row_numbers: false,
                        span: None,
                        max_row_span: 1,
                        scroll_to_row: None,
                    },
                    features: TableViewportFeatures {
                        bordered: true,
                        variable_rows: Some(TableVariableRows {
                            heights: &mut self.heights,
                            revision: self.revision,
                            measure: &|ui, key, widths| {
                                table_text_height(ui, TextKind::Body, note(*key), widths[1]) + 33.0
                            },
                        }),
                        scroll_to: jump,
                        ..Default::default()
                    },
                    tree: None,
                },
            },
        )
        .viewport;
    }
}
