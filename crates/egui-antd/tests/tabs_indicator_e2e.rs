use std::{env, fs, path::Path};

use egui::{Color32, PointerButton, Role, Ui};
use egui_antd::{
    ComponentDefaults, ComponentTokens, ConfigProvider, TabBarExtras, TabEvent, TabItem, TabKind,
    TabPlacement, TabsIndicator, TabsIndicatorSize, TabsOptions, TabsTokens, TextKind, Theme,
    ThemeMetrics, tabs_with, typography,
};
use egui_kittest::{Harness, kittest::Queryable};

/// Verify that a 4-point indicator paints four pixels inward from the content edge.
#[test]
fn tab_indicator_respects_semantic_thickness() {
    let mut harness = Harness::builder()
        .with_size([520.0, 220.0])
        .with_theme(egui::Theme::Light)
        .build_ui(|ui| {
            paint_white(ui);
            let tabs = [TabItem::new("one", "Tab 1"), TabItem::new("two", "Tab 2")];
            for thickness in [2.0, 4.0] {
                tabs_with(
                    ui,
                    &tabs,
                    Some("one"),
                    TabsOptions {
                        heading_weight: Some(700.0),
                        indicator_thickness: Some(thickness),
                        ..Default::default()
                    },
                    TabBarExtras::default(),
                    |_, _| (),
                );
            }
        });
    harness.run_steps(4);
    let headings: Vec<_> = harness
        .get_all_by_role_and_label(Role::Tab, "Tab 1")
        .map(|node| node.rect())
        .collect();
    assert_eq!(headings.len(), 2);
    let frame = capture(&mut harness, "semantic-thickness");
    for (rect, thickness) in headings.into_iter().zip([2, 4]) {
        let x = rect.center().x.floor() as u32;
        let bottom = rect.bottom().round() as u32;
        let indicator = Theme::LIGHT.primary.normal.to_array();
        for y in bottom - thickness..bottom {
            assert_eq!(frame.get_pixel(x, y).0, indicator, "row {y}");
        }
        assert_ne!(frame.get_pixel(x, bottom - thickness - 1).0, indicator);
    }
}

