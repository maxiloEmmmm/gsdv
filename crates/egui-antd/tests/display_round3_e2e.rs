#![cfg(feature = "gallery")]

use egui_antd::gallery as support;

use egui::{Align, Color32, Id, Rect, Role, Ui, vec2};
use egui_antd::*;
use egui_kittest::{Harness, HarnessBuilder, kittest::Queryable};

/// Check a titleless fixed-width card and three equal borderless columns.
#[test]
fn card_composition() {
    for example in ["simple", "in-column"] {
        let mut app = viewport().build_ui(move |ui| {
            surface(ui, |ui| {
                if example == "simple" {
                    let card = card_with(
                        ui,
                        "",
                        CardOptions {
                            width: Some(300.0),
                            ..Default::default()
                        },
                        |ui| {
                            for index in 0..3 {
                                if index > 0 {
                                    ui.add_space(14.0);
                                }
                                typography(ui, TextKind::Body, "Card content");
                            }
                        },
                    );
                    assert_eq!(card.response.rect.width(), 300.0);
                } else {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    let width = (ui.available_width() - 32.0) / 3.0;
                    ui.horizontal(|ui| {
                        for _ in 0..3 {
                            let card = card_with(
                                ui,
                                "Card title",
                                CardOptions {
                                    width: Some(width),
                                    borderless: true,
                                    ..Default::default()
                                },
                                |ui| typography(ui, TextKind::Body, "Card content"),
                            );
                            assert!((card.response.rect.width() - width).abs() < 1.0);
                        }
                    });
                }
            });
        });
        app.run_steps(3);
        assert_eq!(app.query_all_by_value("Card content").count(), 3);
        capture(&mut app, "card", example);
    }
}

/// Verify shaded inner cards keep their own More action and nested padding.
#[test]
fn card_inner() {
    let mut app = viewport().build_ui_state(
        |ui, active| {
            surface(ui, |ui| {
                let width = ui.available_width();
                card_with(
                    ui,
                    "Card title",
                    CardOptions {
                        width: Some(width),
                        ..Default::default()
                    },
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 16.0;
                        let width = ui.available_width();
                        for index in 0..2 {
                            let card = card_presented(
                                ui,
                                "Inner Card title",
                                CardOptions {
                                    inner: true,
                                    width: Some(width),
                                    ..Default::default()
                                },
                                CardPresentation {
                                    extra: Some(CardAction {
                                        label: "More",
                                        icon: None,
                                        enabled: true,
                                    }),
                                    ..Default::default()
                                },
                                |ui| typography(ui, TextKind::Body, "Inner Card content"),
                            );
                            if card.activation == Some(CardActivation::Extra) {
                                *active = Some(index);
                            }
                        }
                    },
                );
            });
        },
        None,
    );
    app.run_steps(3);
    assert_eq!(app.query_all_by_value("Inner Card content").count(), 2);
    let shot = capture(&mut app, "card", "inner");
    assert!(shot.pixels().any(|pixel| pixel.0 == [250, 250, 250, 255]));
    let actions: Vec<_> = app.query_all_by_label("More").collect();
    assert_eq!(actions.len(), 2);
    actions[1].click();
    app.run_steps(3);
    assert_eq!(*app.state(), Some(1));
}

/// Compare outlined, filled and custom-icon timelines and all three horizontal layouts.
#[test]
fn timeline_shapes_and_placement() {
    for example in ["basic", "variant", "custom", "horizontal"] {
        let mut app = viewport().build_ui(move |ui| {
            surface(ui, |ui| {
                if example == "horizontal" {
                    let items =
                        ["Init", "Start", "Pending", "Complete"].map(|content| TimelineItem {
                            content,
                            ..Default::default()
                        });
                    for (index, mode) in [
                        TimelineMode::Start,
                        TimelineMode::End,
                        TimelineMode::Alternate,
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        if index > 0 {
                            divider_with(ui, DividerOptions::default());
                        }
                        timeline_with(
                            ui,
                            &items,
                            TimelineOptions {
                                horizontal: true,
                                mode,
                                ..Default::default()
                            },
                        );
                    }
                } else {
                    let mut items = [
                        "Create a services site 2015-09-01",
                        "Solve initial network problems 2015-09-01",
                        "Technical testing 2015-09-01",
                        "Network problems being solved 2015-09-01",
                    ]
                    .map(|content| TimelineItem {
                        content,
                        ..Default::default()
                    });
                    if example == "custom" {
                        items[2].icon = OfficialIcon::find("clock-circle", IconStyle::Outlined);
                        items[2].icon_size = Some(20.0);
                        items[2].color = Some(rgb(0xff4d4f));
                    }
                    timeline_with(
                        ui,
                        &items,
                        TimelineOptions {
                            filled: example == "variant",
                            ..Default::default()
                        },
                    );
                }
            });
        });
        app.run_steps(3);
        if example == "horizontal" {
            let init = value_bounds(&app, "Init");
            let start = value_bounds(&app, "Start");
            assert_eq!(init.len(), 3);
            assert_eq!(start.len(), 3);
            assert!((init[0].top() - start[0].top()).abs() < 2.0);
            assert!((init[1].top() - start[1].top()).abs() < 2.0);
            assert!((init[2].top() - start[2].top()).abs() > 20.0);
            assert!(start[2].left() > init[2].left());
        } else {
            assert!(value_bounds(&app, "Technical testing 2015-09-01")[0].top() > 80.0);
        }
        let shot = capture(&mut app, "timeline", example);
        if example == "custom" {
            assert!(shot.pixels().any(|pixel| pixel.0 == [255, 77, 79, 255]));
        }
    }
}

