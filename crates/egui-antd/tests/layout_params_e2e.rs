use std::{env, fs, path::PathBuf};

use egui::{Align, Key, vec2};
use egui_antd::{
    AffixOptions, Button, DividerOptions, DividerVariant, FlexOptions, GridBreakpoint, GridColumn,
    GridJustify, GridRowOptions, Input, LayoutSiderBehavior, LayoutSiderOptions, MasonryItem,
    SiderCollapseChange, SiderCollapseSource, SiderTrigger, SiderZeroWidthTriggerStyle, Size,
    SpaceAddonOptions, SpaceCompactOptions, Theme, affix_in_scroll, divider_with,
    divider_with_title, grid_row, layout_sider, layout_sider_with, masonry_with, space_addon,
    space_compact, space_with,
};
use egui_kittest::{Harness, kittest::Queryable};

/// Verify 24-slot responsive geometry, wrapping, ordering and offsets.
#[test]
fn grid_reorders_and_wraps_responsive_columns() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_ui(|ui| {
            let narrow =
                GridBreakpoint::at_width(ui.ctx().content_rect().width()) == GridBreakpoint::Xs;
            grid_row(
                ui,
                &[
                    GridColumn {
                        span: if narrow { 24 } else { 8 },
                        order: 2,
                        ..Default::default()
                    },
                    GridColumn {
                        span: if narrow { 24 } else { 8 },
                        ..Default::default()
                    },
                    GridColumn {
                        span: if narrow { 24 } else { 5 },
                        offset: 3,
                        order: 1,
                        ..Default::default()
                    },
                    GridColumn {
                        span: 0,
                        ..Default::default()
                    },
                ],
                GridRowOptions {
                    gutter: vec2(16.0, 12.0),
                    justify: GridJustify::Start,
                    row_height: 48.0,
                    ..Default::default()
                },
                |index, ui| {
                    ui.add(Button::new(["A", "B", "C", "Hidden"][index]).block(true));
                },
            );
        });
    let a = harness.get_by_label("A").rect();
    let b = harness.get_by_label("B").rect();
    let c = harness.get_by_label("C").rect();
    assert!(b.left() < c.left() && c.left() < a.left());
    assert_eq!(a.top(), b.top());
    assert!(c.left() - b.right() > 16.0);
    assert!(harness.query_by_label("Hidden").is_none());
    capture(&mut harness, "grid", "20-responsive-row");
    harness.set_size(vec2(500.0, 610.0));
    harness.run_steps(2);
    let a = harness.get_by_label("A").rect();
    let b = harness.get_by_label("B").rect();
    let c = harness.get_by_label("C").rect();
    assert!(b.top() < c.top() && c.top() < a.top());
    assert_eq!(a.left(), b.left());
    capture(&mut harness, "grid", "21-responsive-stacked");
}

/// Compare mixed widths, alignment, wrapping and vertical reflow with Ant Design Grid.
#[test]
fn grid_measures_flex_columns_and_aligns_each_line() {
    use egui::{Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui};
    use egui_antd::{
        GridAlign, GridColumnConfig, GridColumnWidth, GridRowConfig, grid_row_configured,
    };

    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, (tall, hits, cells): &mut (f32, usize, Vec<Rect>)| {
                ui.ctx().layer_painter(ui.layer_id()).rect_filled(
                    ui.ctx().content_rect(),
                    0.0,
                    Color32::WHITE,
                );
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(ui.ctx().content_rect().shrink(24.0)),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        cells.clear();
                        let flex = GridColumnWidth::Flex {
                            basis: 0.0,
                            grow: 1.0,
                            shrink: 1.0,
                        };
                        let columns = [
                            GridColumnConfig {
                                width: GridColumnWidth::Fixed(100.0),
                                ..Default::default()
                            },
                            GridColumnConfig {
                                width: flex,
                                ..Default::default()
                            },
                            GridColumnConfig {
                                width: GridColumnWidth::Flex {
                                    basis: 0.0,
                                    grow: 2.0,
                                    shrink: 1.0,
                                },
                                ..Default::default()
                            },
                        ];
                        for (index, align) in [
                            GridAlign::Top,
                            GridAlign::Middle,
                            GridAlign::Bottom,
                            GridAlign::Stretch,
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            grid_row_configured(
                                ui,
                                Id::unique(("flex-grid", index)),
                                &columns,
                                GridRowConfig {
                                    align,
                                    ..Default::default()
                                },
                                |column, ui| {
                                    cells.push(ui.max_rect());
                                    let height = [24.0, *tall, 32.0][column];
                                    let (rect, response) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), height),
                                        Sense::click(),
                                    );
                                    let label = format!("Row {index} column {column}");
                                    response.widget_info(|| {
                                        egui::WidgetInfo::labeled(egui::Role::Button, true, &label)
                                    });
                                    if response.clicked() {
                                        *hits += 1;
                                    }
                                    ui.painter().rect_filled(
                                        rect,
                                        0,
                                        [
                                            Color32::from_rgb(22, 119, 255),
                                            Color32::from_rgb(9, 88, 217),
                                            Color32::from_rgb(22, 119, 255),
                                        ][column],
                                    );
                                    if align == GridAlign::Stretch {
                                        ui.painter().rect_stroke(
                                            ui.max_rect(),
                                            0,
                                            Stroke::new(1.0, Color32::from_gray(192)),
                                            StrokeKind::Inside,
                                        );
                                    }
                                },
                            );
                            ui.add_space(16.0);
                        }
                        let responsive = [
                            (GridBreakpoint::Md, GridColumnWidth::Fraction(0.4)),
                            (GridBreakpoint::Sm, GridColumnWidth::Fraction(0.5)),
                        ];
                        let config = GridColumnConfig {
                            width: GridColumnWidth::Fraction(1.0),
                            responsive: &responsive,
                            ..Default::default()
                        };
                        grid_row_configured(
                            ui,
                            Id::unique("responsive-grid"),
                            &[config; 3],
                            GridRowConfig {
                                gutter: vec2(16.0, 12.0),
                                ..Default::default()
                            },
                            |column, ui: &mut Ui| {
                                let (rect, response) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 24.0),
                                    Sense::hover(),
                                );
                                response.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Label,
                                        true,
                                        format!("Responsive {column}"),
                                    )
                                });
                                ui.painter()
                                    .rect_filled(rect, 0, Color32::from_rgb(9, 88, 217));
                            },
                        );
                    },
                );
            },
            (60.0, 0, Vec::<Rect>::new()),
        );
    harness.run_steps(4);
    let cells = &harness.state().2;
    for row in cells.chunks_exact(3) {
        for (rect, expected) in row.iter().zip([100.0, 592.0 / 3.0, 1184.0 / 3.0]) {
            assert!((rect.width() - expected).abs() <= 0.1);
        }
    }
    assert_eq!(cells[0].top(), cells[1].top());
    assert_eq!(cells[3].center().y, cells[4].center().y);
    assert_eq!(cells[6].bottom(), cells[7].bottom());
    assert!(cells[9..12].iter().all(|rect| rect.height() == 60.0));
    for (row, top) in cells.chunks_exact(3).zip([24.0, 100.0, 176.0, 252.0]) {
        assert_eq!(row[1].top(), top);
    }
    let first = harness.get_by_label("Responsive 0").rect();
    let second = harness.get_by_label("Responsive 1").rect();
    let third = harness.get_by_label("Responsive 2").rect();
    assert_eq!(first.top(), second.top());
    assert_eq!(second.left() - first.right(), 16.0);
    assert_eq!(third.top() - first.bottom(), 12.0);
    capture(&mut harness, "grid", "22-flex-aligned");
    harness.state_mut().0 = 40.0;
    harness.set_size(vec2(500.0, 610.0));
    harness.run_steps(4);
    let cells = &harness.state().2;
    assert_eq!(cells[9].height(), 40.0);
    assert_eq!(cells[6].bottom(), cells[7].bottom());
    let first = harness.get_by_label("Responsive 0").rect();
    let second = harness.get_by_label("Responsive 1").rect();
    assert_eq!(second.top() - first.bottom(), 12.0);
    assert_eq!(first.left(), second.left());
    harness.get_by_label("Row 2 column 0").click();
    harness.run_steps(4);
    assert_eq!(harness.state().1, 1);
    capture(&mut harness, "grid", "24-flex-aligned-narrow");
}

