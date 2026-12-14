#![cfg(feature = "gallery")]

use egui_antd::gallery as support;

use std::{env, fs, path::PathBuf};

use egui::{Align, Color32, Key, Rect, Response, Role, Ui, WidgetInfo, vec2};
use egui_antd::{
    AvatarItem, AvatarOptions, AvatarShape, AvatarSize, BadgeContent, BadgeOptions, Button,
    CardOptions, CascaderValue, DividerOptions, EmptyIllustration, IconColors, IconStyle,
    OfficialIcon, SelectMode, Size, StatisticOptions, StatisticPresentation, TextKind,
    TreeSelectValue, avatar_with, badge_on, badge_with, card_with, divider_with, empty_with,
    select_with, statistic_with, switch, typography, typography_link,
};
use egui_kittest::{Harness, HarnessBuilder, kittest::Queryable};

/// Exercise a stand-alone badge that retains the configured zero while other counts leave.
#[test]
fn badge_no_wrapper() {
    let mut app = viewport().build_ui_state(
        |ui, visible| {
            surface(ui, |ui| {
                ui.horizontal(|ui| {
                    let toggle = switch(ui, "", visible);
                    name(&toggle, ui, Role::Switch, "Show badge counts");
                    badge_with(
                        ui,
                        "",
                        BadgeContent::Count(if *visible { 11 } else { 0 }),
                        BadgeOptions {
                            show_zero: true,
                            color: Some(rgb(0xfaad14)),
                            ..Default::default()
                        },
                    );
                    badge_with(
                        ui,
                        "",
                        BadgeContent::Count(if *visible { 25 } else { 0 }),
                        BadgeOptions::default(),
                    );
                    if *visible {
                        badge_with(
                            ui,
                            "",
                            BadgeContent::Icon(icon("clock-circle")),
                            BadgeOptions {
                                color: Some(rgb(0xf5222d)),
                                ..Default::default()
                            },
                        );
                    }
                    badge_with(
                        ui,
                        "",
                        BadgeContent::Count(if *visible { 109 } else { 0 }),
                        BadgeOptions {
                            color: Some(rgb(0x52c41a)),
                            ..Default::default()
                        },
                    );
                });
            });
        },
        true,
    );
    app.run_steps(3);
    for count in ["11", "25", "99+"] {
        app.get_by_value(count);
    }
    capture(&mut app, "badge", "no-wrapper");
    app.get_by_label("Show badge counts").click();
    app.run_steps(23);
    assert!(!app.state());
    app.get_by_value("0");
    for count in ["11", "25", "99+"] {
        assert!(app.query_by_value(count).is_none());
    }
    app.remove_cursor();
    app.run_steps(5);
    capture(&mut app, "badge", "no-wrapper-hidden");
    app.get_by_label("Show badge counts").click();
    app.run_steps(23);
    app.get_by_value("25");
}

/// Show the exact overflow cutoffs and the two indicator heights anchored to their avatars.
#[test]
fn badge_overflow_and_size() {
    for (example, gap, entries) in [
        (
            "overflow",
            24.0,
            &[
                (99, 99, Size::Middle, "99"),
                (100, 99, Size::Middle, "99+"),
                (99, 10, Size::Middle, "10+"),
                (1000, 999, Size::Middle, "999+"),
            ][..],
        ),
        (
            "size",
            16.0,
            &[(5, 99, Size::Middle, "5"), (5, 99, Size::Small, "5")][..],
        ),
    ] {
        let mut app = viewport().build_ui(move |ui| {
            surface(ui, |ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.horizontal(|ui| {
                    for &(count, max, size, _) in entries {
                        let avatar =
                            avatar_with(ui, AvatarItem::default(), avatar_options(Size::Large));
                        let indicator = badge_on(
                            ui,
                            &avatar,
                            BadgeContent::Count(count),
                            BadgeOptions {
                                overflow_count: max,
                                size,
                                ..Default::default()
                            },
                        )
                        .expect("visible count");
                        assert_eq!(indicator.rect.center(), avatar.rect.right_top());
                        assert_eq!(
                            indicator.rect.height(),
                            if size == Size::Small { 14.0 } else { 20.0 }
                        );
                    }
                });
            });
        });
        app.run_steps(3);
        for &(_, _, _, count) in entries {
            assert_eq!(
                app.query_all_by_value(count).count(),
                entries.iter().filter(|entry| entry.3 == count).count()
            );
        }
        capture(&mut app, "badge", example);
    }
}

