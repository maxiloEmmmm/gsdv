#![cfg(feature = "gallery")]

use std::{env, fs, path::PathBuf};

use egui_antd::gallery;

#[path = "../gallery/demos/transfer_table.rs"]
mod transfer_table;
#[path = "../gallery/demos/transfer_tree.rs"]
mod transfer_tree;

use egui::{Color32, Event, Key, Modifiers, Pos2, Role, Stroke, StrokeKind, Ui, vec2};
use egui_antd::{
    Button, MultiSplitterOptions, Size, SplitterCollapseVisibility, SplitterOptions,
    SplitterOrientation, SplitterPanel, SplitterPanelCollapse, SplitterPresentation, TextKind,
    Theme, Transfer, TransferFooter, TransferItem, TransferPagination, TransferPresentation,
    TransferRendering, TransferSelectAllLabel, TransferSide, TransferState, splitter_panels,
    splitter_panels_with, splitter_with, typography,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

/// Compare mixed sizes, committed collapse, custom controls, and pane remounting.
#[test]
fn splitter_mixed_sizes_and_panel_lifecycle() {
    use egui_antd::{
        SplitterCollapseArrow, SplitterCollapseIcon, SplitterPresentation, SplitterSize,
        SplitterSizedPanel, splitter_sized,
    };

    /// Remember the content identity and destruction notifications for three panes.
    #[derive(Default)]
    struct Scenario {
        /// Current content scope for each panel.
        panes: [Option<egui::Id>; 3],
        /// Actual content frame width before its child widgets lay out.
        widths: [f32; 3],
        /// Ordered destruction notifications.
        destroyed: Vec<usize>,
        /// Whether to supply a controlled first pane size.
        controlled: bool,
    }

    let paint_start = |painter: &egui::Painter, arrow: SplitterCollapseArrow| {
        let center = arrow.rect.center();
        painter.add(egui::Shape::convex_polygon(
            vec![
                center + vec2(-4.0, 0.0),
                center + vec2(3.0, -4.0),
                center + vec2(3.0, 4.0),
            ],
            Color32::from_rgb(114, 46, 209),
            Stroke::NONE,
        ));
    };
    let paint_end = |painter: &egui::Painter, arrow: SplitterCollapseArrow| {
        let center = arrow.rect.center();
        painter.add(egui::Shape::convex_polygon(
            vec![
                center + vec2(4.0, 0.0),
                center + vec2(-3.0, -4.0),
                center + vec2(-3.0, 4.0),
            ],
            Color32::from_rgb(114, 46, 209),
            Stroke::NONE,
        ));
    };
    let mut harness = Harness::builder()
        .with_size([448.0, 240.0])
        .with_step_dt(0.025)
        .with_theme(egui::Theme::Light)
        .with_context_setup(gallery::configure_gallery_fonts)
        .build_ui_state(
            |ui, state: &mut Scenario| {
                let mut canvas = example_canvas(ui);
                let mut on_destroy = |index| state.destroyed.push(index);
                let specs = [
                    SplitterSizedPanel {
                        size: state.controlled.then_some(SplitterSize::Points(100.0)),
                        default_size: Some(SplitterSize::Points(100.0)),
                        minimum: Some(SplitterSize::Points(80.0)),
                        maximum: Some(SplitterSize::Points(140.0)),
                        collapse: SplitterPanelCollapse {
                            end: true,
                            visibility: SplitterCollapseVisibility::Always,
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                    SplitterSizedPanel {
                        minimum: Some(SplitterSize::Percent(10.0)),
                        ..Default::default()
                    },
                    SplitterSizedPanel {
                        size: state.controlled.then_some(SplitterSize::Percent(50.0)),
                        default_size: Some(SplitterSize::Percent(50.0)),
                        ..Default::default()
                    },
                ];
                splitter_sized(
                    &mut canvas,
                    &specs,
                    160.0,
                    Default::default(),
                    SplitterPresentation {
                        collapse_motion: Some(false),
                        collapse_icons: [
                            Some(SplitterCollapseIcon {
                                label: Some("Hide inspector"),
                                paint: &paint_start,
                            }),
                            Some(SplitterCollapseIcon {
                                label: Some("Show inspector"),
                                paint: &paint_end,
                            }),
                        ],
                        panel_destroy_on_hidden: &[Some(true)],
                        on_panel_destroy: Some(&mut on_destroy),
                        ..Default::default()
                    },
                    |index, ui| {
                        state.panes[index] = Some(ui.scope_id());
                        state.widths[index] = ui.max_rect().width();
                        panel(ui, ["First", "Second", "Third"][index]);
                    },
                );
            },
            Scenario::default(),
        );
    let axis = |harness: &Harness<'_, Scenario>| {
        ["Resize panels 1 and 2", "Resize panels 2 and 3"]
            .map(|name| harness.get_by_label(name).rect().center().x)
    };
    assert_eq!(axis(&harness), [124.0, 224.0]);
    let before = harness.state().panes;
    let arrow = harness.get_by_label("Hide inspector").rect().center();
    let expanded = capture(&mut harness, "splitter", "43-mixed-sizes-custom-arrow");
    assert_eq!(pixel(&expanded, arrow), [114, 46, 209, 255]);
    harness.get_by_label("Hide inspector").click_accesskit();
    harness.step();
    assert_eq!(harness.state().destroyed, [0]);
    assert!(harness.query_by_label("First").is_none());
    harness.step();
    assert_eq!(axis(&harness), [24.0, 224.0]);
    harness.get_by_label("Show inspector");
    capture(&mut harness, "splitter", "44-mixed-sizes-destroyed-panel");
    harness.get_by_label("Show inspector").click_accesskit();
    harness.run_steps(2);
    assert_eq!(axis(&harness), [124.0, 224.0]);
    assert_ne!(harness.state().panes[0], before[0]);
    assert_eq!(harness.state().panes[1..], before[1..]);
    assert_eq!(harness.state().destroyed, [0]);

    let press = Pos2::new(124.0, 144.0);
    let target = Pos2::new(194.0, 144.0);
    harness.hover_at(press);
    harness.step();
    mouse(&harness, press, true);
    harness.step();
    harness.hover_at(target);
    harness.step();
    assert_eq!(harness.state().widths, [140.0, 60.0, 200.0]);
    mouse(&harness, target, false);
    harness.run_steps(2);
    assert_eq!(axis(&harness), [164.0, 224.0]);
    capture(&mut harness, "splitter", "45-mixed-sizes-resize-bound");

    harness.state_mut().controlled = true;
    harness.run_steps(20);
    assert_eq!(axis(&harness), [124.0, 224.0]);
    harness.get_by_label("Hide inspector").click_accesskit();
    harness.run_steps(2);
    assert_eq!(axis(&harness), [124.0, 224.0]);
    assert_eq!(harness.state().destroyed, [0]);
}

/// Verify mouse event order, custom grip drawing, and committed collapse states.
#[test]
fn splitter_observes_resize_collapse_double_click_and_custom_grip() {
    use SplitterEventKind::{Collapse, DraggerDoubleClick, Resize, ResizeEnd, ResizeStart};
    use egui_antd::{SplitterEvent, SplitterEventKind, SplitterPresentation, splitter_panels_with};

    let panels = [SplitterPanel {
        fraction: 0.5,
        ..Default::default()
    }; 2];
    let mut harness = Harness::builder()
        .with_size([448.0, 240.0])
        .with_step_dt(0.025)
        .with_theme(egui::Theme::Light)
        .with_context_setup(gallery::configure_gallery_fonts)
        .build_ui_state(
            |ui, (panels, events, lazy): &mut ([SplitterPanel; 2], Vec<SplitterEvent>, bool)| {
                let mut canvas = example_canvas(ui);
                let mut observe = |event| events.push(event);
                splitter_panels_with(
                    &mut canvas,
                    panels,
                    160.0,
                    MultiSplitterOptions {
                        lazy: *lazy,
                        ..Default::default()
                    },
                    &[SplitterPanelCollapse {
                        end: true,
                        visibility: SplitterCollapseVisibility::Always,
                        ..Default::default()
                    }],
                    SplitterPresentation {
                        on_event: Some(&mut observe),
                        dragger: Some(&|painter, grip| {
                            painter.circle_filled(
                                grip.center,
                                6.0,
                                Color32::from_rgb(114, 46, 209),
                            );
                        }),
                        ..Default::default()
                    },
                    |index, ui| panel(ui, ["First", "Second"][index]),
                );
            },
            (panels, Vec::new(), false),
        );
    let at = |harness: &Harness<'_, ([SplitterPanel; 2], Vec<SplitterEvent>, bool)>| {
        harness
            .get_by_label("Resize panels 1 and 2")
            .rect()
            .center()
    };
    let start = at(&harness);
    let resting = capture(&mut harness, "splitter", "40-custom-dragger");
    assert_eq!(pixel(&resting, start), [114, 46, 209, 255]);
    let drag = start + vec2(0.0, 40.0);
    harness.hover_at(drag);
    harness.step();
    mouse(&harness, drag, true);
    harness.step();
    assert_eq!(harness.state().1[0].kind, ResizeStart);
    assert_eq!(harness.state().1[0].sizes, [200.0, 200.0]);
    let finish = drag + vec2(40.0, 0.0);
    harness.hover_at(finish);
    harness.step();
    assert_eq!(harness.state().1[1].kind, Resize);
    assert!((harness.state().1[1].sizes[0] - 240.0).abs() < 0.01);
    mouse(&harness, finish, false);
    harness.step();
    assert_eq!(harness.state().1.last().unwrap().kind, ResizeEnd);
    assert!(harness.state().1.iter().all(|event| event.separator == 0));

    harness.state_mut().1.clear();
    harness.get_by_label("Collapse panel 1").click();
    harness.run_steps(20);
    let events = &harness.state().1;
    assert_eq!(
        events.iter().map(|event| event.kind).collect::<Vec<_>>(),
        [Resize, ResizeEnd, Collapse]
    );
    assert_eq!(events[2].collapsed, [true, false]);
    assert_eq!(events[2].sizes, [0.0, 400.0]);
    capture(&mut harness, "splitter", "41-custom-dragger-collapsed");

    harness.get_by_label("Restore panel 1").click();
    harness.run_steps(20);
    assert_eq!(harness.state().1.last().unwrap().collapsed, [false, false]);
    harness.state_mut().1.clear();
    let point = at(&harness) + vec2(0.0, 40.0);
    harness.hover_at(point);
    harness.step();
    for _ in 0..2 {
        mouse(&harness, point, true);
        harness.step();
        mouse(&harness, point, false);
        harness.step();
    }
    assert_eq!(
        harness
            .state()
            .1
            .iter()
            .map(|event| event.kind)
            .collect::<Vec<_>>(),
        [ResizeStart, ResizeEnd, DraggerDoubleClick]
    );

    harness.state_mut().1.clear();
    harness.state_mut().2 = true;
    harness.state_mut().0 = panels;
    harness.run_steps(20);
    let point = at(&harness) + vec2(0.0, 40.0);
    mouse(&harness, point, true);
    harness.step();
    let end = point - vec2(32.0, 0.0);
    harness.hover_at(end);
    harness.step();
    assert_eq!(harness.state().1.len(), 1);
    capture(&mut harness, "splitter", "42-custom-dragger-lazy-preview");
    mouse(&harness, end, false);
    harness.step();
    assert_eq!(
        harness
            .state()
            .1
            .iter()
            .map(|event| event.kind)
            .collect::<Vec<_>>(),
        [ResizeStart, ResizeEnd]
    );
    assert!((harness.state().1[1].sizes[0] - 168.0).abs() < 0.01);
}

/// Match the official vertical lazy splitter. Example: the preview moves while the panels stay put.
#[test]
fn vertical_splitter_previews_then_commits_and_restores() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(gallery::configure_gallery_fonts)
        .build_ui_state(
            |ui, fraction| {
                let mut canvas = example_canvas(ui);
                let ui = &mut canvas;
                typography(ui, TextKind::Title, "Splitter");
                ui.add_space(15.0);
                splitter_with(
                    ui,
                    fraction,
                    300.0,
                    SplitterOptions {
                        orientation: SplitterOrientation::Vertical,
                        minimum: [0.2, 0.2],
                        lazy: true,
                        collapsible: [true; 2],
                        always_show_collapse: true,
                        ..Default::default()
                    },
                    SplitterPresentation::default(),
                    |ui| panel(ui, "First"),
                    |ui| panel(ui, "Second"),
                );
            },
            0.5_f32,
        );
    let original = harness
        .get_by_role_and_label(Role::Splitter, "Resize panels")
        .rect();
    assert_eq!(original.height(), 6.0);
    let center = original.center();
    let press = center + vec2(-90.0, 1.5);
    let target = press + vec2(0.0, 60.0);
    harness.hover_at(press);
    harness.step();
    harness.drag_at(press);
    harness.step();
    harness.hover_at(target);
    harness.run_steps(2);
    assert_eq!(*harness.state(), 0.5);
    assert_eq!(
        harness
            .get_by_role_and_label(Role::Splitter, "Resize panels")
            .rect(),
        original
    );
    let preview = capture(&mut harness, "splitter", "10-vertical-lazy-preview");
    let preview_pixel = pixel(&preview, target - vec2(0.0, 1.5));
    assert!(
        preview_pixel[2] > preview_pixel[0],
        "preview pixel: {preview_pixel:?}"
    );

    harness.drop_at(target);
    harness.run_steps(2);
    assert!((*harness.state() - 0.7).abs() < 0.001);
    let resize = harness.get_by_role_and_label(Role::Splitter, "Resize panels");
    assert_eq!(resize.rect().center().y, center.y + 60.0);
    assert_eq!(
        resize.accesskit_node().orientation(),
        Some(egui::accesskit::Orientation::Horizontal)
    );
    capture(&mut harness, "splitter", "11-vertical-resized");

    harness.get_by_label("Collapse first panel").click();
    harness.run_steps(5);
    assert_eq!(*harness.state(), 0.0);
    assert!(harness.query_by_label("First").is_none());
    capture(&mut harness, "splitter", "12-vertical-collapsed");

    harness.get_by_label("Restore first panel").click();
    harness.run_steps(5);
    assert!((*harness.state() - 0.7).abs() < 0.001);
    harness.get_by_label("First");
    harness.get_by_label("Resize panels").click();
    harness.run_steps(2);
    harness.key_press(Key::End);
    harness.run_steps(2);
    assert_eq!(*harness.state(), 0.8);
    harness.key_press(Key::ArrowUp);
    harness.run_steps(2);
    assert!((*harness.state() - 0.775).abs() < 0.001);
}