/// Verify the measured CSS flex bases and click targets with Ant's numeric and automatic columns.
#[test]
fn grid_flex_shorthands_measure_the_content_and_reflow() {
    use egui::{Color32, FontId, Id, Sense, UiBuilder};
    use egui_antd::{
        GridColumnConfig, GridColumnWidth, GridIntrinsicWidth, GridRowConfig, TextKind,
        ThemeMetrics, grid_row_configured, typography,
    };

    let mut harness = Harness::builder()
        .with_size([740.0, 340.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, (hits, number_width, cells): &mut (usize, f32, Vec<egui::Rect>)| {
                let viewport = ui.ctx().content_rect();
                ui.ctx()
                    .layer_painter(ui.layer_id())
                    .rect_filled(viewport, 0.0, Color32::WHITE);
                ui.scope_builder(UiBuilder::new().max_rect(viewport.shrink(24.0)), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    cells.clear();
                    for (index, (widths, content)) in [
                        (
                            [
                                GridColumnWidth::Proportional(2.0),
                                GridColumnWidth::Proportional(3.0),
                            ],
                            [*number_width, 100.0],
                        ),
                        (
                            [GridColumnWidth::Fixed(100.0), GridColumnWidth::Auto],
                            [32.0, 60.0],
                        ),
                        (
                            [GridColumnWidth::None, GridColumnWidth::Auto],
                            [100.0, 500.0],
                        ),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let columns = widths.map(|width| GridColumnConfig {
                            width,
                            ..Default::default()
                        });
                        grid_row_configured(
                            ui,
                            Id::unique(("grid-intrinsic", index)),
                            &columns,
                            GridRowConfig {
                                wrap: index != 2,
                                ..Default::default()
                            },
                            |column, ui| {
                                if ui.is_sizing_pass() {
                                    ui.allocate_space(vec2(content[column], 28.0));
                                    return;
                                }
                                cells.push(ui.max_rect());
                                let (rect, response) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 28.0),
                                    Sense::click(),
                                );
                                response.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Button,
                                        true,
                                        format!("Intrinsic {index} {column}"),
                                    )
                                });
                                *hits += usize::from(response.clicked());
                                ui.painter().rect_filled(
                                    rect,
                                    0.0,
                                    if column == 0 {
                                        Color32::from_rgb(22, 119, 255)
                                    } else {
                                        Color32::from_rgb(9, 88, 217)
                                    },
                                );
                            },
                        );
                        ui.add_space(16.0);
                    }

                    let text = "Small Unbreakable";
                    let columns = [
                        GridIntrinsicWidth::MinContent,
                        GridIntrinsicWidth::MaxContent,
                    ]
                    .map(|basis| GridColumnConfig {
                        width: GridColumnWidth::Intrinsic {
                            basis,
                            grow: 0.0,
                            shrink: 0.0,
                        },
                        ..Default::default()
                    });
                    grid_row_configured(
                        ui,
                        Id::unique("grid-text-intrinsic"),
                        &columns,
                        GridRowConfig::default(),
                        |column, ui| {
                            let response = typography(ui, TextKind::Body, text);
                            if !ui.is_sizing_pass() {
                                cells.push(ui.max_rect());
                                let font: FontId = ThemeMetrics::current(ui).font(Size::Middle);
                                let measured = ui.fonts_mut(|fonts| {
                                    fonts
                                        .layout_no_wrap(
                                            if column == 0 { "Unbreakable" } else { text }
                                                .to_owned(),
                                            font,
                                            Color32::BLACK,
                                        )
                                        .size()
                                        .x
                                });
                                assert!((ui.max_rect().width() - measured).abs() < 1.5);
                                assert_eq!(
                                    response.rect.height(),
                                    if column == 0 { 44.0 } else { 22.0 }
                                );
                            }
                        },
                    );
                });
            },
            (0, 60.0, Vec::new()),
        );
    harness.run_steps(3);
    let width = |index: usize| harness.state().2[index].width();
    for (index, expected) in [272.8, 419.2, 100.0, 592.0, 100.0, 592.0]
        .into_iter()
        .enumerate()
    {
        assert!((width(index) - expected).abs() < 0.1);
    }
    assert!(width(6) < width(7));
    capture(&mut harness, "grid", "26-intrinsic-widths");

    harness.state_mut().1 = 80.0;
    harness.set_size(vec2(500.0, 340.0));
    harness.run_steps(3);
    let rects = &harness.state().2;
    assert!((rects[0].width() - 188.8).abs() < 0.1);
    assert_eq!(rects[4].top(), rects[5].top());
    assert_eq!(rects[5].width(), 352.0);
    harness.get_by_label("Intrinsic 2 1").click();
    harness.run_steps(2);
    assert_eq!(harness.state().0, 1);
    capture(&mut harness, "grid", "28-intrinsic-widths-narrow");
}

