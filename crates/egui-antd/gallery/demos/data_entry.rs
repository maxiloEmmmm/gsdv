use std::{collections::BTreeSet, sync::OnceLock};

#[path = "form_control.rs"]
mod form_control;
#[path = "form_examples.rs"]
mod form_examples;
#[path = "form_paths.rs"]
mod form_paths;
#[path = "form_provider.rs"]
mod form_provider;
#[path = "form_transform.rs"]
mod form_transform;
#[path = "table_dynamic.rs"]
mod table_dynamic;
#[path = "table_interactions.rs"]
mod table_interactions;
#[path = "table_layouts.rs"]
mod table_layouts;
#[path = "table_options.rs"]
mod table_options;
#[path = "table_virtual_examples.rs"]
mod table_virtual_examples;
#[path = "table_wrapping.rs"]
mod table_wrapping;
pub use table_wrapping::WrappingTable;
#[path = "transfer_table.rs"]
mod transfer_table;
#[path = "transfer_tree.rs"]
mod transfer_tree;
#[path = "upload_examples.rs"]
mod upload_examples;

use egui::{Color32, Id, Key, Ui};
use egui_antd::{
    Button, ControlledForm, FormEvent, FormField, FormIssue, FormLayout, FormLayoutOptions,
    FormList, FormListAction, FormListRow, FormState, FormTrigger, IncomingUpload, Input,
    InputStatus, Size, Table, TableBody, TableColumn, TableColumnPin, TableFilter,
    TableFilterAction, TableFilterNode, TableFilterOption, TableFilterPanel, TableOptions,
    TableSelection, TableSelectionMode, TableSpan, TableState, TableViewport,
    TableViewportFeatures, Transfer, TransferItem, TransferState, Upload, UploadAction, UploadFile,
    UploadOptions, UploadPicture, UploadPictureLayout, UploadRejection, UploadRejectionReason,
    UploadSelection, UploadStatus, UploadView, UploadViewOptions,
};

/// Route a gallery page to a data component. Example: `show(ui, "form") → true`.
pub fn show(ui: &mut Ui, slug: &str) -> bool {
    match slug {
        "form" => form_demo(ui),
        "transfer" => transfer_demo(ui),
        "upload" => upload_demo(ui),
        _ => return false,
    }
    true
}

/// Profile values retained by the form owner.
#[derive(Clone, Default)]
struct ProfileDemo {
    /// Name entered by the user.
    name: String,
    /// Email entered by the user.
    email: String,
    /// User-provided email confirmation.
    confirmation: String,
}

/// Validate required fields and show errors until the user fixes them.
fn form_demo(ui: &mut Ui) {
    let id = ui.make_persistent_id("profile form");
    let page_id = id.with("examples");
    let mut page = ui
        .data(|data| data.get_temp::<usize>(page_id))
        .unwrap_or_default();
    egui_antd::segmented(
        ui,
        &[
            "Profile",
            "Dynamic list",
            "Form provider",
            "Nested fields",
            "Field controls",
            "Date value",
            "Examples",
        ],
        &mut page,
    );
    ui.data_mut(|data| data.insert_temp(page_id, page));
    if page == 1 {
        passenger_list_demo(ui, id.with("passengers"));
        return;
    }
    if page == 2 {
        form_provider::show(ui, id.with("provider"));
        return;
    }
    if page == 3 {
        form_paths::show(ui, id.with("paths"));
        return;
    }
    if page == 4 {
        form_control::show(ui, id.with("controls"));
        return;
    }
    if page == 5 {
        form_transform::show(ui, id.with("transform"));
        return;
    }
    if page == 6 {
        form_examples::show(ui, id.with("examples content"));
        return;
    }
    let mut state = ui
        .data(|data| data.get_temp::<FormState<ProfileDemo>>(id))
        .unwrap_or_else(|| FormState::new(ProfileDemo::default()));
    let mode = id.with("confirmation");
    let mut confirms = ui
        .data(|data| data.get_temp::<bool>(mode))
        .unwrap_or_default();
    let saved_id = id.with("saved");
    let layout_id = id.with("layout");
    let mut layout = ui
        .data(|data| data.get_temp::<usize>(layout_id))
        .unwrap_or_default();
    let mut saved = ui
        .data(|data| data.get_temp::<bool>(saved_id))
        .unwrap_or_default();
    let fields: [FormField<'_, ProfileDemo>; 3] = [
        FormField {
            name: "name",
            label: "Name",
            required: true,
            value: |profile| &mut profile.name,
            rules: &[|profile| issue(profile.name.trim().is_empty(), "Enter your name")],
            trigger: FormTrigger::Change,
            dependencies: &[],
        },
        FormField {
            name: "email",
            label: "Email",
            required: true,
            value: |profile| &mut profile.email,
            rules: &[|profile| issue(!profile.email_valid(), "Enter a valid email address")],
            trigger: FormTrigger::Blur,
            dependencies: &[],
        },
        FormField {
            name: "confirmation",
            label: "Confirm email",
            required: true,
            value: |profile| &mut profile.confirmation,
            rules: &[|profile| {
                issue(
                    profile.confirmation != profile.email || profile.confirmation.is_empty(),
                    "Email addresses must match",
                )
            }],
            trigger: FormTrigger::Change,
            dependencies: &["email"],
        },
    ];
    ui.horizontal_wrapped(|ui| {
        if egui_antd::checkbox(ui, "Require confirmation", &mut confirms).changed() {
            saved = false;
            ui.data_mut(|data| data.insert_temp(mode, confirms));
        }
        if ui.add(Button::new("Fill example")).clicked() {
            state.values = ProfileDemo {
                name: "Avery".into(),
                email: "avery@example.com".into(),
                confirmation: "avery@example.com".into(),
            };
            state.validate(&fields[..if confirms { 3 } else { 2 }]);
            saved = false;
        }
        if confirms && ui.add(Button::new("Change email")).clicked() {
            state.values.email = "avery.updated@example.com".into();
            saved = false;
        }
    });
    egui_antd::segmented(ui, &["Vertical", "Horizontal", "Inline"], &mut layout);
    let event = ControlledForm {
        id,
        fields: &fields[..if confirms { 3 } else { 2 }],
        enabled: true,
    }
    .show_with_layout(
        ui,
        &mut state,
        FormLayoutOptions {
            layout: [
                FormLayout::Vertical,
                FormLayout::Horizontal,
                FormLayout::Inline,
            ][layout],
            input_width: if layout == 2 { 140.0 } else { 320.0 },
            ..Default::default()
        },
    );
    if let Some(event) = event {
        saved = event == FormEvent::Finish;
    }
    if saved {
        demo_text_color(ui, "Profile saved", egui::Color32::from_rgb(56, 158, 13));
    }
    ui.data_mut(|data| {
        data.insert_temp(id, state);
        data.insert_temp(layout_id, layout);
        data.insert_temp(saved_id, saved);
    });
}

