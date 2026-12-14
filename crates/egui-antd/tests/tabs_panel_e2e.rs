use std::{env, fs, path::Path};

use egui::{Color32, Key, Rect, Role, vec2};
use egui_antd::{
    Button, ComponentDefaults, ComponentTokens, ConfigProvider, Size, TabBarExtras, TabEvent,
    TabItem, TabKind, TabPlacement, TabsOptions, TabsTokens, TextKind, Theme, ThemeMetrics,
    tabs_with, typography,
};
use egui_kittest::{Harness, kittest::Queryable};

const ALPHA: Color32 = Color32::from_rgb(59, 119, 208);
const BRAVO: Color32 = Color32::from_rgb(62, 148, 105);

/// Switch vertical tabs with the keyboard and inspect actual composited pixels.
/// Example: Alpha fades out while Bravo alone receives accessibility input.
#[test]
fn tabs_vertical_panels_crossfade_without_retaining_old_controls() {
    let mut harness = Harness::builder()
        .with_size([460.0, 200.0])
        .with_theme(egui::Theme::Light)
        .with_step_dt(1.0 / 120.0)
        .build_ui_state(
            |ui, (active, reduce_motion, placement)| {
                let metrics = ThemeMetrics {
                    motion: !*reduce_motion,
                    ..ThemeMetrics::NORMAL
                };
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ConfigProvider::new(Theme::LIGHT).show_with(
                    ui,
                    metrics,
                    ComponentTokens::current(ui),
                    ComponentDefaults::default(),
                    |ui| {
                        let (_, event) = tabs_with(
                            ui,
                            &[TabItem::new("a", "Alpha"), TabItem::new("b", "Bravo")],
                            Some(active),
                            TabsOptions {
                                placement: *placement,
                                animate_panel: true,
                                ..Default::default()
                            },
                            TabBarExtras::default(),
                            |ui, selected| {
                                let (_, panel) = ui.allocate_space(vec2(180.0, 64.0));
                                ui.painter().rect_filled(
                                    panel,
                                    0,
                                    if selected == "a" { ALPHA } else { BRAVO },
                                );
                                ui.add(Button::new(if selected == "a" {
                                    "Alpha action"
                                } else {
                                    "Bravo action"
                                }));
                            },
                        );
                        if let Some(TabEvent::Select(key)) = event {
                            *active = key;
                            ui.ctx().request_repaint();
                        }
                    },
                );
            },
            ("a", false, TabPlacement::Start),
        );
    harness.run_steps(3);
    let action = harness.get_by_label("Alpha action").rect();
    let sample = action.left_top() + vec2(14.0, -30.0);
    let pixel = |image: &image::RgbaImage| image.get_pixel(sample.x as u32, sample.y as u32).0;
    assert_eq!(
        pixel(&capture(&mut harness, "panel-fade-initial")),
        ALPHA.to_array()
    );
    harness.get_by_role_and_label(Role::Tab, "Alpha").focus();
    harness.run_steps(2);
    harness.key_press(Key::ArrowDown);
    harness.run_steps(3);
    assert_eq!(harness.state().0, "a");
    harness.key_press(Key::Enter);
    harness.run_steps(9);
    assert_eq!(harness.state().0, "b");
    assert!(harness.query_by_label("Alpha action").is_none());
    assert!(
        harness
            .query_by_role_and_label(Role::TabPanel, "Alpha")
            .is_none()
    );
    harness.get_by_label("Bravo action");
    let moving = pixel(&capture(&mut harness, "panel-fade-moving"));
    assert!(
        ![ALPHA.to_array(), BRAVO.to_array()].contains(&moving),
        "{moving:?}"
    );
    harness.run_steps(38);
    assert_eq!(
        pixel(&capture(&mut harness, "panel-fade-settled")),
        BRAVO.to_array()
    );

    *harness.state_mut() = ("a", true, TabPlacement::Start);
    harness.run_steps(2);
    assert_eq!(
        pixel(&capture(&mut harness, "panel-reduced-motion")),
        ALPHA.to_array()
    );
}