/// Select all three Descriptions densities while keeping both header actions available.
#[test]
fn descriptions_density_switch() {
    let mut app = viewport().build_ui_state(
        |ui, (size, clicks)| {
            surface(ui, |ui| {
                radio_group(
                    ui, Id::unique("description size"), "Density",
                    &["large", "medium", "small"].map(RadioButtonItem::new),
                    size, RadioGroupOptions::default(),
                );
                ui.add_space(36.0);
                let size = [Size::Large, Size::Middle, Size::Small][*size];
                let items = [
                    ("Product", "Cloud Database"), ("Billing", "Prepaid"),
                    ("Time", "18:00:00"), ("Amount", "$80.00"),
                    ("Discount", "$20.00"), ("Official", "$60.00"),
                    ("Config Info", "Data disk type: MongoDB\nDatabase version: 3.4\nPackage: dds.mongo.mid\nStorage space: 10 GB\nReplication factor: 3\nRegion: East China 1"),
                ].map(|(label, value)| DescriptionItem::new(label, value));
                let clicked = std::cell::Cell::new(0);
                let edit = |ui: &mut Ui| {
                    if ui.add(Button::primary("Edit")).clicked() {
                        clicked.set(clicked.get() + 1);
                    }
                };
                for bordered in [true, false] {
                    descriptions_with(ui, Id::unique(("description compare", bordered)), &items[..if bordered { 7 } else { 6 }], DescriptionsOptions { title: Some("Custom Size"), size, bordered, extra: Some(&edit), ..Default::default() }, &mut []);
                    if bordered { ui.add_space(36.0); }
                }
                *clicks += clicked.get();
            });
        },
        (0, 0),
    );
    app.run_steps(3);
    let mut previous = f32::INFINITY;
    for label in ["large", "medium", "small"] {
        app.get_by_role_and_label(Role::RadioButton, label).click();
        app.run_steps(3);
        let row_distance =
            value_bounds(&app, "$80.00")[0].top() - value_bounds(&app, "Cloud Database")[0].top();
        assert!(row_distance <= previous);
        previous = row_distance;
        capture(&mut app, "descriptions", &format!("size-{label}"));
    }
    let edits: Vec<_> = app.query_all_by_label("Edit").collect();
    assert_eq!(edits.len(), 2);
    edits[1].click();
    app.run_steps(3);
    assert_eq!(app.state().1, 1);
}

/// Verify individual timeline entries can reserve height, dash their rails and mute content.
#[test]
fn timeline_semantic() {
    let mut app = viewport().build_ui(|ui| {
        surface(ui, |ui| {
            let mut items = [
                "Create a services site 2015-09-01",
                "Solve initial network problems 2015-09-01",
                "...for a long time...",
                "Technical testing 2015-09-01",
                "Network problems being solved 2015-09-01",
            ]
            .map(|content| TimelineItem {
                content,
                ..Default::default()
            });
            for item in &mut items[1..=2] {
                item.min_height = Some(100.0);
                item.dashed_rail = true;
            }
            items[2].content_opacity = Some(0.45);
            timeline_with(ui, &items, TimelineOptions::default());
        });
    });
    app.run_steps(3);
    let long = value_bounds(&app, "...for a long time...")[0];
    let testing = value_bounds(&app, "Technical testing 2015-09-01")[0];
    assert_eq!(testing.top() - long.top(), 100.0);
    let shapes = &app.output().shapes;
    assert!(shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
        if text.galley.job.text == "...for a long time..." && text.galley.job.sections[0].format.color.a() < 140)));
    assert!(
        shapes
            .iter()
            .filter(
                |shape| matches!(&shape.shape, egui::Shape::LineSegment { points, stroke }
        if stroke.width == 2.0 && (points[0].distance(points[1]) - 4.0).abs() < 0.1)
            )
            .count()
            > 20
    );
    capture(&mut app, "timeline", "semantic");
}

/// Compare timeline styling applied by orientation, including a distinct frame and marker ink.
#[test]
fn timeline_style_class() {
    let mut app = viewport().build_ui(|ui| {
        surface(ui, |ui| {
            let labels = [
                ("2015-09-01", "Create a services site"),
                ("2015-09-01 09:12:11", "Solve initial network problems"),
                ("", "Technical testing"),
            ];
            for horizontal in [true, false] {
                let color = if horizontal {
                    rgb(0x1890ff)
                } else {
                    rgb(0xa294f9)
                };
                let items = labels.map(|(title, content)| TimelineItem {
                    title,
                    content,
                    color: Some(color),
                    ..Default::default()
                });
                egui::Frame::new()
                    .inner_margin(if horizontal {
                        egui::Margin::same(8)
                    } else {
                        egui::Margin::symmetric(6, 10)
                    })
                    .corner_radius(4)
                    .stroke(if horizontal {
                        egui::Stroke::NONE
                    } else {
                        egui::Stroke::new(1.0, color)
                    })
                    .show(ui, |ui| {
                        timeline_with(
                            ui,
                            &items,
                            TimelineOptions {
                                horizontal,
                                ..Default::default()
                            },
                        );
                    });
            }
        });
    });
    app.run_steps(3);
    assert_eq!(value_bounds(&app, "Technical testing").len(), 2);
    let shot = capture(&mut app, "timeline", "style-class");
    for color in [[24, 144, 255, 255], [162, 148, 249, 255]] {
        assert!(shot.pixels().any(|pixel| pixel.0 == color));
    }
}

/// Verify the small and large styled Descriptions label ink and outer padding.
#[test]
fn descriptions_style_class() {
    let mut app = viewport().build_ui(|ui| {
        surface(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 16.0;
            let items = [
                DescriptionItem::new("Product", "Cloud Database"),
                DescriptionItem::new("Billing Mode", "Prepaid"),
                DescriptionItem::new("Automatic Renewal", "YES"),
            ];
            for size in [Size::Small, Size::Large] {
                let is_large = size == Size::Large;
                egui::Frame::new()
                    .inner_margin(10)
                    .corner_radius(8)
                    .stroke(if is_large {
                        egui::Stroke::new(1.0, rgb(0xcdc1ff))
                    } else {
                        egui::Stroke::NONE
                    })
                    .show(ui, |ui| {
                        descriptions_with(
                            ui,
                            Id::unique(("styled descriptions", size as u8)),
                            &items,
                            DescriptionsOptions {
                                title: Some("User Info"),
                                size,
                                bordered: true,
                                label_color: Some(if is_large {
                                    rgb(0xa294f9)
                                } else {
                                    Color32::BLACK
                                }),
                                ..Default::default()
                            },
                            &mut [],
                        );
                    });
            }
        });
    });
    app.run_steps(3);
    assert_eq!(value_bounds(&app, "Product").len(), 2);
    let shot = capture(&mut app, "descriptions", "style-class");
    assert!(shot.pixels().any(|pixel| pixel.0 == [205, 193, 255, 255]));
}