/// Restrict interactive resizing to the two surrounding panels. Example: the middle panel stops at 20%.
#[test]
fn multiple_splitter_panels_enforce_adjacent_bounds() {
    let mut panels = [SplitterPanel {
        fraction: 1.0 / 3.0,
        minimum: 0.1,
        ..Default::default()
    }; 3];
    panels[1].minimum = 0.2;
    panels[2].maximum = 0.45;
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(gallery::configure_gallery_fonts)
        .build_ui_state(
            |ui, panels| {
                let mut canvas = example_canvas(ui);
                typography(&mut canvas, TextKind::Title, "Splitter");
                canvas.add_space(15.0);
                splitter_panels(
                    &mut canvas,
                    panels,
                    200.0,
                    MultiSplitterOptions::default(),
                    |index, ui| panel(ui, ["Panel 1", "Panel 2", "Panel 3"][index]),
                );
            },
            panels,
        );
    let first = harness.get_by_role_and_label(Role::Splitter, "Resize panels 1 and 2");
    let second = harness.get_by_role_and_label(Role::Splitter, "Resize panels 2 and 3");
    assert!((first.rect().width() - 6.0).abs() < 0.001);
    assert!((second.rect().width() - 6.0).abs() < 0.001);
    let left = first.rect().center();
    let right = second.rect().center();
    capture(&mut harness, "splitter", "20-multiple-default");

    let target = left + vec2(140.0, 0.0);
    harness.hover_at(left);
    harness.step();
    harness.drag_at(left);
    harness.step();
    harness.hover_at(target);
    harness.run_steps(2);
    assert!((harness.state()[1].fraction - 0.2).abs() < 0.001);
    assert_eq!(harness.state()[2].fraction, 1.0 / 3.0);
    let image = capture(&mut harness, "splitter", "21-multiple-middle-minimum");
    let handle = harness
        .get_by_role_and_label(Role::Splitter, "Resize panels 1 and 2")
        .rect()
        .center();
    assert_eq!(
        pixel(&image, handle - vec2(0.0, 36.0)),
        Theme::LIGHT.primary.background_hover.to_array()
    );
    harness.drop_at(target);
    harness.run_steps(2);
    let next_right = harness
        .get_by_role_and_label(Role::Splitter, "Resize panels 2 and 3")
        .rect()
        .center();
    assert!((next_right.x - right.x).abs() < 0.001);

    harness
        .get_by_role_and_label(Role::Splitter, "Resize panels 2 and 3")
        .click();
    harness.run_steps(2);
    harness.key_press(Key::ArrowRight);
    harness.run_steps(2);
    assert!((harness.state()[1].fraction - 0.225).abs() < 0.001);
    let left_fraction = harness.state()[0].fraction;
    harness.key_press(Key::Home);
    harness.run_steps(2);
    assert_eq!(harness.state()[0].fraction, left_fraction);
    assert!((harness.state()[1].fraction - 0.2).abs() < 0.001);
    assert!(
        (harness
            .state()
            .iter()
            .map(|panel| panel.fraction)
            .sum::<f32>()
            - 1.0)
            .abs()
            < 0.001
    );

    harness.state_mut()[2].resizable = false;
    harness.run_steps(2);
    let second = harness.get_by_role_and_label(Role::Splitter, "Resize panels 2 and 3");
    let center = second.rect().center();
    let before = harness.state()[2].fraction;
    harness.hover_at(center);
    harness.step();
    harness.drag_at(center);
    harness.step();
    harness.hover_at(center + vec2(100.0, 0.0));
    harness.run_steps(2);
    harness.drop_at(center + vec2(100.0, 0.0));
    harness.run_steps(2);
    assert_eq!(harness.state()[2].fraction, before);
    capture(&mut harness, "splitter", "22-multiple-fixed-third");
}