/// Measure every official line and card height. Example: Large line is 56 points on top and 40 on the left.
#[test]
fn tabs_sizes_match_ant_for_horizontal_and_vertical_strips() {
    let mut harness = Harness::builder()
        .with_size([760.0, 1050.0])
        .with_theme(egui::Theme::Light)
        .build_ui(|ui| {
            ui.painter()
                .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
            for placement in [TabPlacement::Top, TabPlacement::Start] {
                for kind in [TabKind::Line, TabKind::Card, TabKind::EditableCard] {
                    ui.horizontal_top(|ui| {
                        for size in [Size::Small, Size::Middle, Size::Large] {
                            let label = format!("{placement:?} {kind:?} {size:?}");
                            let item = [TabItem::new("a", &label), TabItem::new("b", "Bravo")];
                            let rect = Rect::from_min_size(ui.cursor().min, vec2(240.0, 164.0));
                            ui.allocate_space(rect.size());
                            let mut cell = ui.new_child(
                                egui::UiBuilder::new()
                                    .id_salt(&label)
                                    .max_rect(rect)
                                    .layout(egui::Layout::top_down(egui::Align::Min)),
                            );
                            tabs_with(
                                &mut cell,
                                &item,
                                Some("a"),
                                TabsOptions {
                                    placement,
                                    kind,
                                    size: Some(size),
                                    ..Default::default()
                                },
                                TabBarExtras::default(),
                                |_, _| {},
                            );
                        }
                    });
                    ui.add_space(8.0);
                }
            }
        });
    harness.run_steps(4);
    for placement in [TabPlacement::Top, TabPlacement::Start] {
        for kind in [TabKind::Line, TabKind::Card, TabKind::EditableCard] {
            for (size, height) in
                [Size::Small, Size::Middle, Size::Large]
                    .into_iter()
                    .zip(match (placement, kind) {
                        (TabPlacement::Top, TabKind::Line) => [38.0, 46.0, 56.0],
                        (TabPlacement::Start, TabKind::Line) => [38.0, 38.0, 40.0],
                        _ => [32.0, 40.0, 48.0],
                    })
            {
                let label = format!("{placement:?} {kind:?} {size:?}");
                let tab = harness.get_by_role_and_label(Role::Tab, &label).rect();
                assert_eq!(tab.height(), height, "{label}");
            }
        }
    }
    capture(&mut harness, "panel-sizes");
}

