use std::{borrow::Cow, collections::BTreeSet};

use egui::{Color32, Frame, Rect, Stroke, Ui, pos2, vec2};
use egui_antd::{
    BreadcrumbContent, BreadcrumbItem, BreadcrumbOptions, BreadcrumbRender, BreadcrumbRenderTarget,
    ComponentDefaults, ComponentTokens, ConfigProvider, IconStyle, InlineMenuOptions, MenuEntry,
    MenuPresentation, OfficialIcon, StepItem, StepsOptions, StepsType, TabBar, TabBarExtras,
    TabEvent, TabItem, TabKind, TabPlacement, TabsOptions, TabsTokens, TextKind, Theme,
    affix_in_scroll, breadcrumb_with, inline_menu_with, steps_with, tabs_with, typography,
};

/// Resolve an RGB token. Example: #1890ff is the blue styling sample.
fn color(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

/// Draw a dashed root border after measuring the hosted controls. Example: Steps Navigation uses a blue border.
fn dashed(ui: &mut Ui, fill: Color32, outline: Color32, content: impl FnOnce(&mut Ui)) {
    let result = Frame::new().fill(fill).inner_margin(16).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        content(ui);
    });
    let bounds = result.response.rect.shrink(1.0);
    let path = [
        bounds.left_top(),
        bounds.right_top(),
        bounds.right_bottom(),
        bounds.left_bottom(),
        bounds.left_top(),
    ];
    ui.painter().extend(egui::Shape::dashed_line(
        &path,
        Stroke::new(2.0, outline),
        7.0,
        4.0,
    ));
}

/// Demonstrate root styling on ordinary and Navigation Steps. Example: the navigation border is blue.
pub fn steps_styles(ui: &mut Ui) {
    let items = ["Finished", "In Progress", "Waiting"].map(|title| StepItem {
        content: Some("This is a content."),
        ..StepItem::new(title)
    });
    for (kind, outline) in [
        (StepsType::Default, 0xd9d9d9),
        (StepsType::Navigation, 0x1890ff),
    ] {
        dashed(ui, Color32::TRANSPARENT, color(outline), |ui| {
            steps_with(
                ui,
                &items,
                1,
                StepsOptions {
                    kind,
                    marker_radius_ratio: (kind == StepsType::Default).then_some(0.3),
                    content_italic: kind == StepsType::Default,
                    ..Default::default()
                },
                None,
            );
        });
        ui.add_space(12.0);
    }
}

