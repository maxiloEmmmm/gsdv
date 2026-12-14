use std::{collections::BTreeSet, env, fs, path::Path};

use egui::{Color32, Frame, Id, Key, Role, Ui, pos2};
use egui_antd::{
    Button, GridBreakpoint, Table, TableBody, TableColumn, TableColumnDisplay, TableColumnPin,
    TableExpansion, TableExpansionBehavior, TableFilter, TableFilterOption, TableFilterPanel,
    TableHeaderGroup, TableOptions, TablePresentation, TableRowIndex, TableScrollAlignment,
    TableScrollTo, TableSelection, TableSelectionAction, TableState, TableSummary,
    TableSummaryCell, TableSummaryPlacement, TableTree, TableViewport, TableViewportExpansion,
    TableViewportFeatures, TextKind, table_cell_ellipsis, typography,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use image::RgbaImage;

const BAR: &str = "Scroll table horizontally";
const ROWS: [usize; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
const GROUP_ROWS: [usize; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
const ADDRESS: &str = "New York No. 1 Lake Park, New York No. 1 Lake Park";

/// Show independently selectable virtual rows with disabled records and paging.
fn range_selection_demo(ui: &mut Ui, state: &mut TableState<usize>) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
    let columns = [TableColumn {
        title: "Record",
        width: Some(240.0),
        cell: record,
        sort: Some(usize::cmp),
        sort_priority: None,
        filter: None,
    }];
    let table = Table {
        id: Id::unique("range selection"),
        rows: &GROUP_ROWS,
        columns: &columns,
        row_key: fixture_key,
        row_label: |row| format!("Record {row}"),
        selectable: true,
        page_size: Some(8),
    };
    table
        .show_with(
            ui,
            state,
            TableOptions {
                selection: TableSelection {
                    disabled: Some(|row| *row == 3),
                    ..Default::default()
                },
                body: TableBody::Virtual {
                    viewport: &TableViewport {
                        height: 245.0,
                        row_height: 55.0,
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
}

/// Verify Shift through actual pointer events, including an unmounted anchor and disabled row.
#[test]
fn table_virtual_shift_selection_crosses_the_mounted_range() {
    let mut harness = Harness::builder()
        .with_size([520.0, 440.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(range_selection_demo, TableState::default());
    harness.run_steps(4);
    harness.get_by_label("Select Record 1").click();
    harness.run_steps(3);
    assert_eq!(harness.state().selected, BTreeSet::from([1]));

    harness.hover_at(pos2(200.0, 155.0));
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -205.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(8);
    assert!(harness.query_by_label("Select Record 1").is_none());
    harness
        .get_by_label("Select Record 7")
        .click_modifiers(egui::Modifiers::SHIFT);
    harness.run_steps(4);
    assert_eq!(harness.state().selected, BTreeSet::from([1, 2, 4, 5, 6, 7]));
    screenshot(&mut harness, "89-table-virtual-shift-selection");
    harness
        .get_by_label("Select Record 5")
        .click_modifiers(egui::Modifiers::SHIFT);
    harness.run_steps(4);
    assert_eq!(harness.state().selected, BTreeSet::from([1, 2, 4]));
    harness.get_by_label("Select Record 6").click();
    harness.run_steps(4);

    harness.get_by_label("Next page").click();
    harness.run_steps(4);
    harness
        .get_by_label("Select Record 10")
        .click_modifiers(egui::Modifiers::SHIFT);
    harness.run_steps(4);
    assert_eq!(harness.state().selected, BTreeSet::from([1, 2, 4, 6, 10]));
}

/// Drag the vertical overlay to its end and use the keyboard to return.
#[test]
fn table_virtual_vertical_scrollbar_drags_and_exposes_keyboard_navigation() {
    let mut harness = Harness::builder()
        .with_size([520.0, 440.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(range_selection_demo, TableState::default());
    harness.run_steps(4);
    let label = "Scroll table vertically";
    let track = harness.get_by_role_and_label(Role::ScrollBar, label).rect();
    assert_eq!(track.width(), 8.0);
    assert_eq!(track.height(), 245.0);
    let grab = pos2(track.center().x, track.top() + 68.0);
    let target = pos2(track.center().x, track.bottom() - 1.0);
    harness.hover_at(grab);
    harness.run_steps(3);
    let image = screenshot(&mut harness, "93-table-vertical-scrollbar");
    let pixel = |image: &RgbaImage, y: f32| image.get_pixel(track.center().x as u32, y as u32).0;
    assert!(pixel(&image, grab.y)[0] < pixel(&image, target.y)[0]);
    harness.drag_at(grab);
    harness.step();
    harness.hover_at(target);
    harness.run_steps(3);
    harness.drop_at(target);
    harness.run_steps(4);
    assert!(harness.query_by_label("Record 1").is_none());
    assert_eq!(
        harness
            .get_by_role_and_label(Role::ScrollBar, label)
            .accesskit_node()
            .numeric_value(),
        Some(195.0),
    );
    harness.get_by_label("Record 8");
    screenshot(&mut harness, "95-table-vertical-scrollbar-end");
    harness
        .get_by_role_and_label(Role::ScrollBar, label)
        .click();
    harness.run_steps(3);
    harness.key_press(Key::Home);
    harness.run_steps(4);
    harness.get_by_label("Record 1");
    assert_eq!(
        harness
            .get_by_role_and_label(Role::ScrollBar, label)
            .accesskit_node()
            .numeric_value(),
        Some(0.0),
    );
}

/// State for testing scroll resets and visibility in the virtual presentation.
struct ViewportDisplayDemo {
    /// Current sort, filters and page.
    table: TableState<usize>,
    /// Reported vertical offset after rendering.
    offset: f32,
    /// Scroll policy supplied by the host.
    reset: bool,
    /// Visibility flags for the header and row hover.
    decoration: bool,
}

/// Draw a virtual table tall enough to scroll on either page.
fn viewport_display_demo(ui: &mut Ui, state: &mut ViewportDisplayDemo) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
    let columns = [TableColumn {
        title: "Code",
        width: Some(280.0),
        cell: record,
        sort: Some(usize::cmp),
        sort_priority: None,
        filter: Some(TableFilter {
            options: &[TableFilterOption {
                label: "Even",
                value: "even",
            }],
            panel: TableFilterPanel::Menu,
            multiple: false,
            searchable: false,
            apply_on_close: true,
            matches: |row: &usize, _| row.is_multiple_of(2),
        }),
    }];
    let table = Table {
        id: Id::unique("viewport display defaults"),
        rows: &GROUP_ROWS,
        columns: &columns,
        row_key: fixture_key,
        row_label: |row| format!("Record {row}"),
        selectable: false,
        page_size: Some(8),
    };
    state.offset = table
        .show_with(
            ui,
            &mut state.table,
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Virtual {
                    viewport: &TableViewport {
                        height: 140.0,
                        row_height: 55.0,
                        pins: &[],
                        row_numbers: false,
                        span: None,
                        max_row_span: 1,
                        scroll_to_row: None,
                    },
                    features: TableViewportFeatures {
                        show_header: state.decoration,
                        row_hoverable: state.decoration,
                        scroll_to_first_row_on_change: state.reset,
                        ..TableViewportFeatures::default()
                    },
                    tree: None,
                },
            },
        )
        .viewport
        .scroll_offset
        .y;
}

/// Exercise wheel position across user sorting, paging and controlled filtering.
#[test]
fn table_viewport_scroll_policy_handles_sort_filter_and_page() {
    for reset in [true, false] {
        let mut harness = Harness::builder()
            .with_size([520.0, 360.0])
            .with_theme(egui::Theme::Light)
            .with_render_cursor(false)
            .build_ui_state(
                viewport_display_demo,
                ViewportDisplayDemo {
                    table: TableState::default(),
                    offset: 0.0,
                    reset,
                    decoration: true,
                },
            );
        harness.run_steps(4);
        for action in ["Code", "Next page", "filter"] {
            harness.hover_at(pos2(180.0, 130.0));
            harness.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -88.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            });
            harness.run_steps(5);
            assert!(harness.state().offset > 0.0);
            if action == "filter" {
                harness
                    .state_mut()
                    .table
                    .set_filter(0, BTreeSet::from(["even".to_owned()]));
            } else {
                harness.get_by_label(action).click();
            }
            harness.run_steps(5);
            assert_eq!(harness.state().offset == 0.0, reset);
        }
    }
}

/// Verify the absent header and unchanged row fill with pointer inside a row.
#[test]
fn table_viewport_hides_header_and_row_hover_independently_of_content() {
    let mut harness = Harness::builder()
        .with_size([520.0, 360.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            viewport_display_demo,
            ViewportDisplayDemo {
                table: TableState::default(),
                offset: 0.0,
                reset: true,
                decoration: true,
            },
        );
    harness.run_steps(4);
    let decorated = harness.get_by_label("Record 1").rect().center();
    harness.state_mut().decoration = false;
    harness.run_steps(4);
    assert!(harness.query_by_label("Code").is_none());
    assert!(harness.query_by_label("Filter Code").is_none());
    let plain = harness.get_by_label("Record 1").rect().center();
    assert!(decorated.y - plain.y >= 55.0);
    harness.hover_at(pos2(220.0, plain.y));
    harness.run_steps(4);
    let image = screenshot(&mut harness, "87-table-headerless-no-hover");
    assert_eq!(image.get_pixel(220, plain.y as u32).0, [255, 255, 255, 255]);
}

/// Render a paginated selection menu over one disabled record and one active filter.
fn bulk_demo(ui: &mut Ui, state: &mut TableState<usize>, virtual_body: bool) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
    let columns = [TableColumn {
        title: "Record",
        width: Some(240.0),
        cell: record,
        sort: None,
        sort_priority: None,
        filter: Some(TableFilter {
            options: &[TableFilterOption {
                label: "Even",
                value: "even",
            }],
            panel: TableFilterPanel::Menu,
            multiple: false,
            searchable: false,
            apply_on_close: true,
            matches: |row: &usize, filter| filter == "even" && row.is_multiple_of(2),
        }),
    }];
    let table = Table {
        id: Id::unique("bulk options table"),
        rows: &ROWS,
        columns: &columns,
        row_key: fixture_key,
        row_label: |row| format!("Record {row}"),
        selectable: true,
        page_size: Some(3),
    };
    let selection = TableSelection {
        disabled: Some(|row: &usize| *row == 2),
        ..TableSelection::default()
    };
    let actions = [
        TableSelectionAction::All,
        TableSelectionAction::Invert,
        TableSelectionAction::None,
        TableSelectionAction::Custom {
            label: "First enabled record",
            apply: |keys, checked| {
                if let Some(&key) = keys.first() {
                    checked.insert(key);
                }
            },
        },
    ];
    if virtual_body {
        table
            .show_with(
                ui,
                state,
                TableOptions {
                    selection: selection,
                    body: TableBody::Virtual {
                        viewport: &TableViewport {
                            height: 170.0,
                            row_height: 55.0,
                            pins: &[],
                            row_numbers: false,
                            span: None,
                            max_row_span: 1,
                            scroll_to_row: None,
                        },
                        features: TableViewportFeatures {
                            selection_actions: &actions,
                            ..TableViewportFeatures::default()
                        },
                        tree: None,
                    },
                },
            )
            .viewport;
    } else {
        table.show_with(
            ui,
            state,
            TableOptions {
                selection: selection,
                body: TableBody::Paged(TablePresentation {
                    selection_actions: &actions,
                    ..Default::default()
                }),
            },
        );
    }
}

/// Exercise all current matches, page inversion, locked records, and a caller action.
#[test]
fn table_bulk_selection_honors_filter_and_current_page() {
    for virtual_body in [false, true] {
        let mut state = TableState::default();
        state.selected.extend([1, 2]);
        state.set_filter(0, BTreeSet::from(["even".to_owned()]));
        let mut harness = Harness::builder()
            .with_size([740.0, 390.0])
            .with_theme(egui::Theme::Light)
            .with_render_cursor(false)
            .build_ui_state(move |ui, state| bulk_demo(ui, state, virtual_body), state);
        harness.run_steps(4);
        let trigger = harness.get_by_label("Selection menu").rect().center();
        for (index, (action, expected)) in [
            ("Select all data", BTreeSet::from([2, 4, 6, 8, 10, 12])),
            ("Invert current page", BTreeSet::from([2, 8, 10, 12])),
            ("Clear all data", BTreeSet::from([2])),
            ("First enabled record", BTreeSet::from([2, 4])),
        ]
        .into_iter()
        .enumerate()
        {
            harness.hover_at(trigger);
            harness.run_steps(30);
            if index == 0 {
                screenshot(
                    &mut harness,
                    if virtual_body {
                        "78-virtual-bulk-menu"
                    } else {
                        "77-table-bulk-menu"
                    },
                );
            }
            harness.get_by_label(action).click();
            harness.run_steps(5);
            assert_eq!(harness.state().selected, expected);
            harness.hover_at(pos2(600.0, 300.0));
            harness.run_steps(5);
        }
    }
}

/// Toggle between ordinary and virtual table routes with the same responsive columns.
#[derive(Default)]
struct ResponsiveDemo {
    /// Current sorting and pagination.
    table: TableState<usize>,
    /// Use a viewport when true.
    virtual_body: bool,
}

/// Draw the name at every width, age at Md, and a grouped address at Lg.
fn responsive_demo(ui: &mut Ui, state: &mut ResponsiveDemo) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
    let columns = [
        TableColumn {
            title: "Name",
            width: Some(180.0),
            cell: |ui, _: &usize| {
                typography(ui, TextKind::Body, "John Brown");
            },
            sort: None,
            sort_priority: None,
            filter: None,
        },
        TableColumn {
            title: "Age",
            width: Some(140.0),
            cell: |ui, _: &usize| {
                typography(ui, TextKind::Body, "32");
            },
            sort: Some(usize::cmp),
            sort_priority: None,
            filter: None,
        },
        TableColumn {
            title: "Address",
            width: Some(170.0),
            cell: |ui, _: &usize| {
                table_cell_ellipsis(ui, ADDRESS, 138.0, true);
            },
            sort: None,
            sort_priority: None,
            filter: None,
        },
    ];
    let table = Table {
        id: Id::unique("responsive columns"),
        rows: &[1],
        columns: &columns,
        row_key: fixture_key,
        row_label: |_| "John Brown".to_owned(),
        selectable: false,
        page_size: None,
    };
    let display = [
        TableColumnDisplay {
            column: 1,
            responsive: &[GridBreakpoint::Md],
        },
        TableColumnDisplay {
            column: 2,
            responsive: &[GridBreakpoint::Lg],
        },
    ];
    let groups = [TableHeaderGroup {
        title: "Location",
        columns: 2..3,
        children: &[],
    }];
    let selection = TableSelection::default();
    if state.virtual_body {
        table
            .show_with(
                ui,
                &mut state.table,
                TableOptions {
                    selection: selection,
                    body: TableBody::Virtual {
                        viewport: &TableViewport {
                            height: 55.0,
                            row_height: 55.0,
                            pins: &[],
                            row_numbers: false,
                            span: None,
                            max_row_span: 1,
                            scroll_to_row: None,
                        },
                        features: TableViewportFeatures {
                            headers: &groups,
                            column_display: &display,
                            ..TableViewportFeatures::default()
                        },
                        tree: None,
                    },
                },
            )
            .viewport;
    } else {
        table.show_with(
            ui,
            &mut state.table,
            TableOptions {
                selection: selection,
                body: TableBody::Paged(TablePresentation {
                    column_display: &display,
                    headers: &groups,
                    summary: None,
                    ..Default::default()
                }),
            },
        );
    }
}

/// Exercise breakpoints, nested visibility, sort preservation, and the complete overflow label.
#[test]
fn table_responsive_columns_and_ellipsis_follow_the_viewport() {
    for virtual_body in [false, true] {
        let mut harness = Harness::builder()
            .with_size([740.0, 350.0])
            .with_theme(egui::Theme::Light)
            .with_render_cursor(false)
            .build_ui_state(
                responsive_demo,
                ResponsiveDemo {
                    virtual_body,
                    ..ResponsiveDemo::default()
                },
            );
        harness.run_steps(3);
        harness.get_by_label("John Brown");
        assert!(harness.query_by_label("Age").is_none());
        assert!(harness.query_by_label("Location").is_none());
        if !virtual_body {
            screenshot(&mut harness, "72-responsive-small");
        }

        harness.set_size(egui::vec2(800.0, 350.0));
        harness.run_steps(4);
        harness.get_by_label("Age").click();
        harness.run_steps(3);
        assert!(harness.query_by_label("Address").is_none());
        assert_eq!(harness.state().table.sort, Some((1, false)));

        harness.set_size(egui::vec2(1_000.0, 350.0));
        harness.run_steps(4);
        harness.get_by_label("Location");
        harness.get_by_label("Age ↑");
        let label = harness.get_by_role_and_label(Role::Label, ADDRESS).rect();
        assert!(label.width() < 139.0);
        harness.hover_at(label.center());
        harness.run_steps(44);
        assert_eq!(harness.query_all_by_label(ADDRESS).count(), 2);
        screenshot(
            &mut harness,
            if virtual_body {
                "74-responsive-virtual-ellipsis"
            } else {
                "73-responsive-regular-ellipsis"
            },
        );

        harness.set_size(egui::vec2(740.0, 350.0));
        harness.run_steps(4);
        assert!(harness.query_by_label("Age ↑").is_none());
        assert!(harness.query_by_label("Location").is_none());
        assert_eq!(harness.state().table.sort, Some((1, false)));
    }
}

/// State used to submit one-shot requests to the grouped table.
#[derive(Default)]
struct GroupDemo {
    /// Ordering and current page.
    table: TableState<usize>,
    /// Pending request disappears after the next render.
    next: Option<TableScrollTo<usize>>,
    /// Most recent body offset.
    offset: f32,
    /// Host-owned detail rows.
    expanded: BTreeSet<usize>,
    /// Use the ordinary grid to verify the same group hierarchy.
    regular: bool,
}

/// Draw grouped columns with both pins and an indexed one-shot navigation target.
fn groups_demo(ui: &mut Ui, state: &mut GroupDemo) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
    let columns = [
        TableColumn {
            title: "Record",
            width: Some(128.0),
            cell: record,
            sort: None,
            sort_priority: None,
            filter: None,
        },
        TableColumn {
            title: "ID",
            width: Some(100.0),
            cell: |ui, row| {
                typography(ui, TextKind::Body, row.to_string());
            },
            sort: Some(usize::cmp),
            sort_priority: None,
            filter: None,
        },
        TableColumn {
            title: "Department",
            width: Some(170.0),
            cell: |ui, _| {
                typography(ui, TextKind::Body, "Infrastructure");
            },
            sort: None,
            sort_priority: None,
            filter: None,
        },
        TableColumn {
            title: "Building",
            width: Some(320.0),
            cell: |ui, _| {
                typography(ui, TextKind::Body, "Central");
            },
            sort: None,
            sort_priority: None,
            filter: None,
        },
        TableColumn {
            title: "Action",
            width: Some(108.0),
            cell: action,
            sort: None,
            sort_priority: None,
            filter: None,
        },
    ];
    let table = Table {
        id: Id::unique("grouped columns"),
        rows: &GROUP_ROWS,
        columns: &columns,
        row_key: fixture_key,
        row_label: |row| format!("Record {row}"),
        selectable: false,
        page_size: Some(8),
    };
    let headers = [TableHeaderGroup {
        title: "Organization",
        columns: 1..4,
        children: &[TableHeaderGroup {
            title: "Office",
            columns: 2..4,
            children: &[],
        }],
    }];
    if state.regular {
        table.show_with(
            ui,
            &mut state.table,
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Paged(TablePresentation {
                    headers: &headers,
                    summary: None,
                    ..Default::default()
                }),
            },
        );
        return;
    }
    // The fixture has static source data, so reusing the index also exercises
    // the matching row callback and slice across render passes.
    let index = GROUP_INDEX.get_or_init(|| TableRowIndex::new(&GROUP_ROWS, fixture_key));
    let output = table
        .show_with(
            ui,
            &mut state.table,
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Virtual {
                    viewport: &TableViewport {
                        height: 132.0,
                        row_height: 55.0,
                        pins: &[
                            TableColumnPin::Start,
                            TableColumnPin::Scroll,
                            TableColumnPin::Scroll,
                            TableColumnPin::Scroll,
                            TableColumnPin::End,
                        ],
                        row_numbers: false,
                        span: None,
                        max_row_span: 1,
                        scroll_to_row: None,
                    },
                    features: TableViewportFeatures {
                        headers: &headers,
                        expansion: Some(TableViewportExpansion {
                            expanded: &mut state.expanded,
                            options: TableExpansion::new(&|ui, row| {
                                typography(ui, TextKind::Body, format!("Details for record {row}"));
                            }),
                            detail_height: 40.0,
                        }),
                        expansion_behavior: TableExpansionBehavior {
                            show_expand_column: false,
                            ..TableExpansionBehavior::default()
                        },
                        index: Some(index),
                        scroll_to: state.next.take(),
                        ..TableViewportFeatures::default()
                    },
                    tree: None,
                },
            },
        )
        .viewport;
    state.offset = output.scroll_offset.y;
}

/// Exercise nested spans and leaf sorting in the ordinary paginated grid.
#[test]
fn table_groups_headers_in_the_ordinary_grid() {
    let mut harness = Harness::builder()
        .with_size([740.0, 720.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            groups_demo,
            GroupDemo {
                regular: true,
                ..GroupDemo::default()
            },
        );
    harness.run_steps(4);
    let organization = harness.get_by_label("Organization").rect();
    let office = harness.get_by_label("Office").rect();
    let department = harness.get_by_label("Department").rect();
    let first_record = harness.get_by_label("Record 1").rect();
    screenshot(&mut harness, "66-regular-grouped-headers");
    assert!(organization.bottom() < office.top());
    assert!(
        office.bottom() < department.top() && department.bottom() < first_record.top(),
        "office {office:?}, department {department:?}, record {first_record:?}"
    );
    harness.get_by_label("ID").click();
    harness.run_steps(3);
    harness.get_by_label("ID ↑").click();
    harness.run_steps(3);
    assert_eq!(
        harness.get_by_label("Record 16").rect().top(),
        first_record.top()
    );
    screenshot(&mut harness, "66-regular-grouped-headers");
}

/// Shared index built once for the grouped navigation fixture.
static GROUP_INDEX: std::sync::OnceLock<TableRowIndex<'static, usize, usize>> =
    std::sync::OnceLock::new();

/// Check group spans, independent leaf sorting, start/end pins, and indexed scroll alignment.
#[test]
fn table_groups_headers_and_locates_sorted_keys_in_their_page() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(groups_demo, GroupDemo::default());
    harness.run_steps(4);
    let group = harness.get_by_label("Organization").rect();
    let office = harness.get_by_label("Office").rect();
    let department = harness.get_by_label("Department").rect();
    let id = harness.get_by_label("ID").rect();
    let record = harness.get_by_label("Record").rect();
    let action = harness.get_by_label("Action").rect();
    assert!(group.bottom() < office.top() && office.bottom() < department.top());
    assert!(group.bottom() < id.top() && id.top() < department.top());
    assert!(group.top() < record.top() && record.top() < department.top());
    screenshot(&mut harness, "64-grouped-headers");

    harness.get_by_label(BAR).click();
    harness.key_press(Key::End);
    harness.run_steps(4);
    assert_eq!(harness.get_by_label("Record").rect(), record);
    assert_eq!(harness.get_by_label("Action").rect(), action);
    assert!(harness.get_by_label("Office").rect().left() < office.left());
    harness.key_press(Key::Home);
    harness.run_steps(3);
    harness.get_by_label("ID").click();
    harness.run_steps(3);
    harness.get_by_label("ID ↑").click();
    harness.run_steps(3);

    harness.state_mut().expanded.insert(8);
    harness.state_mut().next = Some(TableScrollTo::Key(6, TableScrollAlignment::End));
    harness.run_steps(4);
    assert_eq!(harness.state().table.page, 1);
    // Records 8, 7 and 6 require 165 points, plus the 40-point detail for record 8.
    assert_eq!(harness.state().offset, 73.0);
    harness.get_by_label("Record 6");
    screenshot(&mut harness, "65-grouped-key-scroll");

    harness.state_mut().next = Some(TableScrollTo::Key(6, TableScrollAlignment::Nearest));
    harness.run_steps(3);
    assert_eq!(harness.state().offset, 73.0);
    harness.state_mut().next = Some(TableScrollTo::Key(6, TableScrollAlignment::Start));
    harness.run_steps(3);
    assert_eq!(harness.state().offset, 150.0);
    harness.state_mut().next = Some(TableScrollTo::KeyOffset(6, 20.0));
    harness.run_steps(3);
    assert_eq!(harness.state().offset, 130.0);
    harness.state_mut().next = Some(TableScrollTo::Index(10, TableScrollAlignment::Center));
    harness.run_steps(3);
    assert_eq!(harness.state().offset, 111.5);
    harness.state_mut().next = Some(TableScrollTo::Top(5.0));
    harness.run_steps(3);
    assert_eq!(harness.state().offset, 5.0);
    harness.state_mut().next = Some(TableScrollTo::Key(99, TableScrollAlignment::Start));
    harness.run_steps(3);
    assert_eq!(harness.state().offset, 5.0);
}

/// Nested records for testing the tree table.
struct TreeRecord {
    /// Stable key across collapsed and expanded layouts.
    key: usize,
    /// Name displayed in the tree column.
    name: &'static str,
    /// Immediate nested records.
    children: &'static [TreeRecord],
}

const TREE_ROWS: &[TreeRecord] = &[
    TreeRecord {
        key: 1,
        name: "Operations",
        children: &[
            TreeRecord {
                key: 4,
                name: "Support",
                children: &[],
            },
            TreeRecord {
                key: 2,
                name: "Engineering",
                children: &[TreeRecord {
                    key: 3,
                    name: "Platform",
                    children: &[],
                }],
            },
        ],
    },
    TreeRecord {
        key: 5,
        name: "Planning",
        children: &[],
    },
];

/// Render a tree with a selectable page and one root per page.
fn tree_demo(ui: &mut Ui, state: &mut ExpansionDemo) {
    draw_tree_demo(ui, state, false, false);
}

/// Render the same tree with linked checkboxes and a disabled branch.
fn linked_tree_demo(ui: &mut Ui, state: &mut ExpansionDemo) {
    draw_tree_demo(ui, state, true, false);
}

/// Share record data and column geometry across the two tree selection modes.
fn draw_tree_demo(ui: &mut Ui, state: &mut ExpansionDemo, linked: bool, virtual_body: bool) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
    let columns = [
        TableColumn {
            title: "Team",
            width: Some(265.0),
            sort_priority: None,
            filter: None,
            sort: Some(|a: &TreeRecord, b: &TreeRecord| a.name.cmp(b.name)),
            cell: |ui, row| {
                typography(ui, TextKind::Body, row.name);
            },
        },
        TableColumn {
            title: "ID",
            width: Some(125.0),
            sort_priority: None,
            filter: None,
            sort: None,
            cell: |ui, row| {
                typography(ui, TextKind::Body, row.key.to_string());
            },
        },
    ];
    Frame::new()
        .inner_margin(24)
        .fill(Color32::WHITE)
        .show(ui, |ui| {
            typography(ui, TextKind::Title, "Tree data");
            ui.add_space(16.0);
            let table = Table {
                id: Id::unique("tree teams"),
                rows: TREE_ROWS,
                columns: &columns,
                row_key: |row| row.key,
                row_label: |row| row.name.to_owned(),
                selectable: true,
                page_size: Some(1),
            };
            let tree = TableTree {
                children: |row: &TreeRecord| row.children,
                expanded: &mut state.expanded,
                column: 0,
                indent: 15.0,
                linked,
            };
            let selection = TableSelection {
                disabled: linked.then_some(|row: &TreeRecord| row.key == 3),
                ..TableSelection::default()
            };
            let body = if virtual_body {
                TableBody::Virtual {
                    viewport: &TableViewport {
                        height: 115.0,
                        row_height: 55.0,
                        pins: &[TableColumnPin::Start],
                        row_numbers: false,
                        span: None,
                        max_row_span: 1,
                        scroll_to_row: None,
                    },
                    features: Default::default(),
                    tree: Some(tree),
                }
            } else {
                TableBody::Tree(tree)
            };
            table.show_with(ui, &mut state.table, TableOptions { selection, body });
        });
}

/// Check that virtual rows mount on scroll and preserve tree checkbox and disclosure behavior.
#[test]
fn tree_table_virtualizes_expanded_descendants() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, state| draw_tree_demo(ui, state, true, true),
            ExpansionDemo::default(),
        );
    harness.run_steps(4);
    harness.get_by_label("Expand Operations").click();
    harness.run_steps(3);
    let root = harness.get_by_label("Operations").rect();
    let engineer = harness.get_by_label("Engineering").rect();
    assert_eq!(engineer.left() - root.left(), 15.0);
    assert!(harness.query_by_label("Platform").is_none());
    harness.get_by_label("Team").click();
    harness.run_steps(3);
    harness.get_by_label("Expand Engineering").click();
    harness.run_steps(3);
    harness.get_by_label("Select Engineering").click();
    harness.run_steps(3);
    assert_eq!(
        harness
            .get_by_label("Select Operations")
            .accesskit_node()
            .toggled(),
        Some(egui::accesskit::Toggled::Mixed)
    );
    assert!(harness.query_by_label("Support").is_none());
    screenshot(&mut harness, "81-virtual-tree-top");

    harness.hover_at(pos2(347.0, 215.0));
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -150.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(6);
    assert!(harness.query_by_label("Operations").is_none());
    assert_eq!(
        harness.get_by_label("Platform").rect().left() - root.left(),
        30.0
    );
    harness.get_by_label("Support");
    harness.get_by_label("Team ↑");
    screenshot(&mut harness, "82-virtual-tree-scrolled");
    harness.get_by_label("Next page").click();
    harness.run_steps(4);
    harness.get_by_label("Planning");
    assert_eq!(harness.state().table.selected, BTreeSet::from([2]));
}