/// Fold through the authorized edge and restore previous widths. Example: panel 2 folds into panel 1.
#[test]
fn multiple_splitter_collapses_each_authorized_edge_and_restores() {
    let panels = [
        SplitterPanel {
            fraction: 0.3,
            minimum: 0.15,
            maximum: 0.6,
            ..Default::default()
        },
        SplitterPanel {
            fraction: 0.4,
            minimum: 0.2,
            maximum: 0.65,
            ..Default::default()
        },
        SplitterPanel {
            fraction: 0.3,
            ..Default::default()
        },
    ];
    let collapse = [
        SplitterPanelCollapse {
            end: true,
            visibility: SplitterCollapseVisibility::Always,
            ..Default::default()
        },
        SplitterPanelCollapse {
            start: true,
            visibility: SplitterCollapseVisibility::Always,
            ..Default::default()
        },
    ];
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(gallery::configure_gallery_fonts)
        .build_ui_state(
            |ui, panels| {
                let mut canvas = example_canvas(ui);
                typography(&mut canvas, TextKind::Title, "Splitter");
                canvas.add_space(15.0);
                splitter_panels_with(
                    &mut canvas,
                    panels,
                    200.0,
                    MultiSplitterOptions::default(),
                    &collapse,
                    SplitterPresentation::default(),
                    |index, ui| panel(ui, ["Panel 1", "Panel 2", "Panel 3"][index]),
                );
            },
            panels,
        );
    harness.get_by_label("Collapse panel 1");
    harness.get_by_label("Collapse panel 2");
    assert!(harness.query_by_label("Collapse panel 3").is_none());
    capture(&mut harness, "splitter", "30-multiple-collapse-controls");
    let third_edge = harness.get_by_label("Resize panels 2 and 3").rect();

    harness.get_by_label("Collapse panel 2").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Panel 2").is_none());
    assert!(harness.query_by_label("Collapse panel 1").is_none());
    assert_eq!(harness.state()[1].fraction, 0.0);
    assert!((harness.state()[0].fraction - 0.7).abs() < 0.001);
    assert_eq!(harness.state()[0].maximum, 0.6);
    assert_eq!(harness.state()[2].fraction, 0.3);
    assert_eq!(
        harness.get_by_label("Resize panels 2 and 3").rect(),
        third_edge
    );
    capture(&mut harness, "splitter", "31-multiple-middle-collapsed");

    harness.get_by_label("Restore panel 2").click();
    harness.run_steps(3);
    harness.get_by_label("Panel 2");
    assert!((harness.state()[0].fraction - 0.3).abs() < 0.001);
    assert!((harness.state()[1].fraction - 0.4).abs() < 0.001);
    capture(&mut harness, "splitter", "32-multiple-middle-restored");

    harness.get_by_label("Collapse panel 1").click();
    harness.run_steps(3);
    assert_eq!(harness.state()[0].fraction, 0.0);
    assert!((harness.state()[1].fraction - 0.7).abs() < 0.001);
    assert!(harness.get_by_label("Restore panel 1").is_focused());
    harness.key_press(Key::Space);
    harness.run_steps(3);
    assert!((harness.state()[0].fraction - 0.3).abs() < 0.001);
    assert!((harness.state()[1].fraction - 0.4).abs() < 0.001);
}

/// Controlled sizes commit immediately while the same divider responds to reversals and dragging.
#[test]
fn splitter_collapse_reverses_in_place_and_hands_off_to_dragging() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_step_dt(0.01)
        .with_context_setup(gallery::configure_gallery_fonts)
        .build_ui_state(
            |ui, fraction| {
                let mut canvas = example_canvas(ui);
                typography(&mut canvas, TextKind::Title, "Splitter");
                canvas.add_space(15.0);
                splitter_with(
                    &mut canvas,
                    fraction,
                    200.0,
                    SplitterOptions {
                        collapsible: [false, true],
                        always_show_collapse: true,
                        minimum: [0.1, 0.0],
                        ..Default::default()
                    },
                    SplitterPresentation::default(),
                    |ui| panel(ui, "First"),
                    |ui| panel(ui, "Second"),
                );
            },
            0.5_f32,
        );
    let first = harness.get_by_label("Resize panels").rect().center();
    harness.get_by_label("Collapse second panel").click();
    harness.step();
    assert_eq!(*harness.state(), 1.0);
    harness.get_by_label("Second");
    assert_eq!(harness.get_by_label("Resize panels").rect().center(), first);

    harness.run_steps(15);
    let halfway = harness.get_by_label("Resize panels").rect().center().x;
    let midpoint = first.x + (716.0 - first.x) * 0.516_875;
    assert!((halfway - midpoint).abs() < 1.0, "divider at {halfway}");
    capture(&mut harness, "splitter", "38-collapse-150-ms");
    harness
        .get_by_label("Restore second panel")
        .click_accesskit();
    harness.step();
    assert_eq!(*harness.state(), 0.5);
    let reversed = harness.get_by_label("Resize panels").rect().center().x;
    assert!(reversed >= halfway && reversed < halfway + 40.0);
    harness.run_steps(20);
    assert_eq!(harness.get_by_label("Resize panels").rect().center(), first);

    harness.get_by_label("Collapse second panel").click();
    harness.step();
    harness.run_steps(11);
    let handle = harness.get_by_label("Resize panels").rect().center() - vec2(0.0, 45.0);
    harness.drag_at(handle);
    harness.step();
    let target = handle - vec2(35.0, 0.0);
    harness.hover_at(target);
    harness.run_steps(2);
    let moved = harness.get_by_label("Resize panels").rect().center().x;
    assert!((moved - 681.0).abs() < 1.0, "divider at {moved}");
    harness.drop_at(target);
    harness.run_steps(30);
    assert_eq!(
        harness.get_by_label("Resize panels").rect().center().x,
        moved
    );
}

/// Match the official 32-point row with full-width hit testing and blue selection fill.
#[test]
fn transfer_rows_fill_the_panel_and_follow_pointer_and_keyboard() {
    let items = [
        TransferItem {
            key: 1,
            label: "Design",
            description: "",
            disabled: false,
        },
        TransferItem {
            key: 2,
            label: "Development",
            description: "",
            disabled: false,
        },
        TransferItem {
            key: 3,
            label: "Review",
            description: "",
            disabled: false,
        },
        TransferItem {
            key: 4,
            label: "Archive",
            description: "",
            disabled: true,
        },
    ];
    let mut state = TransferState::default();
    state.set_target_keys([3]);
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(gallery::configure_gallery_fonts)
        .build_ui_state(
            |ui, state| {
                let mut canvas = example_canvas(ui);
                let ui = &mut canvas;
                typography(ui, TextKind::Title, "Transfer");
                ui.add_space(15.0);
                Transfer {
                    id: ui.make_persistent_id("design transfer"),
                    items: &items,
                    source_title: "Source",
                    target_title: "Target",
                    searchable: true,
                    show_select_all: true,
                    filter_option: None,
                    one_way: false,
                    page_size: None,
                }
                .show(ui, state);
            },
            state,
        );
    let row = harness
        .get_by_role_and_label(Role::CheckBox, "Design")
        .rect();
    assert_eq!(row.size(), vec2(178.0, 32.0));
    let point = row.right_center() - vec2(11.0, 0.0);
    harness.hover_at(point);
    harness.run_steps(2);
    let hover = capture(&mut harness, "transfer", "10-row-hovered");
    let sample = point - vec2(18.0, 0.0);
    assert_eq!(pixel(&hover, sample), Theme::LIGHT.disabled_fill.to_array());
    mouse(&harness, point, true);
    harness.step();
    mouse(&harness, point, false);
    harness.run_steps(2);
    assert!(
        harness
            .state()
            .selected_keys(TransferSide::Source)
            .contains(&1)
    );

    let locked = harness
        .get_by_role_and_label(Role::CheckBox, "Archive")
        .rect()
        .right_center()
        - vec2(12.0, 0.0);
    harness.hover_at(locked);
    harness.step();
    let selected = capture(&mut harness, "transfer", "11-row-selected");
    assert_eq!(
        pixel(&selected, sample),
        Theme::LIGHT.primary.background.to_array()
    );
    assert_eq!(
        pixel(&selected, locked - vec2(18.0, 0.0)),
        Color32::WHITE.to_array()
    );
    mouse(&harness, locked, true);
    harness.step();
    mouse(&harness, locked, false);
    harness.run_steps(2);
    assert!(
        !harness
            .state()
            .selected_keys(TransferSide::Source)
            .contains(&4)
    );
    harness
        .get_by_role_and_label(Role::CheckBox, "Development")
        .click();
    harness.run_steps(2);
    harness.key_press(Key::Space);
    harness.run_steps(2);
    assert_eq!(harness.state().selected_keys(TransferSide::Source).len(), 1);
    harness.get_by_label("Add to target").click();
    harness.run_steps(2);
    assert_eq!(
        harness
            .state()
            .target_keys()
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        [1, 3]
    );
    capture(&mut harness, "transfer", "12-row-transferred");
}