/// Show runtime tab selection with centered headings, icon headings, a pinned bar, or semantic samples.
pub fn tabs_case(ui: &mut Ui, example: usize) {
    if example == 3 {
        let id = ui.make_persistent_id("sticky tabs scroll");
        let view = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 290.0));
        ui.spacing_mut().scroll.fade.strength = 0.0;
        egui::ScrollArea::vertical()
            .id_salt(id)
            .max_height(view.height())
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.add_space(108.0);
                let sticky = |ui: &mut Ui, bar: &mut TabBar<'_, '_>| {
                    let mut target = view;
                    target.min.y += 64.0;
                    let size = vec2(view.width(), 46.0);
                    affix_in_scroll(
                        ui,
                        id.with("tab bar"),
                        size,
                        egui_antd::AffixOptions {
                            target: Some(target),
                            ..Default::default()
                        },
                        |ui| {
                            Frame::new()
                                .fill(Theme::current(ui).surface)
                                .show(ui, |ui| bar.default_bar(ui));
                        },
                    );
                };
                tabs_sample(
                    ui,
                    "sticky",
                    TabsOptions {
                        render_tab_bar: Some(&sticky),
                        ..Default::default()
                    },
                    false,
                    false,
                );
                ui.add_space(470.0);
            });
        return;
    }
    if example == 4 {
        let blue = color(0x1890ff);
        dashed(ui, Color32::TRANSPARENT, Theme::current(ui).border, |ui| {
            let bar = |ui: &mut Ui, bar: &mut TabBar<'_, '_>| {
                Frame::new()
                    .fill(Color32::from_gray(249))
                    .show(ui, |ui| bar.default_bar(ui));
            };
            ConfigProvider::new(Theme::current(ui)).show_with(
                ui,
                egui_antd::ThemeMetrics::current(ui),
                ComponentTokens {
                    tabs: Some(TabsTokens {
                        ink_bar_color: Some(Color32::from_rgba_unmultiplied(255, 77, 79, 77)),
                        item_color: Some(blue),
                        horizontal_item_padding: Some(vec2(10.0, 6.0)),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                ComponentDefaults::default(),
                |ui| {
                    tabs_sample(
                        ui,
                        "object",
                        TabsOptions {
                            render_tab_bar: Some(&bar),
                            indicator_thickness: Some(4.0),
                            heading_weight: Some(700.0),
                            ..Default::default()
                        },
                        false,
                        true,
                    )
                },
            );
        });
        ui.add_space(20.0);
        dashed(ui, Color32::from_gray(251), color(0xd9d9d9), |ui| {
            tabs_sample(
                ui,
                "function",
                TabsOptions {
                    kind: TabKind::Card,
                    placement: TabPlacement::Start,
                    ..Default::default()
                },
                false,
                false,
            );
        });
        return;
    }
    tabs_sample(
        ui,
        if example == 1 { "centered" } else { "icon" },
        TabsOptions {
            centered: example == 1,
            ..Default::default()
        },
        example == 2,
        false,
    );
}

/// Render three keyed tab panels. Example: choosing Tab 2 shows Content of Tab Pane 2.
fn tabs_sample(ui: &mut Ui, scope: &str, options: TabsOptions<'_>, icons: bool, styled: bool) {
    ui.push_id(scope, |ui| {
        let id = ui.make_persistent_id("active tab");
        let mut active = ui
            .data(|data| data.get_temp::<&'static str>(id))
            .unwrap_or("1");
        let items = [
            ("1", "Tab 1", "apple"),
            ("2", "Tab 2", "android"),
            ("3", "Tab 3", "heart"),
        ]
        .map(|(key, label, icon)| TabItem {
            icon: icons
                .then(|| OfficialIcon::find(icon, IconStyle::Outlined))
                .flatten(),
            ..TabItem::new(key, label)
        });
        let (_, event) = tabs_with(
            ui,
            &items,
            Some(active),
            options,
            TabBarExtras::default(),
            |ui, key| {
                Frame::new()
                    .fill(if styled {
                        color(0xeaf9ff)
                    } else {
                        Color32::TRANSPARENT
                    })
                    .inner_margin(if styled { 16 } else { 0 })
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        typography(
                            ui,
                            TextKind::Body,
                            if icons {
                                format!("Tab {key}")
                            } else {
                                format!("Content of Tab Pane {key}")
                            },
                        );
                    });
            },
        );
        if let Some(TabEvent::Select(key)) = event {
            active = key;
            ui.ctx().request_repaint();
        }
        ui.data_mut(|data| data.insert_temp(id, active));
    });
}

/// Draw the two- and three-item styled trails. Example: the longer trail evaluates to a violet item color.
pub fn breadcrumb_styles(ui: &mut Ui) {
    let entries = [
        BreadcrumbItem::Page {
            label: "Ant Design",
            icon: None,
            href: None,
            clickable: false,
            menu: &[],
        },
        BreadcrumbItem::Page {
            label: "Component",
            icon: None,
            href: Some("#component"),
            clickable: true,
            menu: &[],
        },
        BreadcrumbItem::Page {
            label: "Breadcrumb",
            icon: None,
            href: None,
            clickable: false,
            menu: &[],
        },
    ];
    for count in [2, 3] {
        let (outline, ink) = if count == 2 {
            (0xf0f0f0, 0x1890ff)
        } else {
            (0xf5efff, 0x8f87f1)
        };
        Frame::new()
            .inner_margin(8)
            .corner_radius(4)
            .stroke(Stroke::new(1.0, color(outline)))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                let font = egui_antd::ThemeMetrics::current(ui).font(egui_antd::Size::Middle);
                let painter = ui.painter().clone();
                breadcrumb_with(
                    ui,
                    &entries[..count],
                    BreadcrumbOptions::default(),
                    |context| {
                        let BreadcrumbItem::Page { label, .. } = context.item else {
                            return None;
                        };
                        let font = font.clone();
                        let width = painter
                            .layout_no_wrap(label.to_owned(), font.clone(), color(ink))
                            .size()
                            .x;
                        Some(BreadcrumbRender {
                            label: Cow::Borrowed(label),
                            target: BreadcrumbRenderTarget::Original,
                            content: Some(BreadcrumbContent {
                                width,
                                paint: Box::new(move |ui, paint| {
                                    ui.painter().text(
                                        pos2(paint.rect.left(), paint.rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        label,
                                        font,
                                        color(ink),
                                    );
                                }),
                            }),
                        })
                    },
                );
            });
        ui.add_space(12.0);
    }
}