/// Compare component dimensions to the Ant Design token fixture.
/// Example: a 58-point card token and an 18-point heading produce a 64.28-point card.
#[test]
fn tabs_inherit_and_apply_component_size_tokens() {
    let mut harness = Harness::builder()
        .with_size([440.0, 900.0])
        .with_theme(egui::Theme::Light)
        .build_ui(|ui| {
            ui.painter()
                .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
            let tokens = ComponentTokens {
                tabs: Some(TabsTokens {
                    card_height: Some(58.0),
                    card_height_small: Some(40.0),
                    card_height_large: Some(64.0),
                    title_font_size: Some(18.0),
                    title_font_size_small: Some(18.0),
                    title_font_size_large: Some(20.0),
                    card_padding_small: Some(vec2(14.0, 6.0)),
                    horizontal_item_padding: Some(vec2(10.0, 6.0)),
                    horizontal_item_padding_small: Some(vec2(8.0, 4.0)),
                    horizontal_item_padding_large: Some(vec2(16.0, 10.0)),
                    vertical_item_padding: Some(vec2(12.0, 4.0)),
                    card_gutter: Some(12.0),
                    horizontal_item_gutter: Some(24.0),
                    vertical_item_margin: Some(10.0),
                    horizontal_margin: Some(24.0),
                    ..Default::default()
                }),
                ..Default::default()
            };
            ConfigProvider::new(Theme::LIGHT).show_with(
                ui,
                ThemeMetrics::NORMAL,
                tokens,
                ComponentDefaults::default(),
                |ui| {
                    ConfigProvider::new(Theme::LIGHT).show_with(
                        ui,
                        ThemeMetrics::NORMAL,
                        ComponentTokens {
                            tabs: Some(TabsTokens {
                                ink_bar_color: Some(Color32::RED),
                                ..Default::default()
                            }),
                            ..Default::default()
                        },
                        ComponentDefaults::default(),
                        |ui| {
                            for (index, (kind, size, placement)) in
                                size_cases().into_iter().enumerate()
                            {
                                let first = format!("Overview {index}");
                                let second = format!("Activity {index}");
                                let items = [
                                    TabItem {
                                        closable: false,
                                        ..TabItem::new("overview", &first)
                                    },
                                    TabItem {
                                        closable: false,
                                        ..TabItem::new("activity", &second)
                                    },
                                ];
                                let cell_height = if placement == TabPlacement::Start {
                                    100.0
                                } else {
                                    125.0
                                };
                                let rect = egui::Rect::from_min_size(
                                    ui.next_widget_position(),
                                    vec2(ui.available_width(), cell_height),
                                );
                                ui.allocate_space(rect.size());
                                let mut cell = ui.new_child(
                                    egui::UiBuilder::new().id_salt(index).max_rect(rect),
                                );
                                tabs_with(
                                    &mut cell,
                                    &items,
                                    Some("overview"),
                                    TabsOptions {
                                        kind,
                                        size: Some(size),
                                        placement,
                                        ..Default::default()
                                    },
                                    TabBarExtras::default(),
                                    |ui, _| {
                                        typography(
                                            ui,
                                            TextKind::Body,
                                            format!("Panel content {index}"),
                                        )
                                    },
                                );
                            }
                        },
                    );
                },
            );
        });
    harness.run_steps(5);
    let buttons: Vec<_> = harness
        .get_all_by_role_and_label(Role::Button, "Add tab")
        .map(|node| node.rect())
        .collect();
    for (index, height) in [36.28, 40.28, 50.0, 36.28, 42.28, 64.28, 70.0]
        .into_iter()
        .enumerate()
    {
        let first = harness
            .get_by_role_and_label(Role::Tab, &format!("Overview {index}"))
            .rect();
        let second = harness
            .query_by_role_and_label(Role::Tab, &format!("Activity {index}"))
            .unwrap_or_else(|| panic!("missing second tab {index}, first: {first:?}"))
            .rect();
        assert!((first.height() - height).abs() <= 0.5, "{index}: {first:?}");
        let (gap, expected_gap) = match index {
            3 => (second.top() - first.bottom(), 10.0),
            0..=2 => (second.left() - first.right(), 24.0),
            _ => (second.left() - first.right(), 12.0),
        };
        assert!((gap - expected_gap).abs() <= 0.5, "{index}: {gap}");
        if index != 3 {
            let panel = harness
                .get_by_value(&format!("Panel content {index}"))
                .rect();
            assert!((panel.top() - first.bottom() - 24.0).abs() <= 0.5);
        }
        if index >= 4 {
            let add = buttons[index - 4];
            assert_eq!(add.width(), [40.0, 58.0, 64.0][index - 4]);
            assert!((add.height() - height).abs() <= 0.5);
        }
    }
    capture(&mut harness, "size-tokens");
}

/// Pair the token fixture's modes with their size tiers.
/// Example: its fourth row exercises a vertical middle line tab.
fn size_cases() -> [(TabKind, Size, TabPlacement); 7] {
    use TabKind::{EditableCard, Line};
    use TabPlacement::{Start, Top};
    [
        (Line, Size::Small, Top),
        (Line, Size::Middle, Top),
        (Line, Size::Large, Top),
        (Line, Size::Middle, Start),
        (EditableCard, Size::Small, Top),
        (EditableCard, Size::Middle, Top),
        (EditableCard, Size::Large, Top),
    ]
}