/// Mutable app data paired with a controlled tree expanded-key set.
struct LiveTreeDemo {
    /// Records are updated in place between frames.
    roots: Vec<LiveTreeRow>,
    /// Host-owned disclosure state.
    expanded: BTreeSet<usize>,
    /// Host-owned checkbox and ordering state.
    table: TableState<usize>,
    /// Associate parent and child selection when enabled.
    linked: bool,
}

/// Tree record stored by the fixture.
struct LiveTreeRow {
    /// Stable record identity.
    key: usize,
    /// Current immediate children.
    children: Vec<LiveTreeRow>,
    /// Current ability to change this record's checkbox.
    disabled: bool,
}

impl LiveTreeRow {
    /// Create an enabled leaf. Example: `7` is displayed as "Live 7".
    fn leaf(key: usize) -> Self {
        Self {
            key,
            children: Vec::new(),
            disabled: false,
        }
    }
}

/// Paint the live source alongside its linkable checkboxes.
fn live_tree_demo(ui: &mut Ui, state: &mut LiveTreeDemo) {
    let columns = [TableColumn {
        title: "Current records",
        width: Some(260.0),
        cell: |ui, row: &LiveTreeRow| {
            typography(ui, TextKind::Body, format!("Live {}", row.key));
        },
        sort: None,
        sort_priority: None,
        filter: None,
    }];
    let table = Table {
        id: Id::unique("live virtual tree"),
        rows: &state.roots,
        columns: &columns,
        row_key: |row| row.key,
        row_label: |row| format!("Live {}", row.key),
        selectable: true,
        page_size: None,
    };
    table
        .show_with(
            ui,
            &mut state.table,
            TableOptions {
                selection: TableSelection {
                    disabled: Some(|row: &LiveTreeRow| row.disabled),
                    ..TableSelection::default()
                },
                body: TableBody::Virtual {
                    viewport: &TableViewport {
                        height: 235.0,
                        row_height: 55.0,
                        pins: &[],
                        row_numbers: false,
                        span: None,
                        max_row_span: 1,
                        scroll_to_row: None,
                    },
                    features: Default::default(),
                    tree: Some(TableTree {
                        children: |row: &LiveTreeRow| &row.children,
                        expanded: &mut state.expanded,
                        column: 0,
                        indent: 15.0,
                        linked: state.linked,
                    }),
                },
            },
        )
        .viewport;
}