/// Check linked notification dots and exercise the link target with the keyboard.
#[test]
fn badge_dot() {
    let mut app = viewport().build_ui(|ui| {
        surface(ui, |ui| {
            ui.horizontal(|ui| {
                let bell = icon("notification").show(ui, 16.0);
                let link = typography_link(ui, "Link something", "https://ant.design/#", false);
                for anchor in [bell, link] {
                    let dot = badge_on(ui, &anchor, BadgeContent::Dot, BadgeOptions::default())
                        .expect("visible dot");
                    assert_eq!(dot.rect.size(), vec2(6.0, 6.0));
                    assert_eq!(dot.rect.center(), anchor.rect.right_top());
                }
            });
        });
    });
    app.run_steps(3);
    let shot = capture(&mut app, "badge", "dot");
    assert!(shot.pixels().any(|pixel| pixel.0 == [255, 77, 79, 255]));
    app.get_by_role_and_label(Role::Link, "Link something")
        .focus();
    app.run_steps(2);
    app.key_down(Key::Enter);
    app.step();
    assert!(app.output().platform_output.commands.iter().any(|command| {
        matches!(command, egui::OutputCommand::OpenUrl(url) if url.url.ends_with("/#"))
    }));
}

/// Give the full Avatar link a click target and verify its indicator changes color on hover.
#[test]
fn badge_link() {
    let mut app = viewport().build_ui_state(
        |ui, activations| {
            surface(ui, |ui| {
                let avatar = avatar_with(ui, AvatarItem::default(), avatar_options(Size::Large));
                let link = ui.interact(avatar.rect, avatar.id.with("link"), egui::Sense::click());
                link.widget_info(|| WidgetInfo::labeled(Role::Link, true, "Open notifications"));
                badge_on(
                    ui,
                    &link,
                    BadgeContent::Count(5),
                    BadgeOptions {
                        link_hover_color: Some(rgb(0xff7875)),
                        ..Default::default()
                    },
                );
                if link.clicked() {
                    *activations += 1;
                }
            });
        },
        0,
    );
    app.run_steps(3);
    capture(&mut app, "badge", "link");
    app.get_by_role_and_label(Role::Link, "Open notifications")
        .hover();
    app.run_steps(24);
    let hover = capture(&mut app, "badge", "link-hover");
    assert!(hover.pixels().any(|pixel| pixel.0 == [255, 120, 117, 255]));
    app.get_by_role_and_label(Role::Link, "Open notifications")
        .click();
    app.run_steps(3);
    assert_eq!(*app.state(), 1);
}

/// Verify the example's live user cycle and compare the actual glyph width after changing the gap.
#[test]
fn avatar_dynamic() {
    let mut app = viewport().build_ui_state(
        |ui, (user, gap): &mut (usize, usize)| {
            surface(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.horizontal(|ui| {
                    let (label, color) = [
                        ("U", 0xf56a00),
                        ("Lucy", 0x7265e6),
                        ("Tom", 0xffbf00),
                        ("Edward", 0x00a2ae),
                    ][*user];
                    avatar_with(
                        ui,
                        AvatarItem {
                            label,
                            background: Some(rgb(color)),
                            ..Default::default()
                        },
                        AvatarOptions {
                            size: AvatarSize::Standard(Size::Large),
                            gap: (4 - *gap) as f32,
                            ..Default::default()
                        },
                    );
                    if ui
                        .add(Button::new("ChangeUser").size(Size::Small))
                        .clicked()
                    {
                        *user = (*user + 1) % 4;
                    }
                    if ui.add(Button::new("changeGap").size(Size::Small)).clicked() {
                        *gap = (*gap + 1) % 4;
                    }
                });
            });
        },
        (0, 0),
    );
    app.run_steps(3);
    capture(&mut app, "avatar", "dynamic");
    for label in ["Lucy", "Tom", "Edward"] {
        app.get_by_label("ChangeUser").click();
        app.run_steps(3);
        app.get_by_role_and_label(Role::Image, label);
    }
    let before = text_rect(&app, "Edward").width();
    app.get_by_label("changeGap").click();
    app.run_steps(3);
    assert!(text_rect(&app, "Edward").width() > before);
    app.remove_cursor();
    app.run_steps(5);
    capture(&mut app, "avatar", "dynamic-long");
    app.get_by_label("ChangeUser").click();
    app.run_steps(3);
    app.get_by_role_and_label(Role::Image, "U");
}

/// Check the 32-point square avatars with their count and dot anchored in the same position.
#[test]
fn avatar_badge() {
    let mut app = viewport().build_ui(|ui| {
        surface(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 24.0;
            ui.horizontal(|ui| {
                for (label, indicator) in [
                    ("Unread avatar", BadgeContent::Count(1)),
                    ("Online avatar", BadgeContent::Dot),
                ] {
                    let avatar = avatar_with(
                        ui,
                        AvatarItem {
                            label,
                            icon: Some(icon("user")),
                            ..Default::default()
                        },
                        avatar_options(Size::Middle),
                    );
                    assert_eq!(avatar.rect.size(), vec2(32.0, 32.0));
                    let marker = badge_on(ui, &avatar, indicator, BadgeOptions::default()).unwrap();
                    assert_eq!(marker.rect.center(), avatar.rect.right_top());
                }
            });
        });
    });
    app.run_steps(3);
    app.get_by_value("1");
    let shot = capture(&mut app, "avatar", "badge");
    assert!(shot.pixels().any(|pixel| pixel.0 == [255, 77, 79, 255]));
}

