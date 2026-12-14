use std::{cell::Cell, env, fs, path::Path};

use egui::{Color32, Key, Rect, RectAlign, Role, Sense, Ui, WidgetInfo, vec2};
use egui_antd::{
    ComponentDefaults, ComponentTokens, ConfigProvider, IconStyle, OfficialIcon, PopupTrigger,
    PopupType, TabBarExtras, TabEvent, TabItem, TabKind, TabsMore, TabsOptions, TabsTokens,
    TextKind, Theme, ThemeMetrics, tabs_with, typography, with_popup_z_index,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

// The gallery module also holds demos this test does not drive.
#[allow(dead_code)]
#[path = "../gallery/demos/tabs_popup.rs"]
mod tabs_popup;

/// Exercise the gallery search example using the real native text editor and menu.
/// Example: Tab-28 is disabled while Tab-29 can be selected by keyboard.
#[test]
fn tabs_more_replaces_the_menu_with_a_searchable_popup() {
    let mut harness = Harness::builder()
        .with_size([392.0, 420.0])
        .with_theme(egui::Theme::Light)
        .build_ui(|ui| {
            ui.painter()
                .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
            tabs_popup::searchable_tabs(ui);
        });
    harness.get_by_label("More tabs").focus();
    harness.run_steps(3);
    harness.key_press(Key::ArrowDown);
    harness.run_steps(6);
    assert!(harness.get_by_label("Search tabs...").is_focused());
    assert!(!is_open(&harness));
    harness.get_by_label("Content of tab 1");
    harness.event(egui::Event::Text("nomatch".into()));
    harness.run_steps(5);
    harness.get_by_label("No matching tabs");
    capture(&mut harness, "more-popup-empty");
    harness.get_by_label("Clear tab search").click();
    harness.run_steps(5);
    harness.get_by_label("Search tabs...").click();
    harness.event(egui::Event::Text("Tab-28".into()));
    harness.run_steps(5);
    let disabled = harness.get_by_role_and_label(Role::MenuItem, "Tab-28");
    assert!(disabled.accesskit_node().is_disabled());
    disabled.click();
    harness.run_steps(3);
    harness.get_by_label("Content of tab 1");
    harness.get_by_label("Clear tab search").click();
    harness.run_steps(5);
    harness.get_by_label("Search tabs...").click();
    harness.event(egui::Event::Text("Tab-29".into()));
    harness.run_steps(5);
    capture(&mut harness, "more-popup-filtered");
    harness.key_press(Key::ArrowDown);
    harness.run_steps(4);
    assert!(
        harness
            .get_by_role_and_label(Role::MenuItem, "Tab-29")
            .is_focused()
    );
    harness.key_press(Key::Enter);
    harness.run_steps(6);
    harness.get_by_label("Content of tab 29");
    assert!(harness.query_by_label("Search tabs...").is_none());
    harness.get_by_label("More tabs").click();
    harness.run_steps(6);
    harness.key_press(Key::Escape);
    harness.run_steps(6);
    assert!(harness.query_by_label("Search tabs...").is_none());
    assert!(harness.get_by_label("More tabs").is_focused());
}

/// Verify that the closing transition paints a snapshot without keeping its rows interactive.
/// Example: Escape closes the list immediately while its pixels fade over 200 ms.
#[test]
fn tabs_more_fades_out_after_dismissing_its_controls() {
    let mut harness = Harness::builder()
        .with_size([328.0, 300.0])
        .with_theme(egui::Theme::Light)
        .with_step_dt(1.0 / 120.0)
        .build_ui_state(
            |ui, active| {
                example(
                    ui,
                    active,
                    TabsMore {
                        triggers: &[PopupTrigger::Click],
                        ..Default::default()
                    },
                )
            },
            "0",
        );
    harness.get_by_label("More tabs").click();
    harness.run_steps(32);
    let row = harness
        .get_by_role_and_label(Role::ListBoxOption, "Deployment history")
        .rect();
    let open = capture(&mut harness, "more-motion-open");
    harness.key_press(Key::Escape);
    harness.run_steps(18);
    assert!(!is_open(&harness));
    assert!(harness.get_by_label("More tabs").is_focused());
    let fading = capture(&mut harness, "more-motion-exit");
    harness.run_steps(18);
    let closed = capture(&mut harness, "more-motion-settled");
    let pixels = (row.top() as u32..row.bottom() as u32)
        .flat_map(|y| (row.left() as u32..row.right() as u32).map(move |x| (x, y)));
    let text_contrast = |image: &image::RgbaImage| {
        pixels
            .clone()
            .map(|(x, y)| 180_u8.saturating_sub(image.get_pixel(x, y)[0]) as u32)
            .sum::<u32>()
    };
    assert_eq!(text_contrast(&closed), 0);
    assert!(text_contrast(&fading) > 0);
    assert!(text_contrast(&fading) < text_contrast(&open));
}

/// Track the rendered panel bounds for an opening and closing popup in both directions.
/// Example: a menu above the trigger keeps its bottom edge as it shrinks vertically.
#[test]
fn tabs_more_scales_vertically_from_the_trigger_edge() {
    for (placement, name) in [
        (RectAlign::BOTTOM_END, "bottom"),
        (RectAlign::TOP_END, "top"),
    ] {
        let mut harness = Harness::builder()
            .with_size([328.0, 420.0])
            .with_theme(egui::Theme::Light)
            .with_step_dt(1.0 / 120.0)
            .build_ui_state(
                |ui, (active, placement)| {
                    ui.add_space(150.0);
                    example(
                        ui,
                        active,
                        TabsMore {
                            placement: *placement,
                            triggers: &[PopupTrigger::Click],
                            popup_render: Some(&|ui, _| {
                                let (_, rect) = ui.allocate_space(vec2(110.0, 125.0));
                                ui.painter()
                                    .rect_filled(rect, 0, Color32::from_rgb(20, 80, 235));
                            }),
                            ..Default::default()
                        },
                    );
                },
                ("0", placement),
            );
        harness.get_by_label("More tabs").click();
        harness.run_steps(5);
        let entering = color_bounds(&capture(&mut harness, &format!("more-scale-{name}-enter")));
        harness.run_steps(28);
        let settled = color_bounds(&capture(&mut harness, &format!("more-scale-{name}-open")));
        harness.key_press(Key::Escape);
        harness.run_steps(17);
        let leaving = color_bounds(&capture(&mut harness, &format!("more-scale-{name}-exit")));
        for moving in [entering, leaving] {
            assert_eq!(moving.x_range(), settled.x_range());
            assert!(moving.height() > settled.height() * 0.8);
            assert!(
                moving.height() < settled.height() - 2.0,
                "{name}: {moving:?} {settled:?}"
            );
            let anchored_edge = |rect: Rect| {
                if name == "top" {
                    rect.bottom()
                } else {
                    rect.top()
                }
            };
            assert!((anchored_edge(moving) - anchored_edge(settled)).abs() <= 1.0);
        }
    }
}

/// Check the drawing and pointer target of two overlapping Tabs menus.
/// Example: an instance override raises the earlier menu over the later menu.
#[test]
fn tabs_more_z_index_orders_paint_and_pointer_hits() {
    let mut harness = Harness::builder()
        .with_size([328.0, 240.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_step_dt(1.0 / 120.0)
        .build_ui_state(
            |ui, (phase, picked, open)| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                let metrics = ThemeMetrics {
                    motion: *phase == 2,
                    ..ThemeMetrics::NORMAL
                };
                let bounds = ui.available_rect_before_wrap();
                for (index, name, color) in [
                    (0, "Front tab menu", Color32::from_rgb(32, 110, 186)),
                    (1, "Back tab menu", Color32::from_rgb(201, 64, 85)),
                ] {
                    let mut cell =
                        ui.new_child(egui::UiBuilder::new().id_salt(index).max_rect(bounds));
                    let tokens = ComponentTokens {
                        tabs: Some(TabsTokens {
                            z_index_popup: (*phase >= 1).then_some([2100, 2000][index]),
                            ..Default::default()
                        }),
                        ..Default::default()
                    };
                    ConfigProvider::new(Theme::LIGHT).show_with(
                        &mut cell,
                        metrics,
                        tokens,
                        ComponentDefaults::default(),
                        |ui| {
                            let ctx = ui.ctx().clone();
                            let picked = &*picked;
                            let mut show = || {
                                example(
                                    ui,
                                    &mut "0",
                                    TabsMore {
                                        open: Some(open[index]),
                                        placement: RectAlign::BOTTOM_END,
                                        popup_render: Some(&|ui, _| {
                                            let (rect, response) = ui.allocate_exact_size(
                                                vec2(140.0, 98.0),
                                                Sense::click(),
                                            );
                                            response.widget_info(|| {
                                                WidgetInfo::labeled(Role::Button, true, name)
                                            });
                                            ui.painter().rect_filled(rect, 0, color);
                                            if response.clicked() {
                                                picked.set(Some(index));
                                            }
                                        }),
                                        ..Default::default()
                                    },
                                );
                            };
                            if *phase == 2 && index == 1 {
                                with_popup_z_index(&ctx, PopupType::Tabs, 2200, show);
                            } else {
                                show();
                            }
                        },
                    );
                }
            },
            (0, Cell::new(None), [true, true]),
        );
    harness.run_steps(6);
    for (phase, index, rgb) in [
        (0, 1, [201, 64, 85, 255]),
        (1, 0, [32, 110, 186, 255]),
        (2, 1, [201, 64, 85, 255]),
    ] {
        *harness.state_mut() = (phase, Cell::new(None), [true, true]);
        harness.run_steps(5);
        let name = if index == 0 {
            "Front tab menu"
        } else {
            "Back tab menu"
        };
        let center = harness.get_by_label(name).rect().center();
        let image = capture(&mut harness, &format!("more-z-index-{phase}"));
        assert_eq!(image.get_pixel(center.x as u32, center.y as u32).0, rgb);
        harness.get_by_label(name).click();
        harness.run_steps(3);
        assert_eq!(harness.state().1.get(), Some(index));
    }
    let center = harness.get_by_label("Back tab menu").rect().center();
    harness.state_mut().2[1] = false;
    harness.run_steps(17);
    assert!(harness.query_by_label("Back tab menu").is_none());
    let fading = capture(&mut harness, "more-z-index-exit");
    let overlap = fading.get_pixel(center.x as u32, center.y as u32).0;
    assert!(
        overlap[0] > overlap[2] && overlap != [201, 64, 85, 255],
        "departing popup must stay above the first one, got {overlap:?}"
    );
    harness.run_steps(15);
    let settled = capture(&mut harness, "more-z-index-exit-settled");
    assert_eq!(
        settled.get_pixel(center.x as u32, center.y as u32).0,
        [32, 110, 186, 255]
    );
}

/// Bound the blue popup content in a real screenshot, including during a fade.
fn color_bounds(image: &image::RgbaImage) -> Rect {
    image
        .enumerate_pixels()
        .filter(|(_, _, pixel)| u16::from(pixel[2]) > u16::from(pixel[0]) + 70 && pixel[1] < 190)
        .filter(|(x, _, _)| (220..270).contains(x))
        .fold(Rect::NOTHING, |bounds, (x, y, _)| {
            bounds.union(Rect::from_pos(egui::pos2(x as f32, y as f32)))
        })
}

/// Verify timed hover, disabled options and both dismissal paths.
/// Example: moving over a disabled option keeps Summary active.
#[test]
fn tabs_more_defaults_to_delayed_hover_and_ignores_disabled_tabs() {
    let mut harness = Harness::builder()
        .with_size([328.0, 300.0])
        .with_theme(egui::Theme::Light)
        .with_step_dt(1.0 / 120.0)
        .build_ui_state(|ui, active| example(ui, active, TabsMore::default()), "0");
    let trigger = harness.get_by_role_and_label(Role::Button, "More tabs");
    trigger.hover();
    harness.run_steps(6);
    assert!(!is_open(&harness));
    harness.run_steps(20);
    assert!(is_open(&harness));
    let disabled = harness.get_by_role_and_label(Role::ListBoxOption, "Disabled reports");
    assert_eq!(disabled.rect().height(), 30.0);
    assert!(disabled.accesskit_node().is_disabled());
    disabled.click();
    harness.run_steps(20);
    assert_eq!(*harness.state(), "0");
    assert!(is_open(&harness));
    capture(&mut harness, "more-hover-disabled");

    harness.remove_cursor();
    harness.run_steps(6);
    assert!(is_open(&harness));
    harness.run_steps(20);
    assert!(!is_open(&harness));
    let trigger = harness.get_by_label("More tabs");
    trigger.focus();
    harness.run_steps(3);
    harness.key_press(Key::ArrowDown);
    harness.run_steps(5);
    assert!(
        harness
            .get_by_role_and_label(Role::ListBoxOption, "Archived workspaces")
            .is_focused()
    );
    harness.key_press(Key::Escape);
    harness.run_steps(5);
    assert!(!is_open(&harness));
    assert!(harness.get_by_label("More tabs").is_focused());
}

/// Compare actual WGPU output for a supplied icon and use each mouse trigger.
/// Example: on a context menu configuration only the secondary click opens it.
#[test]
fn tabs_more_honors_click_context_menu_and_icon() {
    let mut harness = Harness::builder()
        .with_size([328.0, 300.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (active, context)| {
                let triggers = if *context {
                    &[PopupTrigger::ContextMenu]
                } else {
                    &[PopupTrigger::Click]
                };
                example(
                    ui,
                    active,
                    TabsMore {
                        icon: context
                            .then(|| OfficialIcon::find("down", IconStyle::Outlined).unwrap()),
                        triggers,
                        align_point: *context,
                        ..Default::default()
                    },
                );
            },
            ("0", false),
        );
    harness.run_steps(5);
    let trigger = harness.get_by_label("More tabs").rect();
    let ellipsis = capture(&mut harness, "more-click-closed");
    harness.get_by_label("More tabs").hover();
    harness.run_steps(20);
    assert!(!is_open(&harness));
    harness.get_by_label("More tabs").click_secondary();
    harness.run_steps(5);
    assert!(!is_open(&harness));
    harness.get_by_label("More tabs").click();
    harness.run_steps(5);
    assert!(is_open(&harness));
    capture(&mut harness, "more-click");
    harness.get_by_label("More tabs").click();
    harness.run_steps(5);
    assert!(!is_open(&harness));

    harness.remove_cursor();
    harness.state_mut().1 = true;
    harness.run_steps(5);
    let custom = capture(&mut harness, "more-custom-icon");
    let crop = Rect::from_center_size(trigger.center(), egui::vec2(14.0, 14.0));
    let differences = (crop.top() as u32..crop.bottom() as u32)
        .flat_map(|y| (crop.left() as u32..crop.right() as u32).map(move |x| (x, y)))
        .filter(|&(x, y)| ellipsis.get_pixel(x, y) != custom.get_pixel(x, y))
        .count();
    assert!(
        differences >= 12,
        "custom icon must change the rendered button"
    );
    harness.get_by_label("More tabs").click();
    harness.run_steps(5);
    assert!(!is_open(&harness));
    harness.get_by_label("More tabs").click_secondary();
    harness.run_steps(5);
    assert!(is_open(&harness));
    capture(&mut harness, "more-context-menu");
    harness
        .get_by_role_and_label(Role::ListBoxOption, "Deployment history")
        .click();
    harness.run_steps(5);
    assert_eq!(harness.state().0, "4");
    assert!(!is_open(&harness));
}

/// Verify caller-owned visibility and event payloads.
/// Example: a rejected open request leaves the menu closed.
#[test]
fn tabs_more_reports_visibility_requests_to_controller() {
    let requested = Cell::new(None);
    let mut harness = Harness::builder().with_size([328.0, 300.0]).build_ui_state(
        |ui, (active, open)| {
            example(
                ui,
                active,
                TabsMore {
                    triggers: &[PopupTrigger::Click],
                    open: Some(*open),
                    on_open_change: Some(&|next| requested.set(Some(next))),
                    ..Default::default()
                },
            );
        },
        ("0", false),
    );
    harness.get_by_label("More tabs").click();
    harness.run_steps(5);
    assert_eq!(requested.get(), Some(true));
    assert!(!is_open(&harness));
    harness.state_mut().1 = true;
    harness.run_steps(5);
    assert!(is_open(&harness));
    harness.key_press(Key::Escape);
    harness.run_steps(5);
    assert_eq!(requested.get(), Some(false));
    assert!(is_open(&harness));
    harness.state_mut().1 = false;
    harness.run_steps(5);
    assert!(!is_open(&harness));
}

/// Verify independent removal of a clipped editable card.
/// Example: closing Deployment history leaves Summary selected and the dropdown visible.
#[test]
fn tabs_more_removes_hidden_editable_items_without_selecting() {
    let mut harness = Harness::builder()
        .with_size([328.0, 300.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (active, removed)| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                let mut items = vec![
                    TabItem::new("summary", "Summary"),
                    TabItem::new("activity", "Workspace activity"),
                    TabItem {
                        disabled: true,
                        ..TabItem::new("disabled", "Disabled reports")
                    },
                    TabItem {
                        closable: false,
                        ..TabItem::new("archived", "Archived workspaces")
                    },
                    TabItem::new("deployment", "Deployment history"),
                    TabItem::new("settings", "Settings"),
                ];
                items.retain(|item| Some(item.key) != *removed);
                let (_, event) = tabs_with(
                    ui,
                    &items,
                    Some(active),
                    TabsOptions {
                        kind: TabKind::EditableCard,
                        hide_add: true,
                        more: TabsMore {
                            triggers: &[PopupTrigger::Click],
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                    TabBarExtras::default(),
                    |ui, key| typography(ui, TextKind::Body, format!("Panel: {key}")),
                );
                match event {
                    Some(TabEvent::Select(key)) => *active = key,
                    Some(TabEvent::Remove(key)) => *removed = Some(key),
                    _ => return,
                }
                ui.ctx().request_repaint();
            },
            ("summary", None),
        );
    harness.get_by_label("More tabs").click();
    harness.run_steps(6);
    assert!(is_open(&harness));
    assert!(harness.query_by_label("Close Disabled reports").is_none());
    assert!(
        harness
            .query_by_label("Close Archived workspaces")
            .is_none()
    );
    capture(&mut harness, "more-editable");
    harness
        .get_by_role_and_label(Role::Button, "Close Deployment history")
        .click();
    harness.run_steps(6);
    assert_eq!(*harness.state(), ("summary", Some("deployment")));
    assert!(is_open(&harness));
    assert!(
        harness
            .query_by_role_and_label(Role::ListBoxOption, "Deployment history")
            .is_none()
    );
    capture(&mut harness, "more-editable-removed");
}

/// Show the six-label Ant fixture in a narrow layout. Example: Summary fits before the more button.
fn example(ui: &mut Ui, active: &mut &'static str, more: TabsMore<'_>) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
    let items = [
        TabItem::new("0", "Summary"),
        TabItem::new("1", "Workspace activity"),
        TabItem {
            disabled: true,
            ..TabItem::new("2", "Disabled reports")
        },
        TabItem::new("3", "Archived workspaces"),
        TabItem::new("4", "Deployment history"),
        TabItem::new("5", "Settings"),
    ];
    let (_, event) = tabs_with(
        ui,
        &items,
        Some(active),
        TabsOptions {
            more,
            ..Default::default()
        },
        TabBarExtras::default(),
        |ui, key| {
            let label = items.iter().find(|item| item.key == key).unwrap().label;
            typography(ui, TextKind::Body, format!("Panel: {label}"));
        },
    );
    if let Some(TabEvent::Select(key)) = event {
        *active = key;
        ui.ctx().request_repaint();
    }
}

/// Detect the exposed list. Example: a closed menu returns false.
fn is_open<T>(harness: &Harness<'_, T>) -> bool {
    harness
        .query_by_role_and_label(Role::ListBox, "Hidden tabs")
        .is_some()
}

/// Render and publish a real screenshot when configured. Example: more-hover creates a PNG under tabs.
fn capture<T>(harness: &mut Harness<'_, T>, name: &str) -> image::RgbaImage {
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