/// Exercise a borrowed tree after in-place reorder, child insertion and new host selection.
#[test]
fn virtual_tree_reads_live_children_and_host_selection() {
    let mut harness = Harness::builder()
        .with_size([520.0, 410.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            live_tree_demo,
            LiveTreeDemo {
                roots: vec![LiveTreeRow {
                    key: 1,
                    children: vec![LiveTreeRow::leaf(2), LiveTreeRow::leaf(3)],
                    disabled: false,
                }],
                expanded: BTreeSet::from([1, 3]),
                linked: true,
                table: TableState::default(),
            },
        );
    harness.run_steps(4);
    assert!(
        harness.get_by_label("Live 2").rect().top() < harness.get_by_label("Live 3").rect().top()
    );
    {
        let state = harness.state_mut();
        let children = &mut state.roots[0].children;
        children.swap(0, 1);
        children[0].children.push(LiveTreeRow::leaf(4));
        children[1].disabled = true;
        state.table.selected = BTreeSet::from([4]);
    }
    harness.run_steps(4);
    let root = harness.get_by_label("Live 1").rect();
    let branch = harness.get_by_label("Live 3").rect();
    let child = harness.get_by_label("Live 4").rect();
    assert!(
        branch.top() < child.top() && child.top() < harness.get_by_label("Live 2").rect().top()
    );
    assert_eq!(child.left() - root.left(), 30.0);
    assert!(
        harness
            .get_by_label("Select Live 2")
            .accesskit_node()
            .is_disabled()
    );
    assert_eq!(harness.state().table.selected, BTreeSet::from([1, 3, 4]));
    harness.state_mut().expanded.remove(&3);
    harness.run_steps(3);
    assert!(harness.query_by_label("Live 4").is_none());
    harness.get_by_label("Expand Live 3");
}

/// Send the directional action reported to assistive technology by an expansion control.
fn tree_disclosure_action<State>(
    harness: &mut Harness<'_, State>,
    label: &str,
    action: egui::accesskit::Action,
) {
    let node = harness.get_by_label(label);
    let (target_node, target_tree) = node.accesskit_node().locate();
    harness.event(egui::Event::AccessKitActionRequest(
        egui::accesskit::ActionRequest {
            target_node,
            target_tree,
            action,
            data: None,
        },
    ));
    harness.run_steps(4);
}

/// Verify inclusive ranges, collapsed descendants, disabled nodes, and invalidated anchors.
#[test]
fn virtual_tree_shift_selects_current_page_order_and_discards_stale_anchor() {
    let mut harness = Harness::builder()
        .with_size([520.0, 410.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            live_tree_demo,
            LiveTreeDemo {
                roots: vec![LiveTreeRow {
                    children: vec![
                        LiveTreeRow {
                            children: vec![LiveTreeRow::leaf(3)],
                            ..LiveTreeRow::leaf(2)
                        },
                        LiveTreeRow {
                            disabled: true,
                            children: vec![LiveTreeRow::leaf(5)],
                            ..LiveTreeRow::leaf(4)
                        },
                        LiveTreeRow::leaf(6),
                    ],
                    ..LiveTreeRow::leaf(1)
                }],
                expanded: BTreeSet::new(),
                table: TableState::default(),
                linked: false,
            },
        );
    harness.run_steps(4);
    tree_disclosure_action(
        &mut harness,
        "Expand Live 1",
        egui::accesskit::Action::Expand,
    );
    harness.get_by_label("Collapse Live 1");
    assert!(harness.query_by_label("Select Live 3").is_none());
    assert!(harness.query_by_label("Select Live 5").is_none());
    harness.get_by_label("Select Live 2").click();
    harness.run_steps(4);
    harness
        .get_by_label("Select Live 6")
        .click_modifiers(egui::Modifiers::SHIFT);
    harness.run_steps(4);
    assert_eq!(harness.state().table.selected, BTreeSet::from([2, 3, 5, 6]));
    screenshot(&mut harness, "91-virtual-tree-shift-selection");
    tree_disclosure_action(
        &mut harness,
        "Collapse Live 1",
        egui::accesskit::Action::Collapse,
    );
    assert!(harness.query_by_label("Select Live 6").is_none());
    tree_disclosure_action(
        &mut harness,
        "Expand Live 1",
        egui::accesskit::Action::Expand,
    );

    harness.state_mut().roots[0].children.pop();
    harness.run_steps(4);
    harness
        .get_by_label("Select Live 1")
        .click_modifiers(egui::Modifiers::SHIFT);
    harness.run_steps(4);
    assert_eq!(
        harness.state().table.selected,
        BTreeSet::from([1, 2, 3, 5, 6])
    );
}

/// Verify that Shift retains linked selection and disabled parent isolation.
#[test]
fn virtual_tree_shift_preserves_linked_selection_and_disabled_branches() {
    let mut harness = Harness::builder()
        .with_size([520.0, 410.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            live_tree_demo,
            LiveTreeDemo {
                roots: vec![LiveTreeRow {
                    children: vec![
                        LiveTreeRow {
                            children: vec![LiveTreeRow::leaf(3)],
                            ..LiveTreeRow::leaf(2)
                        },
                        LiveTreeRow {
                            disabled: true,
                            children: vec![LiveTreeRow::leaf(5)],
                            ..LiveTreeRow::leaf(4)
                        },
                        LiveTreeRow::leaf(6),
                    ],
                    ..LiveTreeRow::leaf(1)
                }],
                expanded: BTreeSet::from([1]),
                table: TableState::default(),
                linked: true,
            },
        );
    harness.run_steps(4);
    harness
        .get_by_label("Select Live 1")
        .click_modifiers(egui::Modifiers::SHIFT);
    harness.run_steps(4);
    assert_eq!(harness.state().table.selected, BTreeSet::from([1, 2, 3, 6]));
    harness
        .get_by_label("Select Live 6")
        .click_modifiers(egui::Modifiers::SHIFT);
    harness.run_steps(4);
    assert_eq!(harness.state().table.selected, BTreeSet::from([2, 3]));
    assert_eq!(
        harness
            .get_by_label("Select Live 1")
            .accesskit_node()
            .toggled(),
        Some(egui::accesskit::Toggled::Mixed)
    );
}

/// State for a combined tree viewport with controlled selection and scroll position.
struct CombinedTreeDemo {
    /// Expanded root keys.
    expanded: BTreeSet<usize>,
    /// Page and row selection.
    table: TableState<usize>,
    /// The pending root scroll request.
    scroll_to: Option<TableScrollTo<usize>>,
}

/// Combine responsive tree disclosure, grouped headings, fixed sums and bulk selection.
fn combined_tree_demo(ui: &mut Ui, state: &mut CombinedTreeDemo) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
    let columns = [
        TableColumn {
            title: "Code",
            width: Some(132.0),
            cell: |ui, row: &TreeRecord| {
                typography(ui, TextKind::Body, row.key.to_string());
            },
            sort: None,
            sort_priority: None,
            filter: None,
        },
        TableColumn {
            title: "Team",
            width: Some(170.0),
            cell: |ui, row: &TreeRecord| {
                typography(ui, TextKind::Body, row.name);
            },
            sort: None,
            sort_priority: None,
            filter: None,
        },
        TableColumn {
            title: "Notes",
            width: Some(690.0),
            cell: |ui, _: &TreeRecord| {
                typography(ui, TextKind::Body, "Office records");
            },
            sort: None,
            sort_priority: None,
            filter: None,
        },
    ];
    let table = Table {
        id: Id::unique("combined virtual tree"),
        rows: TREE_ROWS,
        columns: &columns,
        row_key: |row: &TreeRecord| row.key,
        row_label: |row: &TreeRecord| row.name.to_owned(),
        selectable: true,
        page_size: Some(1),
    };
    let summary = TableSummary {
        placement: TableSummaryPlacement::Top,
        row_height: 40.0,
        rows: &[&[
            TableSummaryCell {
                column: 1,
                span: 1,
                draw: &|ui, rows| {
                    let total: usize = rows.iter().map(|row: &TreeRecord| row.key).sum();
                    typography(ui, TextKind::Body, format!("Root total {total}"));
                },
            },
            TableSummaryCell {
                column: 2,
                span: 1,
                draw: &|ui, _| {
                    typography(ui, TextKind::Body, "Notes summary");
                },
            },
        ]],
    };
    table
        .show_with(
            ui,
            &mut state.table,
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Virtual {
                    viewport: &TableViewport {
                        height: 120.0,
                        row_height: 55.0,
                        pins: &[TableColumnPin::Scroll, TableColumnPin::Start],
                        row_numbers: false,
                        span: None,
                        max_row_span: 1,
                        scroll_to_row: None,
                    },
                    features: TableViewportFeatures {
                        headers: &[TableHeaderGroup {
                            title: "Details",
                            columns: 2..3,
                            children: &[],
                        }],
                        column_display: &[TableColumnDisplay {
                            column: 0,
                            responsive: &[GridBreakpoint::Lg],
                        }],
                        summary: Some(&summary),
                        selection_actions: &[
                            TableSelectionAction::All,
                            TableSelectionAction::Invert,
                        ],
                        scroll_to: state.scroll_to.take(),
                        ..TableViewportFeatures::default()
                    },
                    tree: Some(TableTree {
                        children: |row: &TreeRecord| row.children,
                        expanded: &mut state.expanded,
                        column: 0,
                        indent: 15.0,
                        linked: false,
                    }),
                },
            },
        )
        .viewport;
}

/// Keep pinned totals under grouped headers while the tree scrolls, selects and changes page.
#[test]
fn virtual_tree_combines_grouped_headers_summary_and_selection() {
    let mut harness = Harness::builder()
        .with_size([740.0, 530.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            combined_tree_demo,
            CombinedTreeDemo {
                expanded: BTreeSet::from([2]),
                table: TableState::default(),
                scroll_to: None,
            },
        );
    harness.run_steps(4);
    let group = harness.get_by_label("Details").rect();
    let pin = harness.get_by_label("Team").rect();
    let total = harness.get_by_label("Root total 1").rect();
    let notes = harness.get_by_label("Notes summary").rect();
    assert!(group.bottom() < harness.get_by_label("Notes").rect().top());
    assert!(pin.bottom() < total.top());
    assert!(harness.query_by_label("Code").is_none());
    harness.get_by_label("Expand Operations").click();
    harness.run_steps(4);
    harness.get_by_label("Engineering");
    let trigger = harness.get_by_label("Selection menu").rect().center();
    harness.hover_at(trigger);
    harness.run_steps(30);
    harness.get_by_label("Select all data").click();
    harness.run_steps(5);
    assert_eq!(
        harness.state().table.selected,
        BTreeSet::from([1, 2, 3, 4, 5])
    );
    harness.hover_at(pos2(700.0, 450.0));
    harness.run_steps(5);
    harness.hover_at(trigger);
    harness.run_steps(30);
    harness.get_by_label("Invert current page").click();
    harness.run_steps(5);
    assert_eq!(harness.state().table.selected, BTreeSet::from([5]));
    screenshot(&mut harness, "85-virtual-tree-grouped-summary");

    harness.get_by_label(BAR).click();
    harness.key_press(Key::End);
    harness.run_steps(4);
    assert_eq!(harness.get_by_label("Team").rect(), pin);
    assert_eq!(harness.get_by_label("Root total 1").rect(), total);
    assert!(harness.get_by_label("Notes summary").rect().left() < notes.left());
    harness.hover_at(pos2(210.0, 244.0));
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -150.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(8);
    assert!(harness.query_by_label("Operations").is_none());
    harness.get_by_label("Platform");
    assert_eq!(harness.get_by_label("Root total 1").rect(), total);
    screenshot(&mut harness, "86-virtual-tree-grouped-summary-scrolled");

    harness.state_mut().scroll_to = Some(TableScrollTo::Key(5, TableScrollAlignment::Start));
    harness.run_steps(4);
    harness.get_by_label("Planning");
    assert_eq!(harness.get_by_label("Root total 5").rect(), total);
    assert_eq!(harness.state().table.page, 1);
}

/// Check the half-selected branch, disabled leaf and persistent linked checks.
#[test]
fn tree_table_links_enabled_nodes_and_preserves_other_pages() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            linked_tree_demo,
            ExpansionDemo {
                expanded: BTreeSet::from([1, 2]),
                ..ExpansionDemo::default()
            },
        );
    harness.run_steps(4);
    assert!(
        harness
            .get_by_label("Select Platform")
            .accesskit_node()
            .is_disabled()
    );
    harness.get_by_label("Select Engineering").click();
    harness.run_steps(3);
    assert_eq!(harness.state().table.selected, BTreeSet::from([2]));
    assert_eq!(
        harness
            .get_by_label("Select Operations")
            .accesskit_node()
            .toggled(),
        Some(egui::accesskit::Toggled::Mixed)
    );
    screenshot(&mut harness, "70-linked-tree-mixed");
    harness.get_by_label("Select Operations").click();
    harness.run_steps(3);
    assert_eq!(harness.state().table.selected, BTreeSet::from([1, 2, 4]));
    harness.get_by_label("Select Engineering").click();
    harness.run_steps(3);
    assert_eq!(harness.state().table.selected, BTreeSet::from([4]));
    harness.get_by_label("Select Operations").click();
    harness.run_steps(3);
    harness.get_by_label("Next page").click();
    harness.run_steps(3);
    harness.get_by_label("Select Planning").click();
    harness.run_steps(3);
    harness.get_by_label("Previous page").click();
    harness.run_steps(3);
    harness.get_by_label("Select page").click();
    harness.run_steps(3);
    assert_eq!(harness.state().table.selected, BTreeSet::from([5]));
}