/// Controlled passenger fields for the dynamic Form.List example.
#[derive(Clone, Default)]
struct PassengerListDemo {
    /// Dynamic rows with identities independent of their positions.
    rows: Vec<FormListRow<String>>,
    /// Sequence used to allocate new row IDs.
    next: usize,
    /// Whether submit has revealed the validation feedback.
    submitted: bool,
    /// Saved names for the success result.
    saved: Option<String>,
}

/// Render the upstream dynamic-row pattern. Example: Add field at head inserts a populated first row.
fn passenger_list_demo(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data_mut(|data| data.remove_temp::<PassengerListDemo>(id))
        .unwrap_or_default();
    let event = FormList {
        id,
        label: "Passengers",
        add_label: "Add field",
        prepend_label: Some("Add field at head"),
        error: (state.submitted && state.rows.len() < 2).then_some("At least 2 passengers"),
        min_rows: 1,
        max_rows: None,
        movable: true,
        enabled: true,
    }
    .show(ui, &mut state.rows, |ui, row| {
        let empty = row.value.trim().is_empty();
        let label = "Passenger name";
        let response = egui_antd::form_field(
            ui,
            "",
            false,
            (state.submitted && empty)
                .then_some((InputStatus::Error, "Please enter a passenger name")),
            |ui, _, status| {
                ui.add(
                    Input::new(&mut row.value)
                        .width(260.0)
                        .status(status)
                        .placeholder("passenger name"),
                )
                .accessible_name(label)
            },
        );
        if response.changed() {
            state.saved = None;
        }
    });
    if let Some(event) = event {
        state.saved = None;
        match event {
            FormListAction::Append | FormListAction::Prepend => {
                state.next += 1;
                let prepend = event == FormListAction::Prepend;
                let row = FormListRow {
                    id: id.with(state.next),
                    value: if prepend {
                        "The head item".into()
                    } else {
                        String::new()
                    },
                };
                let index = if prepend { 0 } else { state.rows.len() };
                state.rows.insert(index, row);
            }
            FormListAction::Remove(key) => state.rows.retain(|row| row.id != key),
            FormListAction::Move(source, destination) => {
                let from = state.rows.iter().position(|row| row.id == source);
                let to = state.rows.iter().position(|row| row.id == destination);
                if let (Some(from), Some(to)) = (from, to) {
                    let row = state.rows.remove(from);
                    state.rows.insert(to, row);
                }
            }
        }
        ui.ctx().request_repaint();
    }
    if ui.add(Button::primary("Submit passengers")).clicked() {
        state.submitted = true;
        if state.rows.len() >= 2 && state.rows.iter().all(|row| !row.value.trim().is_empty()) {
            state.saved = Some(
                state
                    .rows
                    .iter()
                    .map(|row| row.value.trim())
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
        ui.ctx().request_repaint();
    }
    if let Some(saved) = &state.saved {
        demo_text(ui, format!("Saved passengers {saved}"), false);
    }
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Return a blocking field issue when its predicate fails. Example: empty name requests a name.
fn issue(failed: bool, message: &str) -> Option<FormIssue> {
    failed.then(|| FormIssue {
        status: InputStatus::Error,
        message: message.into(),
    })
}

impl ProfileDemo {
    /// Accept a non-empty local part and dotted domain in the demo email field.
    fn email_valid(&self) -> bool {
        self.email
            .trim()
            .split_once('@')
            .is_some_and(|(local, domain)| {
                !local.is_empty()
                    && domain
                        .split_once('.')
                        .is_some_and(|(host, suffix)| !host.is_empty() && !suffix.is_empty())
                    && !domain.contains('@')
                    && !self.email.chars().any(char::is_whitespace)
            })
    }
}

/// Example row for a list of users.
struct Person {
    /// Stable row identifier.
    id: u32,
    /// Displayed name.
    name: &'static str,
    /// Team name.
    team: &'static str,
    /// Number of completed reviews.
    reviews: u32,
}

/// Demonstrate controlled filtering and sorting with stable selection. Example: "Clear filters" keeps the Reviews sort.
pub fn table_demo(ui: &mut Ui, wrapping: &mut WrappingTable) {
    let case_id = ui.make_persistent_id("table examples");
    let mut case = ui
        .data(|data| data.get_temp::<usize>(case_id))
        .unwrap_or_default();
    let examples = [
        "Table",
        "Editable cells",
        "Drag sorting",
        "Nested tables",
        "Drag handle",
        "Density",
        "Empty table",
        "Shared columns",
        "Editable rows",
        "Drag columns",
        "Auto height",
        "Ajax",
        "Fixed gaps",
        "Semantic styles",
        "Pager placement",
        "Hidden columns",
        "Bordered with captions",
        "Expand all",
        "Text filter",
        "Grouped names",
        "Ellipsis",
        "Tree data",
        "Fixed header",
        "Fixed columns",
        "Fixed columns and header",
        "Summary",
        "Virtual list",
        "Ordered utility columns",
        "Merged contact cells",
        "Nested production tables",
        "Dynamic settings",
        "Variable row heights",
    ];
    if let Some(selected) =
        egui_antd::dropdown(ui, examples.get(case).unwrap_or(&examples[0]), &examples)
    {
        case = selected;
    }
    ui.data_mut(|data| data.insert_temp(case_id, case));
    match case {
        1 => return table_interactions::editable(ui, case_id.with("editable")),
        2 => return table_interactions::sortable(ui, case_id.with("sortable")),
        3 => return table_interactions::nested(ui, case_id.with("nested")),
        4 => return table_interactions::sortable_handle(ui, case_id.with("handle")),
        5 => return table_interactions::density(ui, case_id.with("density")),
        6 => return table_interactions::custom_empty(ui, case_id.with("empty")),
        7 => return table_interactions::shared_columns(ui, case_id.with("shared columns")),
        8 => return table_interactions::editable_rows(ui, case_id.with("editable rows")),
        9 => return table_layouts::draggable_columns(ui, case_id.with("drag columns")),
        10 => return table_layouts::auto_height(ui, case_id.with("auto height")),
        11 => return table_layouts::ajax(ui, case_id.with("ajax")),
        12 => return table_layouts::gapped_pins(ui, case_id.with("fixed gaps")),
        13 => return table_layouts::semantic_styles(ui, case_id.with("semantic styles")),
        14 => return table_options::pagers(ui, case_id.with("pager placement")),
        15 => return table_options::hidden(ui, case_id.with("hidden columns")),
        16 => return table_options::bordered(ui, case_id.with("bordered captions")),
        17 => return table_options::expand_all(ui, case_id.with("expand all")),
        18 => return table_options::text_filter(ui, case_id.with("text filter")),
        19 => return table_options::grouped_names(ui, case_id.with("grouped names")),
        20 => return table_options::ellipsis(ui, case_id.with("ellipsis")),
        21 => return table_options::family_tree(ui, case_id.with("tree data")),
        22 => return table_layouts::fixed_header(ui, case_id.with("fixed header")),
        23 => return table_layouts::fixed_columns(ui, case_id.with("fixed columns"), false),
        24 => {
            return table_layouts::fixed_columns(
                ui,
                case_id.with("fixed header and columns"),
                true,
            );
        }
        25 => return table_layouts::summary(ui, case_id.with("summary")),
        26 => return table_virtual_examples::virtual_list(ui, case_id.with("virtual list")),
        27 => return table_options::ordered_utilities(ui, case_id.with("ordered utility columns")),
        28 => return table_options::merged_contacts(ui, case_id.with("merged contact cells")),
        29 => {
            return table_interactions::nested_production(
                ui,
                case_id.with("nested production tables"),
            );
        }
        30 => return table_dynamic::dynamic(ui, case_id.with("dynamic settings")),
        31 => return wrapping.show(ui),
        _ => {}
    }
    let mode_id = ui.make_persistent_id("virtual table mode");
    let (mut virtual_mode, mut radio, mut disable) = ui
        .data(|data| data.get_temp::<(bool, bool, bool)>(mode_id))
        .unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        egui_antd::checkbox(ui, "Virtual table", &mut virtual_mode);
        egui_antd::checkbox(ui, "Single row selection", &mut radio);
        egui_antd::checkbox(ui, "Disable archived rows", &mut disable);
    });
    ui.data_mut(|data| data.insert_temp(mode_id, (virtual_mode, radio, disable)));
    let mode = if radio {
        TableSelectionMode::Radio
    } else {
        TableSelectionMode::Checkbox
    };
    if virtual_mode {
        virtual_table_demo(ui, mode, disable);
        return;
    }
    const PEOPLE: &[Person] = &[
        Person {
            id: 14,
            name: "Grace Hopper",
            team: "Engineering",
            reviews: 12,
        },
        Person {
            id: 28,
            name: "Katherine Johnson",
            team: "Research",
            reviews: 8,
        },
        Person {
            id: 13,
            name: "Ada Lovelace",
            team: "Design",
            reviews: 20,
        },
        Person {
            id: 30,
            name: "Hedy Lamarr",
            team: "Research",
            reviews: 5,
        },
        Person {
            id: 34,
            name: "Radia Perlman",
            team: "Engineering",
            reviews: 11,
        },
        Person {
            id: 41,
            name: "Mary Jackson",
            team: "Research",
            reviews: 9,
        },
        Person {
            id: 43,
            name: "Margaret Hamilton",
            team: "Engineering",
            reviews: 6,
        },
    ];
    let id = ui.make_persistent_id("review table");
    let mut state = ui
        .data_mut(|data| data.remove_temp::<TableState<u32>>(id))
        .unwrap_or_default();
    let reload_id = id.with("reload selected rows");
    let mut reload = ui.data(|data| data.get_temp::<f64>(reload_id));
    let now = ui.input(|input| input.time);
    if reload.is_some_and(|deadline| now >= deadline) {
        reload = None;
        state.selected.clear();
    }
    ui.horizontal_wrapped(|ui| {
        if ui
            .add(
                Button::primary("Reload")
                    .enabled(!state.selected.is_empty())
                    .loading(reload.is_some()),
            )
            .clicked()
        {
            reload = Some(now + 1.0);
        }
        if ui.add(Button::new("Sort reviews")).clicked() {
            state.clear_sorters();
            state.sort = Some((2, true));
        }
        if ui.add(Button::new("Clear filters")).clicked() {
            state.clear_filters();
        }
        if ui.add(Button::new("Clear filters and sorters")).clicked() {
            state.clear_filters();
            state.clear_sorters();
        }
    });
    if let Some(deadline) = reload {
        ui.data_mut(|data| data.insert_temp(reload_id, deadline));
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(
                (deadline - now).max(0.0),
            ));
    } else {
        ui.data_mut(|data| data.remove::<f64>(reload_id));
    }
    let columns = [
        TableColumn {
            title: "Name",
            width: Some(170.0),
            cell: |ui, person: &Person| {
                demo_text(ui, person.name, false);
            },
            sort: Some(|a, b| a.name.cmp(b.name)),
            sort_priority: None,
            filter: Some(TableFilter {
                options: &[
                    TableFilterOption {
                        label: "Grace",
                        value: "Grace",
                    },
                    TableFilterOption {
                        label: "Katherine",
                        value: "Katherine",
                    },
                    TableFilterOption {
                        label: "Mary",
                        value: "Mary",
                    },
                ],
                panel: TableFilterPanel::Menu,
                multiple: true,
                searchable: true,
                apply_on_close: true,
                matches: |person, value| person.name.starts_with(value),
            }),
        },
        TableColumn {
            title: "Team",
            width: Some(146.0),
            cell: |ui, person: &Person| {
                demo_text(ui, person.team, false);
            },
            sort: Some(|a, b| a.team.cmp(b.team)),
            sort_priority: Some(2),
            filter: Some(TableFilter {
                options: &[],
                panel: TableFilterPanel::Tree(&[
                    TableFilterNode {
                        label: "Product teams",
                        value: None,
                        children: &[
                            TableFilterNode {
                                label: "Engineering",
                                value: Some("Engineering"),
                                children: &[],
                            },
                            TableFilterNode {
                                label: "Design",
                                value: Some("Design"),
                                children: &[],
                            },
                        ],
                    },
                    TableFilterNode {
                        label: "Research",
                        value: Some("Research"),
                        children: &[],
                    },
                ]),
                multiple: true,
                searchable: true,
                apply_on_close: true,
                matches: |person, value| person.team == value,
            }),
        },
        TableColumn {
            title: "Reviews",
            width: Some(140.0),
            cell: |ui, person: &Person| {
                demo_text(ui, person.reviews.to_string(), false);
            },
            sort: Some(|a, b| a.reviews.cmp(&b.reviews)),
            sort_priority: Some(1),
            filter: Some(TableFilter {
                options: &[],
                panel: TableFilterPanel::Custom(reviews_filter),
                multiple: false,
                searchable: false,
                apply_on_close: false,
                matches: |person, value| {
                    value
                        .parse::<u32>()
                        .is_ok_and(|minimum| person.reviews >= minimum)
                },
            }),
        },
    ];
    Table {
        id,
        rows: PEOPLE,
        columns: &columns,
        row_key: |person| person.id,
        row_label: |person| person.name.to_owned(),
        selectable: true,
        page_size: Some(3),
    }
    .show_with(
        ui,
        &mut state,
        TableOptions {
            selection: TableSelection {
                mode,
                disabled: if disable {
                    Some(|person: &Person| person.id == 14)
                } else {
                    None
                },
            },
            body: TableBody::default(),
        },
    );
    demo_text(ui, format!("{} rows selected", state.selected.len()), true);
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Sample record for the virtual table. Example: row 1000 has the stable ID 1000.
struct VirtualRecord {
    /// One-based immutable record ID.
    id: usize,
}

/// Show one thousand virtual records with pinned columns and merged cells.
fn virtual_table_demo(ui: &mut Ui, mode: TableSelectionMode, disable: bool) {
    use TableColumnPin::{End, Scroll, Start};
    static ROWS: OnceLock<Vec<VirtualRecord>> = OnceLock::new();
    let rows = ROWS.get_or_init(|| (1..=1000).map(|id| VirtualRecord { id }).collect());
    let id = ui.make_persistent_id("virtual projects");
    let mut state = ui
        .data_mut(|data| data.remove_temp::<TableState<usize>>(id))
        .unwrap_or_default();
    let details_id = id.with("details");
    let (mut show_details, mut expanded) = ui
        .data_mut(|data| data.remove_temp::<(bool, BTreeSet<usize>)>(details_id))
        .unwrap_or_default();
    egui_antd::checkbox(ui, "Expandable details", &mut show_details);
    let jump = ui.add(Button::new("Scroll to row 1000")).clicked();
    let cols: [TableColumn<'_, VirtualRecord>; 6] = [
        TableColumn {
            title: "Project",
            width: Some(150.0),
            sort: None,
            sort_priority: None,
            filter: None,
            cell: |ui, record| {
                demo_text(ui, format!("Project {:04}", record.id), false);
            },
        },
        TableColumn {
            title: "Program",
            width: Some(180.0),
            sort: None,
            sort_priority: None,
            filter: None,
            cell: |ui, record| {
                demo_text(ui, format!("Program {}", record.id.div_ceil(4)), false);
            },
        },
        TableColumn {
            title: "Owner",
            width: Some(170.0),
            sort: None,
            sort_priority: None,
            filter: None,
            cell: |ui, record| {
                demo_text(ui, format!("Owner {}", record.id), false);
            },
        },
        TableColumn {
            title: "Region",
            width: Some(160.0),
            sort: None,
            sort_priority: None,
            filter: None,
            cell: |ui, record| {
                demo_text(ui, format!("Region {}", record.id), false);
            },
        },
        TableColumn {
            title: "Budget",
            width: Some(220.0),
            sort: None,
            sort_priority: None,
            filter: None,
            cell: |ui, record| {
                demo_text(ui, format!("Budget {}", record.id * 150), false);
            },
        },
        TableColumn {
            title: "Status",
            width: Some(120.0),
            sort: None,
            sort_priority: None,
            filter: None,
            cell: |ui, record| {
                demo_text(ui, format!("Ready {}", record.id), false);
            },
        },
    ];
    let table = Table {
        id,
        rows,
        columns: &cols,
        row_key: |record| record.id,
        row_label: |record| format!("Project {:04}", record.id),
        selectable: true,
        page_size: None,
    };
    let options = TableViewport {
        height: 275.0,
        row_height: 55.0,
        pins: &[Start, Scroll, Scroll, Scroll, Scroll, End],
        row_numbers: true,
        span: Some(|_, index, column| match (index % 4, column) {
            (0, 1) => TableSpan {
                rows: 4,
                columns: 1,
            },
            (_, 1) => TableSpan {
                rows: 0,
                columns: 1,
            },
            (0, 2) => TableSpan {
                rows: 1,
                columns: 2,
            },
            _ => TableSpan::default(),
        }),
        max_row_span: 4,
        scroll_to_row: jump.then_some(999),
    };
    let selection = TableSelection {
        mode,
        disabled: if disable {
            Some(|record: &VirtualRecord| record.id == 1)
        } else {
            None
        },
    };
    let viewport = if show_details {
        table
            .show_with(
                ui,
                &mut state,
                TableOptions {
                    selection: selection,
                    body: TableBody::Virtual {
                        viewport: &options,
                        features: TableViewportFeatures {
                            expansion: Some(egui_antd::TableViewportExpansion {
                                expanded: &mut expanded,
                                options: egui_antd::TableExpansion::new(
                                    &|ui, record: &VirtualRecord| {
                                        demo_text(
                                            ui,
                                            format!("Project {:04} details", record.id),
                                            false,
                                        );
                                    },
                                ),
                                detail_height: 60.0,
                            }),
                            ..Default::default()
                        },
                        tree: None,
                    },
                },
            )
            .viewport
    } else {
        table
            .show_with(
                ui,
                &mut state,
                TableOptions {
                    selection: selection,
                    body: TableBody::Virtual {
                        viewport: &options,
                        features: Default::default(),
                        tree: None,
                    },
                },
            )
            .viewport
    };
    demo_text(ui, format!("{} selected", state.selected.len()), false);
    demo_text(
        ui,
        format!(
            "Rows {}–{} of {}",
            viewport.visible_rows.start + 1,
            viewport.visible_rows.end,
            rows.len()
        ),
        true,
    );
    ui.data_mut(|data| {
        data.insert_temp(id, state);
        data.insert_temp(details_id, (show_details, expanded));
    });
}

/// Render a custom threshold filter. Example: typing 10 and applying includes any row with at least ten reviews.
fn reviews_filter(
    ui: &mut Ui,
    values: &mut BTreeSet<String>,
    query: &mut String,
) -> TableFilterAction {
    let hint = "Minimum reviews";
    if query.is_empty()
        && let Some(value) = values.first()
    {
        query.clone_from(value);
    }
    let response = ui
        .add(
            Input::new(query)
                .size(Size::Small)
                .width(140.0)
                .placeholder(hint),
        )
        .accessible_name(hint);
    if response.changed() {
        values.clear();
        if query.parse::<u32>().is_ok() {
            values.insert(query.clone());
        }
    }
    let valid = query.is_empty() || query.parse::<u32>().is_ok();
    let enter = valid && response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
    let mut action = if enter {
        TableFilterAction::Confirm { close: true }
    } else {
        TableFilterAction::None
    };
    ui.horizontal(|ui| {
        if ui
            .add(Button::primary("Search").size(Size::Small).enabled(valid))
            .clicked()
        {
            action = TableFilterAction::Confirm { close: true };
        }
        if ui
            .add(Button::new("Filter").size(Size::Small).enabled(valid))
            .clicked()
        {
            action = TableFilterAction::Confirm { close: false };
        }
        if ui.add(Button::new("Reset").size(Size::Small)).clicked() {
            action = TableFilterAction::Reset {
                confirm: true,
                close: false,
            };
        }
        if ui.add(Button::new("Close").size(Size::Small)).clicked() {
            action = TableFilterAction::Close;
        }
    });
    action
}

/// Demonstrate searching, moving, and custom content. Example: reload from either footer.
fn transfer_demo(ui: &mut Ui) {
    let items = [
        TransferItem {
            key: 1,
            label: "Figma",
            description: "Design and prototyping",
            disabled: false,
        },
        TransferItem {
            key: 2,
            label: "Linear",
            description: "Issue tracking",
            disabled: false,
        },
        TransferItem {
            key: 3,
            label: "GitHub",
            description: "Source and issue tracking",
            disabled: false,
        },
        TransferItem {
            key: 4,
            label: "Archive",
            description: "Retired issue tracking",
            disabled: true,
        },
    ];
    let id = ui.make_persistent_id("project access");
    let mut state = ui
        .data_mut(|data| data.remove_temp::<TransferState<u32>>(id))
        .unwrap_or_default();
    let (mut one_way, mut paginate, mut disabled) = ui
        .data(|data| data.get_temp::<(bool, bool, bool)>(id.with("modes")))
        .unwrap_or_default();
    let validation = id.with("validation");
    let mut warning = ui
        .data(|data| data.get_temp::<bool>(validation))
        .unwrap_or(false);
    let custom_id = id.with("custom content");
    let mut custom = ui
        .data(|data| data.get_temp::<bool>(custom_id))
        .unwrap_or_default();
    let table_id = id.with("table body");
    let mut table = ui
        .data(|data| data.get_temp::<bool>(table_id))
        .unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        egui_antd::checkbox(ui, "One way", &mut one_way);
        egui_antd::checkbox(ui, "Paginate lists", &mut paginate);
        egui_antd::checkbox(ui, "Disable transfer", &mut disabled);
        egui_antd::checkbox(ui, "Warning status", &mut warning);
        egui_antd::checkbox(ui, "Custom rows and footer", &mut custom);
        egui_antd::checkbox(ui, "Table list", &mut table);
    });
    ui.data_mut(|data| data.insert_temp(id.with("modes"), (one_way, paginate, disabled)));
    ui.data_mut(|data| data.insert_temp(validation, warning));
    ui.data_mut(|data| data.insert_temp(custom_id, custom));
    ui.data_mut(|data| data.insert_temp(table_id, table));
    let mut reset = false;
    let mut render_row = |ui: &mut Ui, item: &TransferItem<'_, u32>, _| {
        egui_antd::typography(
            ui,
            egui_antd::TextKind::Body,
            format!("{} - {}", item.label, item.description),
        );
    };
    let mut render_footer = |ui: &mut Ui, side| {
        let (layout, label) = match side {
            egui_antd::TransferSide::Source => (
                egui::Layout::left_to_right(egui::Align::Center),
                "Left button reload",
            ),
            egui_antd::TransferSide::Target => (
                egui::Layout::right_to_left(egui::Align::Center),
                "Right button reload",
            ),
        };
        ui.with_layout(layout, |ui| {
            ui.add_space(8.0);
            reset |= ui.add(Button::new(label).size(Size::Small)).clicked();
        });
    };
    {
        let mut draw_table = |ui: &mut Ui, body: &mut egui_antd::TransferListBody<'_, '_, u32>| {
            transfer_table::draw(ui, body);
        };
        Transfer {
            id,
            items: &items,
            source_title: "Available",
            target_title: "Assigned",
            searchable: true,
            show_select_all: !table,
            filter_option: Some(|query, item| {
                let query = query.trim().to_lowercase();
                item.label.to_lowercase().contains(&query)
                    || item.description.to_lowercase().contains(&query)
            }),
            one_way,
            page_size: paginate.then_some(2),
        }
        .show_with(
            ui,
            &mut state,
            egui_antd::TransferPresentation {
                disabled,
                select_all_labels: if custom {
                    [
                        Some(egui_antd::TransferSelectAllLabel::Text("Select all")),
                        Some(egui_antd::TransferSelectAllLabel::Draw(&|ui, counts| {
                            egui_antd::typography(
                                ui,
                                egui_antd::TextKind::Body,
                                format!("{}/{}", counts.selected, counts.total),
                            );
                        })),
                    ]
                } else {
                    [None; 2]
                },
                status: if warning {
                    egui_antd::InputStatus::Warning
                } else {
                    egui_antd::InputStatus::Normal
                },
                ..Default::default()
            },
            if custom || table {
                egui_antd::TransferRendering {
                    section_size: Some(egui::vec2(250.0, 300.0)),
                    row: custom.then_some(&mut render_row),
                    footer: custom.then_some(egui_antd::TransferFooter {
                        height: 41.0,
                        draw: &mut render_footer,
                    }),
                }
            } else {
                egui_antd::TransferRendering::default()
            },
            if table { Some(&mut draw_table) } else { None },
            [None, None],
        );
    }
    if reset {
        state = TransferState::default();
        ui.ctx().request_repaint();
    }
    demo_text(
        ui,
        format!("{} tools assigned", state.target_keys().len()),
        true,
    );
    ui.data_mut(|data| data.insert_temp(id, state));
    egui_antd::divider(ui, Some("Tree Transfer"));
    let show_tree_id = id.with("show tree transfer");
    let mut show_tree = ui
        .data(|data| data.get_temp::<bool>(show_tree_id))
        .unwrap_or_default();
    if egui_antd::checkbox(ui, "Show Tree Transfer example", &mut show_tree).changed() {
        ui.data_mut(|data| data.insert_temp(show_tree_id, show_tree));
    }
    if !show_tree {
        return;
    }
    let tree_id = id.with("tree transfer state");
    let mut tree = ui
        .data_mut(|data| data.remove_temp::<TransferState<&'static str>>(tree_id))
        .unwrap_or_default();
    transfer_tree::show(ui, &mut tree);
    ui.data_mut(|data| data.insert_temp(tree_id, tree));
}