/// Remove a fixed Masonry item and append an automatic item without moving the remaining columns.
#[test]
fn masonry_dynamic() {
    let heights = [
        150.0, 50.0, 90.0, 70.0, 110.0, 150.0, 130.0, 80.0, 50.0, 90.0, 100.0, 150.0, 70.0, 50.0,
        80.0,
    ];
    let items: Vec<_> = heights
        .into_iter()
        .enumerate()
        .map(|(index, height)| {
            (
                index + 1,
                MasonryItem {
                    height,
                    column: Some(index % 4),
                },
            )
        })
        .collect();
    let mut app = viewport().build_ui_state(
        |ui, items| {
            surface(ui, |ui| {
                let geometry: Vec<_> = items.iter().map(|(_, geometry)| *geometry).collect();
                let mut removed = None;
                let columns = masonry_with(ui, 4, vec2(16.0, 16.0), &geometry, |ui, index| {
                    let (number, geometry) = items[index];
                    card_with(
                        ui,
                        "",
                        CardOptions {
                            small: true,
                            width: Some(ui.available_width()),
                            ..Default::default()
                        },
                        |ui| {
                            ui.set_min_height(geometry.height - 26.0);
                            ui.horizontal(|ui| {
                                typography(ui, TextKind::Body, number.to_string());
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                    let button = ui.add(Button::new("×").size(Size::Small));
                                    ui.ctx().accesskit_node_builder(button.id, |node| {
                                        node.set_label(format!("Remove {number}"))
                                    });
                                    if button.clicked() {
                                        removed = Some(index);
                                    }
                                });
                            });
                        },
                    );
                });
                for (index, column) in columns.into_iter().enumerate() {
                    items[index].1.column = Some(column);
                }
                if let Some(index) = removed {
                    items.remove(index);
                }
                ui.add_space(16.0);
                if ui
                    .add_sized([ui.available_width(), 32.0], Button::new("Add Item"))
                    .clicked()
                {
                    let next = items.last().map_or(1, |(number, _)| number + 1);
                    items.push((
                        next,
                        MasonryItem {
                            height: 104.0,
                            column: None,
                        },
                    ));
                }
            });
        },
        items,
    );
    app.run_steps(3);
    let second = value_bounds(&app, "2")[0].left();
    capture(&mut app, "masonry", "dynamic");
    app.get_by_label("Remove 1").click();
    app.run_steps(3);
    assert!(app.query_by_value("1").is_none());
    assert_eq!(value_bounds(&app, "2")[0].left(), second);
    capture(&mut app, "masonry", "dynamic-removed");
    app.get_by_label("Add Item").click();
    app.run_steps(3);
    app.get_by_value("16");
    assert_eq!(app.state().len(), 15);
    assert!(app.state().last().unwrap().1.column.is_some());
    capture(&mut app, "masonry", "dynamic-added");
}

/// Scroll the ordinary Listy reproduction to its last row.
#[test]
fn listy_basic() {
    let mut app = viewport().build_ui(|ui| {
        surface(ui, |ui| {
            listy_with(
                ui,
                Id::unique("official listy"),
                20,
                ListyOptions {
                    viewport_height: 400.0,
                    ..Default::default()
                },
                ListyViewport::default(),
                |ui, index| {
                    typography(ui, TextKind::Body, format!("Item {index}"));
                },
            )
            .y;
        });
    });
    app.run_steps(3);
    app.get_by_value("Item 0");
    assert!(app.query_by_value("Item 19").is_none());
    capture(&mut app, "listy", "basic");
    scroll_to_end(&mut app);
    app.get_by_value("Item 19");
    capture(&mut app, "listy", "basic-end");
}

/// Compare wrapped notification rows at two widths and scroll each viewport to its tail.
#[test]
fn listy_rich() {
    let users = [
        "Olivia", "Liam", "Emma", "Noah", "Ava", "Ethan", "Sophia", "Lucas",
    ];
    let messages = [
        "commented on your merge request",
        "invited you to the quarterly planning review. Please confirm your availability before Friday so the agenda can be finalized in time.",
        "mentioned you in the design review thread",
        "assigned you a task that is due next Monday. It covers the remaining accessibility issues found in the latest audit.",
        "starred the report you shared yesterday",
        "requested changes on your pull request. Most of the comments are about naming and the test coverage of the new cache layer.",
    ];
    for width in [760.0, 480.0] {
        let mut app = viewport().with_size([width, 600.0]).build_ui(move |ui| {
            surface(ui, |ui| {
                let text_width = ui.available_width() - 80.0;
                let font = ThemeMetrics::current(ui).font(Size::Middle);
                let heights = ListyRowHeights::new((0..12).map(|index| {
                    let mut job = egui::text::LayoutJob::default();
                    job.wrap.max_width = text_width;
                    let mut format = egui::text::TextFormat::simple(font.clone(), Color32::BLACK);
                    format.line_height = Some(22.0);
                    job.append(messages[index % messages.len()], 0.0, format);
                    let text_height = ui.painter().layout_job(job).size().y;
                    // Allow a 22-point title, two 12-point insets, and a one-point bottom rule.
                    text_height + 47.0
                }));
                listy_viewport_with_row_heights(
                    ui,
                    Id::unique("official notification list"),
                    &heights,
                    ListyOptions {
                        viewport_height: 400.0,
                        ..Default::default()
                    },
                    ListyViewport::default(),
                    |ui, index| {
                        let user = users[index % users.len()];
                        let colors = [0xf56a00, 0x7265e6, 0xffbf00, 0x00a2ae];
                        ui.spacing_mut().item_spacing = vec2(16.0, 0.0);
                        ui.horizontal_top(|ui| {
                            avatar_with(
                                ui,
                                AvatarItem {
                                    label: &user[..1],
                                    background: Some(rgb(colors[index % 4])),
                                    ..Default::default()
                                },
                                AvatarOptions::default(),
                            );
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    typography(ui, TextKind::Strong, user);
                                    ui.with_layout(
                                        egui::Layout::right_to_left(Align::Center),
                                        |ui| {
                                            typography(
                                                ui,
                                                TextKind::Secondary,
                                                format!(
                                                    "{:02}:{:02}",
                                                    (8 + index) % 24,
                                                    (index * 17) % 60
                                                ),
                                            );
                                        },
                                    );
                                });
                                typography(
                                    ui,
                                    TextKind::Secondary,
                                    messages[index % messages.len()],
                                );
                            });
                        });
                    },
                );
            });
        });
        app.run_steps(3);
        let first = value_bounds(&app, users[0])[0];
        let second = value_bounds(&app, users[1])[0];
        let third = value_bounds(&app, users[2])[0];
        assert!((second.top() - first.top() - 69.0).abs() < 1.0);
        assert!(third.top() - second.top() >= 91.0);
        assert!(app.query_by_value("19:07").is_none());
        let example = if width == 760.0 {
            "rich"
        } else {
            "rich-narrow"
        };
        capture(&mut app, "listy", example);
        scroll_to_end(&mut app);
        app.get_by_value("19:07");
        capture(&mut app, "listy", &format!("{example}-end"));
    }
}