/// Exercise nested keyboard disclosure, sibling sorting, page selection and persistent expansion keys.
#[test]
fn tree_table_indents_children_and_preserves_selection() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(tree_demo, ExpansionDemo::default());
    harness.run_steps(4);
    assert!(harness.query_by_label("Engineering").is_none());
    assert!(harness.query_by_label("Planning").is_none());
    harness.get_by_label("Select page").click();
    harness.run_steps(3);
    assert_eq!(harness.state().table.selected, BTreeSet::from([1, 2, 3, 4]));

    harness.get_by_label("Expand Operations").click();
    harness.run_steps(3);
    let root = harness.get_by_label("Operations").rect();
    let child = harness.get_by_label("Engineering").rect();
    assert_eq!(child.left() - root.left(), 15.0);
    assert!(harness.get_by_label("Support").rect().top() < child.top());

    harness.get_by_label("Team").click();
    harness.run_steps(3);
    assert!(
        harness.get_by_label("Engineering").rect().top()
            < harness.get_by_label("Support").rect().top()
    );
    harness.get_by_label("Expand Engineering").click();
    harness.run_steps(3);
    assert_eq!(
        harness.get_by_label("Platform").rect().left() - root.left(),
        30.0
    );
    screenshot(&mut harness, "54-tree-table-expanded");
    assert!(harness.get_by_label("Collapse Engineering").is_focused());
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert!(harness.query_by_label("Platform").is_none());

    harness.get_by_label("Next page").click();
    harness.run_steps(3);
    harness.get_by_label("Planning");
    assert_eq!(harness.state().table.selected, BTreeSet::from([1, 2, 3, 4]));
    harness.get_by_label("Previous page").click();
    harness.run_steps(3);
    harness.get_by_label("Collapse Operations");
    harness.get_by_label("Engineering");
}

