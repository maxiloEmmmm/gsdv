use std::{env, fs, path::PathBuf};

use egui::{Align, Align2, Color32, Id, Key, Rect, Sense, Ui, vec2};
use egui_antd::{
    DividerOptions, GridBreakpoint, GridColumn, GridColumnConfig, GridColumnWidth, GridJustify,
    GridRowConfig, GridRowOptions, PresetColor, Size, SliderMark, SliderOptions, TagOptions,
    TagPresentation, TextKind, ThemeMetrics, divider_with, grid_row, grid_row_configured,
    slider_with, tag_presented, typography,
};
use egui_kittest::{Harness, kittest::Queryable};

/// Marks and dimensions in the official playground.
const GUTTERS: [f64; 6] = [8.0, 16.0, 24.0, 32.0, 40.0, 48.0];

/// Column counts offered by the official playground.
const COUNTS: [usize; 6] = [2, 3, 4, 6, 8, 12];

/// Values chosen in the official playground. Example: [1, 1, 2] draws four columns separated by 16 points.
struct Playground {
    /// Indices of the horizontal and vertical gap and the column count.
    values: [f64; 3],
    /// Current top grid cell rectangles in semantic order.
    cells: Vec<Rect>,
}

/// Draw the three discrete controls and both example Rows. Example: selecting 12 yields three groups of 12.
fn playground(ui: &mut Ui, state: &mut Playground) {
    let labels = [
        "Horizontal Gutter (px)",
        "Vertical Gutter (px)",
        "Column Count",
    ];
    let marks = [
        ["8", "16", "24", "32", "40", "48"],
        ["8", "16", "24", "32", "40", "48"],
        ["2", "3", "4", "6", "8", "12"],
    ];
    for (index, label) in labels.into_iter().enumerate() {
        typography(ui, TextKind::Body, format!("{label}:"));
        let marks: [SliderMark<'_>; 6] = std::array::from_fn(|mark| SliderMark {
            value: mark as f64,
            label: marks[index][mark],
        });
        slider_with(
            ui,
            label,
            &mut state.values[index],
            0.0..=5.0,
            SliderOptions {
                step: None,
                marks: &marks,
                length: Some(ui.available_width() * 0.5),
                tooltip_formatter: Some(&|value| {
                    marks.get(value as usize).map(|mark| mark.label.to_owned())
                }),
                ..Default::default()
            },
        );
    }

    let horizontal = GUTTERS[state.values[0] as usize] as f32;
    let vertical = GUTTERS[state.values[1] as usize] as f32;
    let count = COUNTS[state.values[2] as usize];
    let column = GridColumn {
        span: (24 / count) as u8,
        ..Default::default()
    };
    let options = GridRowOptions {
        gutter: vec2(horizontal, vertical),
        row_height: 120.0,
        ..Default::default()
    };
    ui.add_space(18.0);
    state.cells.clear();
    grid_row(ui, &vec![column; count * 2], options, |_, ui| {
        state.cells.push(playground_cell(ui));
    });
    typography(ui, TextKind::Body, "Another Row:");
    grid_row(ui, &vec![column; count], options, |_, ui| {
        playground_cell(ui);
    });
    let columns = format!("  <Col span={{{}}} />\n", column.span).repeat(count);
    for body in [columns.repeat(2), columns] {
        egui::Frame::new()
            .fill(Color32::from_gray(249))
            .corner_radius(6)
            .inner_margin(12)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                typography(
                    ui,
                    TextKind::Code,
                    format!("<Row gutter={{[{horizontal}, {vertical}]}}>\n{body}</Row>"),
                );
            });
    }
}

/// Paint the blue tile from the playground. Example: a 100-point track yields a 100-by-120 point tile.
fn playground_cell(ui: &mut Ui) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 120.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, 4, Color32::from_rgb(0, 146, 255));
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        "Column",
        ThemeMetrics::current(ui).font(Size::Middle),
        Color32::WHITE,
    );
    rect
}