/// Check heading colors and nested overrides on a rendered line and card strip.
/// Example: a child card fill preserves the surrounding text and indicator colors.
#[test]
fn tabs_use_scoped_heading_ink_and_card_colors() {
    const ITEM: Color32 = Color32::from_rgb(8, 99, 69);
    const SELECTED: Color32 = Color32::from_rgb(36, 58, 136);
    const HOVER: Color32 = Color32::from_rgb(180, 57, 5);
    const ACTIVE: Color32 = Color32::from_rgb(116, 23, 96);
    const INK: Color32 = Color32::from_rgb(114, 46, 209);
    const CARD: Color32 = Color32::from_rgb(232, 246, 238);
    let mut harness = Harness::builder()
        .with_size([520.0, 220.0])
        .with_theme(egui::Theme::Light)
        .build_ui(|ui| {
            paint_white(ui);
            let provider = ConfigProvider::new(Theme::LIGHT);
            provider.show_with(
                ui,
                ThemeMetrics::NORMAL,
                ComponentTokens {
                    tabs: Some(TabsTokens {
                        ink_bar_color: Some(INK),
                        item_color: Some(ITEM),
                        item_active_color: Some(ACTIVE),
                        item_hover_color: Some(HOVER),
                        item_selected_color: Some(SELECTED),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                ComponentDefaults::default(),
                |ui| {
                    let items = [
                        TabItem::new("overview", "Overview"),
                        TabItem::new("reports", "Reports"),
                    ];
                    tabs_with(
                        ui,
                        &items,
                        Some("overview"),
                        TabsOptions::default(),
                        TabBarExtras::default(),
                        |_, _| (),
                    );
                    ui.add_space(12.0);
                    provider.show_with(
                        ui,
                        ThemeMetrics::NORMAL,
                        ComponentTokens {
                            tabs: Some(TabsTokens {
                                card_bg: Some(CARD),
                                ..Default::default()
                            }),
                            ..Default::default()
                        },
                        ComponentDefaults::default(),
                        |ui| {
                            let cards = [
                                TabItem::new("overview", "Card overview"),
                                TabItem::new("reports", "Card reports"),
                            ];
                            tabs_with(
                                ui,
                                &cards,
                                Some("overview"),
                                TabsOptions {
                                    kind: TabKind::Card,
                                    ..Default::default()
                                },
                                TabBarExtras::default(),
                                |_, _| (),
                            );
                        },
                    );
                },
            );
        });
    let selected = harness.get_by_role_and_label(Role::Tab, "Overview").rect();
    let other = harness.get_by_role_and_label(Role::Tab, "Reports").rect();
    let card = harness
        .get_by_role_and_label(Role::Tab, "Card reports")
        .rect();
    let normal = capture(&mut harness, "component-colors");
    assert!(contains_color(&normal, selected, SELECTED));
    assert!(contains_color(&normal, selected, INK));
    assert!(contains_color(&normal, other, ITEM));
    assert!(contains_color(&normal, card, CARD));
    assert!(contains_color(&normal, card, ITEM));
    harness.hover_at(other.center());
    harness.run_steps(2);
    assert!(contains_color(
        &capture(&mut harness, "component-colors-hover"),
        other,
        HOVER
    ));
    harness.event(egui::Event::PointerButton {
        pos: other.center(),
        button: PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
    assert!(contains_color(
        &capture(&mut harness, "component-colors-active"),
        other,
        ACTIVE
    ));
}

/// Find a color inside a specific heading. Example: the indicator shares the selected tab rectangle.
fn contains_color(image: &image::RgbaImage, rect: egui::Rect, color: Color32) -> bool {
    let expected = color.to_array();
    (rect.top() as u32..rect.bottom() as u32).any(|y| {
        (rect.left() as u32..rect.right() as u32).any(|x| {
            let pixel = image.get_pixel(x, y).0;
            pixel
                .iter()
                .zip(expected)
                .all(|(actual, expected)| actual.abs_diff(expected) < 8)
        })
    })
}

/// Check length, alignment and motion on the normal selected-key entry point.
#[test]
fn tab_indicator_animates_to_aligned_custom_range() {
    let mut harness = Harness::builder()
        .with_size([520.0, 220.0])
        .with_theme(egui::Theme::Light)
        .with_step_dt(1.0 / 120.0)
        .build_ui_state(
            |ui, state| {
                paint_white(ui);
                let [active, selected] = state;
                let options = [egui::Align::Min, egui::Align::Center, egui::Align::Max];
                let _ = egui_antd::segmented(ui, &["start", "center", "end"], selected);
                let items = [
                    TabItem::new("summary", "Summary"),
                    TabItem::new("activity", "Workspace activity"),
                ];
                let (_, event) = tabs_with(
                    ui,
                    &items,
                    Some(items[*active].key),
                    TabsOptions {
                        indicator: TabsIndicator {
                            size: TabsIndicatorSize::Transform(|length| length - 20.0),
                            align: options[*selected],
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                    TabBarExtras::default(),
                    |ui, _| typography(ui, TextKind::Body, "Tab content"),
                );
                if let Some(TabEvent::Select("activity")) = event {
                    *active = 1;
                    ui.ctx().request_repaint();
                }
            },
            [0_usize, 1],
        );
    harness.run_steps(6);
    let first = harness.get_by_role_and_label(Role::Tab, "Summary").rect();
    let second = harness
        .get_by_role_and_label(Role::Tab, "Workspace activity")
        .rect();
    let y = (first.bottom() - 1.0) as u32;
    let initial = ink_range(&capture(&mut harness, "indicator-center"), y, false);
    assert!((initial.0 as f32 - first.left() - 10.0).abs() <= 1.0);
    assert!((initial.1 as f32 - first.right() + 10.0).abs() <= 1.0);
    harness
        .get_by_role_and_label(Role::Tab, "Workspace activity")
        .click();
    harness.run_steps(10);
    let moving = ink_range(&capture(&mut harness, "indicator-sliding"), y, false);
    assert!(moving.0 > initial.0 && moving.0 < second.left() as u32);
    harness.run_steps(40);
    let settled = ink_range(&capture(&mut harness, "indicator-selected"), y, false);
    assert!((settled.0 as f32 - second.left() - 10.0).abs() <= 1.0);
    assert!(settled.1 - settled.0 > initial.1 - initial.0);
    harness.state_mut()[1] = 2;
    harness.run_steps(40);
    let end = ink_range(&capture(&mut harness, "indicator-end"), y, false);
    assert!((end.1 as f32 - second.right()).abs() <= 1.0);
    harness.state_mut()[1] = 0;
    harness.run_steps(40);
    let start = ink_range(&capture(&mut harness, "indicator-start"), y, false);
    assert!((start.0 as f32 - second.left()).abs() <= 1.0);
}

/// Check the indicator's orthogonal edge. Example: a 12-point end-aligned vertical indicator ends at the row boundary.
#[test]
fn tab_indicator_aligns_on_vertical_strip() {
    let mut harness = Harness::builder()
        .with_size([520.0, 220.0])
        .with_theme(egui::Theme::Light)
        .build_ui(|ui| {
            paint_white(ui);
            let items = [
                TabItem::new("summary", "Summary"),
                TabItem::new("activity", "Workspace activity"),
            ];
            tabs_with(
                ui,
                &items,
                Some("summary"),
                TabsOptions {
                    placement: TabPlacement::Start,
                    indicator: TabsIndicator {
                        size: TabsIndicatorSize::Points(12.0),
                        align: egui::Align::Max,
                        animated: false,
                    },
                    ..Default::default()
                },
                TabBarExtras::default(),
                |ui, _| typography(ui, TextKind::Body, "Tab content"),
            );
        });
    harness.run_steps(6);
    let tab = harness.get_by_role_and_label(Role::Tab, "Summary").rect();
    let image = capture(&mut harness, "indicator-vertical");
    let range = ink_range(&image, (tab.right() - 1.0) as u32, true);
    assert!((range.0 as f32 - tab.bottom() + 12.0).abs() <= 1.0);
    assert!((range.1 as f32 - tab.bottom()).abs() <= 1.0);
}

/// Paint the plain screenshot surface behind the Tabs. Example: transparent panels appear white.
fn paint_white(ui: &Ui) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
}

/// Find the primary indicator's extent along one axis. Example: a run of blue at x=10 through 21 yields (10, 22).
fn ink_range(image: &image::RgbaImage, cross: u32, vertical: bool) -> (u32, u32) {
    let length = if vertical {
        image.height()
    } else {
        image.width()
    };
    let blue = |position| {
        let point = if vertical {
            (cross, position)
        } else {
            (position, cross)
        };
        image.get_pixel(point.0, point.1).0 == [22, 119, 255, 255]
    };
    let start = (0..length)
        .find(|&position| blue(position))
        .expect("selected indicator");
    let end = (start..length)
        .find(|&position| !blue(position))
        .unwrap_or(length);
    (start, end)
}

/// Capture real renderer output. Example: indicator-start creates a PNG under tabs.
fn capture<State>(harness: &mut Harness<'_, State>, name: &str) -> image::RgbaImage {
    let image = harness.render().expect("tabs screenshot");
    if let Some(path) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = Path::new(&path).join("tabs");
        fs::create_dir_all(&directory).expect("create tabs screenshot directory");
        image
            .save(directory.join(format!("{name}.png")))
            .expect("save tabs screenshot");
    }
    image
}