/// Verify independent scrolling, description filtering, and transfer events in an unpaginated list.
#[test]
fn transfer_basic_reports_scroll_and_description_search() {
    let labels: Vec<_> = (1..=20).map(|index| format!("content{index}")).collect();
    let descriptions: Vec<_> = (1..=20)
        .map(|index| format!("reference {index:02}"))
        .collect();
    let items: Vec<_> = labels
        .iter()
        .zip(&descriptions)
        .enumerate()
        .map(|(key, (label, description))| TransferItem {
            key,
            label,
            description,
            disabled: false,
        })
        .collect();
    let mut initial = TransferState::default();
    initial.set_target_keys(11..20);
    let mut harness = Harness::builder()
        .with_size([466.0, 366.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(gallery::configure_gallery_fonts)
        .build_ui_state(
            |ui,
             (state, searchable, scroll, search): &mut (
                TransferState<usize>,
                bool,
                [bool; 2],
                [bool; 2],
            )| {
                let mut ui = example_canvas(ui);
                let events = Transfer {
                    id: ui.make_persistent_id("basic events"),
                    items: &items,
                    source_title: "Source",
                    target_title: "Target",
                    searchable: *searchable,
                    show_select_all: true,
                    filter_option: Some(|query, item| item.description.contains(query)),
                    one_way: false,
                    page_size: None,
                }
                .show_with(
                    &mut ui,
                    state,
                    TransferPresentation::default(),
                    TransferRendering {
                        section_size: Some(vec2(180.0, 300.0)),
                        ..Default::default()
                    },
                    None,
                    [None, None],
                );
                for side in 0..2 {
                    scroll[side] |= events.scroll[side].is_some_and(|event| event.offset > 0.0);
                    search[side] |= events.search_changed[side];
                }
            },
            (initial, false, [false; 2], [false; 2]),
        );
    for label in ["content1", "content12"] {
        let point = harness
            .get_by_role_and_label(Role::CheckBox, label)
            .rect()
            .center();
        harness.hover_at(point);
        harness.step();
        harness.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -120.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        });
        harness.run_steps(6);
    }
    assert_eq!(harness.state().2, [true, true]);
    let row = harness.get_by_role_and_label(Role::CheckBox, "content11");
    row.click();
    harness.run_steps(3);
    harness.get_by_label("Add to target").click();
    harness.run_steps(3);
    assert_eq!(harness.state().0.target_keys_in_order()[0], 10);
    capture(&mut harness, "transfer", "44-basic-scroll-and-move");

    harness.state_mut().1 = true;
    harness.run_steps(4);
    replace_search(&mut harness, "reference 02");
    harness.get_by_role_and_label(Role::CheckBox, "content2");
    assert_eq!(harness.state().3, [true, false]);
    harness.get_by_label("Search Target").click();
    harness.run_steps(2);
    harness
        .get_by_label("Search Target")
        .type_text("reference 12");
    harness.run_steps(4);
    assert_eq!(harness.state().3, [true, true]);
    harness.get_by_role_and_label(Role::CheckBox, "content12");
    assert!(harness.query_by_label("content11").is_none());
    capture(&mut harness, "transfer", "45-description-search");
}