/// Draw the responsive flex sample at the viewport breakpoint. Example: Sm fits two of ten cells per row.
fn responsive_flex(ui: &mut Ui, cells: &mut Vec<Rect>) {
    const WIDTHS: [(GridBreakpoint, GridColumnWidth); 4] = [
        (GridBreakpoint::Sm, GridColumnWidth::Fraction(0.5)),
        (GridBreakpoint::Md, GridColumnWidth::Fraction(0.4)),
        (GridBreakpoint::Lg, GridColumnWidth::Fraction(0.2)),
        (GridBreakpoint::Xl, GridColumnWidth::Fraction(0.1)),
    ];
    let columns = [GridColumnConfig {
        width: GridColumnWidth::Fraction(1.0),
        responsive: &WIDTHS,
        ..Default::default()
    }; 10];
    cells.clear();
    grid_row_configured(
        ui,
        Id::unique("responsive flex"),
        &columns,
        GridRowConfig {
            gutter: vec2(0.0, 16.0),
            ..Default::default()
        },
        |index, ui| {
            cells.push(official_cell(ui, index, "Col", 54.0));
        },
    );
}

/// Paint the Ant Design documentation's alternating column backgrounds.
fn official_cell(ui: &mut Ui, index: usize, label: &str, height: f32) -> Rect {
    let color = if index.is_multiple_of(2) {
        Color32::from_rgb(80, 153, 255)
    } else {
        Color32::from_rgb(22, 119, 255)
    };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(rect, 0, color);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        ThemeMetrics::current(ui).font(Size::Middle),
        Color32::WHITE,
    );
    rect
}

/// Compare a span, offset, order and shifted column using the standard Row entry point.
fn official_row(
    ui: &mut Ui,
    columns: &[GridColumn],
    labels: &[&str],
    justify: GridJustify,
    shaded: bool,
) -> Vec<Rect> {
    ui.add_space(8.0);
    let background = if shaded {
        Some(ui.painter().add(egui::Shape::Noop))
    } else {
        None
    };
    let mut cells = vec![Rect::NOTHING; columns.len()];
    let row = grid_row(
        ui,
        columns,
        GridRowOptions {
            row_height: 54.0,
            justify,
            ..Default::default()
        },
        |index, ui| {
            cells[index] = official_cell(ui, index, labels[index], 54.0);
        },
    );
    if let Some(background) = background {
        ui.painter().set(
            background,
            egui::Shape::rect_filled(
                row.rect.expand2(vec2(0.0, 8.0)),
                0.0,
                Color32::from_gray(245),
            ),
        );
    }
    ui.add_space(8.0);
    cells
}

/// Draw the title used to separate official Grid rows. Example: "Normal".
fn grid_divider(ui: &mut Ui, title: &str) {
    divider_with(
        ui,
        DividerOptions {
            title: Some(title),
            placement: Align::Min,
            ..Default::default()
        },
    );
}