/// Render the illustration-only Empty and verify no description text is laid out.
#[test]
fn empty_description() {
    let mut app = viewport().build_ui(|ui| {
        surface(ui, |ui| {
            empty_with(
                ui,
                None,
                EmptyIllustration::Default,
                |_, _| {},
                None::<fn(&mut Ui)>,
            );
        });
    });
    app.run_steps(3);
    assert!(app.query_by_label("No data").is_none());
    let shot = capture(&mut app, "empty", "description");
    assert!(shot.get_pixel(380, 110).0 != [255, 255, 255, 255]);
    assert_eq!(shot.get_pixel(380, 128).0, [255, 255, 255, 255]);
}

/// Read the official divider examples in the same order and verify size and title placement.
#[test]
fn divider_size_and_plain() {
    for plain in [false, true] {
        let mut app = viewport().build_ui(move |ui| {
            surface(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(12.0);
                let text = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed nonne merninisti licere mihi ista probare, quae sunt a te dicta? Refert tamen, quo modo.";
                typography(ui, TextKind::Body, text);
                for (size, placement, label) in [
                    (Size::Small, Align::Center, "Text"),
                    (Size::Middle, Align::Min, "Left Text"),
                    (Size::Large, Align::Max, "Right Text"),
                ] {
                    let rule = divider_with(
                        ui,
                        DividerOptions {
                            size: if plain { Size::Large } else { size },
                            placement,
                            title: plain.then_some(label),
                            plain,
                            ..Default::default()
                        },
                    );
                    let height = if plain {
                        54.0
                    } else {
                        match size {
                            Size::Small => 17.0,
                            Size::Middle => 33.0,
                            Size::Large => 49.0,
                        }
                    };
                    assert_eq!(rule.rect.height(), height);
                    typography(ui, TextKind::Body, text);
                }
            });
        });
        app.run_steps(3);
        if plain {
            assert!(text_rect(&app, "Left Text").left() < 100.0);
            assert!((text_rect(&app, "Text").center().x - 380.0).abs() < 2.0);
            assert!(text_rect(&app, "Right Text").right() > 650.0);
        }
        capture(&mut app, "divider", if plain { "plain" } else { "size" });
    }
}

/// Compose the colored metrics inside Ant's borderless cards and verify formatting and ink.
#[test]
fn statistic_card() {
    let mut app = viewport().build_ui(|ui| {
        surface(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            let width = (ui.available_width() - 16.0) / 2.0;
            ui.horizontal(|ui| {
                for (label, value, symbol, color) in [
                    ("Active", "11.28", "arrow-up", rgb(0x3f8600)),
                    ("Idle", "9.3", "arrow-down", rgb(0xcf1322)),
                ] {
                    card_with(
                        ui,
                        "",
                        CardOptions {
                            borderless: true,
                            width: Some(width),
                            ..Default::default()
                        },
                        |ui| {
                            statistic_with(
                                ui,
                                label,
                                value,
                                StatisticOptions {
                                    precision: Some(2),
                                    value_color: Some(color),
                                    suffix: "%",
                                    presentation: StatisticPresentation {
                                        prefix: Some(&|ui, _| {
                                            icon(symbol).show_colored(
                                                ui,
                                                24.0,
                                                IconColors {
                                                    primary: color,
                                                    secondary: Color32::TRANSPARENT,
                                                },
                                            );
                                        }),
                                        ..Default::default()
                                    },
                                    ..Default::default()
                                },
                            );
                        },
                    );
                }
            });
        });
    });
    app.run_steps(3);
    assert!(text_rect(&app, "11.28").left() < text_rect(&app, "9.30").left());
    let frame = capture(&mut app, "statistic", "card");
    for color in [[63, 134, 0, 255], [207, 19, 34, 255]] {
        assert!(frame.pixels().any(|pixel| pixel.0 == color));
    }
}