/// Check the per-edge margins against the three Ant Design placements.
/// Example: the Bottom bar keeps its own 16-point spacing above the strip.
#[test]
fn tabs_apply_directional_margins_to_the_strip_and_following_headings() {
    let mut harness = Harness::builder()
        .with_size([440.0, 480.0])
        .with_theme(egui::Theme::Light)
        .build_ui(|ui| {
            ui.painter()
                .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
            let tokens = ComponentTokens {
                tabs: Some(TabsTokens {
                    horizontal_bar_margin: Some(egui::epaint::MarginF32 {
                        top: 5.0,
                        bottom: 24.0,
                        left: 9.0,
                        right: 12.0,
                    }),
                    vertical_tab_margin: Some(egui::epaint::MarginF32 {
                        top: 10.0,
                        bottom: 4.0,
                        left: 8.0,
                        right: 14.0,
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            };
            ConfigProvider::new(Theme::LIGHT).show_with(
                ui,
                ThemeMetrics::NORMAL,
                tokens,
                ComponentDefaults::default(),
                |ui| {
                    for (index, placement) in
                        [TabPlacement::Top, TabPlacement::Bottom, TabPlacement::Start]
                            .into_iter()
                            .enumerate()
                    {
                        let top = 8.0 + index as f32 * 135.0;
                        let rect = Rect::from_min_size(egui::pos2(8.0, top), vec2(424.0, 175.0));
                        let mut cell =
                            ui.new_child(egui::UiBuilder::new().id_salt(index).max_rect(rect));
                        let labels = [
                            format!("First {index}"),
                            format!("Second {index}"),
                            format!("Third {index}"),
                        ];
                        let items = labels.each_ref().map(|label| TabItem::new(label, label));
                        tabs_with(
                            &mut cell,
                            &items,
                            Some(&labels[0]),
                            TabsOptions {
                                placement,
                                ..Default::default()
                            },
                            TabBarExtras::default(),
                            |ui, _| {
                                typography(ui, TextKind::Body, format!("Selected panel {index}"))
                            },
                        );
                    }
                },
            );
        });
    harness.run_steps(5);
    let tab = |label| harness.get_by_role_and_label(Role::Tab, label).rect();
    let panel = |label| harness.get_by_value(label).rect();
    let top = tab("First 0");
    let bottom = tab("First 1");
    assert_eq!((top.left(), top.top()), (17.0, 13.0));
    assert_eq!(panel("Selected panel 0").top() - top.bottom(), 24.0);
    assert_eq!(bottom.left(), 17.0);
    assert_eq!(bottom.top() - panel("Selected panel 1").bottom(), 16.0);
    let first = tab("First 2");
    let second = tab("Second 2");
    let third = tab("Third 2");
    assert_eq!(second.top() - first.bottom(), 10.0);
    assert_eq!(third.top() - second.bottom(), 14.0);
    assert_eq!(second.left() - first.left(), 8.0);
    assert_eq!(first.right() - second.right(), 14.0);
    let img = capture(&mut harness, "directional-margin");
    assert_ne!(img.get_pixel(419, top.bottom() as u32 - 1).0, [255; 4]);
    assert_eq!(img.get_pixel(422, top.bottom() as u32 - 1).0, [255; 4]);
}

/// Render and publish actual image output. Example: panel-fade-moving captures a partial fade.
fn capture<T>(harness: &mut Harness<'_, T>, name: &str) -> image::RgbaImage {
    let image = harness.render().expect("render tabs");
    if let Some(path) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let output = Path::new(&path).join("tabs");
        fs::create_dir_all(&output).expect("create tabs screenshot directory");
        image
            .save(output.join(format!("{name}.png")))
            .expect("save tabs screenshot");
    }
    image
}