/// Switch the list pagination between all three positions and alignments.
#[test]
fn list_pagination_placement() {
    let mut app = viewport().build_ui_state(
        |ui, (position, align, page)| {
            surface(ui, |ui| {
                for (label, choices, value) in [
                    ("Pagination Position:", ["top", "bottom", "both"], &mut *position),
                    ("Pagination Align:", ["start", "center", "end"], &mut *align),
                ] {
                    ui.horizontal(|ui| {
                        typography(ui, TextKind::Body, label);
                        radio_buttons(ui, Id::unique(label), label, &choices.map(RadioButtonItem::new), value, RadioButtonOptions::default());
                    });
                }
                ui.add_space(20.0);
                let items = [
                    "Ant Design Title 1", "Ant Design Title 2", "Ant Design Title 3", "Ant Design Title 4",
                ].map(|title| ListItem {
                    key: title,
                    title,
                    description: "Ant Design, a design language for background applications, is refined by Ant UED Team",
                    avatar: Some(AvatarItem { label: "A", ..Default::default() }),
                    ..Default::default()
                });
                list_items(ui, Id::unique("list pagination placement"), &items, RichListOptions {
                    pagination: Some(ListPagination {
                        state: page,
                        position: [ListPaginationPosition::Top, ListPaginationPosition::Bottom, ListPaginationPosition::Both][*position],
                        align: [Align::Min, Align::Center, Align::Max][*align],
                        options: PaginationOptions::default(),
                    }),
                    ..Default::default()
                });
            });
        },
        (1, 1, PaginationState::default()),
    );
    app.run_steps(3);
    capture(&mut app, "list", "pagination");
    for (position_index, position) in ["top", "bottom", "both"].into_iter().enumerate() {
        app.get_by_role_and_label(Role::RadioButton, position)
            .click();
        app.run_steps(3);
        let mut previous_x = 0.0;
        for align in ["start", "center", "end"] {
            app.get_by_role_and_label(Role::RadioButton, align).click();
            app.run_steps(3);
            let item_top = value_bounds(&app, "Ant Design Title 1")[0].top();
            let mut controls: Vec<_> = app
                .query_all_by_label("Next page")
                .map(|node| node.rect())
                .collect();
            controls.sort_by(|left, right| left.top().total_cmp(&right.top()));
            assert_eq!(controls.len(), if position_index == 2 { 2 } else { 1 });
            assert_eq!(controls[0].top() < item_top, position_index != 1);
            assert!(controls[0].left() > previous_x);
            previous_x = controls[0].left();
            if position_index == 2 {
                assert!(controls[1].top() > item_top);
            }
        }
        if position_index == 2 {
            capture(&mut app, "list", "pagination-both-end");
        }
    }
}

/// Trigger two virtual Listy batches from a real wheel scroll.
#[test]
fn listy_infinite() {
    let mut app = viewport().with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, (count, deadline): &mut (usize, Option<f64>)| {
            surface(ui, |ui| {
                let now = ui.input(|input| input.time);
                if deadline.is_some_and(|deadline| now >= deadline) {
                    *count += 50;
                    *deadline = None;
                }
                let offset = listy_with(
                    ui,
                    Id::unique("listy infinite"),
                    *count,
                    ListyOptions {
                        viewport_height: 400.0,
                        ..Default::default()
                    },
                    ListyViewport::default(),
                    |ui, index| {
                        typography(ui, TextKind::Body, format!("Item {index}"));
                    },
                )
                .y;
                if *count as f32 * 46.0 - offset - 400.0 <= 200.0 && deadline.is_none() {
                    *deadline = Some(now + 0.6);
                }
                ui.vertical_centered(|ui| {
                    if deadline.is_some() {
                        ui.ctx().request_repaint();
                        spin_with(
                            ui,
                            Id::unique("infinite list loading"),
                            SpinOptions {
                                size: Size::Small,
                                ..Default::default()
                            },
                        );
                    } else {
                        typography(ui, TextKind::Secondary, format!("{count} items loaded"));
                    }
                });
            });
        },
        (50, None),
    );
    app.run_steps(3);
    app.get_by_value("50 items loaded");
    capture(&mut app, "listy", "infinite");
    scroll_to_end(&mut app);
    assert!(app.state().1.is_some());
    capture(&mut app, "listy", "infinite-loading");
    app.run_steps(44);
    app.get_by_value("100 items loaded");
    capture(&mut app, "listy", "infinite-loaded");
    scroll_to_end(&mut app);
    app.run_steps(44);
    app.get_by_value("150 items loaded");
}

/// Verify custom group header colors remain on a sticky group while italic rows scroll.
#[test]
fn listy_style_class() {
    let mut app = viewport().build_ui(|ui| {
        surface(ui, |ui| {
            egui::Frame::new()
                .stroke(egui::Stroke::new(1.0, rgb(0x91caff)))
                .corner_radius(8)
                .show(ui, |ui| {
                    listy_with(
                        ui,
                        Id::unique("styled groups"),
                        8,
                        ListyOptions::default(),
                        ListyViewport {
                            groups: &[
                                ListyGroup {
                                    first_row: 0,
                                    title: "Design",
                                },
                                ListyGroup {
                                    first_row: 3,
                                    title: "Engineering",
                                },
                                ListyGroup {
                                    first_row: 6,
                                    title: "Marketing",
                                },
                            ],
                            sticky: true,
                            heading_style: ListyHeadingStyle {
                                color: Some(rgb(0x1677ff)),
                                fill: Some(rgb(0xe6f4ff)),
                            },
                            ..Default::default()
                        },
                        |ui, index| {
                            let names = [
                                "Olivia", "Liam", "Emma", "Noah", "Ava", "Ethan", "Sophia", "Lucas",
                            ];
                            typography(ui, TextKind::Italic, names[index]);
                        },
                    );
                });
        });
    });
    app.run_steps(3);
    let shot = capture(&mut app, "listy", "style-class");
    assert!(shot.pixels().any(|pixel| pixel.0 == [230, 244, 255, 255]));
    assert!(
        app.output()
            .shapes
            .iter()
            .any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
        if text.galley.job.text == "Olivia" && text.galley.job.sections[0].format.italics))
    );
    scroll_to_end(&mut app);
    app.get_by_value("Lucas");
    app.get_by_value("Marketing");
}

