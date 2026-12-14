use std::collections::BTreeSet;

use egui::{Align, Frame, Id, Ui};
use egui_antd::{
    Button, ButtonColor, ButtonVariant, IconPlacement, IconStyle, OfficialIcon, PaginationOptions,
    PaginationState, RadioButtonItem, RadioButtonOptions, Size, SpinOptions, Table, TableBody,
    TableColumn, TableColumnPin, TableExpansion, TableFilter, TableFilterOption, TableFilterPanel,
    TableOptions, TableSelection, TableState, TableViewport, TableViewportExpansion,
    TableViewportFeatures, TextKind, pagination_with, radio_buttons, spin_nested, switch,
    table_cell_ellipsis, typography,
};

/// One generated record in the dynamic settings example.
struct Record {
    /// Stable index used for detail and selection state.
    id: usize,
    /// Age used for numeric sorting.
    age: usize,
    /// Street address used by the column filter.
    address: String,
}

/// State of the controls and table in the same composition.
#[derive(Clone)]
struct Settings {
    /// Draw the table grid and border.
    bordered: bool,
    /// Show the loading overlay.
    loading: bool,
    /// Show the title band.
    title: bool,
    /// Show the column heading band.
    header: bool,
    /// Show the footer band.
    footer: bool,
    /// Include row disclosures.
    expandable: bool,
    /// Include row selection.
    selection: bool,
    /// Restrict the body to a 240-point scroll viewport.
    scroll_y: bool,
    /// Include the standard records.
    has_data: bool,
    /// Opt into ellipsis in the address column.
    ellipsis: bool,
    /// Index of the current density.
    size: usize,
    /// Horizontal scroll setting from Unset, Scroll, and Fixed Columns.
    scroll_x: usize,
    /// Layout setting from Unset and Fixed.
    layout: usize,
    /// Alignment option for the top pager.
    top: usize,
    /// Alignment option for the bottom pager.
    bottom: usize,
    /// Stable table interaction state across changes to settings.
    table: TableState<usize>,
    /// Records currently showing their details.
    expanded: BTreeSet<usize>,
}

impl Default for Settings {
    /// Open with standard density, selectable rows, and a footer. Example: the bottom pager is at End.
    fn default() -> Self {
        Self {
            bordered: false,
            loading: false,
            title: false,
            header: true,
            footer: true,
            expandable: true,
            selection: true,
            scroll_y: false,
            has_data: true,
            ellipsis: false,
            size: 0,
            scroll_x: 0,
            layout: 0,
            top: 3,
            bottom: 2,
            table: TableState::default(),
            expanded: BTreeSet::new(),
        }
    }
}

/// Draw joined label controls. Example: "Small" uses the compact row geometry.
fn choices(ui: &mut Ui, id: Id, label: &str, labels: &[&str], value: &mut usize) {
    let items: Vec<_> = labels.iter().copied().map(RadioButtonItem::new).collect();
    ui.horizontal(|ui| {
        typography(ui, TextKind::Body, format!("{label}:"));
        radio_buttons(
            ui,
            id.with(label),
            label,
            &items,
            value,
            RadioButtonOptions::default(),
        );
    });
}