/// Reproduce the layout examples that use static or viewport-dependent column parameters.
fn official_geometry(ui: &mut Ui, demo: &str, rows: &mut Vec<Vec<Rect>>) {
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let active = GridBreakpoint::at_width(ui.ctx().content_rect().width());
    let column = |span, offset| GridColumn {
        span,
        offset,
        ..Default::default()
    };
    rows.clear();
    match demo {
        "basic" => {
            for (count, label) in [(1, "col"), (2, "col-12"), (3, "col-8"), (4, "col-6")] {
                rows.push(official_row(
                    ui,
                    &vec![column(24 / count as u8, 0); count],
                    &vec![label; count],
                    GridJustify::Start,
                    false,
                ));
            }
        }
        "gutter" => {
            let responsive_gap = match active {
                GridBreakpoint::Xs => 8.0,
                GridBreakpoint::Sm => 16.0,
                GridBreakpoint::Md => 24.0,
                _ => 32.0,
            };
            for (title, horizontal, vertical, count) in [
                ("Horizontal", 16.0, 0.0, 4),
                ("Responsive", responsive_gap, 0.0, 4),
                ("Vertical", 16.0, 24.0, 8),
                ("Gutter(string)", 32.0, 0.0, 4),
            ] {
                grid_divider(ui, title);
                let mut cells = Vec::with_capacity(count);
                grid_row(
                    ui,
                    &vec![column(6, 0); count],
                    GridRowOptions {
                        gutter: vec2(horizontal, vertical),
                        row_height: 38.0,
                        ..Default::default()
                    },
                    |_, ui| {
                        let (rect, _) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
                        ui.painter()
                            .rect_filled(rect, 0, Color32::from_rgb(0, 146, 255));
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            "col-6",
                            ThemeMetrics::current(ui).font(Size::Middle),
                            Color32::WHITE,
                        );
                        cells.push(rect);
                    },
                );
                rows.push(cells);
            }
        }
        "offset" => {
            for (columns, labels) in [
                (&[column(8, 0), column(8, 8)][..], &["col-8", "col-8"][..]),
                (
                    &[column(6, 6), column(6, 6)][..],
                    &["col-6 col-offset-6"; 2][..],
                ),
                (&[column(12, 6)][..], &["col-12 col-offset-6"][..]),
            ] {
                rows.push(official_row(ui, columns, labels, GridJustify::Start, false));
            }
        }
        "sort" => rows.push(official_row(
            ui,
            &[
                GridColumn {
                    push: 6,
                    ..column(18, 0)
                },
                GridColumn {
                    pull: 18,
                    ..column(6, 0)
                },
            ],
            &["col-18 col-push-6", "col-6 col-pull-18"],
            GridJustify::Start,
            false,
        )),
        "flex" => {
            for (title, justify) in [
                ("sub-element align left", GridJustify::Start),
                ("sub-element align center", GridJustify::Center),
                ("sub-element align right", GridJustify::End),
                (
                    "sub-element monospaced arrangement",
                    GridJustify::SpaceBetween,
                ),
                ("sub-element align full", GridJustify::SpaceAround),
                ("sub-element align evenly", GridJustify::SpaceEvenly),
            ] {
                grid_divider(ui, title);
                rows.push(official_row(
                    ui,
                    &[column(4, 0); 4],
                    &["col-4"; 4],
                    justify,
                    true,
                ));
            }
        }
        "flex-order" => {
            let responding = match active {
                GridBreakpoint::Xs => [1, 2, 3, 4],
                GridBreakpoint::Sm => [2, 1, 4, 3],
                GridBreakpoint::Md => [3, 4, 2, 1],
                _ => [4, 3, 1, 2],
            };
            for (title, ordering, labels) in [
                (
                    "Normal",
                    [4, 3, 2, 1],
                    [
                        "1 col-order-4",
                        "2 col-order-3",
                        "3 col-order-2",
                        "4 col-order-1",
                    ],
                ),
                (
                    "Responsive",
                    responding,
                    [
                        "1 col-order-responsive",
                        "2 col-order-responsive",
                        "3 col-order-responsive",
                        "4 col-order-responsive",
                    ],
                ),
            ] {
                grid_divider(ui, title);
                let columns = ordering.map(|order| GridColumn {
                    order,
                    ..column(6, 0)
                });
                rows.push(official_row(
                    ui,
                    &columns,
                    &labels,
                    GridJustify::Start,
                    true,
                ));
            }
        }
        "responsive" => {
            let span = match active {
                GridBreakpoint::Xs => 2,
                GridBreakpoint::Sm => 4,
                GridBreakpoint::Md => 6,
                GridBreakpoint::Lg => 8,
                _ => 10,
            };
            let columns = [column(span, 0), column(24 - 2 * span, 0), column(span, 0)];
            rows.push(official_row(
                ui,
                &columns,
                &["Col"; 3],
                GridJustify::Start,
                false,
            ));
        }
        "responsive-more" => {
            let columns = if active >= GridBreakpoint::Lg {
                [column(6, 2); 3]
            } else {
                [column(5, 1), column(11, 1), column(5, 1)]
            };
            rows.push(official_row(
                ui,
                &columns,
                &["Col"; 3],
                GridJustify::Start,
                false,
            ));
        }
        _ => unreachable!("unknown Grid example"),
    }
}

/// Paint the matching breakpoints. Example: a wide desktop renders sm, md and lg together.
fn breakpoint_tags(ui: &mut Ui, visible: &mut Vec<&'static str>) {
    let breakpoint = GridBreakpoint::at_width(ui.ctx().content_rect().width());
    let all = [
        (GridBreakpoint::Sm, "sm"),
        (GridBreakpoint::Md, "md"),
        (GridBreakpoint::Lg, "lg"),
        (GridBreakpoint::Xl, "xl"),
        (GridBreakpoint::Xxl, "xxl"),
        (GridBreakpoint::Xxxl, "xxxl"),
    ];
    visible.clear();
    if breakpoint == GridBreakpoint::Xs {
        visible.push("xs");
    }
    visible.extend(
        all.into_iter()
            .filter_map(|(active, label)| (active <= breakpoint).then_some(label)),
    );
    ui.horizontal(|ui| {
        typography(ui, TextKind::Body, "Current break point:");
        for label in &*visible {
            tag_presented(
                ui,
                label,
                TagOptions::default(),
                TagPresentation {
                    preset: Some(PresetColor::Blue),
                    ..Default::default()
                },
            );
        }
    });
}