/// An inline menu with a selected nested option. Example: opening Navigation One closes Navigation Two.
pub fn menu_cases(ui: &mut Ui, styled: bool) {
    let subtree = [
        MenuEntry::item("231", "Option 1"),
        MenuEntry::item("232", "Option 2"),
        MenuEntry::item("233", "Option 3"),
    ];
    let entries = [
        MenuEntry::SubMenu {
            key: "one",
            label: "Navigation One",
            icon: OfficialIcon::find("mail", IconStyle::Outlined),
            disabled: false,
            children: &[
                MenuEntry::item("11", "Option 1"),
                MenuEntry::item("12", "Option 2"),
                MenuEntry::item("13", "Option 3"),
                MenuEntry::item("14", "Option 4"),
            ],
        },
        MenuEntry::SubMenu {
            key: "two",
            label: "Navigation Two",
            icon: OfficialIcon::find("appstore", IconStyle::Outlined),
            disabled: false,
            children: &[
                MenuEntry::item("21", "Option 1"),
                MenuEntry::item("22", "Option 2"),
                MenuEntry::SubMenu {
                    key: "23",
                    label: "Submenu",
                    icon: None,
                    disabled: false,
                    children: &subtree,
                },
                MenuEntry::SubMenu {
                    key: "24",
                    label: "Submenu 2",
                    icon: None,
                    disabled: false,
                    children: &[
                        MenuEntry::item("241", "Option 1"),
                        MenuEntry::item("242", "Option 2"),
                        MenuEntry::item("243", "Option 3"),
                    ],
                },
            ],
        },
        MenuEntry::SubMenu {
            key: "three",
            label: "Navigation Three",
            icon: OfficialIcon::find("setting", IconStyle::Outlined),
            disabled: false,
            children: &[
                MenuEntry::item("31", "Option 1"),
                MenuEntry::item("32", "Option 2"),
                MenuEntry::item("33", "Option 3"),
                MenuEntry::item("34", "Option 4"),
            ],
        },
    ];
    if styled {
        let menus = [
            MenuEntry::SubMenu {
                key: "one",
                label: "Navigation One",
                icon: None,
                disabled: false,
                children: &[MenuEntry::Group {
                    label: "Item 1",
                    children: &[
                        MenuEntry::item("1", "Option 1"),
                        MenuEntry::item("2", "Option 2"),
                    ],
                }],
            },
            MenuEntry::item("two", "Navigation Two"),
        ];
        for (index, background) in [Color32::WHITE, color(0xf6fbff)].into_iter().enumerate() {
            Frame::new()
                .fill(background)
                .inner_margin(8)
                .corner_radius(4)
                .stroke(Stroke::new(1.0, color(0xf0f0f0)))
                .show(ui, |ui| {
                    let mut theme = Theme::current(ui);
                    theme.text = color(0x1677ff);
                    theme.surface = background;
                    let width = ui.available_width().min(582.0);
                    ui.set_min_width(width);
                    ConfigProvider::new(theme).show(ui, |ui| {
                        if index == 0 {
                            egui_antd::menu_with(
                                ui,
                                ui.scope_id().with("styled popup"),
                                &menus,
                                &BTreeSet::new(),
                                egui_antd::MenuOptions {
                                    width: Some(width),
                                    ..Default::default()
                                },
                                egui_antd::MenuPresentation::default(),
                            );
                        } else {
                            inline_accordion(ui, "styled inline", &menus, width);
                        }
                    });
                });
            ui.add_space(12.0);
        }
    } else {
        inline_accordion(ui, "sider current", &entries, 256.0);
    }
}

/// Keep at most one open root branch. Example: toggling two collapses the previously open branch.
fn inline_accordion(ui: &mut Ui, scope: &str, entries: &[MenuEntry<'_>], width: f32) {
    let id = ui.make_persistent_id(scope);
    let (mut selected, mut open) = ui
        .data(|data| data.get_temp::<(BTreeSet<String>, BTreeSet<String>)>(id))
        .unwrap_or_else(|| {
            if scope == "sider current" {
                (
                    BTreeSet::from(["231".into()]),
                    BTreeSet::from(["two".into(), "23".into()]),
                )
            } else {
                Default::default()
            }
        });
    let action = inline_menu_with(
        ui,
        id,
        entries,
        &selected,
        &open,
        InlineMenuOptions {
            width,
            ..Default::default()
        },
        MenuPresentation::default(),
    );
    if let Some(selection) = action.selection {
        selected = selection.selected_keys;
    }
    if let Some(mut next) = action.open_keys {
        if let Some(key @ ("one" | "two" | "three")) = action.title_click {
            let enabled = next.contains(key);
            next.retain(|branch| branch == key && enabled);
        }
        open = next;
        ui.ctx().request_repaint();
    }
    ui.data_mut(|data| data.insert_temp(id, (selected, open)));
}