/// Apply the example's separate panel and item styles to both Masonry layouts.
#[test]
fn masonry_style_class() {
    let mut app = viewport().with_size([760.0, 820.0]).build_ui(|ui| {
        surface(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(25.0);
            for columns in [4, 3] {
                if columns == 3 {
                    ui.add_space(24.0);
                    divider_with(ui, DividerOptions::default());
                    ui.add_space(48.0);
                }
                typography(
                    ui,
                    TextKind::Heading(HeadingLevel::Four),
                    if columns == 4 {
                        "classNames and styles Object"
                    } else {
                        "classNames and styles Function"
                    },
                );
                ui.add_space(11.0);
                let (fill, stroke, gap, height) = if columns == 4 {
                    (
                        rgb(0xfcfcfc),
                        egui::Stroke::new(1.0, rgb(0xd9d9d9)),
                        16.0,
                        260.0,
                    )
                } else {
                    (
                        rgb(0xf6fbff),
                        egui::Stroke::new(2.0, rgb(0x1890ff)),
                        12.0,
                        280.0,
                    )
                };
                let (panel, _) = ui
                    .allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
                ui.painter().rect(
                    panel,
                    if columns == 4 { 12 } else { 8 },
                    fill,
                    stroke,
                    egui::StrokeKind::Inside,
                );
                // Ant positions masonry children absolutely from the inner border edge.
                // The root padding therefore does not inset the cards.
                let mut content = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(panel.shrink(stroke.width))
                        .layout(egui::Layout::top_down(Align::Min)),
                );
                let items = [120.0, 80.0, 100.0, 60.0, 140.0, 90.0, 110.0, 70.0].map(|height| {
                    MasonryItem {
                        height,
                        column: None,
                    }
                });
                masonry_with(
                    &mut content,
                    columns,
                    vec2(gap, gap),
                    &items[..if columns == 4 { 8 } else { 6 }],
                    |ui, index| {
                        let bounds = ui.max_rect().scale_from_center(0.98);
                        let ink = if columns == 4 {
                            rgb(0xcccccc)
                        } else {
                            rgb(0x1890ff)
                        };
                        if columns == 3 {
                            let shadow = egui::epaint::Shadow {
                                offset: [0, 2],
                                blur: 8,
                                spread: 0,
                                color: Color32::from_black_alpha(26),
                            };
                            ui.painter().add(shadow.as_shape(bounds, 12));
                        }
                        ui.painter().rect(
                            bounds,
                            12,
                            Color32::WHITE,
                            egui::Stroke::new(1.0, ink),
                            egui::StrokeKind::Inside,
                        );
                        ui.scope_builder(
                            egui::UiBuilder::new().max_rect(bounds.shrink(12.0)),
                            |ui| {
                                typography(ui, TextKind::Body, (index + 1).to_string());
                            },
                        );
                    },
                );
            }
        });
    });
    app.run_steps(3);
    let shot = capture(&mut app, "masonry", "style-class");
    assert!(shot.pixels().any(|pixel| pixel.0 == [24, 144, 255, 255]));
    let first = value_bounds(&app, "1");
    assert_eq!(first.len(), 2);
    assert!((first[0].left() - 32.0).abs() < 3.0);
    assert!((first[1].left() - 34.0).abs() < 3.0);
}

/// Start an append through the List footer and show per-row placeholders until the batch arrives.
#[test]
fn list_loadmore() {
    let mut app = viewport().with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, (count, pending): &mut (usize, Option<f64>)| {
            surface(ui, |ui| {
                let time = ui.input(|input| input.time);
                if pending.is_some_and(|deadline| time >= deadline) {
                    *count += 3;
                    *pending = None;
                }
                let users = ["Alex Morgan", "Sam Carter", "Taylor Jordan", "Casey Lee", "Drew Parker", "Robin Taylor"];
                let render_content = |ui: &mut Ui| { typography(ui, TextKind::Body, "content"); };
                let placeholders = |ui: &mut Ui| {
                    skeleton_with(ui, SkeletonOptions {
                        avatar: Some(SkeletonAvatar::default()), active: true, title: false,
                        rows: Some(2), ..Default::default()
                    });
                };
                let actions = ["edit", "more"].map(|label| ListAction { label, icon: None, enabled: true });
                let keys: Vec<_> = (0..*count + if pending.is_some() { 3 } else { 0 }).map(|index| index.to_string()).collect();
                let items: Vec<_> = keys.iter().enumerate().map(|(index, key)| {
                    let loaded = index < *count;
                    ListItem {
                        key,
                        title: if loaded { users[index % users.len()] } else { "" },
                        description: if loaded { "Ant Design, a design language for background applications, is refined by Ant UED Team" } else { "" },
                        avatar: loaded.then_some(AvatarItem { label: "U", ..Default::default() }),
                        actions: &actions,
                        presentation: ListItemPresentation {
                            content: Some(if loaded { &render_content } else { &placeholders }),
                            ..Default::default()
                        },
                    }
                }).collect();
                list_items(ui, Id::unique("append list rows"), &items, RichListOptions::default());
                if pending.is_some() {
                    ui.ctx().request_repaint();
                } else {
                    ui.add_space(12.0);
                    ui.vertical_centered(|ui| {
                        if ui.add(Button::new("loading more")).clicked() {
                            *pending = Some(time + 0.6);
                            ui.ctx().request_repaint();
                        }
                    });
                }
            });
        },
        (3, None),
    );
    app.run_steps(3);
    assert_eq!(app.query_all_by_value("content").count(), 3);
    capture(&mut app, "list", "loadmore");
    app.get_by_label("loading more").click();
    app.run_steps(5);
    assert!(app.state().1.is_some());
    assert!(app.query_by_label("loading more").is_none());
    capture(&mut app, "list", "loadmore-loading");
    app.run_steps(43);
    assert_eq!(app.state().0, 6);
    assert_eq!(app.query_all_by_value("content").count(), 6);
    app.get_by_label("loading more");
    capture(&mut app, "list", "loadmore-appended");
}