/// Verify strict selection between parent and child, plus checked state round-tripping.
#[test]
fn transfer_tree_tracks_moved_nodes_and_independent_checks() {
    let mut harness = Harness::builder()
        .with_size([466.0, 348.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(gallery::configure_gallery_fonts)
        .build_ui_state(
            |ui, state| transfer_tree::show(&mut example_canvas(ui), state),
            TransferState::default(),
        );
    harness.get_by_role_and_label(Role::TreeItem, "0-1");
    harness
        .get_by_role_and_label(Role::TreeItem, "0-1-0")
        .click();
    harness.run_steps(3);
    assert_eq!(
        harness
            .state()
            .selected_keys(TransferSide::Source)
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        ["0-1-0"]
    );
    harness.get_by_label("Check 0-4").click();
    harness.run_steps(3);
    assert_eq!(
        harness
            .state()
            .selected_keys(TransferSide::Source)
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        ["0-1-0", "0-4"]
    );
    capture(&mut harness, "transfer", "35-tree-selected");
    harness.get_by_label("Add to target").click();
    harness.run_steps(3);
    assert_eq!(harness.state().target_keys_in_order(), ["0-1-0", "0-4"]);
    assert!(
        harness
            .get_by_label("Check 0-1-0")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        !harness
            .get_by_label("Check 0-1")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut harness, "transfer", "36-tree-moved");
    harness
        .get_by_role_and_label(Role::CheckBox, "0-1-0")
        .click();
    harness.run_steps(3);
    harness.get_by_label("Return to source").click();
    harness.run_steps(3);
    assert_eq!(harness.state().target_keys_in_order(), ["0-4"]);
    assert!(
        !harness
            .get_by_label("Check 0-1-0")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut harness, "transfer", "37-tree-restored");
}

/// Exercise the official 2,000-row scenario with selection, pages and disabled one-way removal.
#[test]
fn transfer_paginated_one_way_keeps_membership_when_disabled() {
    let labels: Vec<_> = (1..=2_000).map(|index| format!("content{index}")).collect();
    let items: Vec<_> = labels
        .iter()
        .enumerate()
        .map(|(key, label)| TransferItem {
            key,
            label,
            description: "",
            disabled: key == 1,
        })
        .collect();
    let mut initial = TransferState::default();
    initial.set_target_keys((0..2_000).step_by(2));
    let mut harness = Harness::builder()
        .with_size([620.0, 490.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(gallery::configure_gallery_fonts)
        .build_ui_state(
            |ui, (state, one_way, disabled)| {
                let mut canvas = example_canvas(ui);
                egui_antd::checkbox(&mut canvas, "One way", one_way);
                egui_antd::checkbox(&mut canvas, "Disable transfer", disabled);
                Transfer {
                    id: canvas.make_persistent_id("two thousand transfer"),
                    items: &items,
                    source_title: "Source",
                    target_title: "Target",
                    searchable: false,
                    show_select_all: true,
                    filter_option: None,
                    one_way: *one_way,
                    page_size: None,
                }
                .show_with(
                    &mut canvas,
                    state,
                    TransferPresentation {
                        disabled: *disabled,
                        pagination: Some(TransferPagination {
                            page_size: 10,
                            simple: true,
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    TransferRendering {
                        section_size: Some(vec2(230.0, 350.0)),
                        ..Default::default()
                    },
                    None,
                    [None, None],
                );
            },
            (initial, false, false),
        );
    assert!(
        harness
            .get_by_label("content2")
            .accesskit_node()
            .is_disabled()
    );
    harness
        .query_all_by_label("Next page")
        .next()
        .unwrap()
        .click();
    harness.run_steps(3);
    assert_eq!(harness.state().0.page(TransferSide::Source), 1);
    harness.get_by_label("content22").click();
    harness.run_steps(3);
    assert!(
        harness
            .state()
            .0
            .selected_keys(TransferSide::Source)
            .contains(&21)
    );
    harness.get_by_label("Add to target").click();
    harness.run_steps(3);
    assert_eq!(harness.state().0.target_keys_in_order()[0], 21);
    capture(&mut harness, "transfer", "38-large-data-moved");
    harness.get_by_label("One way").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Return to source").is_none());
    harness.get_by_label("Disable transfer").click();
    harness.run_steps(3);
    let remove = harness.get_by_label("Remove content22");
    assert!(remove.accesskit_node().is_disabled());
    let point = remove.rect().center();
    harness.hover_at(point);
    harness.step();
    mouse(&harness, point, true);
    harness.step();
    mouse(&harness, point, false);
    harness.run_steps(3);
    assert_eq!(harness.state().0.target_keys_in_order()[0], 21);
    capture(&mut harness, "transfer", "39-one-way-disabled");
    harness.get_by_label("Disable transfer").click();
    harness.run_steps(3);
    harness.get_by_label("Remove content22").click();
    harness.run_steps(3);
    assert_eq!(harness.state().0.target_keys().len(), 1_000);
    assert!(!harness.state().0.target_keys().contains(&21));
    assert_eq!(harness.state().0.page(TransferSide::Source), 1);
    assert!(harness.query_by_label("content22").is_some());
    capture(&mut harness, "transfer", "40-one-way-removed");
}

/// Verify large lists stay interactive and reflect externally updated membership.
#[test]
fn transfer_large_lists_scroll_filter_paginate_and_track_membership() {
    let names: Vec<_> = (0..100_000).map(|key| format!("Design {key:06}")).collect();
    let items: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(key, name)| TransferItem {
            key,
            label: if key == 99_999 {
                "Kelvin Archive"
            } else {
                name
            },
            description: "",
            disabled: key == 99_998,
        })
        .collect();
    let mut state = TransferState::default();
    state.set_target_keys([12_345]);
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(gallery::configure_gallery_fonts)
        .build_ui_state(
            |ui, (state, paginate)| {
                let mut canvas = example_canvas(ui);
                typography(&mut canvas, TextKind::Title, "Transfer");
                canvas.add_space(15.0);
                Transfer {
                    id: canvas.make_persistent_id("large transfer"),
                    items: &items,
                    source_title: "Source",
                    target_title: "Target",
                    searchable: true,
                    show_select_all: true,
                    filter_option: None,
                    one_way: false,
                    page_size: if *paginate { Some(10) } else { None },
                }
                .show(&mut canvas, state);
            },
            (state, false),
        );
    let source = harness.get_by_role_and_label(Role::CheckBox, "Design 000000");
    let row_center = source.rect().center();
    assert!(harness.query_by_label("Design 099998").is_none());
    harness.hover_at(row_center);
    harness.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -1024.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    harness.run_steps(12);
    assert!(harness.query_by_label("Design 000000").is_none());

    let search = harness.get_by_label("Search Source");
    search.click();
    harness.run_steps(2);
    harness
        .get_by_label("Search Source")
        .type_text(" DESIGN 09999 ");
    harness.run_steps(4);
    harness.get_by_label("9 items");
    let disabled = harness.get_by_role_and_label(Role::CheckBox, "Design 099998");
    assert!(disabled.accesskit_node().is_disabled());
    assert!(harness.query_by_label("Design 000000").is_none());
    harness.get_by_label("Select all Source").click();
    harness.run_steps(2);
    assert_eq!(
        harness.state().0.selected_keys(TransferSide::Source).len(),
        8
    );
    assert!(
        !harness
            .state()
            .0
            .selected_keys(TransferSide::Source)
            .contains(&99_998)
    );
    capture(&mut harness, "transfer", "16-100k-filtered");

    replace_search(&mut harness, "KELVIN");
    harness.get_by_label("Kelvin Archive");
    harness.get_by_label("Kelvin Archive").click();
    harness.run_steps(2);
    assert!(
        harness
            .state()
            .0
            .selected_keys(TransferSide::Source)
            .contains(&99_999)
    );
    let mut keys = harness.state().0.target_keys_in_order().to_vec();
    keys.push(99_999);
    harness.state_mut().0.set_target_keys(keys);
    harness.run_steps(2);
    assert!(
        !harness
            .state()
            .0
            .selected_keys(TransferSide::Source)
            .contains(&99_999)
    );
    harness.get_by_label("2 items");

    harness.state_mut().1 = true;
    replace_search(&mut harness, "design 0999");
    assert_eq!(harness.state().0.page(TransferSide::Source), 0);
    harness.get_by_label("Next Source page").click();
    harness.run_steps(3);
    assert_eq!(harness.state().0.page(TransferSide::Source), 1);
    harness.get_by_label("Design 099910");
    assert!(harness.query_by_label("Design 099900").is_none());
    capture(&mut harness, "transfer", "17-100k-filtered-page-two");
}

/// Display custom labels and apply a direction-aware predicate. Example: "assign" matches the target pane.
#[test]
fn transfer_presentation_controls_borders_actions_and_direction_filters() {
    let items = [
        TransferItem {
            key: 1,
            label: "Design",
            description: "",
            disabled: false,
        },
        TransferItem {
            key: 2,
            label: "Review",
            description: "",
            disabled: false,
        },
    ];
    let mut state = TransferState::default();
    state.set_target_keys([2]);
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(gallery::configure_gallery_fonts)
        .build_ui_state(
            |ui, (state, disabled)| {
                let mut canvas = example_canvas(ui);
                typography(&mut canvas, TextKind::Title, "Transfer");
                canvas.add_space(15.0);
                Transfer {
                    id: canvas.make_persistent_id("presented transfer"),
                    items: &items,
                    source_title: "Source",
                    target_title: "Target",
                    searchable: true,
                    show_select_all: true,
                    filter_option: None,
                    one_way: false,
                    page_size: None,
                }
                .show_with(
                    &mut canvas,
                    state,
                    TransferPresentation {
                        disabled: *disabled,
                        status: egui_antd::InputStatus::Error,
                        units: ["entry", "entries"],
                        search_placeholders: ["Find draft", "Find assigned"],
                        empty_text: ["No drafts", "No assigned entries"],
                        actions: [Some("Remove"), Some("Assign")],
                        filter: Some(&|query, _, side| match side {
                            TransferSide::Source => query == "draft",
                            TransferSide::Target => query == "assign",
                        }),
                        ..Default::default()
                    },
                    TransferRendering::default(),
                    None,
                    [None, None],
                )
                .movement;
            },
            (state, false),
        );
    replace_search(&mut harness, "assign");
    harness.get_by_label("No drafts");
    assert!(harness.query_by_label("Design").is_none());
    harness.get_by_label("Search Target").click();
    harness.run_steps(2);
    harness.get_by_label("Search Target").type_text("assign");
    harness.run_steps(2);
    harness.get_by_label("Review");
    replace_search(&mut harness, "draft");
    harness.get_by_label("Design").click();
    harness.run_steps(2);
    let image = capture(&mut harness, "transfer", "18-localized-error");
    assert_eq!(
        image.get_pixel(24, 110).0,
        Theme::LIGHT.error.normal.to_array()
    );
    harness.get_by_label("Assign").click();
    harness.run_steps(3);
    assert!(harness.state().0.target_keys().contains(&1));
    harness.state_mut().1 = true;
    harness.run_steps(2);
    let assign = harness.get_by_label("Assign");
    assert!(assign.accesskit_node().is_disabled());
}

/// Compare full and simple pagination while scrolling and using a replacement transfer action.
#[test]
fn transfer_custom_actions_paginate_and_report_scroll_position() {
    let labels: Vec<_> = (0..100)
        .map(|index| format!("Content {}", index + 1))
        .collect();
    let items: Vec<_> = labels
        .iter()
        .enumerate()
        .map(|(key, label)| TransferItem {
            key,
            label,
            description: "",
            disabled: false,
        })
        .collect();
    let mut initial = TransferState::default();
    initial.set_target_keys(70..100);
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(gallery::configure_gallery_fonts)
        .build_ui_state(
            |ui,
             state: &mut (
                TransferState<usize>,
                bool,
                [Option<egui_antd::TransferScroll>; 2],
            )| {
                let mut ui = example_canvas(ui);
                if ui.add(Button::new("Simple pagination")).clicked() {
                    state.1 = true;
                }
                if ui.add(Button::new("Numbered pagination")).clicked() {
                    state.1 = false;
                }
                let action = |ui: &mut Ui, side, enabled| {
                    let (label, icon) = if side == TransferSide::Target {
                        ("Move To Right", "double-right")
                    } else {
                        ("Move To Left", "double-left")
                    };
                    let icon = egui_antd::OfficialIcon::find(icon, egui_antd::IconStyle::Outlined)
                        .unwrap();
                    ui.add(
                        Button::primary(label)
                            .size(Size::Small)
                            .enabled(enabled)
                            .icon(icon, egui_antd::IconPlacement::Start),
                    )
                    .clicked()
                };
                let events = Transfer {
                    id: ui.make_persistent_id("transfer pagination options"),
                    items: &items,
                    source_title: "Source",
                    target_title: "Target",
                    searchable: false,
                    show_select_all: true,
                    filter_option: None,
                    one_way: false,
                    page_size: None,
                }
                .show_with(
                    &mut ui,
                    &mut state.0,
                    TransferPresentation {
                        action_renderer: Some((122.0, &action)),
                        pagination: Some(TransferPagination {
                            page_size: 10,
                            simple: state.1,
                            show_size_changer: true,
                            show_less_items: true,
                            page_size_options: &[10, 20],
                        }),
                        ..Default::default()
                    },
                    TransferRendering {
                        section_size: Some(vec2(282.0, 257.0)),
                        ..Default::default()
                    },
                    None,
                    [None, None],
                );
                for (last, event) in state.2.iter_mut().zip(events.scroll) {
                    if event.is_some() {
                        *last = event;
                    }
                }
            },
            (initial, false, [None; 2]),
        );
    assert!(
        harness
            .get_by_label("Move To Right")
            .accesskit_node()
            .is_disabled()
    );
    harness.get_by_label("Content 1").click();
    harness.run_steps(3);
    assert!(
        !harness
            .get_by_label("Move To Right")
            .accesskit_node()
            .is_disabled()
    );
    capture(
        &mut harness,
        "transfer",
        "31-custom-actions-numbered-pagination",
    );
    harness.get_by_label("Move To Right").click();
    harness.run_steps(3);
    assert!(harness.state().0.target_keys().contains(&0));
    harness.get_by_label("Source page size").click();
    harness.run_steps(4);
    harness.get_by_label("20 / page").click();
    harness.run_steps(4);
    assert_eq!(harness.state().0.page_size(TransferSide::Source), Some(20));
    assert_eq!(harness.state().0.page_size(TransferSide::Target), None);
    harness.get_by_label("Simple pagination").click();
    harness.run_steps(3);
    let source = harness.get_by_label("Content 2").rect().center();
    harness.hover_at(source);
    harness.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -180.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    harness.run_steps(8);
    let scroll = harness.state().2[0].expect("source scrolled");
    assert_eq!(scroll.side, TransferSide::Source);
    assert!(scroll.offset > 0.0 && scroll.offset <= scroll.max_offset);
    assert!(harness.state().2[1].is_none());
    capture(&mut harness, "transfer", "32-simple-pagination-scrolled");
}

/// Verify custom rows are virtualized and each pane's footer stays interactive.
#[test]
fn transfer_custom_rows_and_footers_keep_existing_interactions() {
    let mut items: Vec<_> = (0..10_000)
        .map(|key| TransferItem {
            key,
            label: "Design",
            description: "Project assets",
            disabled: false,
        })
        .collect();
    items[9999].label = "Review";
    items[9999].description = "Pending changes";
    let mut harness = Harness::builder()
        .with_size([620.0, 370.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(gallery::configure_gallery_fonts)
        .build_ui_state(
            |ui, (state, painted, footer, paginated, disabled)| {
                let mut canvas = example_canvas(ui);
                *painted = 0;
                let mut row = |ui: &mut Ui, item: &TransferItem<'_, usize>, _| {
                    *painted += 1;
                    typography(
                        ui,
                        TextKind::Body,
                        format!("{} - {}", item.label, item.description),
                    );
                };
                let mut draw_footer = |ui: &mut Ui, side| {
                    let (layout, title) = match side {
                        TransferSide::Source => (
                            egui::Layout::left_to_right(egui::Align::Center),
                            "Left button reload",
                        ),
                        TransferSide::Target => (
                            egui::Layout::right_to_left(egui::Align::Center),
                            "Right button reload",
                        ),
                    };
                    ui.with_layout(layout, |ui| {
                        ui.add_space(8.0);
                        if ui.add(Button::new(title).size(Size::Small)).clicked() {
                            *footer = Some(side);
                        }
                    });
                };
                Transfer {
                    id: canvas.make_persistent_id("custom transfer"),
                    items: &items,
                    source_title: "Source",
                    target_title: "Target",
                    searchable: true,
                    show_select_all: true,
                    filter_option: None,
                    one_way: false,
                    page_size: if *paginated { Some(10) } else { None },
                }
                .show_with(
                    &mut canvas,
                    state,
                    TransferPresentation {
                        disabled: *disabled,
                        actions: [Some("to left"), Some("to right")],
                        ..Default::default()
                    },
                    TransferRendering {
                        section_size: Some(vec2(250.0, 300.0)),
                        row: Some(&mut row),
                        footer: Some(TransferFooter {
                            height: 41.0,
                            draw: &mut draw_footer,
                        }),
                    },
                    None,
                    [None, None],
                )
                .movement;
            },
            (TransferState::default(), 0, None, false, false),
        );
    assert!((1..16).contains(&harness.state().1));
    assert!(harness.query_by_label("Review - Pending changes").is_none());
    replace_search(&mut harness, "project assets");
    assert_eq!(harness.state().1, 0);
    replace_search(&mut harness, "review");
    assert_eq!(harness.state().1, 1);
    let row = harness
        .get_by_role_and_label(Role::CheckBox, "Review")
        .rect();
    let label = harness.get_by_label("Review - Pending changes").rect();
    assert!(row.contains_rect(label));
    let center = label.center();
    harness.hover_at(center);
    harness.step();
    mouse(&harness, center, true);
    harness.step();
    mouse(&harness, center, false);
    harness.run_steps(3);
    assert!(
        harness
            .state()
            .0
            .selected_keys(TransferSide::Source)
            .contains(&9999)
    );
    assert!(harness.get_by_label("No data").rect().center().y > row.bottom() + 60.0);
    harness.remove_cursor();
    harness.run_steps(2);
    capture(&mut harness, "transfer", "23-custom-row-footer");
    harness.get_by_label("to right").click();
    harness.run_steps(3);
    assert!(harness.state().0.target_keys().contains(&9999));
    let footer = harness.get_by_label("Right button reload").rect().center();
    harness.hover_at(footer);
    harness.step();
    mouse(&harness, footer, true);
    harness.step();
    mouse(&harness, footer, false);
    harness.run_steps(3);
    assert_eq!(harness.state().2, Some(TransferSide::Target));

    harness.state_mut().3 = true;
    replace_search(&mut harness, "design");
    let pagination = harness.get_by_label("Next Source page").rect();
    let footer = harness.get_by_label("Left button reload").rect();
    assert!(pagination.bottom() < footer.top());
    harness.get_by_label("Next Source page").click();
    harness.run_steps(3);
    assert_eq!(harness.state().0.page(TransferSide::Source), 1);
    assert!((1..18).contains(&harness.state().1));
    harness.get_by_label("Left button reload").click();
    harness.run_steps(3);
    assert_eq!(harness.state().2, Some(TransferSide::Source));
    capture(
        &mut harness,
        "transfer",
        "24-custom-footer-after-pagination",
    );
    harness.state_mut().4 = true;
    harness.run_steps(2);
    assert!(
        harness
            .get_by_label("Right button reload")
            .accesskit_node()
            .is_disabled()
    );
}

/// Verify independent labels over the complete filtered sets. Example: disabled matches count in the total.
#[test]
fn transfer_select_all_labels_follow_filtered_and_paginated_selection() {
    let items = [
        TransferItem {
            key: 1,
            label: "Alpha draft",
            description: "",
            disabled: false,
        },
        TransferItem {
            key: 2,
            label: "Alpha archive",
            description: "",
            disabled: true,
        },
        TransferItem {
            key: 3,
            label: "Beta draft",
            description: "",
            disabled: false,
        },
        TransferItem {
            key: 4,
            label: "Alpha review",
            description: "",
            disabled: false,
        },
        TransferItem {
            key: 5,
            label: "Alpha locked",
            description: "",
            disabled: true,
        },
        TransferItem {
            key: 6,
            label: "Beta review",
            description: "",
            disabled: false,
        },
    ];
    let mut state = TransferState::default();
    state.set_target_keys([4, 5, 6]);
    let mut harness = Harness::builder()
        .with_size([560.0, 340.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(gallery::configure_gallery_fonts)
        .build_ui_state(
            |ui, (state, paginate, disabled, dynamic_source)| {
                let mut canvas = example_canvas(ui);
                Transfer {
                    id: canvas.make_persistent_id("custom selection labels"),
                    items: &items,
                    source_title: "Source",
                    target_title: "Target",
                    searchable: true,
                    show_select_all: true,
                    filter_option: None,
                    one_way: false,
                    page_size: bool::then_some(*paginate, 1),
                }
                .show_with(
                    &mut canvas,
                    state,
                    TransferPresentation {
                        disabled: *disabled,
                        select_all_labels: [
                            Some(if *dynamic_source {
                                TransferSelectAllLabel::Draw(&|ui, counts| {
                                    typography(
                                        ui,
                                        TextKind::Body,
                                        format!(
                                            "S {}/{} ({})",
                                            counts.selected, counts.total, counts.selectable
                                        ),
                                    );
                                })
                            } else {
                                TransferSelectAllLabel::Text("Select All")
                            }),
                            Some(TransferSelectAllLabel::Draw(&|ui, counts| {
                                typography(
                                    ui,
                                    TextKind::Body,
                                    format!(
                                        "T {}/{} ({})",
                                        counts.selected, counts.total, counts.selectable
                                    ),
                                );
                            })),
                        ],
                        ..Default::default()
                    },
                    TransferRendering::default(),
                    None,
                    [None, None],
                )
                .movement;
            },
            (state, false, false, false),
        );
    harness.get_by_label("Select All");
    harness.get_by_label("T 0/3 (2)");
    harness.get_by_label("Beta review").click();
    harness.run_steps(2);
    harness.get_by_label("T 1/3 (2)");
    harness.get_by_label("Search Target").click();
    harness.run_steps(2);
    harness.get_by_label("Search Target").type_text("Alpha");
    harness.run_steps(3);
    harness.get_by_label("T 0/2 (1)");
    harness.get_by_label("Select all Target").click();
    harness.run_steps(2);
    harness.get_by_label("T 1/2 (1)");
    capture(&mut harness, "transfer", "25-select-all-labels-filtered");

    harness.state_mut().1 = true;
    harness.state_mut().3 = true;
    replace_search(&mut harness, "Alpha");
    harness.get_by_label("S 0/2 (1)");
    harness.get_by_label("Source selection options").click();
    harness.run_steps(2);
    harness.get_by_label("Select current page").click();
    harness.run_steps(3);
    harness.get_by_label("S 1/2 (1)");
    harness.get_by_label("Next Source page").click();
    harness.run_steps(3);
    harness.get_by_label("Alpha archive");
    harness.get_by_label("S 1/2 (1)");
    assert!(harness.query_by_label("Alpha draft").is_none());
    harness.state_mut().2 = true;
    harness.run_steps(2);
    harness.get_by_label("S 1/2 (1)");
    harness.get_by_label("T 1/2 (1)");
    assert!(
        harness
            .get_by_label("Source selection options")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        harness
            .get_by_label("Target selection options")
            .accesskit_node()
            .is_disabled()
    );
    capture(
        &mut harness,
        "transfer",
        "26-select-all-labels-paginated-disabled",
    );
}

/// Drive custom filtered rows and verify that selection and search are reported by side.
#[test]
fn transfer_custom_list_reports_actions_and_virtualizes_large_data() {
    use egui_antd::{TransferEvents, TransferListBody};

    let names: Vec<_> = (0..100_000)
        .map(|index| format!("Project {index:06}"))
        .collect();
    let items: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(key, label)| TransferItem {
            key,
            label: match key {
                0 => "Design",
                1 => "Archive",
                2 => "Review",
                3 => "Research",
                _ => label,
            },
            description: match key {
                0 | 3 => "Plan",
                1 => "Closed",
                2 => "Ready",
                _ => "",
            },
            disabled: key == 1,
        })
        .collect();
    let mut state = TransferState::default();
    state.set_target_keys([2]);
    state.set_selected_keys(TransferSide::Source, [0, 1, 2, 100_001]);
    let mut harness = Harness::builder()
        .with_size([630.0, 335.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(gallery::configure_gallery_fonts)
        .build_ui_state(
            |ui,
             (state, last, painted, built_in, use_all): &mut (
                TransferState<usize>,
                Option<TransferEvents<usize>>,
                usize,
                bool,
                bool,
            )| {
                let mut canvas = example_canvas(ui);
                *painted = 0;
                let mut draw = |ui: &mut Ui, list: &mut TransferListBody<'_, '_, usize>| {
                    *painted += transfer_table::draw(ui, list);
                };
                let output = Transfer {
                    id: canvas.make_persistent_id("transfer list slot"),
                    items: if *use_all { &items } else { &items[..4] },
                    source_title: "Source",
                    target_title: "Target",
                    searchable: true,
                    show_select_all: false,
                    filter_option: None,
                    one_way: false,
                    page_size: Some(10),
                }
                .show_with(
                    &mut canvas,
                    state,
                    TransferPresentation {
                        filter: Some(&|query, item, side| {
                            match side {
                                TransferSide::Source => item.label,
                                TransferSide::Target => item.description,
                            }
                            .contains(query)
                        }),
                        ..Default::default()
                    },
                    TransferRendering {
                        section_size: Some(vec2(271.0, 280.0)),
                        ..Default::default()
                    },
                    if *built_in { None } else { Some(&mut draw) },
                    [None, None],
                );
                if output.movement.is_some()
                    || output.selection_changed.contains(&true)
                    || output.search_changed.contains(&true)
                    || output.page_changed.contains(&true)
                {
                    *last = Some(output);
                }
            },
            (state, None, 0, false, true),
        );
    assert_eq!(
        harness
            .state()
            .0
            .selected_keys(TransferSide::Source)
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        [0]
    );
    assert!(harness.state().2 < 20);
    assert!(harness.query_by_label("Next Source page").is_none());
    assert!(
        harness
            .get_by_label("Select Archive")
            .accesskit_node()
            .is_disabled()
    );
    harness.state_mut().4 = false;
    harness.run_steps(2);
    capture(&mut harness, "transfer", "27-custom-list");
    replace_search(&mut harness, "Res");
    assert_eq!(
        harness.state().1.as_ref().unwrap().search_changed,
        [true, false]
    );
    assert_eq!(harness.state().2, 2);
    let point = harness.get_by_label("Research").rect().center();
    harness.hover_at(point);
    harness.step();
    mouse(&harness, point, true);
    harness.step();
    mouse(&harness, point, false);
    harness.run_steps(3);
    assert_eq!(
        harness.state().1.as_ref().unwrap().selection_changed,
        [true, false]
    );
    harness.get_by_label("Add to target").click();
    harness.run_steps(3);
    let result = harness.state().1.as_ref().unwrap();
    assert_eq!(result.selection_changed, [true, false]);
    let movement = result.movement.as_ref().unwrap();
    assert_eq!(movement.destination, TransferSide::Target);
    assert_eq!(movement.keys.iter().copied().collect::<Vec<_>>(), [0, 3]);
    assert_eq!(harness.state().0.target_keys_in_order(), [0, 3, 2]);
    let design = harness.get_by_label("Design").rect();
    let research = harness.get_by_label("Research").rect();
    let review = harness.get_by_label("Review").rect();
    assert!(design.top() < research.top() && research.top() < review.top());
    capture(&mut harness, "transfer", "28-custom-list-moved");
    harness.get_by_label("Assignment");
    harness.get_by_label("Search Target").click();
    harness.run_steps(2);
    harness.get_by_label("Search Target").type_text("Ready");
    harness.run_steps(3);
    harness.get_by_label("Review");
    assert!(harness.query_by_label("Design").is_none());
    assert!(harness.query_by_label("Research").is_none());
    capture(&mut harness, "transfer", "41-table-directional-search");

    harness.state_mut().4 = true;
    harness.state_mut().0.set_query(TransferSide::Source, "");
    harness.state_mut().3 = true;
    harness.run_steps(3);
    harness.get_by_label("Next Source page").click();
    harness.run_steps(3);
    assert_eq!(harness.state().0.page(TransferSide::Source), 1);
    assert_eq!(
        harness.state().1.as_ref().unwrap().page_changed,
        [true, false]
    );
}

/// Verify status outlines around both empty panes and the warning search fields.
#[test]
fn transfer_empty_error_and_warning_status() {
    let mut harness = Harness::builder()
        .with_size([480.0, 520.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(gallery::configure_gallery_fonts)
        .build_ui_state(
            |ui, states: &mut [TransferState<u32>; 2]| {
                let mut ui = example_canvas(ui);
                for (index, status) in [
                    egui_antd::InputStatus::Error,
                    egui_antd::InputStatus::Warning,
                ]
                .into_iter()
                .enumerate()
                {
                    Transfer {
                        id: ui.make_persistent_id(("status", index)),
                        items: &[],
                        source_title: "Source",
                        target_title: "Target",
                        searchable: index == 1,
                        show_select_all: true,
                        filter_option: None,
                        one_way: false,
                        page_size: None,
                    }
                    .show_with(
                        &mut ui,
                        &mut states[index],
                        TransferPresentation {
                            status,
                            ..Default::default()
                        },
                        TransferRendering::default(),
                        None,
                        [None, None],
                    )
                    .movement;
                    ui.add_space(16.0);
                }
            },
            Default::default(),
        );
    assert_eq!(harness.query_all_by_label("Search Source").count(), 1);
    assert_eq!(
        harness
            .query_all_by_label("Add to target")
            .filter(|node| node.accesskit_node().is_disabled())
            .count(),
        2
    );
    let image = capture(&mut harness, "transfer", "42-validation-status");
    for color in [Theme::LIGHT.error.normal, Theme::LIGHT.warning.normal] {
        assert!(
            image
                .pixels()
                .filter(|pixel| pixel.0 == color.to_array())
                .count()
                > 200
        );
    }
}

/// Compare Transfer section and header styling across error and warning groups.
#[test]
fn transfer_applies_section_and_header_styles() {
    use egui_antd::TransferAppearance;

    let rows = ["content1", "content2", "content3", "content4"].map(|label| TransferItem {
        key: label,
        label,
        description: "",
        disabled: false,
    });
    let mut initial = TransferState::default();
    initial.set_target_keys(["content3", "content4"]);
    let mut harness = Harness::builder()
        .with_size([466.0, 500.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(gallery::configure_gallery_fonts)
        .build_ui_state(
            |ui, states: &mut [TransferState<&str>; 2]| {
                let mut ui = example_canvas(ui);
                let green = Color32::from_rgb(250, 255, 244);
                for (index, status, fill, ink, stroke) in [
                    (
                        0,
                        egui_antd::InputStatus::Error,
                        Color32::from_gray(252),
                        Theme::LIGHT.primary.normal,
                        None,
                    ),
                    (
                        1,
                        egui_antd::InputStatus::Warning,
                        green,
                        Color32::from_rgb(141, 188, 199),
                        Some(Color32::from_rgb(183, 235, 143)),
                    ),
                ] {
                    Transfer {
                        id: ui.make_persistent_id(("styles", index)),
                        items: &rows,
                        source_title: "Source",
                        target_title: "Target",
                        searchable: false,
                        show_select_all: true,
                        filter_option: None,
                        one_way: false,
                        page_size: None,
                    }
                    .show_with(
                        &mut ui,
                        &mut states[index],
                        TransferPresentation {
                            status,
                            appearance: TransferAppearance {
                                section_fill: Some(fill),
                                section_border: stroke,
                                header_color: Some(ink),
                                header_weight: Some(if index == 0 { 700.0 } else { 400.0 }),
                                action_fill: Some(Color32::from_rgb(255, 247, 241)),
                            },
                            ..Default::default()
                        },
                        TransferRendering {
                            section_size: Some(vec2(180.0, 208.0)),
                            ..Default::default()
                        },
                        None,
                        [None, None],
                    )
                    .movement;
                    ui.add_space(24.0);
                }
            },
            [initial.clone(), initial],
        );
    let image = capture(&mut harness, "transfer", "43-semantic-styles");
    for color in [
        [252, 252, 252, 255],
        [250, 255, 244, 255],
        [183, 235, 143, 255],
        [255, 247, 241, 255],
    ] {
        assert!(image.pixels().filter(|pixel| pixel.0 == color).count() > 200);
    }
    let item = harness.query_all_by_label("content1").last().unwrap();
    item.click();
    harness.run_steps(3);
    let move_button = harness.query_all_by_label("Add to target").last().unwrap();
    move_button.click();
    harness.run_steps(3);
    assert_eq!(
        harness.state()[1].target_keys_in_order(),
        ["content1", "content3", "content4"]
    );
    assert_eq!(
        harness.state()[0].target_keys_in_order(),
        ["content3", "content4"]
    );
}

/// Verify controlled order and both directions. Example: checked rows prepend in check order.
#[test]
fn transfer_target_order_follows_controlled_keys_and_moves() {
    let items = ["One", "Two", "Three", "Four", "Five"].map(|label| TransferItem {
        key: label,
        label,
        description: "",
        disabled: false,
    });
    let mut state = TransferState::default();
    state.set_target_keys(["Five", "Three"]);
    let mut harness = Harness::builder()
        .with_size([560.0, 340.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (state, one_way)| {
                let mut canvas = example_canvas(ui);
                Transfer {
                    id: canvas.make_persistent_id("ordered transfer"),
                    items: &items,
                    source_title: "Source",
                    target_title: "Target",
                    searchable: true,
                    show_select_all: true,
                    filter_option: None,
                    one_way: *one_way,
                    page_size: None,
                }
                .show_with(
                    &mut canvas,
                    state,
                    TransferPresentation::default(),
                    TransferRendering {
                        section_size: Some(vec2(215.0, 300.0)),
                        ..Default::default()
                    },
                    None,
                    [None, None],
                )
                .movement;
            },
            (state, false),
        );
    assert!(harness.get_by_label("Five").rect().top() < harness.get_by_label("Three").rect().top());
    harness.get_by_label("Four").click();
    harness.run_steps(2);
    harness.get_by_label("Two").click();
    harness.run_steps(2);
    harness.get_by_label("Add to target").click();
    harness.run_steps(3);
    assert_eq!(
        harness.state().0.target_keys_in_order(),
        ["Four", "Two", "Five", "Three"]
    );
    capture(&mut harness, "transfer", "29-ordered-target-prepend");
    harness.get_by_label("Two").click();
    harness.run_steps(2);
    harness.get_by_label("Return to source").click();
    harness.run_steps(3);
    assert_eq!(
        harness.state().0.target_keys_in_order(),
        ["Four", "Five", "Three"]
    );
    assert!(harness.get_by_label("One").rect().top() < harness.get_by_label("Two").rect().top());
    harness
        .state_mut()
        .0
        .set_target_keys(["Three", "Four", "Five"]);
    harness.state_mut().1 = true;
    harness.run_steps(3);
    let start = harness.get_by_label("Remove Three").rect();
    assert!(start.top() < harness.get_by_label("Remove Four").rect().top());
    harness.get_by_label("Remove Four").click();
    harness.run_steps(3);
    assert_eq!(harness.state().0.target_keys_in_order(), ["Three", "Five"]);
    assert!(harness.get_by_label("Two").rect().top() < harness.get_by_label("Four").rect().top());
    capture(&mut harness, "transfer", "30-ordered-target-removal");
}

/// Replace the source search through the keyboard. Example: a new query starts again at page 1.
fn replace_search<State>(harness: &mut Harness<'_, State>, query: &str) {
    harness.get_by_label("Search Source").click();
    harness.run_steps(2);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.get_by_label("Search Source").type_text(query);
    harness.run_steps(3);
}

/// Draw the example on a white canvas. Example: screenshots share the browser sample background.
fn example_canvas(ui: &mut Ui) -> Ui {
    let rect = ui.ctx().content_rect();
    ui.painter()
        .with_clip_rect(rect)
        .rect_filled(rect, 0.0, Color32::WHITE);
    ui.new_child(
        egui::UiBuilder::new()
            .id_salt("comparison canvas")
            .max_rect(rect.shrink(24.0)),
    )
}

/// Frame a Splitter panel. Example: "First" stays clipped by the current split.
fn panel(ui: &mut Ui, name: &str) {
    let rect = ui.max_rect();
    ui.painter().rect_stroke(
        rect,
        0,
        Stroke::new(1.0, Theme::LIGHT.hover_fill),
        StrokeKind::Inside,
    );
    let mut content = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(12.0)).layout(
        egui::Layout::centered_and_justified(egui::Direction::TopDown),
    ));
    typography(&mut content, TextKind::Secondary, name);
}

/// Send a physical pointer event. Example: a press inside row padding selects the row on release.
fn mouse<State>(harness: &Harness<'_, State>, pos: Pos2, pressed: bool) {
    harness.event(Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
}

/// Render and save a real frame. Example: "transfer" creates its screenshot subdirectory.
fn capture<State>(
    harness: &mut Harness<'_, State>,
    component: &str,
    state: &str,
) -> image::RgbaImage {
    let image = harness.render().expect("render component");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = PathBuf::from(root).join(component);
        fs::create_dir_all(&directory).expect("create screenshot directory");
        image
            .save(directory.join(format!("{state}.png")))
            .expect("write screenshot");
    }
    image
}

/// Sample one screenshot pixel. Example: the row's blank area contains the selection color.
fn pixel(image: &image::RgbaImage, point: Pos2) -> [u8; 4] {
    image
        .get_pixel(point.x.round() as u32, point.y.round() as u32)
        .0
}