/// Controlled state for the page total and sticky summary.
#[derive(Default)]
struct SummaryDemo {
    /// Current table ordering, page and filter.
    table: TableState<usize>,
    /// Draw a fixed summary above the virtual rows.
    virtual_body: bool,
}

/// Draw a merged total and a fixed-column page count.
fn summary_demo(ui: &mut Ui, state: &mut SummaryDemo) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
    let columns = [
        TableColumn {
            title: "Record",
            width: Some(110.0),
            cell: record,
            sort: Some(usize::cmp),
            sort_priority: None,
            filter: None,
        },
        TableColumn {
            title: "Notes",
            width: Some(510.0),
            cell: record,
            sort: None,
            sort_priority: None,
            filter: None,
        },
        TableColumn {
            title: "Action",
            width: Some(205.0),
            cell: action,
            sort: None,
            sort_priority: None,
            filter: None,
        },
    ];
    let table = Table {
        id: Id::unique("summary table"),
        rows: &ROWS,
        columns: &columns,
        row_key: fixture_key,
        row_label: |row| format!("Record {row}"),
        selectable: false,
        page_size: Some(6),
    };
    let cells = [
        TableSummaryCell {
            column: 0,
            span: 1,
            draw: &|ui, rows| {
                typography(ui, TextKind::Body, format!("{} records", rows.iter().len()));
            },
        },
        TableSummaryCell {
            column: 1,
            span: 2,
            draw: &|ui, rows| {
                typography(
                    ui,
                    TextKind::Body,
                    format!("Total {}", rows.iter().sum::<usize>()),
                );
            },
        },
    ];
    let rows = [&cells[..]];
    let summary = TableSummary {
        placement: if state.virtual_body {
            TableSummaryPlacement::Top
        } else {
            TableSummaryPlacement::Bottom
        },
        row_height: 55.0,
        rows: &rows,
    };
    if state.virtual_body {
        table
            .show_with(
                ui,
                &mut state.table,
                TableOptions {
                    selection: TableSelection::default(),
                    body: TableBody::Virtual {
                        viewport: &TableViewport {
                            height: 160.0,
                            row_height: 55.0,
                            pins: &[
                                TableColumnPin::Start,
                                TableColumnPin::Scroll,
                                TableColumnPin::Scroll,
                            ],
                            row_numbers: false,
                            span: None,
                            max_row_span: 1,
                            scroll_to_row: None,
                        },
                        features: TableViewportFeatures {
                            summary: Some(&summary),
                            ..Default::default()
                        },
                        tree: None,
                    },
                },
            )
            .viewport;
    } else {
        table.show_with(
            ui,
            &mut state.table,
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Paged(TablePresentation {
                    summary: Some(&summary),
                    ..Default::default()
                }),
            },
        );
    }
}

/// Verify current-page totals and sticky summary placement during vertical scroll.
#[test]
fn table_summary_uses_current_page_and_remains_fixed() {
    for virtual_body in [false, true] {
        let mut harness = Harness::builder()
            .with_size([740.0, 610.0])
            .with_theme(egui::Theme::Light)
            .build_ui_state(
                summary_demo,
                SummaryDemo {
                    virtual_body,
                    ..SummaryDemo::default()
                },
            );
        harness.run_steps(4);
        let count = harness.get_by_label("6 records").rect();
        let total = harness.get_by_label("Total 21").rect();
        let first = harness.get_by_label("Action 1").rect();
        assert!(if virtual_body {
            count.bottom() < first.top()
        } else {
            count.top() > first.bottom()
        });
        assert_eq!(count.center().y, total.center().y);
        screenshot(
            &mut harness,
            if virtual_body {
                "53-virtual-summary-top"
            } else {
                "52-table-summary-bottom"
            },
        );
        if virtual_body {
            harness.hover_at(pos2(350.0, 205.0));
            harness.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -160.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            });
            harness.run_steps(16);
            assert_eq!(harness.get_by_label("6 records").rect(), count);
            assert!(harness.query_by_label("Action 1").is_none());
        }
        harness.get_by_label("Next page").click();
        harness.run_steps(4);
        harness.get_by_label("Total 57");
    }
}

/// Display the record number with a prefix. Example: row 1 renders "Record 1".
fn record(ui: &mut Ui, row: &usize) {
    typography(ui, TextKind::Body, format!("Record {row}"));
}