/// Verify two-dimensional gaps, separators, and explicit Masonry columns.
#[test]
fn space_separates_items_and_masonry_preserves_assigned_columns() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_ui(|ui| {
            space_with(
                ui,
                3,
                FlexOptions {
                    vertical: true,
                    gap: vec2(0.0, 11.0),
                    ..Default::default()
                },
                Some(&mut |ui| {
                    divider_with(
                        ui,
                        DividerOptions {
                            size: Size::Small,
                            ..Default::default()
                        },
                    );
                }),
                |index, ui| {
                    ui.add(Button::new(format!("Action {index}")));
                },
            );
            masonry_with(
                ui,
                3,
                vec2(12.0, 10.0),
                &[
                    MasonryItem {
                        height: 60.0,
                        column: Some(2),
                    },
                    MasonryItem {
                        height: 90.0,
                        column: None,
                    },
                    MasonryItem {
                        height: 60.0,
                        column: None,
                    },
                    MasonryItem {
                        height: 66.0,
                        column: Some(2),
                    },
                ],
                |ui, index| {
                    ui.add(Button::new(format!("Card {index}")).block(true));
                },
            );
        });
    let action = harness.get_by_label("Action 0").rect();
    let second = harness.get_by_label("Action 1").rect();
    assert!((second.top() - action.bottom() - 39.0).abs() < 1.0);
    let card0 = harness.get_by_label("Card 0").rect();
    let card1 = harness.get_by_label("Card 1").rect();
    let card3 = harness.get_by_label("Card 3").rect();
    assert!(card1.left() < card0.left());
    assert_eq!(card0.left(), card3.left());
    assert!((card3.top() - card0.top() - 70.0).abs() < 1.0);
    capture(&mut harness, "space", "20-vertical-separators");
    capture(&mut harness, "masonry", "20-pinned-columns");
}

/// Verify sparse Masonry column geometry. Example: three items retain a four-column grid.
#[test]
fn masonry_retains_configured_columns_and_clamps_pinned_items() {
    let mut harness = Harness::builder()
        .with_size([480.0, 360.0])
        .with_theme(egui::Theme::Light)
        .build_ui(|ui| {
            let canvas = ui.ctx().content_rect();
            ui.painter()
                .with_clip_rect(canvas)
                .rect_filled(canvas, 0, egui::Color32::WHITE);
            let placement = masonry_with(
                ui,
                4,
                vec2(12.0, 10.0),
                &[
                    MasonryItem {
                        column: Some(6),
                        height: 50.0,
                    },
                    MasonryItem {
                        column: None,
                        height: 60.0,
                    },
                    MasonryItem {
                        column: Some(3),
                        height: 42.0,
                    },
                ],
                |ui, index| {
                    ui.add(Button::new(format!("Card {}", index + 1)).block(true));
                },
            );
            assert_eq!(placement, [3, 0, 3]);
        });
    let first = harness.get_by_label("Card 1").rect();
    let second = harness.get_by_label("Card 2").rect();
    let third = harness.get_by_label("Card 3").rect();
    assert_eq!(first.width(), 107.0);
    assert_eq!(first.left() - second.left(), 357.0);
    assert_eq!(third.left(), first.left());
    assert_eq!(third.top() - first.top(), 60.0);
    capture(&mut harness, "masonry", "21-sparse-configured-columns");
}