/// Scroll the two paged lists through their batches, including the finite end marker.
#[test]
fn list_scroll_loading() {
    for virtualized in [false, true] {
        let page_size = if virtualized { 20 } else { 10 };
        let mut app = viewport()
            .with_context_setup(|ctx| {
                support::configure_gallery_fonts(ctx);
                ctx.add_font_provider(std::sync::Arc::new(
                    egui_system_font_provider::SystemFontProvider::new(),
                ));
            })
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(
                move |ui,
                      (count, deadline, previous_offset, feedback): &mut (
                    usize,
                    Option<f64>,
                    f32,
                    Feedback,
                )| {
                    surface(ui, |ui| {
                        let now = ui.input(|input| input.time);
                        let done = !virtualized && *count >= 50;
                        if deadline.is_some_and(|deadline| now >= deadline) {
                            *count += page_size;
                            *deadline = None;
                            if virtualized {
                                feedback.message(
                                    ui.ctx(),
                                    Status::Success,
                                    format!("{page_size} more items loaded!"),
                                );
                            }
                        }
                        let visible_rows =
                            *count + usize::from(!virtualized && (done || deadline.is_some()));
                        let row_height = if virtualized { 47.0 } else { 57.0 };
                        let offset = egui::Frame::new()
                            .stroke(if virtualized {
                                egui::Stroke::NONE
                            } else {
                                egui::Stroke::new(1.0, rgb(0xd9d9d9))
                            })
                            .show(ui, |ui| {
                                listy_with(
                                    ui,
                                    Id::unique("remote rows"),
                                    visible_rows,
                                    ListyOptions {
                                        viewport_height: 400.0,
                                        row_height,
                                        ..Default::default()
                                    },
                                    ListyViewport::default(),
                                    |ui, index| {
                                        if index < *count {
                                            ui.horizontal_centered(|ui| {
                                                avatar_with(
                                                    ui,
                                                    AvatarItem::default(),
                                                    AvatarOptions::default(),
                                                );
                                                ui.vertical(|ui| {
                                                    ui.spacing_mut().item_spacing.y = 0.0;
                                                    typography_link(
                                                        ui,
                                                        &format!("User {:02}", index + 1),
                                                        "https://ant.design",
                                                        false,
                                                    );
                                                    typography(
                                                        ui,
                                                        TextKind::Secondary,
                                                        format!("user{}@example.test", index + 1),
                                                    );
                                                });
                                                typography(ui, TextKind::Body, "Content");
                                            });
                                        } else if done {
                                            typography(
                                                ui,
                                                TextKind::Secondary,
                                                "It is all, nothing more 🤐",
                                            );
                                        } else {
                                            skeleton_with(
                                                ui,
                                                SkeletonOptions {
                                                    avatar: Some(SkeletonAvatar::default()),
                                                    active: true,
                                                    rows: Some(1),
                                                    ..Default::default()
                                                },
                                            );
                                        }
                                    },
                                )
                                .y
                            })
                            .inner;
                        let remaining = *count as f32 * row_height - 400.0 - offset;
                        if !done
                            && deadline.is_none()
                            && offset > *previous_offset
                            && remaining <= 2.0
                        {
                            *deadline = Some(now + 0.6);
                        }
                        *previous_offset = offset;
                        if deadline.is_some() {
                            ui.ctx().request_repaint();
                        }
                    });
                    feedback.show(ui.ctx(), Id::unique("remote list feedback"));
                },
                (page_size, None, 0.0, Feedback::default()),
            );
        let example = if virtualized {
            "virtual-list"
        } else {
            "infinite-load"
        };
        app.run_steps(3);
        assert!(app.query_by_label("User 01").is_some());
        capture(&mut app, "list", example);
        scroll_to_end(&mut app);
        assert!(app.state().1.is_some());
        if !virtualized {
            capture(&mut app, "list", &format!("{example}-loading"));
        }
        app.run_steps(43);
        assert_eq!(app.state().0, 2 * page_size);
        if virtualized {
            app.run_steps(12);
            app.get_by_value("20 more items loaded!");
            capture(&mut app, "list", "virtual-list-success");
        }
        scroll_to_end(&mut app);
        if !virtualized {
            for _ in 0..3 {
                app.run_steps(43);
                scroll_to_end(&mut app);
            }
            app.get_by_value("It is all, nothing more 🤐");
            assert!(app.state().1.is_none());
        } else {
            assert!(app.query_by_label("User 40").is_some());
        }
        capture(&mut app, "list", &format!("{example}-appended"));
    }
}

/// Exercise full-item and handle-only sorting in rows, a grid, and the virtual list.
#[test]
fn list_sorting() {
    for (example, grid, handle, listy) in [
        ("drag-sorting", false, false, false),
        ("drag-sorting-handler", false, true, false),
        ("grid-drag-sorting", true, false, false),
        ("grid-drag-sorting-handler", true, true, false),
        ("drag-sorting", false, true, true),
    ] {
        let component = if listy { "listy" } else { "list" };
        let count = if listy {
            20
        } else if grid {
            6
        } else {
            5
        };
        let mut app = viewport().build_ui_state(
            move |ui, order: &mut Vec<usize>| {
                surface(ui, |ui| {
                    let mut movement = None;
                    let mut row = |ui: &mut Ui, index| {
                        let value = order[index];
                        let title = sortable_row_label(value, grid, listy);
                        let row_height = if grid { 108.0 } else { 46.0 };
                        let width = ui.available_width();
                        let (bounds, _) =
                            ui.allocate_exact_size(vec2(width, row_height), egui::Sense::hover());
                        let inset = if grid { 16.0 } else { 0.0 };
                        let handle_bounds =
                            Rect::from_min_size(bounds.min + vec2(inset, 8.0), vec2(24.0, 24.0));
                        if grid {
                            ui.painter().rect_stroke(
                                bounds,
                                8,
                                egui::Stroke::new(1.0, rgb(0xf0f0f0)),
                                egui::StrokeKind::Inside,
                            );
                            ui.painter().hline(
                                bounds.x_range(),
                                bounds.top() + 56.0,
                                egui::Stroke::new(1.0, rgb(0xf0f0f0)),
                            );
                        } else if !listy {
                            ui.painter().hline(
                                bounds.x_range(),
                                bounds.bottom() - 0.5,
                                egui::Stroke::new(1.0, rgb(0xf0f0f0)),
                            );
                        }
                        if handle {
                            OfficialIcon::find("holder", IconStyle::Outlined)
                                .unwrap()
                                .paint(
                                    ui,
                                    handle_bounds.shrink(4.0),
                                    IconColors {
                                        primary: rgb(0x1f1f1f),
                                        secondary: Color32::TRANSPARENT,
                                    },
                                );
                        }
                        let text_area = Rect::from_min_max(
                            bounds.min
                                + vec2(
                                    inset + if handle { 32.0 } else { 0.0 },
                                    if grid { 16.0 } else { 10.0 },
                                ),
                            bounds.max,
                        );
                        let mut cell = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(text_area)
                                .layout(egui::Layout::top_down(Align::Min)),
                        );
                        typography(
                            &mut cell,
                            if grid {
                                TextKind::Strong
                            } else {
                                TextKind::Body
                            },
                            &title,
                        );
                        if grid {
                            cell.add_space(34.0);
                            typography(&mut cell, TextKind::Body, "Card content");
                        }
                        let result = list_sort_item(
                            ui,
                            ListSortItem {
                                group: Id::unique((component, example)),
                                key: Id::unique(value),
                                index,
                                len: count,
                                label: &format!("Move {value}"),
                                bounds,
                                handle: handle.then_some(handle_bounds),
                            },
                        );
                        movement = movement.or(result);
                    };
                    ui.spacing_mut().item_spacing = vec2(16.0, 0.0);
                    if listy {
                        listy_with(
                            ui,
                            Id::unique("sortable listy"),
                            count,
                            ListyOptions {
                                viewport_height: 400.0,
                                row_height: 46.0,
                                ..Default::default()
                            },
                            ListyViewport::default(),
                            row,
                        )
                        .y;
                    } else if grid {
                        for start in (0..count).step_by(4) {
                            let width = (ui.available_width() - 48.0) / 4.0;
                            ui.horizontal(|ui| {
                                for index in start..(start + 4).min(count) {
                                    ui.allocate_ui_with_layout(
                                        vec2(width, 0.0),
                                        egui::Layout::top_down(Align::Min),
                                        |ui| {
                                            ui.set_width(width);
                                            row(ui, index);
                                        },
                                    );
                                }
                            });
                            ui.add_space(16.0);
                        }
                    } else {
                        for index in 0..count {
                            row(ui, index);
                        }
                    }
                    if let Some(movement) = movement {
                        let item = order.remove(movement.source);
                        order.insert(movement.target, item);
                    }
                });
            },
            (0..count).collect(),
        );
        app.run_steps(3);
        capture(&mut app, component, example);
        let first = app.get_by_label("Move 0").rect().center();
        let third = app.get_by_label("Move 2").rect().center();
        if handle {
            let title = sortable_row_label(0, grid, listy);
            let content = value_bounds(&app, &title)[0].center();
            drag_item(&mut app, content, third);
            assert_eq!(&app.state()[..3], &[0, 1, 2]);
        }
        drag_item(&mut app, first, third);
        assert_eq!(&app.state()[..3], &[1, 2, 0], "{component}/{example}");
        capture(&mut app, component, &format!("{example}-moved"));
        if listy {
            app.get_by_label("Move 0").focus();
            app.run_steps(2);
            for key in [egui::Key::Space, egui::Key::ArrowUp, egui::Key::Space] {
                app.key_press(key);
                app.run_steps(2);
            }
            assert_eq!(&app.state()[..3], &[1, 0, 2]);
            capture(&mut app, component, &format!("{example}-keyboard"));
        }
    }
}