/// Display a second stable label. Example: row 1 renders "Action 1".
fn action(ui: &mut Ui, row: &usize) {
    typography(ui, TextKind::Body, format!("Action {row}"));
}

/// Render while retaining the selection for later frames. Example: repeated frames draw the same row keys.
fn demo(ui: &mut Ui, state: &mut TableState<usize>) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
    // This data deliberately overflows a 740-point viewport. The first and last columns stay pinned.
    let columns = [
        TableColumn {
            title: "Record",
            width: Some(142.0),
            cell: record,
            sort: None,
            sort_priority: None,
            filter: None,
        },
        TableColumn {
            title: "Region",
            width: Some(220.0),
            cell: record,
            sort: None,
            sort_priority: None,
            filter: None,
        },
        TableColumn {
            title: "Description",
            width: Some(420.0),
            cell: record,
            sort: None,
            sort_priority: None,
            filter: None,
        },
        TableColumn {
            title: "Owner",
            width: Some(180.0),
            cell: record,
            sort: None,
            sort_priority: None,
            filter: None,
        },
        TableColumn {
            title: "Action",
            width: Some(100.0),
            cell: action,
            sort: None,
            sort_priority: None,
            filter: None,
        },
    ];
    Frame::new()
        .inner_margin(24)
        .fill(Color32::WHITE)
        .show(ui, |ui| {
            typography(ui, TextKind::Title, "Fixed columns");
            ui.add_space(16.0);
            Table {
                id: Id::unique("sticky-table"),
                rows: &ROWS,
                columns: &columns,
                row_key: |row| *row,
                row_label: |row| format!("Record {row}"),
                selectable: true,
                page_size: None,
            }
            .show_with(
                ui,
                state,
                TableOptions {
                    selection: TableSelection::default(),
                    body: TableBody::Virtual {
                        viewport: &TableViewport {
                            height: 275.0,
                            row_height: 55.0,
                            pins: &[
                                TableColumnPin::Start,
                                TableColumnPin::Scroll,
                                TableColumnPin::Scroll,
                                TableColumnPin::Scroll,
                                TableColumnPin::End,
                            ],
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
        });
}

/// Drag from inside the thumb, then return with Home. Example: pinned Action remains at the same x-coordinate.
#[test]
fn table_scrollbar_drags_and_pins_columns() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(demo, TableState::default());
    harness.run_steps(3);

    let track = harness.get_by_role_and_label(Role::ScrollBar, BAR).rect();
    assert_eq!(track.height(), 8.0);
    let end = harness.get_by_label("Action 1").rect();
    let left = harness.get_by_label("Select Record 1").rect();
    assert!(harness.query_by_label("Owner").is_none());
    let initial = screenshot(&mut harness, "17-sticky-scrollbar");
    assert_eq!(
        initial
            .get_pixel((track.left() + 15.0) as u32, track.center().y as u32)
            .0,
        [207, 207, 207, 255]
    );

    let grab = pos2(track.left() + 100.0, track.center().y);
    let target = pos2(track.right() - 20.0, track.center().y);
    harness.hover_at(grab);
    harness.step();
    harness.drag_at(grab);
    harness.step();
    harness.hover_at(target);
    harness.run_steps(3);
    let dragged = screenshot(&mut harness, "18-sticky-scrollbar-dragging");
    assert_eq!(
        dragged
            .get_pixel((track.right() - 15.0) as u32, track.center().y as u32)
            .0,
        [112, 112, 112, 255]
    );
    harness.drop_at(target);
    harness.run_steps(3);
    harness.get_by_label("Owner");
    assert_eq!(harness.get_by_label("Action 1").rect(), end);
    assert_eq!(harness.get_by_label("Select Record 1").rect(), left);

    harness.get_by_role_and_label(Role::ScrollBar, BAR).click();
    harness.run_steps(3);
    assert!(
        harness
            .get_by_role_and_label(Role::ScrollBar, BAR)
            .is_focused()
    );
    harness.key_press(Key::Home);
    harness.run_steps(3);
    assert!(harness.query_by_label("Owner").is_none());

    let row_point = pos2(left.center().x + 30.0, left.center().y + 9.0);
    harness.hover_at(row_point);
    harness.run_steps(3);
    let hovered = screenshot(&mut harness, "19-row-hover");
    assert_eq!(
        hovered.get_pixel(row_point.x as u32, row_point.y as u32).0,
        [250, 250, 250, 255]
    );
    harness.get_by_label("Select Record 1").click();
    harness.run_steps(3);
    harness.hover_at(row_point);
    harness.run_steps(3);
    let selected = screenshot(&mut harness, "20-selected-row-hover");
    assert_eq!(
        selected.get_pixel(row_point.x as u32, row_point.y as u32).0,
        [186, 224, 255, 255]
    );
}

/// Save actual rendered pixels. Example: "17-sticky-scrollbar" publishes one PNG under table/.
fn screenshot<State>(harness: &mut Harness<'_, State>, name: &str) -> RgbaImage {
    let image = harness.render().expect("render table with wgpu");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let dir = Path::new(&root).join("table");
        fs::create_dir_all(&dir).expect("create table capture directory");
        let path = dir.join(format!("{name}.png"));
        let temporary = path.with_extension("png.part");
        image
            .save_with_format(&temporary, image::ImageFormat::Png)
            .expect("save table capture");
        fs::rename(temporary, path).expect("publish table capture");
    }
    image
}

/// Controlled fixture for paginated record expansion.
#[derive(Default)]
struct ExpansionDemo {
    /// Sort and page positions.
    table: TableState<usize>,
    /// Persistent row keys, including rows on other pages.
    expanded: BTreeSet<usize>,
}

/// Render the same detail row after sorting or paging. Example: record 2 never exposes a disclosure.
fn expansion_demo(ui: &mut Ui, demo: &mut ExpansionDemo) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
    let columns = [
        TableColumn {
            title: "Record",
            width: Some(240.0),
            cell: record,
            sort: Some(usize::cmp),
            sort_priority: None,
            filter: None,
        },
        TableColumn {
            title: "Action",
            width: Some(230.0),
            cell: action,
            sort: None,
            sort_priority: None,
            filter: None,
        },
    ];
    Frame::new()
        .inner_margin(24)
        .fill(Color32::WHITE)
        .show(ui, |ui| {
            typography(ui, TextKind::Title, "Expandable rows");
            ui.add_space(16.0);
            Table {
                id: Id::unique("expandable-table"),
                rows: &ROWS[..5],
                columns: &columns,
                row_key: |row| *row,
                row_label: |row| format!("Record {row}"),
                selectable: false,
                page_size: Some(3),
            }
            .show_with(
                ui,
                &mut demo.table,
                TableOptions {
                    selection: TableSelection::default(),
                    body: TableBody::Expandable {
                        expanded: &mut demo.expanded,
                        expansion: TableExpansion {
                            row_expandable: Some(|row| *row != 2),
                            show_expand_all: true,
                            ..TableExpansion::new(&|ui, row| {
                                typography(ui, TextKind::Body, format!("Details for record {row}"));
                            })
                        },
                        behavior: Default::default(),
                    },
                },
            )
            .expansion_changed;
        });
}

/// Verify controlled details, stable columns, and current-page bulk actions.
#[test]
fn table_expands_rows_by_key_and_preserves_columns() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(expansion_demo, ExpansionDemo::default());
    harness.run_steps(3);
    let old_body = harness.get_by_label("Action 2").rect();
    let old_header = harness.get_by_label("Action").rect();
    assert!(harness.query_by_label("Expand Record 2").is_none());
    assert!(harness.query_by_label("Details for record 1").is_none());
    screenshot(&mut harness, "25-expandable-collapsed");

    let toggle = harness.get_by_label("Expand Record 1").rect().center();
    harness.hover_at(toggle);
    harness.run_steps(2);
    harness.drag_at(toggle);
    harness.step();
    harness.drop_at(toggle);
    harness.run_steps(3);
    let details = harness.get_by_label("Details for record 1").rect();
    let moved = harness.get_by_label("Action 2").rect();
    assert_eq!(old_body.left(), moved.left());
    assert_eq!(old_header, harness.get_by_label("Action").rect());
    assert!(details.bottom() < moved.top());
    assert!(moved.top() > old_body.top() + 50.0);
    let opened = screenshot(&mut harness, "26-expandable-open");
    assert_eq!(
        opened.get_pixel(500, details.center().y as u32).0,
        [250, 250, 250, 255]
    );
    assert_eq!(harness.state().expanded, BTreeSet::from([1]));
    assert!(harness.get_by_label("Collapse Record 1").is_focused());
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert!(harness.state().expanded.is_empty());
    assert!(harness.query_by_label("Details for record 1").is_none());

    harness.get_by_label("Expand current page").click();
    harness.run_steps(3);
    assert_eq!(harness.state().expanded, BTreeSet::from([1, 3]));
    harness.get_by_label("Details for record 3");
    screenshot(&mut harness, "27-expandable-current-page");
    harness.get_by_label("Next page").click();
    harness.run_steps(3);
    harness.get_by_label("Expand current page").click();
    harness.run_steps(3);
    assert_eq!(harness.state().expanded, BTreeSet::from([1, 3, 4, 5]));
    harness.get_by_label("Collapse current page").click();
    harness.run_steps(3);
    assert_eq!(harness.state().expanded, BTreeSet::from([1, 3]));
    harness.get_by_label("Previous page").click();
    harness.run_steps(3);
    harness.get_by_label("Details for record 1");

    harness.get_by_label("Record").click();
    harness.run_steps(3);
    harness.get_by_label("Record ↑").click();
    harness.run_steps(3);
    harness.get_by_label("Details for record 3");
    assert!(harness.query_by_label("Details for record 1").is_none());
    assert_eq!(harness.state().expanded, BTreeSet::from([1, 3]));
}

