use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    collections::BTreeSet,
    time::{Duration, Instant},
};

use egui::{Context, Event, Id, RawInput, Rect, Ui, pos2, vec2};
use egui_antd::{
    Table, TableBody, TableColumn, TableColumnPin, TableExpansion, TableFilter, TableFilterPanel,
    TableHeaderGroup, TableOptions, TableSelection, TableState, TableSummary, TableSummaryCell,
    TableSummaryPlacement, TableTree, TableViewport, TableViewportExpansion, TableViewportFeatures,
    TextKind, typography,
};

thread_local! {
    static ALLOCATIONS: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
    static ROW_KEYS: Cell<usize> = const { Cell::new(0) };
    static CELLS: Cell<usize> = const { Cell::new(0) };
    static TREE_CHILDREN: Cell<usize> = const { Cell::new(0) };
    static LARGE_ALLOCATIONS: Cell<(usize, usize)> = const { Cell::new((usize::MAX, 0)) };
}

/// Nested records for a wide tree viewport.
struct TreeRow {
    /// Globally unique stable key.
    key: usize,
    /// Immediate descendants.
    children: Vec<TreeRow>,
}

/// Sample the viewport of an expanded branch containing 100,000 leaves.
fn measure_tree(linked: bool, scrolling: bool, grouped: bool) -> Vec<(Sample, usize)> {
    let context = Context::default();
    let roots = [TreeRow {
        key: 0,
        children: (1..=100_000)
            .map(|key| TreeRow {
                key,
                children: Vec::new(),
            })
            .collect(),
    }];
    let columns = [TableColumn {
        title: "Record",
        width: Some(240.0),
        cell: |ui, row: &TreeRow| render_cell(ui, &row.key),
        sort: None,
        sort_priority: None,
        filter: None,
    }];
    let table = Table {
        id: Id::unique("wide tree"),
        rows: &roots,
        columns: &columns,
        row_key: |row| row_key(&row.key),
        row_label: |row| format!("Record {}", row.key),
        selectable: linked,
        page_size: None,
    };
    let mut state = TableState::default();
    state.selected.extend(linked.then_some(5));
    let mut expanded = BTreeSet::from([0]);
    let summary = TableSummary {
        placement: TableSummaryPlacement::Top,
        row_height: 40.0,
        rows: &[&[TableSummaryCell {
            column: 0,
            span: 1,
            draw: &|ui, rows| {
                assert_eq!(rows.iter().len(), 1);
                typography(ui, TextKind::Body, "1 root");
            },
        }]],
    };
    let mut output = Vec::new();
    for frame in 0..32 {
        let events = if scrolling {
            vec![
                Event::PointerMoved(pos2(180.0, 200.0)),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -45.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        } else {
            Vec::new()
        };
        ALLOCATIONS.with(|count| count.set((0, 0)));
        ROW_KEYS.with(|count| count.set(0));
        TREE_CHILDREN.with(|count| count.set(0));
        CELLS.with(|count| count.set(0));
        let started = Instant::now();
        let mut result = context.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(740.0, 510.0))),
                time: Some(frame as f64 / 60.0),
                events,
                ..Default::default()
            },
            |ui| {
                let output = table
                    .show_with(
                        ui,
                        &mut state,
                        TableOptions {
                            selection: TableSelection::default(),
                            body: TableBody::Virtual {
                                viewport: &TableViewport {
                                    height: 320.0,
                                    row_height: 55.0,
                                    pins: &[TableColumnPin::Start],
                                    row_numbers: false,
                                    span: None,
                                    max_row_span: 1,
                                    scroll_to_row: None,
                                },
                                features: if grouped {
                                    TableViewportFeatures {
                                        headers: &[TableHeaderGroup {
                                            title: "Organization",
                                            columns: 0..1,
                                            children: &[],
                                        }],
                                        summary: Some(&summary),
                                        ..TableViewportFeatures::default()
                                    }
                                } else {
                                    TableViewportFeatures::default()
                                },
                                tree: Some(TableTree {
                                    children: |row| {
                                        TREE_CHILDREN.with(|count| count.set(count.get() + 1));
                                        &row.children
                                    },
                                    expanded: &mut expanded,
                                    column: 0,
                                    indent: 15.0,
                                    linked: linked,
                                }),
                            },
                        },
                    )
                    .viewport;
                assert!(!output.visible_rows.is_empty());
                if scrolling && frame > 7 {
                    assert!(output.visible_rows.start > 0);
                }
            },
        );
        std::hint::black_box(context.tessellate(result.shapes, result.pixels_per_point));
        result.textures_delta.clear();
        let time = started.elapsed();
        let (allocations, bytes) = ALLOCATIONS.with(Cell::get);
        if frame >= 8 {
            output.push((
                Sample {
                    time,
                    allocations,
                    bytes,
                    large_allocations: 0,
                    keys: ROW_KEYS.with(Cell::get),
                    cells: CELLS.with(Cell::get),
                },
                TREE_CHILDREN.with(Cell::get),
            ));
        }
    }
    output
}