/// Controlled state for the file-picker and drop examples.
#[derive(Clone, Default)]
struct UploadDemo {
    /// Files and their current transfer status.
    files: Vec<UploadFile>,
    /// Outcomes of the most recent admission attempt.
    rejected: Vec<UploadRejection>,
    /// Whether the sample file selector is expanded.
    picker: bool,
    /// Whether one selection can add several files.
    multiple: bool,
    /// Whether accepting a new file replaces the current queue.
    replace: bool,
    /// Whether to use the Dragger or the standard upload button.
    trigger: usize,
    /// Attachments for the picture variants.
    pictures: Vec<UploadFile>,
    /// Stable image storage for list tiles and full-screen previews.
    thumbnail: Option<egui::TextureHandle>,
    /// Last file requested by the demo's download callback.
    download: Option<String>,
    /// Enable drag sorting for the active file list.
    sortable: bool,
    /// Sequence for stable keys, including duplicate file names.
    sequence: u64,
}

impl UploadDemo {
    /// Start with three existing file states. Example: prototype.fig shows 62%.
    fn new(id: Id) -> Self {
        Self {
            files: [
                ("release-notes.pdf", UploadStatus::Done),
                ("prototype.fig", UploadStatus::Uploading(0.62)),
                ("archive.zip", UploadStatus::Error),
            ]
            .into_iter()
            .map(|(name, status)| UploadFile {
                id: id.with(name),
                name: name.into(),
                status,
            })
            .collect(),
            rejected: Vec::new(),
            picker: false,
            multiple: true,
            replace: false,
            trigger: 0,
            pictures: [
                ("Mountain lake.png", UploadStatus::Done),
                ("Landscape preview.png", UploadStatus::Uploading(0.5)),
                ("Missing picture.png", UploadStatus::Error),
            ]
            .into_iter()
            .map(|(name, status)| UploadFile {
                id: id.with(name),
                name: name.into(),
                status,
            })
            .collect(),
            thumbnail: None,
            download: None,
            sortable: false,
            sequence: 0,
        }
    }