/// Open each empty picker and verify the inherited render callback and its restoration.
#[test]
fn empty_config_provider() {
    use egui_antd::{ConfigProvider, EmptyComponent, SwitchOptions, Theme, switch_with};
    use std::sync::{Arc, Mutex};

    let rendered = Arc::new(Mutex::new(Vec::new()));
    let callback_results = rendered.clone();
    let mut app = viewport().build_ui_state(
        move |ui, customized| {
            surface(ui, |ui| {
                let toggle = switch_with(
                    ui,
                    "",
                    customized,
                    SwitchOptions {
                        checked_label: "customize",
                        unchecked_label: "default",
                        ..Default::default()
                    },
                );
                name(&toggle, ui, Role::Switch, "Customize empty states");
                divider_with(ui, DividerOptions::default());
                let provider = ConfigProvider::new(Theme::LIGHT);
                if *customized {
                    let callback_results = callback_results.clone();
                    provider.show_with_empty(
                        ui,
                        Arc::new(move |ui, component| {
                            callback_results.lock().unwrap().push(component);
                            paint_no_data(ui, "Data Not Found");
                        }),
                        empty_provider_components,
                    );
                } else {
                    provider.show(ui, empty_provider_components);
                }
            });
        },
        true,
    );

    app.run_steps(4);
    assert_eq!(app.query_all_by_value("Data Not Found").count(), 3);
    capture(&mut app, "empty", "config-provider");
    for (label, component, state) in [
        ("Select", EmptyComponent::Select, "config-provider-select"),
        (
            "TreeSelect",
            EmptyComponent::TreeSelect,
            "config-provider-tree",
        ),
        (
            "Cascader",
            EmptyComponent::Cascader,
            "config-provider-cascader",
        ),
    ] {
        rendered.lock().unwrap().clear();
        app.get_by_role_and_label(Role::ComboBox, label).click();
        app.run_steps(5);
        assert_eq!(app.query_all_by_value("Data Not Found").count(), 4);
        assert!(rendered.lock().unwrap().contains(&component));
        capture(&mut app, "empty", state);
        app.key_press(Key::Escape);
        app.run_steps(5);
        assert_eq!(app.query_all_by_value("Data Not Found").count(), 3);
    }
    app.get_by_label("Customize empty states").click();
    app.run_steps(15);
    assert_eq!(app.query_all_by_value("Data Not Found").count(), 0);
    assert!(app.query_all_by_value("No data").count() >= 2);
    capture(&mut app, "empty", "config-provider-default");
}

/// Verify a nested provider replaces the selected subtree and restores the parent on exit.
#[test]
fn empty_config_provider_nested() {
    use egui_antd::{ConfigProvider, EmptyComponent, Theme};
    use std::sync::Arc;

    let mut app = viewport().build_ui(|ui| {
        surface(ui, |ui| {
            let provider = ConfigProvider::new(Theme::LIGHT);
            provider.show_with_empty(
                ui,
                Arc::new(|ui, component| {
                    assert_eq!(component, EmptyComponent::Table);
                    typography(ui, TextKind::Body, "Parent table renderer");
                }),
                |ui| {
                    empty_provider_table(ui, "first parent table");
                    provider.show(ui, |ui| empty_provider_table(ui, "inherited table"));
                    provider.show_with_empty(
                        ui,
                        Arc::new(|ui, component| {
                            assert_eq!(component, EmptyComponent::Table);
                            typography(ui, TextKind::Body, "Nested table renderer");
                        }),
                        |ui| empty_provider_table(ui, "nested table"),
                    );
                    empty_provider_table(ui, "restored parent table");
                },
            );
            empty_provider_table(ui, "default table");
        });
    });
    app.run_steps(5);
    assert_eq!(app.query_all_by_value("Parent table renderer").count(), 3);
    assert_eq!(app.query_all_by_value("Nested table renderer").count(), 1);
    assert_eq!(app.query_all_by_value("No data").count(), 1);
}

/// Draw the five empty widgets from the provider example.
fn empty_provider_components(ui: &mut Ui) {
    use egui_antd::{
        CascaderOptions, SelectOptions, SelectPresentation, Transfer, TransferState,
        TreeSelectOptions, cascader_with, tree_select_with,
    };
    let fields = SelectPresentation {
        field_width: Some(200.0),
        ..Default::default()
    };
    typography(ui, TextKind::Strong, "Select");
    select_with(
        ui,
        egui::Id::unique("empty provider select"),
        "Select",
        &[],
        SelectMode::Single(&mut None),
        SelectOptions {
            show_label: false,
            presentation: fields,
            placeholder: "",
            ..Default::default()
        },
    );
    typography(ui, TextKind::Strong, "TreeSelect");
    let tree = tree_select_with(
        ui,
        egui::Id::unique("empty provider tree"),
        "",
        &[],
        TreeSelectValue::One(&mut vec![]),
        TreeSelectOptions {
            placeholder: Some(""),
            presentation: fields,
            ..Default::default()
        },
    );
    name(&tree, ui, Role::ComboBox, "TreeSelect");
    typography(ui, TextKind::Strong, "Cascader");
    let cascader = cascader_with(
        ui,
        egui::Id::unique("empty provider cascader"),
        "",
        &[],
        CascaderValue::Path(&mut vec![]),
        CascaderOptions {
            placeholder: Some(""),
            show_search: true,
            presentation: fields,
            ..Default::default()
        },
    );
    name(&cascader, ui, Role::ComboBox, "Cascader");
    typography(ui, TextKind::Strong, "Transfer");
    Transfer::<usize> {
        id: egui::Id::unique("empty provider transfer"),
        items: &[],
        source_title: "Source",
        target_title: "Target",
        searchable: false,
        show_select_all: true,
        filter_option: None,
        one_way: false,
        page_size: None,
    }
    .show(ui, &mut TransferState::default());
    typography(ui, TextKind::Strong, "Table");
    empty_provider_table(ui, "provider table");
}