/// Verify Masonry measures expansion after one draw per pass and follows responsive gutters.
#[test]
fn masonry_measures_live_content_and_responds_to_viewport_size() {
    use egui_antd::{MasonryMeasuredItem, MasonryOptions, MasonryResponsive, masonry_measured};
    let items = [0, 1, 2].map(|index| MasonryMeasuredItem {
        key: egui::Id::unique(index),
        column: (index == 2).then_some(0),
        height: (index == 1).then_some(54.0),
    });
    let mut harness = Harness::builder()
        .with_size([620.0, 360.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (expanded, calls)| {
                paint_sider_canvas(ui);
                let id = ui.make_persistent_id("naturally sized cards");
                *calls = 0;
                masonry_measured(
                    ui,
                    id,
                    MasonryOptions {
                        columns: MasonryResponsive::Breakpoints(&[
                            (GridBreakpoint::Sm, 2),
                            (GridBreakpoint::Xs, 1),
                        ]),
                        horizontal_gap: MasonryResponsive::Fixed(12.0),
                        vertical_gap: Some(MasonryResponsive::Breakpoints(&[
                            (GridBreakpoint::Xs, 8.0),
                            (GridBreakpoint::Sm, 16.0),
                        ])),
                    },
                    &items,
                    true,
                    |ui, index| {
                        *calls += 1;
                        let label = ["Toggle first card", "Fixed card", "Following card"][index];
                        if ui.add(Button::new(label).block(true)).clicked() && index == 0 {
                            *expanded = !*expanded;
                        }
                        if index == 0 && *expanded {
                            ui.add_space(48.0);
                        }
                    },
                );
            },
            (false, 0_usize),
        );
    harness.run_steps(3);
    assert_eq!(harness.state().1, 3);
    let first = harness.get_by_label("Toggle first card").rect();
    let fixed = harness.get_by_label("Fixed card").rect();
    let start = harness.get_by_label("Following card").rect();
    assert!(fixed.left() >= first.right() + 11.9);
    assert_eq!(start.top() - first.bottom(), 16.0);
    harness.get_by_label("Toggle first card").click();
    harness.run_steps(3);
    assert!(harness.state().0);
    assert_eq!(harness.state().1, 3);
    let expanded = harness.get_by_label("Following card").rect();
    assert!(expanded.top() >= start.top() + 48.0);
    capture(&mut harness, "masonry", "23-automatic-height-expanded");
    harness.set_size(vec2(540.0, 360.0));
    harness.run_steps(3);
    let fixed = harness.get_by_label("Fixed card").rect();
    let last = harness.get_by_label("Following card").rect();
    assert_eq!(fixed.left(), first.left());
    assert_eq!(last.left(), first.left());
    assert_eq!(last.top() - fixed.top(), 62.0);
    capture(&mut harness, "masonry", "24-automatic-height-xs");
}

/// Verify cross-axis wrapping and how fixed, growing and shrinking children take available space.
#[test]
fn flex_allocates_main_axis_and_wraps_vertical_items() {
    use egui_antd::{FlexItem, FlexItemsOptions, flex_items};

    let mut harness = Harness::builder()
        .with_size([480.0, 350.0])
        .with_theme(egui::Theme::Light)
        .build_ui(|ui| {
            paint_sider_canvas(ui);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let items = [FlexItem::fixed(vec2(84.0, 32.0)); 4];
            flex_items(
                ui,
                FlexItemsOptions {
                    height: Some(80.0),
                    flex: FlexOptions {
                        vertical: true,
                        wrap: true,
                        gap: vec2(12.0, 8.0),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                &items,
                |ui, index| {
                    ui.add(Button::new(format!("Action {}", index + 1)).block(true));
                },
            );
            ui.add_space(24.0);
            flex_items(
                ui,
                FlexItemsOptions {
                    justify: GridJustify::SpaceBetween,
                    ..Default::default()
                },
                &items[..3],
                |ui, index| {
                    ui.add(Button::new(format!("Spread {}", index + 1)).block(true));
                },
            );
            ui.add_space(24.0);
            flex_items(
                ui,
                FlexItemsOptions {
                    flex: FlexOptions {
                        gap: vec2(12.0, 0.0),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                &[
                    FlexItem {
                        size: vec2(84.0, 32.0),
                        grow: 1.0,
                        shrink: 1.0,
                    },
                    FlexItem {
                        size: vec2(84.0, 32.0),
                        grow: 2.0,
                        shrink: 1.0,
                    },
                ],
                |ui, index| {
                    ui.add(Button::new(format!("Grow {}", index + 1)).block(true));
                },
            );
            ui.add_space(24.0);
            flex_items(
                ui,
                FlexItemsOptions::default(),
                &[
                    FlexItem {
                        size: vec2(300.0, 32.0),
                        grow: 0.0,
                        shrink: 1.0,
                    },
                    FlexItem {
                        size: vec2(300.0, 32.0),
                        grow: 0.0,
                        shrink: 1.0,
                    },
                ],
                |ui, index| {
                    ui.add(Button::new(format!("Shrink {}", index + 1)).block(true));
                },
            );
            ui.add_space(24.0);
            flex_items(
                ui,
                FlexItemsOptions {
                    height: Some(80.0),
                    wrap_reverse: true,
                    flex: FlexOptions {
                        vertical: true,
                        wrap: true,
                        gap: vec2(12.0, 8.0),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                &items,
                |ui, index| {
                    ui.add(Button::new(format!("Reverse {}", index + 1)).block(true));
                },
            );
        });
    let rect = |label| harness.get_by_label(label).rect();
    let [first, second, third, fourth] = ["Action 1", "Action 2", "Action 3", "Action 4"].map(rect);
    assert_eq!(third.left() - first.right(), 12.0);
    assert_eq!(third.top(), first.top());
    assert_eq!(second.top() - first.bottom(), 8.0);
    assert_eq!(fourth.top(), second.top());
    let [first, center, last] = ["Spread 1", "Spread 2", "Spread 3"].map(rect);
    assert_eq!(first.left(), 8.0);
    assert_eq!(center.center().x, 240.0);
    assert_eq!(last.right(), 472.0);
    let [first, second] = ["Grow 1", "Grow 2"].map(rect);
    assert!((first.width() - (84.0 + 284.0 / 3.0)).abs() < 0.1);
    assert_eq!(second.right(), 472.0);
    assert_eq!(rect("Shrink 1").width(), 232.0);
    assert_eq!(rect("Shrink 2").width(), 232.0);
    assert_eq!(rect("Reverse 1").left() - rect("Reverse 3").right(), 12.0);
    capture(&mut harness, "flex", "21-main-axis-and-vertical-wrap");
}

/// Verify the Ant separator on adjacent solid buttons and the disabled edge.
#[test]
fn compact_solid_buttons_paint_a_seam_only_between_enabled_neighbors() {
    let mut harness = Harness::builder()
        .with_size([400.0, 180.0])
        .with_theme(egui::Theme::Light)
        .build_ui(|ui| {
            space_compact(ui, 3, SpaceCompactOptions::default(), |index, ui| {
                ui.add(
                    Button::primary(["Save", "Duplicate", "Disabled"][index]).enabled(index != 2),
                );
            });
        });
    harness.run_steps(3);
    let second = harness.get_by_label("Duplicate").rect();
    let third = harness.get_by_label("Disabled").rect();
    let sample = |image: &image::RgbaImage, rect: egui::Rect| {
        image
            .get_pixel(rect.left().round() as u32, rect.center().y.round() as u32)
            .0
    };
    let frame = capture(&mut harness, "space", "compact-solid-seam");
    assert_eq!(
        sample(&frame, second),
        Theme::LIGHT.primary.hover.to_array()
    );
    // Ant keeps the one-pixel disabled border here and omits the colored join.
    assert_eq!(sample(&frame, third), Theme::LIGHT.border.to_array());
    harness.hover_at(second.center());
    harness.run_steps(3);
    let hovered = harness.render().expect("render compact hover");
    assert_eq!(
        sample(&hovered, second),
        hovered
            .get_pixel(
                second.left().round() as u32 + 2,
                second.center().y.round() as u32
            )
            .0
    );
}

/// Edit an input and trigger its joined button. Example: the add-on, input and button share their seams.
#[test]
fn compact_controls_share_borders_and_keep_pointer_and_keyboard_actions() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (value, saves): &mut (String, usize)| {
                let canvas = ui.ctx().content_rect();
                ui.painter()
                    .with_clip_rect(canvas)
                    .rect_filled(canvas, 0.0, egui::Color32::WHITE);
                ui.add_space(16.0);
                space_compact(
                    ui,
                    3,
                    SpaceCompactOptions {
                        size: Some(Size::Small),
                        ..Default::default()
                    },
                    |index, ui| match index {
                        0 => {
                            space_addon(ui, "https://", SpaceAddonOptions::default());
                        }
                        1 => {
                            ui.add(Input::new(value).width(140.0))
                                .accessible_name("Host");
                        }
                        _ => {
                            if ui.add(Button::new("Save")).clicked() {
                                *saves += 1;
                            }
                        }
                    },
                );
                ui.add_space(16.0);
                ui.allocate_ui(vec2(132.0, 0.0), |ui| {
                    space_compact(
                        ui,
                        3,
                        SpaceCompactOptions {
                            vertical: true,
                            block: true,
                            size: Some(Size::Small),
                        },
                        |index, ui| {
                            let mut button = Button::new(["Copy", "Move", "Delete"][index]);
                            if index == 1 {
                                button = button.size(Size::Middle);
                            }
                            ui.add(button);
                        },
                    );
                });
            },
            (String::new(), 0),
        );
    let addon = harness.get_by_label("https://").rect();
    let input = harness.get_by_label("Host").rect();
    let button = harness.get_by_label("Save").rect();
    assert_eq!(addon.height(), 24.0);
    assert_eq!(input.height(), 24.0);
    assert_eq!(button.height(), 24.0);
    assert!(
        (addon.right() - input.left() - 1.0).abs() <= 0.1,
        "{addon:?} {input:?}"
    );
    assert!(
        (input.right() - button.left() - 1.0).abs() <= 0.1,
        "{input:?} {button:?}"
    );
    let copy = harness.get_by_label("Copy").rect();
    let moving = harness.get_by_label("Move").rect();
    let delete = harness.get_by_label("Delete").rect();
    assert_eq!(moving.height(), 32.0);
    assert!((copy.bottom() - moving.top() - 1.0).abs() <= 0.1);
    assert_eq!(copy.width(), delete.width());
    let image = capture(&mut harness, "space", "22-compact-addon");
    let y = input.top().floor() as u32;
    let left = input.left().round() as u32;
    let right = input.right().round() as u32;
    let border = Theme::LIGHT.border.to_array();
    assert!((left..right).all(|x| image.get_pixel(x, y).0 == border));
    assert_eq!(
        image.get_pixel(addon.left() as u32, y).0,
        egui::Color32::WHITE.to_array()
    );
    harness.get_by_label("Host").click();
    harness.run_steps(2);
    harness.get_by_label("Host").type_text("example.org");
    harness.run_steps(2);
    assert_eq!(harness.state().0, "example.org");
    harness.get_by_label("Save").click();
    harness.run_steps(2);
    assert_eq!(harness.state().1, 1);
    capture(&mut harness, "space", "23-compact-filled");
}

/// Verify divider raster patterns and custom title position.
#[test]
fn divider_paints_dashed_rails_and_aligned_titles() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_ui(|ui| {
            let top = ui.ctx().content_rect();
            ui.painter()
                .with_clip_rect(top)
                .rect_filled(top, 0.0, egui::Color32::WHITE);
            ui.add_space(20.0);
            divider_with(
                ui,
                DividerOptions {
                    title: Some("Early title"),
                    placement: Align::Min,
                    edge_margin: Some(24.0),
                    variant: DividerVariant::Dashed,
                    ..Default::default()
                },
            );
            divider_with(
                ui,
                DividerOptions {
                    title: Some("Late title"),
                    placement: Align::Max,
                    variant: DividerVariant::Dotted,
                    plain: true,
                    ..Default::default()
                },
            );
            ui.horizontal(|ui| {
                ui.add(Button::new("Left"));
                divider_with(
                    ui,
                    DividerOptions {
                        vertical: true,
                        ..Default::default()
                    },
                );
                ui.add(Button::new("Right"));
            });
        });
    let first = harness.get_by_label("Early title").rect();
    let image = capture(&mut harness, "divider", "20-title-and-variants");
    let y = first.center().y.floor() as u32;
    assert!((200..620).any(|x| image.get_pixel(x, y).0[0] < 253));
    assert!((200..620).any(|x| image.get_pixel(x, y).0[0] == 255));
    assert!((8..30).all(|x| image.get_pixel(x, y).0[0] == 255));
    assert!(
        harness.get_by_label("Right").rect().left() - harness.get_by_label("Left").rect().right()
            >= 17.0
    );
}

/// Render live title controls and verify alignment, rail offsets and inline vertical behavior.
#[test]
fn divider_aligns_custom_titles_and_keeps_them_interactive() {
    let mut harness = Harness::builder()
        .with_size([480.0, 288.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (count, rects): &mut (usize, [egui::Rect; 5])| {
                let canvas = ui.ctx().content_rect();
                ui.painter()
                    .with_clip_rect(canvas)
                    .rect_filled(canvas, 0, egui::Color32::WHITE);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                for (index, (placement, edge_margin, label)) in [
                    (Align::Min, Some(28.0), "Start"),
                    (Align::Center, Some(200.0), "Center"),
                    (Align::Max, None, "End"),
                    (Align::Max, Some(36.0), "Offset end"),
                ]
                .into_iter()
                .enumerate()
                {
                    let result = divider_with_title(
                        ui,
                        DividerOptions {
                            placement,
                            edge_margin,
                            ..Default::default()
                        },
                        vec2(112.0, 24.0),
                        |ui| ui.add(Button::new(label).size(Size::Small).block(true)),
                    );
                    rects[index] = result.response.rect;
                    if result.inner.is_some_and(|button| button.clicked()) {
                        *count += 1;
                    }
                }
                ui.horizontal(|ui| {
                    ui.add(Button::new("Before"));
                    let result = divider_with_title(
                        ui,
                        DividerOptions {
                            vertical: true,
                            variant: DividerVariant::Dashed,
                            ..Default::default()
                        },
                        vec2(112.0, 24.0),
                        |_| panic!("vertical divider rendered a title"),
                    );
                    assert!(result.inner.is_none());
                    rects[4] = result.response.rect;
                    ui.add(Button::new("After"));
                });
            },
            (0, [egui::Rect::NOTHING; 5]),
        );
    let [start, center, end, offset_end, vertical] = harness.state().1;
    let start_title = harness.get_by_label("Start").rect();
    let center_title = harness.get_by_label("Center").rect();
    let end_title = harness.get_by_label("End").rect();
    let offset_title = harness.get_by_label("Offset end").rect();
    assert_eq!(start_title.size(), vec2(112.0, 24.0));
    assert_eq!(start_title.left() - start.left(), 28.0);
    assert_eq!(center_title.center(), center.center());
    let short_rail = (end.width() - 112.0 - 32.0) * 0.05;
    assert!((end.right() - end_title.right() - short_rail - 16.0).abs() < 0.1);
    assert_eq!(offset_end.right() - offset_title.right(), 36.0);
    assert_eq!(vertical.width(), 17.0);
    assert!((vertical.height() - 12.6).abs() <= 0.51, "{vertical:?}");
    assert_eq!(
        harness.get_by_label("Before").rect().right(),
        vertical.left()
    );
    assert_eq!(
        harness.get_by_label("After").rect().left(),
        vertical.right()
    );
    let image = capture(&mut harness, "divider", "21-custom-title-alignments");
    assert_eq!(image.get_pixel(12, start.center().y as u32).0[0], 255);
    assert!(image.get_pixel(450, start.center().y as u32).0[0] < 250);
    assert!(image.get_pixel(12, offset_end.center().y as u32).0[0] < 250);
    assert_eq!(image.get_pixel(450, offset_end.center().y as u32).0[0], 255);
    let point = center_title.center();
    harness.hover_at(point);
    harness.step();
    harness.drag_at(point);
    harness.step();
    harness.drop_at(point);
    harness.run_steps(3);
    assert_eq!(harness.state().0, 1);
    harness.get_by_label("Center").focus();
    harness.step();
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert_eq!(harness.state().0, 2);
}

/// Verify responsive collapse and keyboard activation of a zero-width sider trigger.
#[test]
fn layout_sider_collapses_at_breakpoint_and_reports_changes() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_step_dt(0.025)
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, collapsed| {
                paint_sider_canvas(ui);
                layout_sider(
                    ui,
                    collapsed,
                    200.0,
                    LayoutSiderOptions {
                        collapsible: true,
                        collapsed_width: 0.0,
                        breakpoint: Some(576.0),
                        ..Default::default()
                    },
                    |ui| {
                        ui.add(Button::new("Sider item"));
                    },
                    |ui| {
                        ui.add(Button::new("Body item"));
                    },
                );
            },
            false,
        );
    let open_x = harness.get_by_label("Body item").rect().left();
    assert!(!*harness.state());
    harness.set_size(vec2(520.0, 610.0));
    harness.run_steps(3);
    assert!(*harness.state());
    let in_motion = harness.get_by_label("Body item").rect().left();
    assert!(in_motion < open_x && in_motion > open_x - 200.0);
    harness.run_steps(10);
    assert!((open_x - harness.get_by_label("Body item").rect().left() - 200.0).abs() < 1.0);
    assert!(harness.query_by_label("Sider item").is_none());
    let trigger = harness.get_by_label("Expand sider").rect();
    assert_eq!(
        trigger.top() - harness.get_by_label("Body item").rect().top(),
        64.0
    );
    assert_eq!(trigger.size(), vec2(40.0, 40.0));
    capture(&mut harness, "layout", "20-responsive-zero-sider");
    harness.get_by_label("Expand sider").focus();
    harness.step();
    harness.key_press(Key::Space);
    harness.run_steps(10);
    assert!(!*harness.state());
    harness.get_by_label("Sider item");
    capture(&mut harness, "layout", "21-expanded-sider");
}

/// Measure the native trigger halfway through the browser's 200 ms collapse.
/// Example: a 200-to-80 point Sider measures 103.7 points at 100 ms.
#[test]
fn layout_sider_width_and_trigger_follow_css_ease() {
    let mut harness = Harness::builder()
        .with_size([480.0, 190.0])
        .with_step_dt(0.025)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, closed| {
                paint_sider_canvas(ui);
                layout_sider(
                    ui,
                    closed,
                    166.0,
                    LayoutSiderOptions {
                        collapsible: true,
                        ..Default::default()
                    },
                    |_| {},
                    |ui| {
                        ui.add(Button::new("Document"));
                    },
                );
            },
            false,
        );
    *harness.state_mut() = true;
    harness.step();
    harness.run_steps(4);
    let trigger = harness.get_by_label("Expand sider").rect();
    assert!((trigger.width() - 103.7).abs() < 1.0, "halfway {trigger:?}");
    assert!((trigger.right() - harness.get_by_label("Document").rect().left()).abs() < 1.0);
    capture(&mut harness, "layout", "30-sider-mid-collapse");
    harness.run_steps(5);
    assert_eq!(harness.get_by_label("Expand sider").rect().width(), 80.0);
}

/// Verify custom Sider content, physical mouse and keyboard input, and hidden trigger layout.
#[test]
fn layout_sider_custom_and_hidden_triggers() {
    let mut harness = Harness::builder()
        .with_size([480.0, 182.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, state: &mut (bool, bool, egui::Rect)| {
                paint_sider_canvas(ui);
                const OPTIONS: LayoutSiderOptions = LayoutSiderOptions {
                    width: 160.0,
                    collapsed_width: 120.0,
                    collapsible: true,
                    end: false,
                    dark: true,
                    breakpoint: None,
                };
                let mut draw = |ui: &mut egui::Ui, collapsed| {
                    ui.painter().text(
                        ui.max_rect().center(),
                        egui::Align2::CENTER_CENTER,
                        if collapsed {
                            "Show panel"
                        } else {
                            "Hide panel"
                        },
                        egui::FontId::proportional(14.0),
                        egui::Color32::WHITE,
                    );
                };
                let trigger = if state.1 {
                    SiderTrigger::Hidden
                } else {
                    SiderTrigger::Custom {
                        names: ["Hide panel", "Show panel"],
                        draw: &mut draw,
                    }
                };
                layout_sider_with(
                    ui,
                    &mut state.0,
                    166.0,
                    OPTIONS,
                    LayoutSiderBehavior {
                        trigger: trigger,
                        ..Default::default()
                    },
                    |ui| state.2 = ui.max_rect(),
                    |ui| {
                        ui.add(Button::new("Document"));
                    },
                );
            },
            (false, false, egui::Rect::NOTHING),
        );
    let trigger = harness.get_by_label("Hide panel").rect();
    assert_eq!(trigger.height(), 48.0);
    assert_eq!(harness.state().2.height(), 118.0);
    let image = capture(&mut harness, "layout", "22-custom-sider-trigger");
    let center = trigger.center();
    assert!((center.x as u32 - 34..center.x as u32 + 34).any(|x| {
        (center.y as u32 - 8..center.y as u32 + 8).any(|y| image.get_pixel(x, y).0[0] > 200)
    }));
    harness.hover_at(center);
    harness.step();
    harness.drag_at(center);
    harness.step();
    harness.drop_at(center);
    harness.run_steps(3);
    assert!(harness.state().0);
    harness.get_by_label("Show panel");
    capture(&mut harness, "layout", "23-custom-sider-collapsed");

    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert!(!harness.state().0);
    harness.state_mut().1 = true;
    harness.run_steps(3);
    assert_eq!(harness.state().2.height(), 166.0);
    assert!(harness.query_by_label("Hide panel").is_none());
    assert!(harness.query_by_label("Collapse sider").is_none());
}

/// Verify that reversing the default trigger paints the matching chevron.
#[test]
fn layout_sider_reverses_default_arrow() {
    let mut harness = Harness::builder()
        .with_size([480.0, 182.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, reverse| {
                paint_sider_canvas(ui);
                let mut collapsed = false;
                layout_sider_with(
                    ui,
                    &mut collapsed,
                    166.0,
                    LayoutSiderOptions {
                        collapsible: true,
                        ..Default::default()
                    },
                    LayoutSiderBehavior {
                        trigger: SiderTrigger::Default {
                            reverse_arrow: *reverse,
                        },
                        ..Default::default()
                    },
                    |_| {},
                    |_| {},
                );
            },
            false,
        );
    let center = harness.get_by_label("Collapse sider").rect().center();
    let regular = harness.render().expect("render standard collapse arrow");
    *harness.state_mut() = true;
    harness.run_steps(3);
    let reverse = capture(&mut harness, "layout", "24-sider-reversed-arrow");
    let x = center.x as u32;
    let y = center.y as u32;
    assert!(regular.get_pixel(x - 4, y).0[0] > regular.get_pixel(x + 3, y).0[0]);
    assert!(reverse.get_pixel(x + 3, y).0[0] > reverse.get_pixel(x - 4, y).0[0]);
}

/// Host state for a responsive Sider whose requests may be rejected.
struct ControlledSider {
    /// Viewport subscription chosen by the caller.
    breakpoint: GridBreakpoint,
    /// Visibility retained by the host.
    collapsed: bool,
    /// Recorded breakpoint notifications.
    breakpoints: Vec<bool>,
    /// Recorded source and state of each collapse request.
    changes: Vec<SiderCollapseChange>,
}

/// Resize across the official media query and click a custom, reversed zero-width trigger.
#[test]
fn layout_sider_reports_responsive_and_trigger_sources_independently() {
    let mut harness = Harness::builder()
        .with_size([740.0, 182.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, state: &mut ControlledSider| {
                paint_sider_canvas(ui);
                let mut local = false;
                let mut paint = |ui: &mut egui::Ui, collapsed| {
                    let x = if collapsed { 6.0 } else { -6.0 };
                    ui.painter().circle_filled(
                        ui.max_rect().center() + vec2(x, 0.0),
                        4.0,
                        egui::Color32::WHITE,
                    );
                };
                let output = layout_sider_with(
                    ui,
                    &mut local,
                    166.0,
                    LayoutSiderOptions {
                        end: true,
                        collapsed_width: 0.0,
                        ..Default::default()
                    },
                    LayoutSiderBehavior {
                        collapsed: Some(state.collapsed),
                        breakpoint: Some(state.breakpoint),
                        overlay: false,
                        reverse_arrow: Some(true),
                        trigger: SiderTrigger::Custom {
                            names: ["Hide panel", "Show panel"],
                            draw: &mut paint,
                        },
                        zero_width_trigger: SiderZeroWidthTriggerStyle {
                            size: Some(vec2(52.0, 32.0)),
                            top: Some(32.0),
                            background: Some(egui::Color32::from_rgb(64, 48, 97)),
                            radius: Some(egui::CornerRadius::same(6)),
                            ..Default::default()
                        },
                    },
                    |ui| {
                        ui.add(Button::new("Sider item"));
                    },
                    |ui| {
                        ui.add(Button::new("Body item"));
                    },
                );
                assert!(!local);
                assert_eq!(output.collapsed, state.collapsed);
                state.breakpoints.extend(output.breakpoint_change);
                state.changes.extend(output.collapse);
            },
            ControlledSider {
                breakpoint: GridBreakpoint::Sm,
                collapsed: false,
                breakpoints: Vec::new(),
                changes: Vec::new(),
            },
        );
    harness.run_steps(3);
    assert_eq!(harness.state().breakpoints, [false]);
    assert!(harness.state().changes.is_empty());
    assert!(harness.query_by_label("Hide panel").is_none());
    harness.set_size(vec2(575.0, 182.0));
    harness.run_steps(4);
    assert_eq!(harness.state().breakpoints, [false, true]);
    let responsive = SiderCollapseChange {
        collapsed: true,
        source: SiderCollapseSource::Responsive,
    };
    assert_eq!(harness.state().changes, [responsive]);
    let expanded_trigger = harness.get_by_label("Hide panel").rect();
    assert_eq!(expanded_trigger.size(), vec2(52.0, 32.0));
    assert_eq!(expanded_trigger.left(), 315.0);
    assert_eq!(expanded_trigger.top(), 40.0);
    assert_eq!(
        expanded_trigger.right(),
        harness.get_by_label("Sider item").rect().left()
    );
    capture(&mut harness, "layout", "26-sider-responsive-request");

    harness.state_mut().collapsed = true;
    harness.run_steps(4);
    let trigger = harness.get_by_label("Show panel");
    assert_eq!(trigger.rect().right() - expanded_trigger.right(), 200.0);
    assert_eq!(trigger.rect().left(), 515.0);
    assert!(harness.query_by_label("Sider item").is_none());
    capture(&mut harness, "layout", "28-sider-styled-zero-trigger");
    harness.get_by_label("Show panel").click();
    harness.run_steps(4);
    assert_eq!(
        harness.state().changes,
        [
            responsive,
            SiderCollapseChange {
                collapsed: false,
                source: SiderCollapseSource::ClickTrigger
            },
        ]
    );
    assert!(harness.query_by_label("Sider item").is_none());
    harness.state_mut().collapsed = false;
    harness.set_size(vec2(576.0, 182.0));
    harness.run_steps(4);
    assert_eq!(harness.state().breakpoints, [false, true, false]);
    assert!(harness.query_by_label("Hide panel").is_none());
    assert_eq!(harness.state().changes.len(), 2);

    harness.set_size(vec2(1840.0, 182.0));
    harness.state_mut().breakpoint = GridBreakpoint::Xxxl;
    harness.run_steps(4);
    assert_eq!(harness.state().breakpoints, [false, true, false, false]);
    harness.set_size(vec2(1839.0, 182.0));
    harness.run_steps(4);
    assert_eq!(
        harness.state().breakpoints,
        [false, true, false, false, true]
    );
    assert_eq!(harness.state().changes.last(), Some(&responsive));
}

/// Match the reference page canvas. Example: Sider snapshots use a white page background.
fn paint_sider_canvas(ui: &egui::Ui) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, egui::Color32::WHITE);
}

/// Verify the sticky threshold, placeholder and click while pinned.
#[test]
fn affix_pins_on_threshold_and_restores_inline_position() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, state: &mut (f32, bool, usize)| {
                let origin = ui.cursor().min;
                let viewport = egui::Rect::from_min_size(origin, vec2(320.0, 180.0));
                let id = ui.make_persistent_id("sticky threshold");
                ui.spacing_mut().scroll.fade.strength = 0.0;
                let mut scroll = egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .min_scrolled_height(180.0)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .id_salt("affix owner");
                if state.0 >= 0.0 {
                    scroll = scroll.vertical_scroll_offset(state.0);
                }
                scroll.show(ui, |ui| {
                    ui.set_min_width(320.0);
                    ui.add_space(70.0);
                    let result = affix_in_scroll(
                        ui,
                        id,
                        vec2(118.0, 32.0),
                        AffixOptions {
                            target: Some(viewport),
                            offset_top: Some(12.0),
                            offset_bottom: None,
                        },
                        |ui| ui.add(Button::primary("Affix action")).clicked(),
                    );
                    state.1 = result.affixed;
                    state.2 += usize::from(result.inner);
                    ui.add_space(280.0);
                });
            },
            (0.0, false, 0),
        );
    let resting = harness.get_by_label("Affix action").rect().top();
    assert!(!harness.state().1);
    harness.state_mut().0 = 100.0;
    harness.run_steps(3);
    let fixed = harness.get_by_label("Affix action").rect().top();
    assert!(harness.state().1);
    assert!((resting - fixed - 58.0).abs() < 1.0);
    harness.get_by_label("Affix action").click();
    harness.run_steps(3);
    assert_eq!(harness.state().2, 1);
    capture(&mut harness, "affix", "20-scroll-threshold");
    harness.state_mut().0 = 0.0;
    harness.run_steps(3);
    assert!(!harness.state().1);
    assert_eq!(harness.get_by_label("Affix action").rect().top(), resting);
}

/// Save the actual frame into the component's preview directory.
fn capture<State>(
    harness: &mut Harness<'_, State>,
    component: &str,
    name: &str,
) -> image::RgbaImage {
    let image = harness.render().expect("render layout");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let path = PathBuf::from(root).join(component);
        fs::create_dir_all(&path).expect("create preview directory");
        image
            .save(path.join(format!("{name}.png")))
            .expect("save layout preview");
    }
    image
}