/// Return the row title from the corresponding upstream fixture.
fn sortable_row_label(value: usize, grid: bool, listy: bool) -> String {
    if listy {
        format!("Item {value}")
    } else if grid {
        format!("Title {}", value + 1)
    } else {
        let headlines = [
            "Racing car sprays burning fuel into crowd.",
            "Japanese princess to wed commoner.",
            "Australian walks 100km after outback crash.",
            "Man charged over missing wedding girl.",
            "Los Angeles battles huge wildfires.",
        ];
        format!("{} {}", value + 1, headlines[value])
    }
}

/// Begin a real egui mouse drag and release over the target.
fn drag_item<State>(app: &mut Harness<'_, State>, start: egui::Pos2, end: egui::Pos2) {
    app.hover_at(start);
    app.step();
    app.drag_at(start);
    app.step();
    app.hover_at(start.lerp(end, 0.45));
    app.step();
    app.hover_at(end);
    app.step();
    app.drop_at(end);
    app.run_steps(3);
}

/// Render the actual card cover and compare the idle and hovered elevations.
#[test]
fn card_flexible_content() {
    let mut app = viewport().build_ui_state(
        |ui, texture| {
            surface(ui, |ui| {
                let image = texture
                    .get_or_insert_with(|| reference_texture(ui.ctx(), "card-street-photo.png"));
                let cover_height = 240.0 * image.size()[1] as f32 / image.size()[0] as f32;
                card_presented(
                    ui,
                    "",
                    CardOptions {
                        borderless: true,
                        hoverable: true,
                        width: Some(240.0),
                        ..Default::default()
                    },
                    CardPresentation {
                        cover: Some(CardCover {
                            texture: image.id(),
                            label: "example",
                            height: cover_height,
                        }),
                        ..Default::default()
                    },
                    |ui| card_meta(ui, "Europe Street beat", "www.instagram.com", None),
                );
            });
        },
        None::<egui::TextureHandle>,
    );
    app.run_steps(3);
    let bounds = app.get_by_role_and_label(Role::Image, "example").rect();
    assert_eq!(bounds.width(), 240.0);
    let idle = capture(&mut app, "card", "flexible-content");
    app.hover_at(bounds.center());
    app.run_steps(4);
    let hovered = capture(&mut app, "card", "flexible-content-hover");
    assert_ne!(idle, hovered);
}

/// Show custom Card styles with independent Meta and action ink and use the colored actions.
#[test]
fn card_style_class() {
    let mut app = viewport().build_ui_state(
        |ui,
         (activation, image): &mut (
            Option<(usize, CardActivation)>,
            Option<egui::TextureHandle>,
        )| {
            let image = image
                .get_or_insert_with(|| reference_texture(ui.ctx(), "card-style-avatar.png"))
                .id();
            surface(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.horizontal(|ui| {
                    for (index, title) in ["Object Card", "Function Card"].into_iter().enumerate() {
                        let ink = (index == 1).then_some(rgb(0xa7aae1));
                        let actions = [
                            ("Favorite", "heart"),
                            ("Share", "share-alt"),
                            ("Edit", "edit"),
                        ]
                        .map(|(label, icon)| CardAction {
                            label,
                            icon: OfficialIcon::find(icon, IconStyle::Outlined),
                            enabled: true,
                        });
                        let card = card_presented(
                            ui,
                            title,
                            CardOptions {
                                width: Some(300.0),
                                borderless: index == 0,
                                ..Default::default()
                            },
                            CardPresentation {
                                extra: Some(CardAction {
                                    label: "More",
                                    icon: None,
                                    enabled: true,
                                }),
                                actions: &actions,
                                style: CardStyle {
                                    border_color: Some(if index == 0 {
                                        rgb(0xf0f0f0)
                                    } else {
                                        rgb(0x696fc7)
                                    }),
                                    shadow: Some(egui::epaint::Shadow {
                                        offset: [0, 2],
                                        blur: 8,
                                        spread: 0,
                                        color: ink.unwrap_or_else(|| Color32::from_black_alpha(15)),
                                    }),
                                    title_color: ink,
                                    title_weight: Some(500.0),
                                    hide_header_rule: true,
                                    body_top: Some(0),
                                    extra_color: Some(
                                        ink.unwrap_or(Theme::current(ui).primary.normal),
                                    ),
                                    action_colors: &[rgb(0xff6b6b), rgb(0x4ecdc4), rgb(0x45b7d1)],
                                },
                                ..Default::default()
                            },
                            |ui| {
                                card_meta_styled(
                                    ui,
                                    &format!("{title} Meta title"),
                                    "This is the description",
                                    Some(AvatarItem {
                                        label: "A",
                                        image: Some(image),
                                        background: Some(rgb(0xf2edfe)),
                                        color: Some(rgb(0x696fc7)),
                                        ..Default::default()
                                    }),
                                    CardMetaStyle {
                                        title_color: ink,
                                        description_color: ink,
                                    },
                                );
                            },
                        );
                        if let Some(action) = card.activation {
                            *activation = Some((index, action));
                        }
                    }
                });
            });
        },
        (None, None),
    );
    app.run_steps(3);
    let shot = capture(&mut app, "card", "style-class");
    assert!(shot.pixels().any(|pixel| pixel.0 == [105, 111, 199, 255]));
    // The outline is thin enough that a pixel can contain both ink and white.
    assert!(shot.pixels().any(|pixel| {
        let [red, green, blue, alpha] = pixel.0;
        red >= 250 && green == blue && (107..=170).contains(&green) && alpha == 255
    }));
    let actions: Vec<_> = app.query_all_by_label("Share").collect();
    assert_eq!(actions.len(), 2);
    actions[1].click();
    app.run_steps(3);
    assert_eq!(app.state().0, Some((1, CardActivation::Action(1))));
}