/// Render an empty two-column table. The row renderer is unused with zero rows.
fn empty_provider_table(ui: &mut Ui, id: &str) {
    use egui_antd::{Table, TableColumn, TableState};
    let columns = ["Name", "Age"].map(|title| TableColumn {
        title,
        width: Some(ui.available_width() * 0.5),
        cell: |_, _: &usize| {},
        sort: None,
        sort_priority: None,
        filter: None,
    });
    Table {
        id: egui::Id::unique(id),
        rows: &[],
        columns: &columns,
        row_key: |row| *row,
        row_label: usize::to_string,
        selectable: false,
        page_size: None,
    }
    .show(ui, &mut TableState::default());
}

/// Render the icon and caption returned from the provider hook.
fn paint_no_data(ui: &mut Ui, label: &str) {
    ui.vertical_centered(|ui| {
        icon("smile").show(ui, 20.0);
        typography(ui, TextKind::Body, label);
    });
}

/// Exercise custom indicator fonts and ribbon text over a pair of small cards.
#[test]
fn badge_style_class() {
    use egui_antd::{RibbonPlacement, RibbonStyle, badge_ribbon_styled};
    let mut app = viewport().build_ui(|ui| {
        surface(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(16.0, 16.0);
            ui.horizontal(|ui| {
                for (size, font_size, color) in [
                    (Size::Small, 10.0, None),
                    (Size::Middle, 14.0, Some(rgb(0x696fc7))),
                ] {
                    let avatar = avatar_with(ui, AvatarItem::default(), avatar_options(Size::Large));
                    badge_on(ui, &avatar, BadgeContent::Count(5), BadgeOptions {
                        size,
                        font_size: Some(font_size),
                        color,
                        ..Default::default()
                    });
                }
            });
            ui.add_space(8.0);
            for color in [None, Some(rgb(0x696fc7))] {
                let style = RibbonStyle {
                    weight: color.map(|_| 700.0),
                    shadow: egui::epaint::Shadow {
                        offset: [0, 2],
                        blur: 4,
                        spread: 0,
                        color: Color32::from_black_alpha(26),
                    },
                };
                egui::Frame::new().stroke(egui::Stroke::new(1.0, rgb(0xd9d9d9))).corner_radius(10).show(ui, |ui| {
                    badge_ribbon_styled(ui, "Custom Ribbon", color, RibbonPlacement::End, style, |ui| {
                        card_with(ui, "Card with custom ribbon", CardOptions { small: true, width: Some(398.0), ..Default::default() }, |ui| {
                            typography(ui, TextKind::Body, "This card has a customized ribbon with semantic classNames and styles.");
                        });
                    });
                });
            }
        });
    });
    app.run_steps(3);
    let shot = capture(&mut app, "badge", "style-class");
    assert!(shot.pixels().any(|pixel| pixel.0 == [105, 111, 199, 255]));
    let badges: Vec<_> = app
        .output()
        .shapes
        .iter()
        .filter_map(|entry| match &entry.shape {
            egui::Shape::Text(text) if text.galley.job.text == "5" => {
                Some(text.galley.job.sections[0].format.font_id.size)
            }
            _ => None,
        })
        .collect();
    assert_eq!(badges, [10.0, 14.0]);
}

/// Verify the divider's independent title treatment, stroke width and opacity.
#[test]
fn divider_style_class() {
    use egui_antd::DividerVariant;
    let mut app = viewport().build_ui(|ui| {
        surface(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for options in [
                DividerOptions {
                    title: Some("classNames Object"),
                    ..Default::default()
                },
                DividerOptions {
                    title: Some("classNames Function"),
                    placement: Align::Min,
                    ..Default::default()
                },
                DividerOptions {
                    title: Some("styles Object"),
                    variant: DividerVariant::Dashed,
                    rail_width: 2.0,
                    rail_opacity: 0.85,
                    title_italic: true,
                    ..Default::default()
                },
                DividerOptions {
                    title: Some("styles Function"),
                    rail_opacity: 0.6,
                    size: Size::Small,
                    ..Default::default()
                },
            ] {
                divider_with(ui, options);
            }
        });
    });
    app.run_steps(3);
    let shapes = &app.output().shapes;
    assert!(
        shapes
            .iter()
            .any(|entry| matches!(&entry.shape, egui::Shape::Text(text)
        if text.galley.job.text == "styles Object" && text.galley.job.sections[0].format.italics))
    );
    assert!(shapes.iter().any(|entry| matches!(&entry.shape, egui::Shape::LineSegment { stroke, .. } if stroke.width == 2.0)));
    assert!(text_rect(&app, "classNames Function").left() < 100.0);
    capture(&mut app, "divider", "style-class");
}