/// Render a long, horizontally overflowing table with a viewport-pinned detail.
fn virtual_expansion_demo(ui: &mut Ui, demo: &mut ExpansionDemo) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
    let columns = [
        TableColumn {
            title: "Record",
            width: Some(160.0),
            cell: record,
            sort: None,
            sort_priority: None,
            filter: None,
        },
        TableColumn {
            title: "Description",
            width: Some(720.0),
            cell: record,
            sort: None,
            sort_priority: None,
            filter: None,
        },
        TableColumn {
            title: "Action",
            width: Some(120.0),
            cell: action,
            sort: None,
            sort_priority: None,
            filter: None,
        },
    ];
    Frame::new()
        .inner_margin(24)
        .fill(Color32::WHITE)
        .show(ui, |ui| {
            typography(ui, TextKind::Title, "Expandable virtual table");
            ui.add_space(16.0);
            Table {
                id: Id::unique("expandable virtual table"),
                rows: &ROWS,
                columns: &columns,
                row_key: |row| *row,
                row_label: |row| format!("Record {row}"),
                selectable: false,
                page_size: None,
            }
            .show_with(
                ui,
                &mut demo.table,
                TableOptions {
                    selection: TableSelection::default(),
                    body: TableBody::Virtual {
                        viewport: &TableViewport {
                            height: 220.0,
                            row_height: 55.0,
                            pins: &[
                                TableColumnPin::Start,
                                TableColumnPin::Scroll,
                                TableColumnPin::End,
                            ],
                            row_numbers: false,
                            span: None,
                            max_row_span: 1,
                            scroll_to_row: None,
                        },
                        features: TableViewportFeatures {
                            expansion: Some(TableViewportExpansion {
                                expanded: &mut demo.expanded,
                                detail_height: 60.0,
                                options: TableExpansion {
                                    row_expandable: Some(|row| *row != 2),
                                    show_expand_all: true,
                                    ..TableExpansion::new(&|ui, row| {
                                        typography(
                                            ui,
                                            TextKind::Body,
                                            format!("Details for record {row}"),
                                        );
                                    })
                                },
                            }),
                            ..Default::default()
                        },
                        tree: None,
                    },
                },
            )
            .viewport;
        });
}

/// Open, scroll offscreen, revisit, and close a virtual detail row with pinned columns.
#[test]
fn table_virtualizes_expanded_details_and_pins_columns() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(virtual_expansion_demo, ExpansionDemo::default());
    harness.run_steps(3);
    let original = harness.get_by_label("Action 2").rect();
    let left = harness.get_by_label("Expand Record 1").rect();
    let right = harness.get_by_label("Action 1").rect();
    assert!(harness.query_by_label("Expand Record 2").is_none());
    assert!(harness.query_by_label("Action 12").is_none());

    harness.get_by_label("Expand Record 1").click();
    harness.run_steps(3);
    let details = harness.get_by_label("Details for record 1").rect();
    assert_eq!(
        harness.get_by_label("Action 2").rect().top(),
        original.top() + 60.0
    );
    assert_eq!(harness.state().expanded, BTreeSet::from([1]));
    let initial = screenshot(&mut harness, "31-virtual-expandable-open");
    assert_eq!(
        initial.get_pixel(585, details.center().y as u32).0,
        [255, 255, 255, 255]
    );

    harness.get_by_role_and_label(Role::ScrollBar, BAR).click();
    harness.run_steps(3);
    harness.key_press(Key::End);
    harness.run_steps(3);
    assert_eq!(harness.get_by_label("Collapse Record 1").rect(), left);
    assert_eq!(harness.get_by_label("Action 1").rect(), right);
    assert_eq!(harness.get_by_label("Details for record 1").rect(), details);
    screenshot(&mut harness, "32-virtual-expandable-scrolled");

    for delta in [-650.0, 650.0] {
        harness.hover_at(pos2(350.0, 260.0));
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, delta),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run_steps(16);
        if delta < 0.0 {
            assert!(harness.query_by_label("Details for record 1").is_none());
            harness.get_by_label("Action 12");
            assert_eq!(harness.state().expanded, BTreeSet::from([1]));
        }
    }
    assert_eq!(harness.get_by_label("Details for record 1").rect(), details);
    harness.get_by_label("Collapse Record 1").click();
    harness.run_steps(3);
    assert!(harness.state().expanded.is_empty());
    assert!(harness.query_by_label("Details for record 1").is_none());
    assert_eq!(harness.get_by_label("Action 2").rect(), original);
    screenshot(&mut harness, "33-virtual-expandable-closed");
}

/// Render the same sortable header and independent filter as the browser fixture.
fn sortable_demo(ui: &mut Ui, state: &mut TableState<usize>) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
    let choices = [
        TableFilterOption {
            label: "Even",
            value: "even",
        },
        TableFilterOption {
            label: "Odd",
            value: "odd",
        },
    ];
    let columns = [
        TableColumn {
            title: "Record",
            width: Some(290.0),
            cell: record,
            sort: Some(usize::cmp),
            sort_priority: None,
            filter: Some(TableFilter {
                options: &choices,
                panel: TableFilterPanel::Menu,
                multiple: true,
                searchable: false,
                apply_on_close: true,
                matches: |row, value| row.is_multiple_of(2) == (value == "even"),
            }),
        },
        TableColumn {
            title: "Action",
            width: Some(230.0),
            cell: action,
            sort: None,
            sort_priority: None,
            filter: None,
        },
    ];
    Frame::new()
        .inner_margin(24)
        .fill(Color32::WHITE)
        .show(ui, |ui| {
            typography(ui, TextKind::Title, "Sortable columns");
            ui.add_space(16.0);
            Table {
                id: Id::unique("sortable table"),
                rows: &[3, 1, 4, 2],
                columns: &columns,
                row_key: |row| *row,
                row_label: |row| format!("Record {row}"),
                selectable: false,
                page_size: None,
            }
            .show(ui, state);
        });
}

/// Verify hover prompts, keyboard sorting, padding hit targets and distinct filter actions.
#[test]
fn table_sorter_prompts_and_filter_have_independent_targets() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(sortable_demo, TableState::default());
    harness.run_steps(3);
    let header = harness.get_by_role_and_label(Role::Button, "Record").rect();
    let hit = pos2(header.left() + 6.0, header.top() + 6.0);
    harness.hover_at(hit);
    harness.run_steps(36);
    harness.get_by_label("Click to sort ascending");
    screenshot(&mut harness, "37-sorter-ascending-prompt");

    harness.key_press(Key::Tab);
    harness.run_steps(3);
    assert!(
        harness
            .get_by_role_and_label(Role::Button, "Record")
            .is_focused()
    );
    harness.key_press(Key::Enter);
    harness.run_steps(36);
    assert_eq!(harness.state().sort, Some((0, false)));
    assert!(harness.get_by_label("Record ↑").is_focused());
    assert!(
        harness.get_by_label("Record 1").rect().top()
            < harness.get_by_label("Record 3").rect().top()
    );
    harness.get_by_label("Click to sort descending");
    screenshot(&mut harness, "38-sorter-descending-prompt");

    harness.hover_at(hit);
    harness.step();
    harness.drag_at(hit);
    harness.step();
    harness.drop_at(hit);
    harness.run_steps(3);
    assert_eq!(harness.state().sort, Some((0, true)));
    assert!(
        harness.get_by_label("Record 4").rect().top()
            < harness.get_by_label("Record 3").rect().top()
    );
    harness.hover_at(hit);
    harness.run_steps(36);
    harness.get_by_label("Click to cancel sorting");
    screenshot(&mut harness, "39-sorter-cancel-prompt");

    harness.get_by_label("Filter Record").click();
    harness.run_steps(3);
    harness
        .get_by_role_and_label(Role::CheckBox, "Even")
        .click();
    harness.run_steps(3);
    harness.get_by_label("OK").click();
    harness.run_steps(3);
    assert_eq!(harness.state().sort, Some((0, true)));
    assert!(harness.query_by_label("Record 3").is_none());
    assert!(
        harness.get_by_label("Record 4").rect().top()
            < harness.get_by_label("Record 2").rect().top()
    );
    let header = harness.get_by_label("Record ↓");
    header.click();
    harness.run_steps(3);
    assert_eq!(harness.state().sort, None);
    assert!(harness.query_by_label("Record 3").is_none());
    screenshot(&mut harness, "40-sorter-filter-retained");
}

/// Render tied multi-column priorities with a filter and three records per page.
fn tied_sort_demo(ui: &mut Ui, state: &mut TableState<usize>) {
    let columns = [
        TableColumn {
            title: "Group",
            width: Some(160.0),
            cell: record,
            sort: Some(|a, b| (a / 10 % 10).cmp(&(b / 10 % 10))),
            sort_priority: Some(2),
            filter: None,
        },
        TableColumn {
            title: "Priority",
            width: Some(160.0),
            cell: action,
            sort: Some(|a, b| (a % 10).cmp(&(b % 10))),
            sort_priority: Some(1),
            filter: Some(TableFilter {
                options: &[TableFilterOption {
                    label: "Active",
                    value: "active",
                }],
                panel: TableFilterPanel::Menu,
                multiple: false,
                searchable: false,
                apply_on_close: true,
                matches: |row, value| value == "active" && row % 10 != 9,
            }),
        },
    ];
    Table {
        id: Id::unique("tied sort table"),
        rows: &[122, 222, 120, 220, 121, 221, 119, 219, 118, 218],
        columns: &columns,
        row_key: |row| *row,
        row_label: |row| format!("Record {row}"),
        selectable: false,
        page_size: Some(3),
    }
    .show(ui, state);
}

/// Preserve source order for ties through filtered pages, including a tied pair split across pages.
#[test]
fn table_keeps_tied_rows_stable_across_filtered_pages() {
    let mut state = TableState::default();
    state.multiple_sorts.extend([(0, false), (1, true)]);
    state.set_filter(1, BTreeSet::from(["active".to_owned()]));
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(tied_sort_demo, state);
    for (page, expected) in [&[118, 218, 122][..], &[222, 121, 221], &[120, 220]]
        .into_iter()
        .enumerate()
    {
        harness.run_steps(3);
        let mut rendered = [118, 218, 119, 219, 122, 222, 121, 221, 120, 220]
            .into_iter()
            .filter_map(|key| {
                harness
                    .query_by_label(&format!("Record {key}"))
                    .map(|node| (node.rect().top(), key))
            })
            .collect::<Vec<_>>();
        rendered.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(
            rendered.into_iter().map(|(_, key)| key).collect::<Vec<_>>(),
            expected
        );
        assert_eq!(harness.state().page, page);
        if page < 2 {
            harness.get_by_label("Next page").click();
        }
    }
}

const INDEXED_ROWS: [usize; 6] = [5, 2, 4, 1, 3, 6];
const REPLACEMENT_ROWS: [usize; 6] = [1, 3, 6, 5, 2, 4];

/// Supply the same stable key to the table and its borrowed source-row index.
fn fixture_key(row: &usize) -> usize {
    *row
}