/// Paint an opaque white fixture backdrop. Example: the blue tiles have white gutter regions.
fn paint_backdrop(ui: &Ui) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
}

/// Save one actual render in the Grid folder. Example: "official-playground" records the default marks.
fn capture<T>(ui: &mut Harness<'_, T>, name: &str) {
    let frame = ui.render().expect("render Grid");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let path = PathBuf::from(root).join("grid").join(format!("{name}.png"));
        fs::create_dir_all(path.parent().unwrap()).expect("create Grid capture folder");
        let pending = path.with_extension("png.part");
        frame
            .save_with_format(&pending, image::ImageFormat::Png)
            .expect("save Grid capture");
        fs::rename(pending, path).expect("publish Grid capture");
    }
}

/// Ensure pointer and keyboard marks rebuild the documented Grid layout.
#[test]
fn grid_official_playground_changes_gutters_and_count() {
    let mut ui = Harness::builder()
        .with_size([760.0, 960.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, state| {
                paint_backdrop(ui);
                playground(ui, state);
            },
            Playground {
                values: [1.0, 1.0, 2.0],
                cells: Vec::new(),
            },
        );
    ui.run_steps(4);
    assert_eq!(ui.state().cells.len(), 8);
    assert!((ui.state().cells[1].left() - ui.state().cells[0].right() - 16.0).abs() < 0.1);
    capture(&mut ui, "official-playground");

    for label in [
        "Horizontal Gutter (px)",
        "Vertical Gutter (px)",
        "Column Count",
    ] {
        ui.get_by_label(label).click();
        ui.run_steps(3);
        ui.key_press(Key::End);
        ui.run_steps(3);
    }
    assert_eq!(ui.state().values, [5.0, 5.0, 5.0]);
    assert_eq!(ui.state().cells.len(), 24);
    let cells = &ui.state().cells;
    assert!((cells[1].left() - cells[0].right() - 48.0).abs() < 0.1);
    assert!((cells[12].top() - cells[0].bottom() - 48.0).abs() < 0.1);
    capture(&mut ui, "official-playground-updated");
}

/// Ensure a real native viewport resize reflows the ten breakpoint-driven flex cells.
#[test]
fn grid_official_responsive_flex_reflows_after_resize() {
    let mut ui = Harness::builder()
        .with_size([760.0, 640.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, cells| {
                paint_backdrop(ui);
                ui.add_space(8.0);
                responsive_flex(ui, cells);
            },
            Vec::<Rect>::new(),
        );
    for (width, columns, name) in [
        (760.0, 2, "official-responsive-flex-sm"),
        (920.0, 2, "official-responsive-flex-md"),
        (1040.0, 5, "official-responsive-flex-lg"),
        (1240.0, 10, "official-responsive-flex-xl"),
        (500.0, 1, "official-responsive-flex-xs"),
    ] {
        ui.set_size(vec2(width, 640.0));
        ui.run_steps(4);
        assert_eq!(ui.state().len(), 10);
        let actual = ui
            .state()
            .iter()
            .take_while(|cell| cell.top() == ui.state()[0].top())
            .count();
        assert_eq!(actual, columns);
        capture(&mut ui, name);
    }
}

/// Verify the official fixed columns and responsive parameter examples using measured geometry.
#[test]
fn grid_official_placement_and_order() {
    for (demo, width, name) in [
        ("basic", 760.0, "official-basic"),
        ("gutter", 500.0, "official-gutter-xs"),
        ("gutter", 1024.0, "official-gutter-lg"),
        ("offset", 760.0, "official-offset"),
        ("sort", 760.0, "official-sort"),
        ("flex", 760.0, "official-flex"),
        ("flex-order", 760.0, "official-flex-order"),
        ("flex-order", 1024.0, "official-flex-order-lg"),
        ("responsive", 500.0, "official-responsive-xs"),
        ("responsive", 1024.0, "official-responsive-lg"),
        ("responsive-more", 500.0, "official-responsive-more-xs"),
        ("responsive-more", 1024.0, "official-responsive-more-lg"),
    ] {
        let mut ui = Harness::builder()
            .with_size([width, 840.0])
            .with_theme(egui::Theme::Light)
            .with_render_cursor(false)
            .build_ui_state(
                move |ui, rows| {
                    paint_backdrop(ui);
                    official_geometry(ui, demo, rows);
                },
                Vec::<Vec<Rect>>::new(),
            );
        ui.run_steps(4);
        let rows = ui.state();
        let unit = (width - 16.0) / 24.0;
        let equal = |left: f32, right: f32| (left - right).abs() < 0.1;
        let positions = |rects: &[Rect]| {
            let mut indices: Vec<_> = (0..rects.len()).collect();
            indices.sort_by(|left, right| rects[*left].left().total_cmp(&rects[*right].left()));
            indices
        };
        match demo {
            "basic" => {
                assert_eq!(rows.iter().map(Vec::len).collect::<Vec<_>>(), [1, 2, 3, 4]);
                for row in rows {
                    assert!(equal(row[0].width() * row.len() as f32, unit * 24.0));
                }
            }
            "gutter" => {
                let responsive = if width > 992.0 { 32.0 } else { 8.0 };
                for (row, gap) in rows.iter().zip([16.0, responsive, 16.0, 32.0]) {
                    assert!(equal(row[1].left() - row[0].right(), gap));
                }
                assert!(equal(rows[2][4].top() - rows[2][0].bottom(), 24.0));
            }
            "offset" => {
                assert!(equal(rows[0][1].left() - rows[0][0].right(), 8.0 * unit));
                assert!(equal(rows[1][0].left() - rows[0][0].left(), 6.0 * unit));
            }
            "sort" => {
                assert!(equal(rows[0][0].left(), rows[0][1].right()));
                assert!(rows[0][0].left() > rows[0][1].left());
            }
            "flex" => {
                for (index, (start, gap)) in [
                    (0.0, 0.0),
                    (4.0, 0.0),
                    (8.0, 0.0),
                    (0.0, 8.0 / 3.0),
                    (1.0, 2.0),
                    (1.6, 1.6),
                ]
                .into_iter()
                .enumerate()
                {
                    let row = &rows[index];
                    assert!(equal(row[0].left() - rows[0][0].left(), start * unit));
                    assert!(equal(row[1].left() - row[0].right(), gap * unit));
                }
            }
            "flex-order" => {
                assert_eq!(positions(&rows[0]), [3, 2, 1, 0]);
                let expected = if width > 992.0 {
                    [2, 3, 1, 0]
                } else {
                    [1, 0, 3, 2]
                };
                assert_eq!(positions(&rows[1]), expected);
            }
            "responsive" => {
                let expected = if width > 992.0 { [8, 8, 8] } else { [2, 20, 2] };
                for (cell, span) in rows[0].iter().zip(expected) {
                    assert!(equal(cell.width(), span as f32 * unit));
                }
            }
            "responsive-more" => {
                let gap = if width > 992.0 { 2.0 } else { 1.0 };
                assert!(equal(rows[0][1].left() - rows[0][0].right(), gap * unit));
            }
            _ => unreachable!(),
        }
        capture(&mut ui, name);
    }
}

/// Verify that resizing the native viewport renders the set of matching Ant Design breakpoints.
#[test]
fn grid_official_breakpoint_tags_track_viewport() {
    let mut ui = Harness::builder()
        .with_size([760.0, 190.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, labels| {
                paint_backdrop(ui);
                breakpoint_tags(ui, labels);
            },
            Vec::<&'static str>::new(),
        );
    for (width, labels, name) in [
        (500.0, &["xs"][..], "official-useBreakpoint-xs"),
        (760.0, &["sm"][..], "official-useBreakpoint-sm"),
        (1024.0, &["sm", "md", "lg"][..], "official-useBreakpoint-lg"),
        (
            1920.0,
            &["sm", "md", "lg", "xl", "xxl", "xxxl"][..],
            "official-useBreakpoint-xxxl",
        ),
    ] {
        ui.set_size(vec2(width, 190.0));
        ui.run_steps(4);
        assert_eq!(ui.state().as_slice(), labels);
        capture(&mut ui, name);
    }
}