/// Display an animated formatter and verify that both values increase and settle.
#[test]
fn statistic_animated() {
    let mut app = viewport().with_step_dt(1.0 / 60.0).build_ui(|ui| {
        surface(ui, |ui| {
            let time = ui.input(|input| input.time);
            let start = ui.data_mut(|data| {
                *data.get_temp_mut_or_insert_with(
                    egui::Id::unique("animated statistic start"),
                    || time,
                )
            });
            let normalized = ((time - start) / 2.0).clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - normalized).powi(3);
            let count = (eased * 112_893.0).round().to_string();
            if normalized < 1.0 {
                ui.ctx().request_repaint();
            }
            let width = (ui.available_width() - 16.0) / 2.0;
            ui.spacing_mut().item_spacing.x = 16.0;
            ui.horizontal(|ui| {
                for title in ["Active Users", "Account Balance (CNY)"] {
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        statistic_with(
                            ui,
                            title,
                            "112893",
                            StatisticOptions {
                                formatter: Some(&|_| group_digits(&count)),
                                ..Default::default()
                            },
                        );
                    });
                }
            });
        });
    });
    app.run_steps(3);
    let start = animated_statistic_value(&app);
    capture(&mut app, "statistic", "animated-start");
    app.run_steps(35);
    let midway = animated_statistic_value(&app);
    assert!(
        start < midway && midway < 112_893,
        "start={start}, midway={midway}"
    );
    capture(&mut app, "statistic", "animated-mid");
    app.run_steps(130);
    assert_eq!(animated_statistic_value(&app), 112_893);
    capture(&mut app, "statistic", "animated");
}