/// Controls and retained source index for the indexed expansion fixture.
struct IndexedExpansionDemo {
    /// Host-owned filter, sorting and current page.
    table: TableState<usize>,
    /// Host-owned expanded keys across the source rows.
    expanded: BTreeSet<usize>,
    /// Index built once for the initial source rows.
    index: TableRowIndex<'static, usize, usize>,
    /// Switch to the live replacement source while carrying the old index.
    replace: bool,
    /// Reject the third row's expanded state without removing its key.
    block_third: bool,
}

/// Render the index through the same column, filter and pagination paths used by the regular viewport.
fn indexed_expansion_demo(ui: &mut Ui, state: &mut IndexedExpansionDemo) {
    let columns = [TableColumn {
        title: "Record",
        width: Some(260.0),
        cell: record,
        sort: Some(usize::cmp),
        sort_priority: None,
        filter: Some(TableFilter {
            options: &[TableFilterOption {
                label: "Even",
                value: "even",
            }],
            panel: TableFilterPanel::Menu,
            multiple: false,
            searchable: false,
            apply_on_close: true,
            matches: |row, value| value == "even" && row.is_multiple_of(2),
        }),
    }];
    Table {
        id: Id::unique("indexed expansion"),
        rows: if state.replace {
            &REPLACEMENT_ROWS
        } else {
            &INDEXED_ROWS
        },
        columns: &columns,
        row_key: fixture_key,
        row_label: |row| format!("Record {row}"),
        selectable: false,
        page_size: Some(3),
    }
    .show_with(
        ui,
        &mut state.table,
        TableOptions {
            selection: TableSelection::default(),
            body: TableBody::Virtual {
                viewport: &TableViewport {
                    height: 290.0,
                    row_height: 55.0,
                    pins: &[TableColumnPin::Start],
                    row_numbers: false,
                    span: None,
                    max_row_span: 1,
                    scroll_to_row: None,
                },
                features: TableViewportFeatures {
                    expansion: Some(TableViewportExpansion {
                        expanded: &mut state.expanded,
                        options: TableExpansion {
                            row_expandable: state.block_third.then_some(|row: &usize| *row != 3),
                            ..TableExpansion::new(&|ui, row| {
                                typography(ui, TextKind::Body, format!("Details for record {row}"));
                            })
                        },
                        detail_height: 48.0,
                    }),
                    index: Some(&state.index),
                    ..Default::default()
                },
                tree: None,
            },
        },
    )
    .viewport;
}

/// Keep controlled expansion and placement live through filters, sorting, and source replacement.
#[test]
fn table_row_index_tracks_current_display_and_falls_back_for_replaced_rows() {
    let state = IndexedExpansionDemo {
        table: TableState::default(),
        expanded: BTreeSet::from([3, 5, 7]),
        index: TableRowIndex::new(&INDEXED_ROWS, fixture_key),
        replace: false,
        block_third: false,
    };
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(indexed_expansion_demo, state);
    harness.run_steps(3);
    harness.get_by_label("Details for record 5");
    assert!(harness.query_by_label("Details for record 3").is_none());
    assert!(harness.query_by_label("Details for record 7").is_none());

    harness.get_by_label("Next page").click();
    harness.run_steps(3);
    harness.get_by_label("Details for record 3");
    assert!(harness.query_by_label("Details for record 5").is_none());
    harness.state_mut().table.page = 0;
    harness.state_mut().table.sort = Some((0, false));
    harness.run_steps(3);
    harness.get_by_label("Details for record 3");
    assert!(harness.query_by_label("Details for record 5").is_none());

    harness
        .state_mut()
        .table
        .set_filter(0, BTreeSet::from(["even".to_owned()]));
    harness.run_steps(3);
    harness.get_by_label("Record 4");
    assert!(harness.query_by_label("Details for record 3").is_none());

    harness.state_mut().table.clear_filters();
    harness.state_mut().table.clear_sorters();
    harness.state_mut().replace = true;
    harness.run_steps(3);
    harness.get_by_label("Details for record 3");
    assert!(harness.query_by_label("Details for record 5").is_none());
    harness.state_mut().block_third = true;
    harness.run_steps(3);
    assert!(harness.query_by_label("Details for record 3").is_none());
    assert_eq!(harness.state().expanded, BTreeSet::from([3, 5, 7]));
}

/// State for testing row-click expansion with or without a separate icon.
#[derive(Default)]
struct RowClickDemo {
    /// Selection and pagination state.
    table: TableState<usize>,
    /// Expanded record keys.
    expanded: BTreeSet<usize>,
    /// Whether the visual disclosure column is hidden.
    hide: bool,
    /// Whether to draw the virtual body.
    virtual_body: bool,
}

/// Paint a triangle in blue when closed and gold when open to verify custom artwork is used.
fn custom_disclosure(ui: &Ui, rect: egui::Rect, open: bool, _: Color32) {
    let center = rect.center();
    let color = if open { Color32::GOLD } else { Color32::BLUE };
    let points = if open {
        [
            center + egui::vec2(-7.0, -5.0),
            center + egui::vec2(7.0, -5.0),
            center + egui::vec2(0.0, 8.0),
        ]
    } else {
        [
            center + egui::vec2(-5.0, -7.0),
            center + egui::vec2(-5.0, 7.0),
            center + egui::vec2(8.0, 0.0),
        ]
    };
    ui.painter().add(egui::Shape::convex_polygon(
        points.to_vec(),
        color,
        egui::Stroke::NONE,
    ));
}

/// Show one ordinary control inside a clickable table row.
fn draw_child_action(ui: &mut Ui, row: &usize) {
    ui.add(Button::new(format!("Inspect {row}")));
}

/// Share the same row interaction fixture across ordinary and virtual layouts.
fn row_click_demo(ui: &mut Ui, state: &mut RowClickDemo) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
    let table = Table {
        id: Id::unique("clickable table rows"),
        rows: &[1, 2, 3],
        columns: &[
            TableColumn {
                title: "Record",
                width: Some(240.0),
                cell: record,
                sort: None,
                sort_priority: None,
                filter: None,
            },
            TableColumn {
                title: "Action",
                width: Some(155.0),
                cell: draw_child_action,
                sort: None,
                sort_priority: None,
                filter: None,
            },
        ],
        row_key: fixture_key,
        row_label: |row| format!("Record {row}"),
        selectable: false,
        page_size: None,
    };
    let options = TableExpansion {
        row_expandable: Some(|row| *row != 2),
        show_expand_all: true,
        ..TableExpansion::new(&|ui, row| {
            typography(ui, TextKind::Body, format!("Details for record {row}"));
        })
    };
    let behavior = TableExpansionBehavior {
        expand_row_by_click: true,
        show_expand_column: !state.hide,
        draw_icon: Some(custom_disclosure),
    };
    if state.virtual_body {
        table
            .show_with(
                ui,
                &mut state.table,
                TableOptions {
                    selection: TableSelection::default(),
                    body: TableBody::Virtual {
                        viewport: &TableViewport {
                            height: 270.0,
                            row_height: 62.0,
                            pins: &[TableColumnPin::Start],
                            row_numbers: false,
                            span: None,
                            max_row_span: 1,
                            scroll_to_row: None,
                        },
                        features: TableViewportFeatures {
                            expansion: Some(TableViewportExpansion {
                                expanded: &mut state.expanded,
                                options,
                                detail_height: 54.0,
                            }),
                            expansion_behavior: behavior,
                            index: None,
                            ..Default::default()
                        },
                        tree: None,
                    },
                },
            )
            .viewport;
    } else {
        table
            .show_with(
                ui,
                &mut state.table,
                TableOptions {
                    selection: TableSelection::default(),
                    body: TableBody::Expandable {
                        expanded: &mut state.expanded,
                        expansion: options,
                        behavior: behavior,
                    },
                },
            )
            .expansion_changed;
    }
}

/// Verify clickable rows keep nested button actions, hide the icon column, and remain keyboard-accessible.
#[test]
fn table_detail_disclosures_support_row_click_hidden_column_and_custom_icons() {
    for virtual_body in [false, true] {
        let mut harness = Harness::builder()
            .with_size([740.0, 610.0])
            .with_theme(egui::Theme::Light)
            .with_render_cursor(false)
            .build_ui_state(
                row_click_demo,
                RowClickDemo {
                    virtual_body,
                    ..RowClickDemo::default()
                },
            );
        harness.run_steps(3);
        let icon = harness.get_by_label("Expand Record 1").rect().center();
        let closed = screenshot(
            &mut harness,
            if virtual_body {
                "49-virtual-custom-disclosure"
            } else {
                "45-table-custom-disclosure"
            },
        );
        assert_eq!(
            closed.get_pixel(icon.x as u32, icon.y as u32).0,
            [0, 0, 255, 255]
        );

        let label = harness
            .get_by_role_and_label(Role::Label, "Record 1")
            .rect();
        harness.hover_at(label.center());
        harness.step();
        harness.drag_at(label.center());
        harness.step();
        harness.drop_at(label.center());
        harness.run_steps(3);
        assert_eq!(harness.state().expanded, BTreeSet::from([1]));
        harness.get_by_label("Details for record 1");
        let open = screenshot(
            &mut harness,
            if virtual_body {
                "50-virtual-row-click-open"
            } else {
                "46-table-row-click-open"
            },
        );
        assert_eq!(
            open.get_pixel(icon.x as u32, icon.y as u32).0,
            [255, 215, 0, 255]
        );
        harness.get_by_label("Inspect 1").click();
        harness.run_steps(3);
        assert_eq!(harness.state().expanded, BTreeSet::from([1]));
        let old_left = label.left();

        harness.state_mut().hide = true;
        harness.run_steps(4);
        let body_label = harness
            .get_by_role_and_label(Role::Label, "Record 1")
            .rect();
        assert_eq!(old_left - body_label.left(), 48.0);
        let toggle = harness.get_by_label("Collapse Record 1").rect();
        assert!(toggle.width() > 300.0);
        assert!(harness.query_by_label("Expand current page").is_none());
        harness.hover_at(body_label.center());
        harness.step();
        harness.drag_at(body_label.center());
        harness.step();
        harness.drop_at(body_label.center());
        harness.run_steps(3);
        assert!(harness.state().expanded.is_empty());
        assert!(harness.get_by_label("Expand Record 1").is_focused());
        harness.key_press(Key::Enter);
        harness.run_steps(3);
        assert_eq!(harness.state().expanded, BTreeSet::from([1]));
        assert!(harness.query_by_label("Expand Record 2").is_none());
        screenshot(
            &mut harness,
            if virtual_body {
                "51-virtual-hidden-disclosure"
            } else {
                "47-table-hidden-disclosure"
            },
        );
    }
}