/// Populate Masonry with the reference photos and verify sizing after the images resolve.
#[test]
fn masonry_reference_images() {
    for example in ["basic", "image"] {
        let pictures_only = example == "image";
        let mut app = viewport().with_size([760.0, 980.0]).build_ui_state(
            move |ui, (textures, ready): &mut (Vec<egui::TextureHandle>, bool)| {
                if *ready && textures.is_empty() {
                    let indexes: Vec<_> = if pictures_only {
                        (0..16).collect()
                    } else {
                        vec![11]
                    };
                    textures.extend(indexes.into_iter().map(|index| {
                        reference_texture(ui.ctx(), &format!("masonry-images/{index}.png"))
                    }));
                }
                surface(ui, |ui| {
                    let fixed_heights = [
                        150.0, 50.0, 90.0, 70.0, 110.0, 150.0, 130.0, 80.0, 50.0, 90.0, 100.0,
                        150.0, 60.0, 50.0, 80.0,
                    ];
                    let items: Vec<_> = (0..if pictures_only { 16 } else { 15 })
                        .map(|index| MasonryMeasuredItem {
                            key: Id::unique(index),
                            height: if pictures_only || index == 4 {
                                None
                            } else {
                                Some(fixed_heights[index])
                            },
                            column: None,
                        })
                        .collect();
                    masonry_measured(
                        ui,
                        Id::unique("reference images"),
                        MasonryOptions {
                            columns: MasonryResponsive::Fixed(4),
                            horizontal_gap: MasonryResponsive::Fixed(16.0),
                            vertical_gap: None,
                        },
                        &items,
                        true,
                        |ui, index| {
                            let width = ui.available_width();
                            if pictures_only {
                                let label = format!("Photo {}", index + 1);
                                let image = textures.get(index);
                                let height = image.map_or(60.0, |image| {
                                    width * image.size()[1] as f32 / image.size()[0] as f32
                                });
                                image_content(
                                    ui,
                                    Id::unique(("photo", index)),
                                    ImageContent {
                                        source: image.map_or(ImageSource::Loading(None), |image| {
                                            ImageSource::Loaded(image.id())
                                        }),
                                        fallback: None,
                                        placeholder: None,
                                        size: vec2(width, height),
                                        label: &label,
                                    },
                                    &mut false,
                                    ImageOptions {
                                        preview: false,
                                        cover: false,
                                        ..Default::default()
                                    },
                                    ImagePreviewPresentation::default(),
                                );
                            } else if index == 4 {
                                let image = textures.first();
                                card_presented(
                                    ui,
                                    "",
                                    CardOptions {
                                        size: Some(Size::Small),
                                        width: Some(width),
                                        ..Default::default()
                                    },
                                    CardPresentation {
                                        cover: image.map(|image| CardCover {
                                            texture: image.id(),
                                            label: "food",
                                            height: width * image.size()[1] as f32
                                                / image.size()[0] as f32,
                                        }),
                                        ..Default::default()
                                    },
                                    |ui| card_meta(ui, "I'm Special", "Let's have a meal", None),
                                );
                            } else {
                                card_with(
                                    ui,
                                    "",
                                    CardOptions {
                                        size: Some(Size::Small),
                                        width: Some(width),
                                        ..Default::default()
                                    },
                                    |ui| {
                                        ui.set_min_height(fixed_heights[index] - 26.0);
                                        typography(ui, TextKind::Body, (index + 1).to_string());
                                    },
                                );
                            }
                        },
                    );
                });
            },
            (Vec::new(), false),
        );
        app.run_steps(6);
        let before = if pictures_only {
            app.get_by_label("Photo 5").rect().top()
        } else {
            value_bounds(&app, "Let's have a meal")[0].top()
        };
        if pictures_only {
            capture(&mut app, "masonry", "image-loading");
        }
        app.state_mut().1 = true;
        app.run_steps(6);
        let after = if pictures_only {
            app.get_by_label("Photo 5").rect().top()
        } else {
            value_bounds(&app, "Let's have a meal")[0].top()
        };
        assert!(after > before + 20.0, "{example}: {before} to {after}");
        capture(&mut app, "masonry", example);
    }
}

/// Load a local reference fixture when available. Use a sample texture for offline E2E execution.
fn reference_texture(ctx: &egui::Context, name: &str) -> egui::TextureHandle {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/egui-antd/reference/antd-6.7.2");
    let image = image::open(root.join(name))
        .ok()
        .map(|decoded| {
            let rgba = decoded.to_rgba8();
            egui::ColorImage::from_rgba_unmultiplied(
                [rgba.width() as usize, rgba.height() as usize],
                rgba.as_raw(),
            )
        })
        .unwrap_or_else(|| egui::ColorImage::filled([48, 61], rgb(0x6983ac)));
    ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
}

/// Feed the list a full mouse-wheel scroll over its viewport.
fn scroll_to_end<State>(app: &mut Harness<'_, State>) {
    app.hover_at(egui::pos2(190.0, 180.0));
    app.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -3800.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    app.run_steps(5);
}

/// Use the shared platform font and offscreen rendering size.
fn viewport<State>() -> HarnessBuilder<State> {
    Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([760.0, 600.0])
        .with_render_cursor(false)
        .with_context_setup(support::configure_gallery_fonts)
}

/// Paint a white background and apply sixteen points of content inset.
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

/// Read bounding rectangles for a visible textual value in paint order.
fn value_bounds<State>(app: &Harness<'_, State>, value: &str) -> Vec<Rect> {
    let mut bounds: Vec<_> = app
        .query_all_by_value(value)
        .map(|node| node.rect())
        .collect();
    bounds.sort_by(|left, right| left.top().total_cmp(&right.top()));
    bounds
}

/// Convert one CSS hex color to egui RGB.
fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Render to a real image and update the example directory.
fn capture<State>(
    app: &mut Harness<'_, State>,
    component: &str,
    example: &str,
) -> image::RgbaImage {
    let shot = app.render().expect("render display fixture");
    if let Some(directory) = std::env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = std::path::PathBuf::from(directory).join(component);
        std::fs::create_dir_all(&directory).expect("create component screenshots");
        shot.save(directory.join(format!("official-{example}.png")))
            .expect("save display fixture");
    }
    shot
}