/// Format a count in groups of three. Example: 112893 becomes 112,893.
fn group_digits(value: &str) -> String {
    let mut grouped = String::new();
    for (index, digit) in value.chars().enumerate() {
        if index > 0 && (value.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// Read both painted counts and return their common numeric value.
fn animated_statistic_value(app: &Harness<'_>) -> u32 {
    let values: Vec<_> = app
        .output()
        .shapes
        .iter()
        .filter_map(|entry| match &entry.shape {
            egui::Shape::Text(text) => text.galley.job.text.replace(',', "").parse::<u32>().ok(),
            _ => None,
        })
        .collect();
    assert_eq!(values.len(), 2);
    assert_eq!(values[0], values[1]);
    values[0]
}

/// Show custom title and value nodes with styling derived from each raw number.
#[test]
fn statistic_style_class() {
    let mut app = viewport().build_ui(|ui| {
        surface(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 16.0;
            for (title, value, suffix, title_ink, value_ink, fill) in [
                (
                    "Monthly Active Users",
                    "93241",
                    "users",
                    0x1890ff,
                    0x0958d9,
                    0xe6f4ff,
                ),
                ("Yearly Loss", "-18.7", "%", 0xff4d4f, 0xff7875, 0xfff1f0),
            ] {
                let negative = value.starts_with('-');
                let frame = egui::Frame::new().inner_margin(18).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    statistic_with(
                        ui,
                        title,
                        value,
                        StatisticOptions {
                            suffix,
                            value_color: negative.then_some(rgb(value_ink)),
                            presentation: StatisticPresentation {
                                title: Some(&|ui| {
                                    ui.visuals_mut().override_text_color = Some(rgb(title_ink));
                                    let mut format = egui::text::TextFormat::simple(
                                        egui::FontId::proportional(14.0),
                                        rgb(title_ink),
                                    );
                                    if !negative {
                                        format.coords.push("wght", 600.0);
                                    }
                                    let galley = ui.painter().layout_job(
                                        egui::text::LayoutJob::single_section(
                                            title.to_owned(),
                                            format,
                                        ),
                                    );
                                    let (rect, _) = ui.allocate_exact_size(
                                        vec2(galley.size().x, 22.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().galley(
                                        rect.left_center() - vec2(0.0, galley.size().y / 2.0),
                                        galley,
                                        rgb(title_ink),
                                    );
                                }),
                                prefix: Some(&|ui, _| {
                                    icon("arrow-up").show_colored(
                                        ui,
                                        24.0,
                                        IconColors {
                                            primary: if negative {
                                                rgb(value_ink)
                                            } else {
                                                rgb(0x1f1f1f)
                                            },
                                            secondary: Color32::TRANSPARENT,
                                        },
                                    );
                                }),
                                value: Some(&|ui, displayed| {
                                    egui::Frame::new()
                                        .inner_margin(egui::Margin::symmetric(6, 0))
                                        .corner_radius(4)
                                        .fill(rgb(fill))
                                        .show(ui, |ui| {
                                            let mut displayed = egui_antd::StatisticValue {
                                                raw: displayed.raw,
                                                formatted: displayed.formatted,
                                                format: displayed.format.clone(),
                                            };
                                            displayed.format.color = rgb(value_ink);
                                            displayed.paint(ui);
                                        });
                                }),
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                    );
                });
                let rect = frame.response.rect.shrink(1.0);
                let corners = [
                    rect.left_top(),
                    rect.right_top(),
                    rect.right_bottom(),
                    rect.left_bottom(),
                    rect.left_top(),
                ];
                ui.painter().extend(egui::Shape::dashed_line(
                    &corners,
                    egui::Stroke::new(2.0, rgb(0xcccccc)),
                    5.0,
                    3.0,
                ));
            }
        });
    });
    app.run_steps(3);
    assert!(text_rect(&app, "93,241").top() < text_rect(&app, "-18.7").top());
    let shot = capture(&mut app, "statistic", "style-class");
    for color in [[230, 244, 255, 255], [255, 241, 240, 255]] {
        assert!(shot.pixels().any(|pixel| pixel.0 == color));
    }
}

/// Compose the custom Empty description and frame styles and keep both footers interactive.
#[test]
fn empty_style_class() {
    use egui_antd::empty_presented;
    let mut app = viewport().build_ui_state(
        |ui, created| {
            surface(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 16.0;
                for (index, label, fill) in [
                    (0, "Object styles", rgb(0xf5f5f5)),
                    (1, "Function styles", rgb(0xe6f7ff)),
                ] {
                    let frame = egui::Frame::new()
                        .inner_margin(16)
                        .corner_radius(8)
                        .fill(fill)
                        .stroke(if index == 1 {
                            egui::Stroke::new(1.0, rgb(0x91d5ff))
                        } else {
                            egui::Stroke::NONE
                        })
                        .show(ui, |ui| {
                            let theme = egui_antd::Theme {
                                surface: fill,
                                ..egui_antd::Theme::LIGHT
                            };
                            egui_antd::ConfigProvider::new(theme).show(ui, |ui| {
                                if empty_presented(
                                    ui,
                                    EmptyIllustration::Simple,
                                    |_, _| {},
                                    Some(|ui: &mut Ui| {
                                        let mut format = egui::text::TextFormat::simple(
                                            egui::FontId::proportional(14.0),
                                            rgb(0x1890ff),
                                        );
                                        format.coords.push("wght", 700.0);
                                        let galley = ui.painter().layout_job(
                                            egui::text::LayoutJob::single_section(
                                                label.to_owned(),
                                                format,
                                            ),
                                        );
                                        let (rect, _) = ui.allocate_exact_size(
                                            vec2(galley.size().x, 22.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().galley(
                                            rect.center() - galley.size() * 0.5,
                                            galley,
                                            rgb(0x1890ff),
                                        );
                                    }),
                                    Some(|ui: &mut Ui| {
                                        let button = ui.add(Button::primary("Create Now"));
                                        name(&button, ui, Role::Button, label);
                                        button.clicked()
                                    }),
                                ) == Some(true)
                                {
                                    *created = Some(index);
                                }
                            });
                        });
                    if index == 0 {
                        let rect = frame.response.rect.shrink(0.5);
                        let corners = [
                            rect.left_top(),
                            rect.right_top(),
                            rect.right_bottom(),
                            rect.left_bottom(),
                            rect.left_top(),
                        ];
                        ui.painter().extend(egui::Shape::dashed_line(
                            &corners,
                            egui::Stroke::new(1.0, rgb(0xcccccc)),
                            4.0,
                            3.0,
                        ));
                    }
                }
            });
        },
        None,
    );
    app.run_steps(3);
    assert!(text_rect(&app, "Object styles").top() < text_rect(&app, "Function styles").top());
    let shot = capture(&mut app, "empty", "style-class");
    for color in [[245, 245, 245, 255], [230, 247, 255, 255]] {
        assert!(shot.pixels().any(|pixel| pixel.0 == color));
    }
    for (index, label) in ["Object styles", "Function styles"].into_iter().enumerate() {
        app.get_by_role_and_label(Role::Button, label).click();
        app.run_steps(3);
        assert_eq!(*app.state(), Some(index));
    }
}

/// Configure the native offscreen surface at the size of the browser fixtures.
fn viewport<State>() -> HarnessBuilder<State> {
    Harness::builder()
        .with_size([760.0, 600.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(support::configure_gallery_fonts)
}

/// Paint a white canvas and lay out the example inside the browser's 16-point inset.
fn surface(ui: &mut Ui, draw: impl FnOnce(&mut Ui)) {
    let viewport = ui.ctx().content_rect();
    ui.ctx()
        .layer_painter(egui::LayerId::background())
        .rect_filled(viewport, 0, Color32::WHITE);
    let rect = viewport.shrink(16.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.set_max_width(rect.width());
        draw(ui);
    });
}

/// Name a control that the Ant demo renders without visible text.
fn name(response: &Response, ui: &Ui, role: Role, text: &str) {
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_role(role);
        node.set_label(text);
    });
}

/// Resolve an icon included in Ant's outline catalog.
fn icon(name: &str) -> OfficialIcon {
    OfficialIcon::find(name, IconStyle::Outlined).expect("official outlined icon")
}

/// Use the square Avatar shown throughout the badge demos.
fn avatar_options(size: Size) -> AvatarOptions<'static> {
    AvatarOptions {
        size: AvatarSize::Standard(size),
        shape: AvatarShape::Square,
        ..Default::default()
    }
}

/// Translate a CSS hex token into an opaque renderer color.
fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Read the positioned galley from the renderer to verify text width or placement.
fn text_rect<State>(app: &Harness<'_, State>, label: &str) -> Rect {
    app.output()
        .shapes
        .iter()
        .find_map(|entry| match &entry.shape {
            egui::Shape::Text(text) if text.galley.job.text == label => {
                Some(text.galley.rect.translate(text.pos.to_vec2()))
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing painted text {label}"))
}

/// Save the actual test renderer frame under a component and official example name.
fn capture<State>(
    app: &mut Harness<'_, State>,
    component: &str,
    example: &str,
) -> image::RgbaImage {
    let shot = app.render().expect("render official display fixture");
    if let Some(directory) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = PathBuf::from(directory).join(component);
        fs::create_dir_all(&directory).expect("create screenshot directory");
        shot.save(directory.join(format!("official-{example}.png")))
            .expect("save screenshot");
    }
    shot
}

#[path = "../gallery/demos/avatar_official.rs"]
mod avatar_official;

/// Check both silhouettes, all five static sizes, and each breakpoint at its exact CSS threshold.
#[test]
fn avatar_official_sizes_and_responsive_viewport() {
    let mut h = Harness::builder().with_size([500.0, 230.0]).build_ui(|ui| {
        ui.painter()
            .rect_filled(ui.ctx().content_rect(), 0, egui::Color32::WHITE);
        avatar_official::basic(ui);
    });
    h.run_steps(3);
    let rects: Vec<_> = h
        .query_all_by_role_and_label(egui::Role::Image, "User")
        .map(|n| n.rect())
        .collect();
    let shot = capture(&mut h, "avatar", "basic-silhouettes");
    assert_eq!(rects.len(), 10);
    for row in rects.chunks(5) {
        for (r, d) in row.iter().zip([64.0, 40.0, 32.0, 24.0, 14.0]) {
            assert_eq!(r.size(), egui::Vec2::splat(d));
        }
    }
    let corner = |r: egui::Rect| shot.get_pixel((r.left() + 7.0) as u32, (r.top() + 7.0) as u32)[0];
    assert!(corner(rects[0]) > corner(rects[5]));
    let mut h = Harness::builder()
        .with_size([500.0, 150.0])
        .build_ui(avatar_official::responsive);
    for (width, d) in [
        (375.0, 24.0),
        (576.0, 32.0),
        (768.0, 40.0),
        (992.0, 64.0),
        (1200.0, 80.0),
        (1600.0, 100.0),
    ] {
        h.set_size(egui::vec2(width, 150.0));
        h.run_steps(3);
        assert_eq!(
            h.get_by_role_and_label(egui::Role::Image, "Ant Design")
                .rect()
                .size(),
            egui::Vec2::splat(d)
        );
        capture(&mut h, "avatar", &format!("responsive-{}", d as usize));
    }
}

/// A right-to-left group mirrors both the overflow trigger and the hidden avatars opened by a click.
#[test]
fn avatar_group_mirrors_overflow_and_hidden_items() {
    use egui_antd::{
        AntDirection, AvatarGroupOptions, ConfigProvider, PopupOptions, PopupTrigger,
        RegionalSettings, Theme, avatar_group,
    };
    let mut app = viewport().build_ui(|ui| {
        ConfigProvider::new(Theme::LIGHT).show_regional(
            ui,
            RegionalSettings {
                direction: Some(AntDirection::Rtl),
                ..Default::default()
            },
            |ui| {
                ui.add_space(80.0);
                let members = ["A", "B", "C", "D"].map(|label| AvatarItem {
                    label,
                    ..Default::default()
                });
                avatar_group(
                    ui,
                    ui.make_persistent_id("rtl avatars"),
                    &members,
                    AvatarGroupOptions {
                        max: Some(2),
                        popover: PopupOptions {
                            trigger: PopupTrigger::Click,
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                );
            },
        );
    });
    app.run_steps(3);
    let a = app.get_by_role_and_label(Role::Image, "A").rect();
    let b = app.get_by_role_and_label(Role::Image, "B").rect();
    let trigger = app.get_by_role_and_label(Role::Button, "+2");
    assert!(a.center().x > b.center().x && b.center().x > trigger.rect().center().x);
    trigger.click();
    app.run_steps(12);
    let c = app.get_by_role_and_label(Role::Image, "C").rect();
    let d = app.get_by_role_and_label(Role::Image, "D").rect();
    assert!(c.center().x > d.center().x);
    capture(&mut app, "avatar", "rtl-overflow");
}