/// Draw the settings panel and its live table. Example: hiding Column Header leaves data and footer visible.
pub fn dynamic(ui: &mut Ui, id: Id) {
    let mut settings = ui
        .data_mut(|data| data.remove_temp::<Settings>(id))
        .unwrap_or_default();
    let width = ui.available_width();
    for group in [
        &mut [
            ("Bordered", &mut settings.bordered),
            ("loading", &mut settings.loading),
            ("Title", &mut settings.title),
            ("Column Header", &mut settings.header),
            ("Footer", &mut settings.footer),
            ("Expandable", &mut settings.expandable),
            ("Checkbox", &mut settings.selection),
        ][..],
        &mut [
            ("Fixed Header", &mut settings.scroll_y),
            ("Has Data", &mut settings.has_data),
            ("Ellipsis", &mut settings.ellipsis),
        ][..],
    ] {
        let group_size = ((width / 137.0) as usize).max(1);
        for line in group.chunks_mut(group_size) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 9.0;
                for (label, value) in line {
                    typography(ui, TextKind::Body, format!("{label}:"));
                    switch(ui, "", value).accessible_name(*label);
                }
            });
        }
        ui.add_space(4.0);
    }
    ui.horizontal_wrapped(|ui| {
        choices(
            ui,
            id,
            "Size",
            &["Large", "Medium", "Small"],
            &mut settings.size,
        );
    });
    ui.horizontal_wrapped(|ui| {
        choices(
            ui,
            id,
            "Table Scroll",
            &["Unset", "Scroll", "Fixed Columns"],
            &mut settings.scroll_x,
        );
        choices(
            ui,
            id,
            "Table Layout",
            &["Unset", "Fixed"],
            &mut settings.layout,
        );
    });
    ui.horizontal_wrapped(|ui| {
        choices(
            ui,
            id,
            "Pagination Top",
            &["TopStart", "TopCenter", "TopEnd", "None"],
            &mut settings.top,
        );
        choices(
            ui,
            id,
            "Pagination Bottom",
            &["BottomStart", "BottomCenter", "BottomEnd", "None"],
            &mut settings.bottom,
        );
    });
    ui.add_space(12.0);
    spin_nested(
        ui,
        id.with("loading"),
        SpinOptions {
            spinning: settings.loading,
            ..Default::default()
        },
        |ui| {
            pager(
                ui,
                id.with("top pager"),
                settings.top,
                settings.size,
                settings.has_data,
                width,
            );
            if settings.title {
                caption(ui, "Here is title", width, settings.size);
            }
            dynamic_table(ui, id, width, &mut settings);
            if settings.footer {
                caption(ui, "Here is footer", width, settings.size);
            }
            pager(
                ui,
                id.with("bottom pager"),
                settings.bottom,
                settings.size,
                settings.has_data,
                width,
            );
        },
    );
    ui.data_mut(|data| data.insert_temp(id, settings));
}

/// Paint a table caption. Example: "Here is footer" occupies a full-width band.
fn caption(ui: &mut Ui, value: &str, width: f32, size: usize) {
    let inset = [16_i8, 12, 8][size];
    Frame::new()
        .fill(egui_antd::Theme::current(ui).hover_fill)
        .inner_margin(inset)
        .show(ui, |ui| {
            ui.set_min_width((width - 2.0 * f32::from(inset)).max(1.0));
            typography(ui, TextKind::Body, value);
        });
}

/// Show the single page for the generated data. Example: Small uses a 24-point page button.
fn pager(ui: &mut Ui, id: Id, position: usize, size: usize, has_data: bool, width: f32) {
    let Some(&align) = [Align::Min, Align::Center, Align::Max].get(position) else {
        return;
    };
    ui.add_space(12.0);
    ui.allocate_ui_with_layout(
        egui::vec2(width, 0.0),
        egui::Layout::top_down(Align::Min),
        |ui| {
            ui.set_max_width(width);
            pagination_with(
                ui,
                id,
                if has_data { 10 } else { 0 },
                &mut PaginationState::default(),
                PaginationOptions {
                    align,
                    size: Some([Size::Large, Size::Middle, Size::Small][size]),
                    ..Default::default()
                },
            );
        },
    );
    ui.add_space(12.0);
}