    /// Apply the selection to the active queue. Example: accepting a replacement clears old entries.
    fn receive<T>(&mut self, id: Id, selection: UploadSelection<T>) {
        let files = if self.trigger >= 2 {
            &mut self.pictures
        } else {
            &mut self.files
        };
        if selection.replace_existing {
            files.clear();
        }
        self.rejected = selection.rejected;
        for file in selection.accepted {
            self.sequence = self.sequence.wrapping_add(1);
            files.push(UploadFile {
                id: id.with(self.sequence),
                name: file.name,
                status: if self.trigger >= 2 {
                    UploadStatus::Done
                } else {
                    UploadStatus::Waiting
                },
            });
        }
    }
}

/// Apply the same rules to native drops and selected sample files. Example: images are rejected for this queue.
fn upload_demo(ui: &mut Ui) {
    let id = ui.make_persistent_id("release upload");
    if upload_examples::show(ui, id.with("examples")) {
        return;
    }
    let mut state = ui
        .data_mut(|data| data.remove_temp::<UploadDemo>(id))
        .unwrap_or_else(|| UploadDemo::new(id));
    ui.horizontal_wrapped(|ui| {
        egui_antd::checkbox(ui, "Allow multiple files", &mut state.multiple);
        egui_antd::checkbox(ui, "Replace existing file", &mut state.replace);
        egui_antd::checkbox(ui, "Sort files by dragging", &mut state.sortable);
    });
    if egui_antd::segmented(
        ui,
        &[
            "Dragger",
            "Upload button",
            "Picture",
            "Picture card",
            "Picture circle",
        ],
        &mut state.trigger,
    )
    .changed()
    {
        state.picker = false;
        state.rejected.clear();
        state.download = None;
    }
    let pictures = state.trigger >= 2;
    let options = UploadOptions {
        multiple: state.multiple,
        accept: if pictures { ".png" } else { ".md, .txt" },
        max_count: Some(if state.replace { 1 } else { 5 }),
    };
    demo_text(
        ui,
        format!(
            "Accepts {} · {} file capacity",
            if pictures { ".png" } else { ".md and .txt" },
            options.max_count.unwrap_or_default()
        ),
        true,
    );
    let upload = Upload {
        id,
        files: if pictures {
            &state.pictures
        } else {
            &state.files
        },
        enabled: true,
        options,
    };
    let texture = pictures.then(|| {
        state
            .thumbnail
            .get_or_insert_with(|| {
                ui.ctx().load_texture(
                    "upload-landscape",
                    super::visual::landscape(),
                    egui::TextureOptions::LINEAR,
                )
            })
            .clone()
    });
    let image = |key| {
        let texture = texture.as_ref()?;
        upload
            .files
            .iter()
            .find(|file| file.id == key && file.status != UploadStatus::Error)?;
        Some(UploadPicture {
            thumbnail: texture.id(),
            size: texture.resolution_vec2(),
            preview: None,
        })
    };
    let view = match state.trigger {
        0 => UploadView::Dragger,
        1 => UploadView::Button {
            label: "Choose files",
        },
        index => UploadView::Pictures {
            label: "Upload",
            layout: match index {
                2 => UploadPictureLayout::Picture,
                3 => UploadPictureLayout::PictureCard,
                _ => UploadPictureLayout::PictureCircle,
            },
            image: &image,
        },
    };
    let output = upload.show_with(
        ui,
        view,
        UploadViewOptions {
            sortable: state.sortable,
            downloadable: true,
            ..Default::default()
        },
    );
    if let Some(id) = output.download {
        state.download = upload
            .files
            .iter()
            .find(|file| file.id == id)
            .map(|file| file.name.clone());
    }
    if let Some((source, target)) = output.reorder {
        let files = if pictures {
            &mut state.pictures
        } else {
            &mut state.files
        };
        let from = files.iter().position(|file| file.id == source);
        let to = files.iter().position(|file| file.id == target);
        if let (Some(from), Some(to)) = (from, to) {
            let file = files.remove(from);
            files.insert(to, file);
            ui.ctx().request_repaint();
        }
    }
    match output.action {
        Some(UploadAction::Browse) => state.picker = true,
        Some(UploadAction::Dropped(dropped)) => {
            state.receive(id, dropped);
            ui.ctx().request_repaint();
        }
        Some(UploadAction::Remove(key)) => {
            let files = if pictures {
                &mut state.pictures
            } else {
                &mut state.files
            };
            files.retain(|file| file.id != key);
            ui.ctx().request_repaint();
        }
        None => {}
    }
    if state.picker {
        ui.horizontal_wrapped(|ui| {
            let mut picked: &[_] = &[];
            if pictures {
                if ui.add(Button::new("Attach mountain-lake.png")).clicked() {
                    picked = &["mountain-lake.png"];
                }
            } else {
                if ui.add(Button::new("Attach changelog.md")).clicked() {
                    picked = &["changelog.md"];
                }
                if ui.add(Button::new("Attach sample batch")).clicked() {
                    picked = &["summary.txt", "changelog.md", "photo.png"];
                }
            }
            if !picked.is_empty() {
                let files = picked.iter().map(|name| IncomingUpload {
                    name: name.to_string(),
                    mime_type: None,
                    value: (),
                });
                let count = if pictures {
                    state.pictures.len()
                } else {
                    state.files.len()
                };
                let selection = options.select(count, files);
                state.receive(id, selection);
                state.picker = false;
                ui.ctx().request_repaint();
            }
            if ui.add(Button::new("Cancel file selection")).clicked() {
                state.picker = false;
                ui.ctx().request_repaint();
            }
        });
    }
    for rejection in &state.rejected {
        let reason = match rejection.reason {
            UploadRejectionReason::FileType => "unsupported type",
            UploadRejectionReason::MultipleDisabled => "only one file can be selected",
            UploadRejectionReason::MaxCount => "file limit reached",
        };
        demo_text_color(
            ui,
            format!("{} — {reason}", rejection.name),
            egui_antd::Theme::current(ui).error.active,
        );
    }
    if let Some(name) = &state.download {
        demo_text(ui, format!("Download requested for {name}"), true);
    }
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Draw a gallery label using the Ant foreground or secondary ink.
fn demo_text(ui: &mut Ui, value: impl AsRef<str>, muted: bool) -> egui::Response {
    let kind = if muted {
        egui_antd::TextKind::Secondary
    } else {
        egui_antd::TextKind::Body
    };
    egui_antd::typography(ui, kind, value)
}

/// Allocate and paint a static label with its accessibility value.
fn demo_text_color(ui: &mut Ui, value: impl AsRef<str>, color: Color32) -> egui::Response {
    let font = egui_antd::ThemeMetrics::current(ui).font(Size::Middle);
    egui_antd::paint_text(ui, value, font, color)
}