/// Print the local costs for expanded virtual tree idle and wheel frames.
#[test]
#[ignore = "reports machine-specific measurements"]
fn tree_frame_cost() {
    for linked in [false, true] {
        for scrolling in [false, true] {
            let mut samples = measure_tree(linked, scrolling, false);
            samples.sort_by_key(|(sample, _)| sample.time);
            let (frame, children) = samples[samples.len() / 2];
            println!("linked={linked} scroll={scrolling} frame={frame:?} children={children}");
        }
    }
}

/// Prevent full-node work in the default unsorted tree with one open branch.
#[test]
fn virtual_tree_cost_tracks_mounted_rows_at_one_hundred_thousand_nodes() {
    for scrolling in [false, true] {
        for (frame, children) in measure_tree(false, scrolling, false) {
            assert!(frame.cells <= 7, "{frame:?}");
            assert!(frame.keys <= 12, "{frame:?}");
            assert!(children <= 12, "visited {children} child slices");
            assert!(frame.bytes < 1_000_000, "{frame:?}");
        }
        for (frame, children) in measure_tree(true, scrolling, false) {
            assert!(frame.cells <= 7, "{frame:?}");
            assert!(frame.keys <= 100_100, "{frame:?}");
            assert!(children <= 100_100, "visited {children} child slices");
            assert!(frame.bytes < 1_000_000, "{frame:?}");
        }
    }
}

/// Keep grouped headings and a fixed summary independent of expanded descendant count.
#[test]
fn grouped_virtual_tree_summary_keeps_mounted_work_bounded() {
    for (frame, children) in measure_tree(false, true, true) {
        assert!(frame.cells <= 7, "{frame:?}");
        assert!(frame.keys <= 12, "{frame:?}");
        assert!(children <= 12, "visited {children} child slices");
        assert!(frame.bytes < 1_000_000, "{frame:?}");
    }
}

/// Count allocations on the test thread using the system allocator.
struct CountedAllocator;

#[global_allocator]
static ALLOCATOR: CountedAllocator = CountedAllocator;

/// Count allocations large enough to store another complete row index.
fn count_large_allocation(bytes: usize) {
    let _ = LARGE_ALLOCATIONS.try_with(|counter| {
        let (minimum, count) = counter.get();
        if bytes >= minimum {
            counter.set((minimum, count + 1));
        }
    });
}

// The wrapper forwards the same allocator layout and pointer for each operation.
unsafe impl GlobalAlloc for CountedAllocator {
    /// Count an allocation's bytes. Example: allocating a 64-byte layout adds 64 bytes.
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_large_allocation(layout.size());
        let _ = ALLOCATIONS.try_with(|counts| {
            let (operations, bytes) = counts.get();
            counts.set((operations + 1, bytes + layout.size()));
        });
        unsafe { System.alloc(layout) }
    }

    /// Free a pointer allocated by the wrapper using its original layout.
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) };
    }

    /// Count a resize and pass it to the same allocator.
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count_large_allocation(size);
        let _ = ALLOCATIONS.try_with(|counts| {
            let (operations, bytes) = counts.get();
            counts.set((operations + 1, bytes + size));
        });
        unsafe { System.realloc(pointer, layout, size) }
    }
}

/// Count a caller-provided key access. Example: index 5 has key 5.
fn row_key(row: &usize) -> usize {
    ROW_KEYS.with(|count| count.set(count.get() + 1));
    *row
}

/// Draw and count a data cell. Example: index 5 paints "Record 5".
fn render_cell(ui: &mut Ui, row: &usize) {
    CELLS.with(|count| count.set(count.get() + 1));
    typography(ui, TextKind::Body, format!("Record {row}"));
}

/// Table workload for either an idle or a scrolling frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scenario {
    /// Three scrolling columns.
    Plain,
    /// First and last columns pinned, with a real horizontal overflow.
    Pinned,
    /// Pinned columns and one open detail.
    Expanded,
    /// The same open detail with a reusable source-row index.
    IndexedExpansion,
    /// Pinned columns ordered by the first column.
    Sorted,
    /// Pinned columns ordered by two priorities with many tied values.
    MultiSorted,
    /// The same two priorities, 25% matching rows, and a 1,000-row page.
    FilteredPage,
}