/// Apply the selected controls to the table viewport and its data.
fn dynamic_table(ui: &mut Ui, id: Id, width: f32, settings: &mut Settings) {
    let records: Vec<_> = (0..10)
        .map(|id| Record {
            id,
            age: id * 10 + 2,
            address: format!("New York No. {id} Lake Park"),
        })
        .collect();
    let width = width * if settings.scroll_x == 0 { 0.997 } else { 1.2 };
    let width =
        width - 48.0 * (usize::from(settings.selection) + usize::from(settings.expandable)) as f32;
    let widths = if settings.layout == 1 || settings.scroll_y {
        [0.25; 4]
    } else {
        [0.20, 0.13, 0.37, 0.30]
    };
    let columns = [
        (
            "Name",
            (|ui: &mut Ui, _: &Record| {
                typography(ui, TextKind::Body, "John Brown");
            }) as fn(&mut Ui, &Record),
        ),
        ("Age", |ui, row: &Record| {
            typography(ui, TextKind::Body, row.age.to_string());
        }),
        (
            "Address",
            if settings.ellipsis {
                |ui, row: &Record| {
                    table_cell_ellipsis(ui, &row.address, ui.available_width(), true);
                }
            } else {
                |ui, row: &Record| {
                    typography(ui, TextKind::Body, &row.address);
                }
            },
        ),
        ("Action", |ui, _| {
            actions(ui);
        }),
    ];
    let columns = std::array::from_fn::<_, 4, _>(|index| {
        let (title, cell) = columns[index];
        TableColumn {
            title,
            cell,
            width: Some((width * widths[index]).max(64.0)),
            sort: match index {
                1 => Some(|left, right| left.age.cmp(&right.age)),
                3 => Some(|_, _| std::cmp::Ordering::Equal),
                _ => None,
            },
            sort_priority: None,
            filter: (index == 2).then_some(TableFilter {
                options: &[
                    TableFilterOption {
                        label: "London",
                        value: "London",
                    },
                    TableFilterOption {
                        label: "New York",
                        value: "New York",
                    },
                ],
                panel: TableFilterPanel::Menu,
                multiple: true,
                searchable: false,
                apply_on_close: true,
                matches: |row: &Record, value| row.address.starts_with(value),
            }),
        }
    });
    let row_height = [55.0, 47.0, 39.0][settings.size];
    let height = if settings.scroll_y {
        240.0
    } else if !settings.has_data {
        65.0
    } else {
        row_height * 10.0
            + 55.0
                * if settings.expandable {
                    settings.expanded.len()
                } else {
                    0
                } as f32
    };
    use TableColumnPin::{End, Scroll, Start};
    Table {
        id: id.with("configurable table"),
        rows: if settings.has_data { &records } else { &[] },
        columns: &columns,
        row_key: |row| row.id,
        row_label: |row| format!("John Brown {}", row.id),
        selectable: settings.selection,
        page_size: None,
    }
    .show_with(
        ui,
        &mut settings.table,
        TableOptions {
            selection: TableSelection::default(),
            body: TableBody::Virtual {
                viewport: &TableViewport {
                    height,
                    row_height,
                    pins: if settings.scroll_x == 2 {
                        &[Start, Scroll, Scroll, End]
                    } else {
                        &[]
                    },
                    row_numbers: false,
                    span: None,
                    max_row_span: 1,
                    scroll_to_row: None,
                },
                features: TableViewportFeatures {
                    show_header: settings.header,
                    bordered: settings.bordered,
                    cell_padding: (settings.size != 0).then_some(8.0),
                    expansion: settings.expandable.then_some(TableViewportExpansion {
                        expanded: &mut settings.expanded,
                        detail_height: 55.0,
                        options: TableExpansion::new(&|ui, row: &Record| {
                            typography(
                                ui,
                                TextKind::Body,
                                format!(
                                    "My name is John Brown, I am {} years old, living in {}.",
                                    row.age, row.address
                                ),
                            );
                        }),
                    }),
                    ..Default::default()
                },
                tree: None,
            },
        },
    )
    .viewport;
}

/// Draw the official example's two presentation-only row actions.
fn actions(ui: &mut Ui) {
    ui.horizontal(|ui| {
        for label in ["Delete", "More actions"] {
            let mut button = Button::new(label)
                .color(ButtonColor::Primary)
                .variant(ButtonVariant::Link)
                .style(egui_antd::ButtonStyle {
                    padding_x: Some(0.0),
                    ..Default::default()
                });
            if label == "More actions"
                && let Some(icon) = OfficialIcon::find("down", IconStyle::Outlined)
            {
                button = button.icon(icon, IconPlacement::End);
            }
            ui.add(button);
        }
    });
}