/// CPU and traversal measurements for one prepared viewport.
#[derive(Clone, Copy, Debug)]
struct Sample {
    /// UI layout plus CPU tessellation time.
    time: Duration,
    /// Allocation and reallocation calls.
    allocations: usize,
    /// Requested bytes, including reallocations.
    bytes: usize,
    /// Allocations and reallocations at least as large as one full row index.
    large_allocations: usize,
    /// Invocations of the host's stable-key callback.
    keys: usize,
    /// Invocations of the host's cell callback.
    cells: usize,
}

/// Measure warmed frames from one viewport. Example: scrolling changes the visible records.
fn measure(row_count: usize, scenario: Scenario, scrolling: bool, samples: usize) -> Vec<Sample> {
    if cfg!(debug_assertions) && scenario == Scenario::Sorted {
        // egui debug builds register widget ID sources in a process-wide map.
        // Prime every ID on this run's trajectory before measuring the same frames.
        measure_trajectory(row_count, scenario, scrolling, samples);
    }
    measure_trajectory(row_count, scenario, scrolling, samples)
}

/// Render the same wheel trajectory from a fresh context and collect per-frame costs.
fn measure_trajectory(
    row_count: usize,
    scenario: Scenario,
    scrolling: bool,
    samples: usize,
) -> Vec<Sample> {
    let context = Context::default();
    let multi = matches!(scenario, Scenario::MultiSorted | Scenario::FilteredPage);
    let filtered = scenario == Scenario::FilteredPage;
    let rows: Vec<usize> = if multi {
        (0..row_count)
            .map(|index| index * 8713 % row_count)
            .collect()
    } else {
        (0..row_count).rev().collect()
    };
    let columns = [
        TableColumn {
            title: "Name",
            width: Some(140.0),
            cell: render_cell,
            sort: Some(if multi {
                |a, b| (a % 8).cmp(&(b % 8))
            } else {
                usize::cmp
            }),
            sort_priority: multi.then_some(2),
            filter: None,
        },
        TableColumn {
            title: "Address",
            width: Some(720.0),
            cell: render_cell,
            sort: multi.then_some(|a: &usize, b: &usize| (a % 64).cmp(&(b % 64))),
            sort_priority: multi.then_some(1),
            filter: filtered.then_some(TableFilter {
                options: &[],
                panel: TableFilterPanel::Menu,
                multiple: false,
                searchable: false,
                apply_on_close: true,
                matches: |row, _| row.is_multiple_of(4),
            }),
        },
        TableColumn {
            title: "Action",
            width: Some(110.0),
            cell: render_cell,
            sort: None,
            sort_priority: None,
            filter: None,
        },
    ];
    let table = Table {
        id: Id::unique("scale table"),
        rows: &rows,
        columns: &columns,
        row_key,
        row_label: |row| row.to_string(),
        selectable: false,
        page_size: filtered.then_some(1000),
    };
    let row_index = (scenario == Scenario::IndexedExpansion).then(|| table.index_rows());
    let fixed = [
        TableColumnPin::Start,
        TableColumnPin::Scroll,
        TableColumnPin::End,
    ];
    let options = TableViewport {
        height: 320.0,
        row_height: 55.0,
        pins: if scenario == Scenario::Plain {
            &[]
        } else {
            &fixed
        },
        row_numbers: false,
        span: None,
        max_row_span: 1,
        scroll_to_row: None,
    };
    let mut state = TableState::default();
    if scenario == Scenario::Sorted {
        state.sort = Some((0, false));
    }
    if multi {
        state.multiple_sorts.extend([(0, false), (1, true)]);
    }
    if filtered {
        state.set_filter(1, BTreeSet::from(["multiples-of-four".to_owned()]));
        state.page = 2;
    }
    let mut expanded = BTreeSet::from([row_count - 1]);
    let selection = TableSelection::default();
    let details = |ui: &mut Ui, row: &usize| {
        typography(ui, TextKind::Body, format!("Details {row}"));
    };
    let mut output = Vec::with_capacity(samples);
    for index in 0..samples + 8 {
        let events = if scrolling {
            vec![
                Event::PointerMoved(pos2(340.0, 140.0)),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -45.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        } else {
            Vec::new()
        };
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(740.0, 510.0))),
            time: Some(index as f64 / 60.0),
            events,
            ..RawInput::default()
        };
        ALLOCATIONS.with(|count| count.set((0, 0)));
        LARGE_ALLOCATIONS.with(|count| count.set((row_count * size_of::<usize>(), 0)));
        ROW_KEYS.with(|count| count.set(0));
        CELLS.with(|count| count.set(0));
        let started = Instant::now();
        let mut frame = context.run_ui(input, |ui| {
            if matches!(scenario, Scenario::Expanded | Scenario::IndexedExpansion) {
                let expansion = TableViewportExpansion {
                    expanded: &mut expanded,
                    options: TableExpansion::new(&details),
                    detail_height: 60.0,
                };
                if let Some(row_index) = &row_index {
                    table
                        .show_with(
                            ui,
                            &mut state,
                            TableOptions {
                                selection: selection,
                                body: TableBody::Virtual {
                                    viewport: &options,
                                    features: TableViewportFeatures {
                                        expansion: Some(expansion),
                                        index: Some(row_index),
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
                            &mut state,
                            TableOptions {
                                selection: selection,
                                body: TableBody::Virtual {
                                    viewport: &options,
                                    features: TableViewportFeatures {
                                        expansion: Some(expansion),
                                        ..Default::default()
                                    },
                                    tree: None,
                                },
                            },
                        )
                        .viewport;
                }
            } else {
                table
                    .show_with(
                        ui,
                        &mut state,
                        TableOptions {
                            selection: TableSelection::default(),
                            body: TableBody::Virtual {
                                viewport: &options,
                                features: Default::default(),
                                tree: None,
                            },
                        },
                    )
                    .viewport;
            }
        });
        let primitives = context.tessellate(frame.shapes, frame.pixels_per_point);
        std::hint::black_box(primitives);
        // A CPU-only sample has no GPU textures to update.
        frame.textures_delta.clear();
        let large_allocations = LARGE_ALLOCATIONS.with(|count| count.replace((usize::MAX, 0)).1);
        let time = started.elapsed();
        let (allocations, bytes) = ALLOCATIONS.with(Cell::get);
        if index >= 8 {
            output.push(Sample {
                time,
                allocations,
                bytes,
                large_allocations,
                keys: ROW_KEYS.with(Cell::get),
                cells: CELLS.with(Cell::get),
            });
        }
    }
    output
}

/// Keep the fixed-column path proportional to mounted rows at 10,000 and 100,000 records.
#[test]
fn visible_row_work_stays_bounded_at_one_hundred_thousand_rows() {
    for row_count in [10_000, 100_000] {
        for scenario in [Scenario::Plain, Scenario::Pinned] {
            for scrolling in [false, true] {
                let frames = measure(row_count, scenario, scrolling, 12);
                assert!(
                    frames
                        .iter()
                        .all(|sample| sample.keys <= 7 && sample.cells <= 21)
                );
                assert!(frames.iter().any(|sample| sample.cells >= 12));
            }
        }
    }
}

/// Reuse the row-index storage on warm monotonic sort frames.
#[test]
fn monotonic_sort_reuses_index_allocation_at_one_hundred_thousand_rows() {
    for scrolling in [false, true] {
        let frames = measure(100_000, Scenario::Sorted, scrolling, 12);
        let budget = 250_000;
        assert!(
            frames
                .iter()
                .all(|sample| sample.bytes <= budget && sample.large_allocations == 0),
            "row-index or sort scratch allocations exceeded {budget} bytes: {frames:?}"
        );
    }
}

/// Keep sparse expansion proportional to mounted rows after one source-index build.
#[test]
fn indexed_expansion_visits_only_mounted_keys_at_one_hundred_thousand_rows() {
    for scrolling in [false, true] {
        let indexed = measure(100_000, Scenario::IndexedExpansion, scrolling, 12);
        let scanned = measure(100_000, Scenario::Expanded, scrolling, 12);
        for (indexed, scanned) in indexed.iter().zip(scanned) {
            assert!(indexed.keys <= 14, "indexed frame {indexed:?}");
            assert_eq!(indexed.cells, scanned.cells);
            assert_eq!(indexed.keys + 100_000, scanned.keys);
        }
    }
}

/// Print a sampled frame-time matrix. Run explicitly to record local baseline and comparison.
#[test]
#[ignore = "reports machine-specific measurements"]
fn table_frame_cost_matrix() {
    for row_count in [10_000, 100_000] {
        for scenario in [
            Scenario::Plain,
            Scenario::Pinned,
            Scenario::Expanded,
            Scenario::IndexedExpansion,
            Scenario::Sorted,
            Scenario::MultiSorted,
            Scenario::FilteredPage,
        ] {
            for scrolling in [false, true] {
                let mut samples = measure(row_count, scenario, scrolling, 100);
                samples.sort_by_key(|sample| sample.time);
                let middle = samples[samples.len() / 2];
                let p95 = samples[samples.len() * 95 / 100];
                println!(
                    "{row_count:>6} {scenario:?} scroll={scrolling} p50={:.1}us p95={:.1}us alloc/frame={} bytes/frame={} max_keys={} max_cells={}",
                    middle.time.as_secs_f64() * 1_000_000.0,
                    p95.time.as_secs_f64() * 1_000_000.0,
                    middle.allocations,
                    middle.bytes,
                    samples.iter().map(|sample| sample.keys).max().unwrap(),
                    samples.iter().map(|sample| sample.cells).max().unwrap(),
                );
            }
        }
    }
}
