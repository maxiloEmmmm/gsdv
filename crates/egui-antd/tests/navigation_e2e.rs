use std::{collections::BTreeSet, env, fs, path::PathBuf, time::Duration};

#[cfg(feature = "gallery")]
use egui_antd::gallery as ui;

use egui::{Color32, Key, Role, Ui, pos2};
use egui_antd::{
    BreadcrumbEvent, BreadcrumbItem, BreadcrumbOptions, DropdownSelection, MenuPresentation,
    TabBarExtras, breadcrumb_with,
};
use egui_antd::{
    Button, IconStyle, MenuEntry, OfficialIcon, TextKind, dropdown, inline_menu, menu, pagination,
    steps, tabs, typography,
};
use egui_antd::{InlineMenuOptions, MenuChanges, inline_menu_with};
use egui_antd::{PaginationMode, PaginationOptions, PaginationState, pagination_with};
use egui_antd::{
    StepItem, StepStatus, StepsOptions, StepsOrientation, StepsTitlePlacement, StepsType,
    StepsVariant, steps_with,
};
use egui_antd::{TabBarSlot, TabEvent, TabItem, TabKind, TabPlacement, TabsOptions, tabs_with};
use egui_antd::{active_anchor, anchor_with_active};
use egui_antd::{active_anchor_with_offsets, anchor_horizontal, scroll_to_anchor_with_offset};

use egui_antd::{
    CarouselAutoplay, CarouselChanges, CarouselCommand, CarouselDotPlacement, CarouselEasing,
    CarouselEffect, CarouselOptions, carousel_with,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

/// Reserve both extra slots while scrolling and activate their controls independently.
#[test]
fn tabs_reserve_extra_content_outside_the_overflow_viewport() {
    let mut gallery = Harness::builder()
        .with_size([440.0, 220.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (selected, actions)| {
                white_surface(ui);
                let items = [
                    TabItem::new("summary", "Summary"),
                    TabItem::new("activity", "Activity"),
                    TabItem::new("settings", "Settings"),
                    TabItem::new("members", "Members"),
                    TabItem::new("reports", "Reports"),
                ];
                let mut refresh = false;
                let mut export = false;
                let (_, event) = tabs_with(
                    ui,
                    &items,
                    Some(selected),
                    TabsOptions::default(),
                    TabBarExtras {
                        leading: Some(TabBarSlot {
                            size: egui::vec2(92.0, 32.0),
                            content: &mut |ui| {
                                refresh = ui.add(Button::new("Refresh")).clicked();
                            },
                        }),
                        trailing: Some(TabBarSlot {
                            size: egui::vec2(74.0, 32.0),
                            content: &mut |ui| {
                                export = ui.add(Button::new("Export")).clicked();
                            },
                        }),
                    },
                    |ui, key| typography(ui, TextKind::Body, key),
                );
                if let Some(TabEvent::Select(key)) = event {
                    *selected = key;
                }
                if refresh {
                    actions.push("refresh");
                }
                if export {
                    actions.push("export");
                }
            },
            ("summary", Vec::<&'static str>::new()),
        );
    gallery.run_steps(3);
    let left = gallery.get_by_label("Refresh").rect();
    let right = gallery.get_by_label("Export").rect();
    let summary = gallery.get_by_role_and_label(Role::Tab, "Summary").rect();
    let more = gallery.get_by_label("More tabs").rect();
    assert!(left.right() <= summary.left());
    assert!(more.right() <= right.left());
    capture(&mut gallery, "tabs", "80-extra-actions");

    gallery.get_by_label("Refresh").click();
    gallery.run_steps(3);
    gallery.get_by_label("Export").focus();
    gallery.run_steps(2);
    press(&mut gallery, Key::Enter);
    assert_eq!(gallery.state().1, ["refresh", "export"]);
    assert_eq!(gallery.state().0, "summary");

    gallery.get_by_label("More tabs").click();
    gallery.run_steps(3);
    gallery
        .get_by_role_and_label(Role::ListBoxOption, "Reports")
        .click();
    gallery.run_steps(3);
    assert_eq!(gallery.state().0, "reports");
    assert_eq!(gallery.get_by_label("Refresh").rect(), left);
    assert_eq!(gallery.get_by_label("Export").rect(), right);
    capture(&mut gallery, "tabs", "81-extra-actions-after-overflow");
}

/// Keep tabs aligned to the chosen panel edge and navigate vertical bars using Down.
#[test]
fn tabs_place_the_strip_around_the_panel() {
    let mut gallery = Harness::builder()
        .with_size([500.0, 300.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (placement, selected)| {
                white_surface(ui);
                let items = [
                    TabItem::new("one", "Tab 1"),
                    TabItem::new("two", "Tab 2"),
                    TabItem::new("three", "Tab 3"),
                ];
                let (_, event) = tabs_with(
                    ui,
                    &items,
                    Some(selected),
                    TabsOptions {
                        placement: *placement,
                        ..Default::default()
                    },
                    TabBarExtras::default(),
                    |ui, key| {
                        typography(
                            ui,
                            TextKind::Body,
                            format!(
                                "Content of Tab {}",
                                match key {
                                    "one" => 1,
                                    "two" => 2,
                                    _ => 3,
                                }
                            ),
                        )
                    },
                );
                if let Some(TabEvent::Select(key)) = event {
                    *selected = key;
                }
            },
            (TabPlacement::Start, "one"),
        );
    gallery.run_steps(3);
    let tab = gallery.get_by_role_and_label(Role::Tab, "Tab 1");
    let first = tab.rect();
    let second = gallery.get_by_role_and_label(Role::Tab, "Tab 2").rect();
    let panel = gallery.get_by_label("Content of Tab 1").rect();
    assert!(panel.left() - first.right() >= 23.0, "{panel:?}, {first:?}");
    assert_eq!(second.top() - first.bottom(), 16.0);
    let image = capture(&mut gallery, "tabs", "70-placement-start");
    let ink = first.right_center() - egui::vec2(1.0, 0.0);
    assert_eq!(
        image.get_pixel(ink.x as u32, ink.y as u32).0,
        [22, 119, 255, 255]
    );
    gallery.get_by_role_and_label(Role::Tab, "Tab 1").focus();
    gallery.run_steps(2);
    press(&mut gallery, Key::ArrowDown);
    assert!(
        gallery
            .get_by_role_and_label(Role::Tab, "Tab 2")
            .is_focused()
    );
    assert_eq!(gallery.state().1, "one");
    press(&mut gallery, Key::Enter);
    assert_eq!(gallery.state().1, "two");
    gallery.state_mut().0 = TabPlacement::End;
    gallery.run_steps(3);
    let tab = gallery.get_by_role_and_label(Role::Tab, "Tab 2").rect();
    let panel = gallery.get_by_label("Content of Tab 2").rect();
    assert!(panel.right() < tab.left(), "{panel:?}, {tab:?}");
    capture(&mut gallery, "tabs", "71-placement-end");
    gallery.state_mut().0 = TabPlacement::Bottom;
    gallery.run_steps(3);
    let tab = gallery.get_by_role_and_label(Role::Tab, "Tab 2").rect();
    let panel = gallery.get_by_label("Content of Tab 2").rect();
    assert!(tab.top() - panel.bottom() >= 15.0, "{panel:?}, {tab:?}");
    let image = capture(&mut gallery, "tabs", "72-placement-bottom");
    let ink = tab.center_top() + egui::vec2(0.0, 1.0);
    assert_eq!(
        image.get_pixel(ink.x as u32, ink.y as u32).0,
        [22, 119, 255, 255]
    );
}

/// Select a vertically clipped tab from the overflow menu and reveal it in the column.
#[test]
fn tabs_reveal_vertical_overflow_selection() {
    let mut gallery = Harness::builder()
        .with_size([440.0, 190.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, selected| {
                white_surface(ui);
                let items = [
                    TabItem::new("one", "Tab 1"),
                    TabItem::new("two", "Tab 2"),
                    TabItem::new("three", "Tab 3"),
                    TabItem::new("four", "Tab 4"),
                    TabItem::new("five", "Tab 5"),
                ];
                let (_, event) = tabs_with(
                    ui,
                    &items,
                    Some(selected),
                    TabsOptions {
                        placement: TabPlacement::Start,
                        ..Default::default()
                    },
                    TabBarExtras::default(),
                    |ui, key| typography(ui, TextKind::Body, key),
                );
                if let Some(TabEvent::Select(key)) = event {
                    *selected = key;
                }
            },
            "one",
        );
    gallery.run_steps(3);
    assert!(
        gallery
            .query_by_role_and_label(Role::Tab, "Tab 5")
            .is_none()
    );
    gallery.get_by_label("More tabs").hover();
    gallery.run_steps(16);
    gallery
        .get_by_role_and_label(Role::ListBoxOption, "Tab 5")
        .click();
    gallery.run_steps(3);
    assert_eq!(*gallery.state(), "five");
    let last = gallery.get_by_role_and_label(Role::Tab, "Tab 5");
    assert!(last.is_focused());
    assert!(last.rect().bottom() <= gallery.get_by_label("More tabs").rect().top());
    capture(&mut gallery, "tabs", "76-placement-start-overflow");
}

/// Apply inherited sizes to both tab entry points while retaining an explicit middle override.
#[test]
fn tabs_inherit_provider_size_and_keep_a_middle_override() {
    use egui_antd::{
        ComponentDefaults, ComponentTokens, ConfigProvider, Size, Theme, ThemeMetrics,
    };

    let mut gallery = Harness::builder()
        .with_size([580.0, 300.0])
        .with_theme(egui::Theme::Light)
        .build_ui(|ui| {
            white_surface(ui);
            ConfigProvider::new(Theme::LIGHT).show_with(
                ui,
                ThemeMetrics::NORMAL,
                ComponentTokens::default(),
                ComponentDefaults {
                    size: Some(Size::Small),
                    ..Default::default()
                },
                |ui| {
                    tabs(ui, &["Inherited labels"], &mut 0, |_, _| {});
                    tabs_with(
                        ui,
                        &[TabItem::new("small", "Inherited card")],
                        Some("small"),
                        TabsOptions {
                            kind: TabKind::Card,
                            ..Default::default()
                        },
                        TabBarExtras::default(),
                        |_, _| {},
                    );
                    tabs_with(
                        ui,
                        &[TabItem::new("middle", "Explicit medium card")],
                        Some("middle"),
                        TabsOptions {
                            kind: TabKind::Card,
                            size: Some(Size::Middle),
                            ..Default::default()
                        },
                        TabBarExtras::default(),
                        |_, _| {},
                    );
                },
            );
            tabs(ui, &["Outside provider"], &mut 0, |_, _| {});
        });
    gallery.run_steps(3);
    for (title, height) in [
        ("Inherited labels", 38.0),
        ("Inherited card", 32.0),
        ("Explicit medium card", 40.0),
        ("Outside provider", 46.0),
    ] {
        assert_eq!(
            gallery
                .get_by_role_and_label(Role::Tab, title)
                .rect()
                .height(),
            height
        );
    }
    capture(&mut gallery, "tabs", "60-provider-size");
}

/// Move keyboard focus separately from tab selection. Example: Right focuses Activity and Enter activates it.
#[test]
fn tabs_follow_the_keyboard_and_paint_the_indicator() {
    let mut tabs_ui = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, current| {
                white_surface(ui);
                tabs(
                    ui,
                    &["Summary", "Activity", "Settings"],
                    current,
                    |ui, index| {
                        typography(
                            ui,
                            TextKind::Body,
                            ["Project summary", "Recent activity", "Project settings"][index],
                        );
                    },
                );
            },
            0_usize,
        );
    tabs_ui.run_steps(3);
    let summary = tabs_ui.get_by_role_and_label(Role::Tab, "Summary");
    let summary_rect = summary.rect();
    let activity_rect = tabs_ui.get_by_role_and_label(Role::Tab, "Activity").rect();
    assert_eq!(summary_rect.height(), 46.0);
    assert_eq!(activity_rect.left() - summary_rect.right(), 32.0);
    summary.focus();
    tabs_ui.run_steps(2);
    press(&mut tabs_ui, Key::ArrowRight);
    assert!(
        tabs_ui
            .get_by_role_and_label(Role::Tab, "Activity")
            .is_focused()
    );
    assert_eq!(*tabs_ui.state(), 0);
    press(&mut tabs_ui, Key::Enter);
    assert_eq!(*tabs_ui.state(), 1);
    assert_eq!(
        tabs_ui
            .get_by_role_and_label(Role::Tab, "Activity")
            .accesskit_node()
            .is_selected(),
        Some(true),
    );
    let image = capture(&mut tabs_ui, "tabs", "30-keyboard-activity");
    let ink = pos2(activity_rect.center().x, activity_rect.bottom() - 1.0);
    assert_eq!(
        image.get_pixel(ink.x as u32, ink.y as u32).0,
        [22, 119, 255, 255]
    );
    press(&mut tabs_ui, Key::End);
    assert!(
        tabs_ui
            .get_by_role_and_label(Role::Tab, "Settings")
            .is_focused()
    );
    press(&mut tabs_ui, Key::ArrowRight);
    assert!(
        tabs_ui
            .get_by_role_and_label(Role::Tab, "Summary")
            .is_focused()
    );
    press(&mut tabs_ui, Key::Space);
    assert_eq!(*tabs_ui.state(), 0);
}

/// Exercise editable tab changes through pointer and keyboard events with caller-owned state.
#[test]
fn tabs_edit_cards_and_skip_disabled_tabs() {
    let initial = ["1", "2", "3", "disabled"];
    let mut gallery = Harness::builder()
        .with_size([540.0, 300.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (keys, active, hide_add, edits, accepts)| {
                white_surface(ui);
                let items: Vec<_> = keys
                    .iter()
                    .map(|&key| TabItem {
                        disabled: key == "disabled",
                        closable: key != "3",
                        ..TabItem::new(
                            key,
                            match key {
                                "1" => "Tab 1",
                                "2" => "Tab 2",
                                "3" => "Tab 3",
                                "disabled" => "Disabled",
                                _ => "New Tab",
                            },
                        )
                    })
                    .collect();
                let (_, event) = tabs_with(
                    ui,
                    &items,
                    *active,
                    TabsOptions {
                        kind: TabKind::EditableCard,
                        hide_add: *hide_add,
                        ..TabsOptions::default()
                    },
                    TabBarExtras::default(),
                    |ui, key| {
                        typography(ui, TextKind::Body, format!("Content of tab {key}"));
                    },
                );
                if let Some(event) = event {
                    edits.push(event);
                }
                if *accepts {
                    match event {
                        Some(TabEvent::Add) => {
                            keys.push("new");
                            *active = Some("new");
                        }
                        Some(TabEvent::Remove(key)) => {
                            let index = keys.iter().position(|item| *item == key).unwrap();
                            keys.remove(index);
                            if *active == Some(key) {
                                *active = keys[..index]
                                    .iter()
                                    .rev()
                                    .find(|&&key| key != "disabled")
                                    .copied()
                                    .or_else(|| keys.first().copied());
                            }
                        }
                        Some(TabEvent::Select(key)) => *active = Some(key),
                        None => {}
                    }
                }
            },
            (
                initial.to_vec(),
                Some("1"),
                false,
                Vec::<TabEvent<'static>>::new(),
                true,
            ),
        );
    gallery.run_steps(3);
    assert!(gallery.query_by_label("Close Tab 3").is_none());
    assert!(gallery.query_by_label("Close Disabled").is_none());
    let tab = gallery.get_by_role_and_label(Role::Tab, "Tab 1");
    assert_eq!(tab.rect().height(), 40.0);
    capture(&mut gallery, "tabs", "50-editable-card");
    gallery.get_by_label("Add tab").focus();
    gallery.run_steps(2);
    press(&mut gallery, Key::Enter);
    assert_eq!(gallery.state().1, Some("new"));
    assert_eq!(gallery.state().3, [TabEvent::Add]);
    capture(&mut gallery, "tabs", "51-editable-card-added");
    gallery.get_by_label("Close New Tab").click();
    gallery.run_steps(3);
    assert_eq!(gallery.state().1, Some("3"));
    assert_eq!(gallery.state().3.last(), Some(&TabEvent::Remove("new")));
    let tab3 = gallery.get_by_role_and_label(Role::Tab, "Tab 3");
    tab3.focus();
    gallery.run_steps(2);
    press(&mut gallery, Key::ArrowRight);
    assert!(
        gallery
            .get_by_role_and_label(Role::Tab, "Tab 1")
            .is_focused()
    );
    gallery.state_mut().4 = false;
    press(&mut gallery, Key::Enter);
    assert_eq!(gallery.state().1, Some("3"));
    assert_eq!(gallery.state().3.last(), Some(&TabEvent::Select("1")));
    gallery.state_mut().2 = true;
    gallery.run_steps(2);
    assert!(gallery.query_by_label("Add tab").is_none());
    capture(&mut gallery, "tabs", "52-editable-card-hidden-add");
}

/// Keep an overflowing row on one line and bring hidden tabs into view on activation.
/// Example: End reveals Reports, and a hidden Activity tab can be chosen from the list.
#[test]
fn tabs_reveal_hidden_items_from_arrows_and_overflow() {
    let mut gallery = Harness::builder()
        .with_size([300.0, 410.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, current| {
                white_surface(ui);
                tabs(
                    ui,
                    &[
                        "Summary", "Activity", "Settings", "Members", "Billing", "Reports",
                    ],
                    current,
                    |ui, index| {
                        typography(ui, TextKind::Body, format!("Panel {}", index + 1));
                    },
                );
            },
            0_usize,
        );
    gallery.run_steps(3);
    let summary = gallery.get_by_role_and_label(Role::Tab, "Summary");
    let summary_rect = summary.rect();
    let more = gallery.get_by_label("More tabs").rect();
    assert_eq!(summary_rect.top(), more.top());
    assert_eq!(more.height(), 46.0);
    assert!(gallery.query_by_label("Reports").is_none());
    summary.focus();
    gallery.run_steps(2);
    press(&mut gallery, Key::End);
    let reports = gallery.get_by_role_and_label(Role::Tab, "Reports");
    assert!(reports.is_focused());
    assert!(reports.rect().right() <= more.left());
    assert_eq!(*gallery.state(), 0);
    press(&mut gallery, Key::Enter);
    assert_eq!(*gallery.state(), 5);
    let state = gallery
        .get_by_role_and_label(Role::Tab, "Reports")
        .accesskit_node();
    assert_eq!(state.is_selected(), Some(true));
    capture(&mut gallery, "tabs", "40-overflow-keyboard-reports");

    gallery.get_by_label("More tabs").focus();
    gallery.run_steps(2);
    press(&mut gallery, Key::ArrowDown);
    assert!(
        gallery
            .get_by_role_and_label(Role::ListBoxOption, "Summary")
            .is_focused()
    );
    assert!(
        gallery
            .query_by_role_and_label(Role::ListBoxOption, "Reports")
            .is_none()
    );
    capture(&mut gallery, "tabs", "41-overflow-menu");
    press(&mut gallery, Key::ArrowDown);
    assert!(
        gallery
            .get_by_role_and_label(Role::ListBoxOption, "Activity")
            .is_focused()
    );
    press(&mut gallery, Key::Enter);
    assert_eq!(*gallery.state(), 1);
    let activity = gallery.get_by_role_and_label(Role::Tab, "Activity");
    assert!(activity.is_focused());
    assert!(activity.rect().right() <= more.left());
    assert!(
        gallery
            .query_by_role_and_label(Role::ListBoxOption, "Summary")
            .is_none()
    );
    capture(&mut gallery, "tabs", "42-overflow-selected-activity");

    *gallery.state_mut() = 5;
    gallery.run_steps(3);
    assert!(
        gallery
            .get_by_role_and_label(Role::Tab, "Reports")
            .rect()
            .right()
            <= more.left()
    );
    assert_eq!(*gallery.state(), 5);
}

/// Keep vertical and horizontal keyboard movement inside the focused menu.
/// Example: Down focuses Activity in a vertical menu.
#[test]
fn menus_move_focus_by_orientation() {
    for (vertical, next, name) in [
        (true, Key::ArrowDown, "30-keyboard-vertical"),
        (false, Key::ArrowRight, "31-keyboard-horizontal"),
    ] {
        let mut menu_ui = Harness::builder()
            .with_size([740.0, 610.0])
            .with_theme(egui::Theme::Light)
            .build_ui_state(
                move |ui, current| {
                    white_surface(ui);
                    menu(ui, &["Overview", "Activity", "Settings"], current, vertical);
                    ui.add(Button::new("Outside"));
                },
                0_usize,
            );
        menu_ui.run_steps(3);
        menu_ui
            .get_by_role_and_label(Role::MenuItem, "Overview")
            .focus();
        menu_ui.run_steps(2);
        press(&mut menu_ui, next);
        assert!(
            menu_ui
                .get_by_role_and_label(Role::MenuItem, "Activity")
                .is_focused()
        );
        assert_eq!(*menu_ui.state(), 0);
        press(&mut menu_ui, Key::End);
        assert!(
            menu_ui
                .get_by_role_and_label(Role::MenuItem, "Settings")
                .is_focused()
        );
        press(&mut menu_ui, Key::Enter);
        assert_eq!(*menu_ui.state(), 2);
        capture(&mut menu_ui, "menu", name);
        press(&mut menu_ui, next);
        assert!(
            menu_ui
                .get_by_role_and_label(Role::MenuItem, "Overview")
                .is_focused()
        );
        press(&mut menu_ui, Key::Tab);
        assert!(
            !menu_ui
                .get_by_role_and_label(Role::MenuItem, "Overview")
                .is_focused()
        );
    }
}

/// Move hidden horizontal menu items into an accessible submenu while preserving selection on resize.
#[test]
fn horizontal_menu_overflow_preserves_selection_and_focus() {
    let mut gallery = Harness::builder()
        .with_size([490.0, 300.0])
        .with_step_dt(0.02)
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (width, selected)| {
                white_surface(ui);
                ui.vertical(|ui| {
                    ui.set_width(*width);
                    menu(
                        ui,
                        &["Overview", "Activity", "Settings", "Reports"],
                        selected,
                        false,
                    );
                });
            },
            (250.0, 0_usize),
        );
    gallery.run_steps(3);
    let first = gallery
        .get_by_role_and_label(Role::MenuItem, "Overview")
        .rect();
    let more = gallery
        .get_by_role_and_label(Role::MenuItem, "More menu items")
        .rect();
    assert_eq!(first.top(), more.top());
    assert!(more.right() <= first.left() + 250.0);
    assert!(gallery.query_by_label("Reports").is_none());
    gallery.hover_at(more.center());
    gallery.run_steps(4);
    assert!(gallery.query_by_label("Reports").is_some());
    capture(&mut gallery, "menu", "60-horizontal-overflow");
    gallery.hover_at(pos2(440.0, 250.0));
    gallery.run_steps(9);
    assert!(gallery.query_by_label("Reports").is_none());
    gallery.get_by_label("More menu items").focus();
    gallery.run_steps(2);
    press(&mut gallery, Key::ArrowDown);
    assert!(gallery.get_by_label("Settings").is_focused());
    press(&mut gallery, Key::ArrowDown);
    assert!(gallery.get_by_label("Reports").is_focused());
    press(&mut gallery, Key::Enter);
    assert_eq!(gallery.state().1, 3);
    assert!(gallery.query_by_label("Reports").is_none());
    assert!(gallery.get_by_label("More menu items").is_focused());
    let frame = capture(&mut gallery, "menu", "61-horizontal-overflow-selected");
    let ink = more.center_bottom() - egui::vec2(0.0, 1.0);
    assert_eq!(
        frame.get_pixel(ink.x as u32, ink.y as u32).0,
        [22, 119, 255, 255]
    );
    gallery.state_mut().0 = 450.0;
    gallery.run_steps(4);
    assert!(gallery.query_by_label("More menu items").is_none());
    assert_eq!(
        gallery
            .get_by_label("Reports")
            .accesskit_node()
            .is_selected(),
        Some(true)
    );
}

/// Follow collapsed submenu hover, keyboard and click while preserving the inline branch keys.
#[test]
fn inline_menu_collapse_preserves_open_keys_and_activates_submenus() {
    use egui_antd::DropdownTrigger;

    let mut gallery = Harness::builder()
        .with_size([490.0, 300.0])
        .with_step_dt(0.025)
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (collapsed, trigger, selected, open, titles)| {
                white_surface(ui);
                if ui.add(Button::new("Collapse menu")).clicked() {
                    *collapsed = !*collapsed;
                    ui.ctx().request_repaint();
                }
                ui.add_space(13.0);
                let entries = [
                    MenuEntry::Item {
                        key: "overview",
                        label: "Overview",
                        icon: OfficialIcon::find("appstore", IconStyle::Outlined),
                        disabled: false,
                        danger: false,
                    },
                    MenuEntry::SubMenu {
                        key: "projects",
                        label: "Projects",
                        icon: OfficialIcon::find("folder", IconStyle::Outlined),
                        disabled: false,
                        children: &[
                            MenuEntry::item("recent", "Recent"),
                            MenuEntry::Item {
                                key: "archive",
                                label: "Archive",
                                icon: None,
                                disabled: true,
                                danger: false,
                            },
                            MenuEntry::item("all", "All projects"),
                        ],
                    },
                    MenuEntry::item("settings", "Settings"),
                ];
                let changes = inline_menu_with(
                    ui,
                    egui::Id::unique("collapsible-menu"),
                    &entries,
                    selected,
                    open,
                    InlineMenuOptions {
                        collapsed: *collapsed,
                        collapsed_trigger: *trigger,
                        ..Default::default()
                    },
                    MenuPresentation::default(),
                );
                if let Some(next) = changes.selection {
                    *selected = next.selected_keys;
                    ui.ctx().request_repaint();
                }
                if let Some(keys) = changes.open_keys {
                    *open = keys;
                }
                if let Some(title) = changes.title_click {
                    titles.push(title.to_owned());
                }
            },
            (
                false,
                DropdownTrigger::Hover,
                BTreeSet::from(["overview".to_owned()]),
                BTreeSet::from(["projects".to_owned()]),
                Vec::<String>::new(),
            ),
        );
    gallery.run_steps(3);
    let expanded = gallery
        .get_by_role_and_label(Role::MenuItem, "Projects")
        .rect();
    assert!(
        gallery
            .query_by_role_and_label(Role::MenuItem, "Recent")
            .is_some()
    );
    gallery.get_by_label("Collapse menu").click();
    gallery.run_steps(4);
    let compact = gallery
        .get_by_role_and_label(Role::MenuItem, "Projects")
        .rect();
    assert!(expanded.width() > compact.width());
    assert_eq!(compact.width(), 72.0);
    assert!(
        gallery
            .query_by_role_and_label(Role::MenuItem, "Recent")
            .is_none()
    );
    capture(&mut gallery, "menu", "70-collapsed");
    gallery.hover_at(compact.center());
    gallery.run_steps(5);
    let first = gallery
        .get_by_role_and_label(Role::MenuItem, "Recent")
        .rect();
    assert!(first.left() > compact.right());
    capture(&mut gallery, "menu", "71-collapsed-submenu");
    gallery.hover_at(pos2(460.0, 270.0));
    gallery.run_steps(9);
    assert!(
        gallery
            .query_by_role_and_label(Role::MenuItem, "Recent")
            .is_none()
    );
    gallery
        .get_by_role_and_label(Role::MenuItem, "Projects")
        .focus();
    gallery.run_steps(2);
    press(&mut gallery, Key::ArrowRight);
    assert!(
        gallery
            .get_by_role_and_label(Role::MenuItem, "Recent")
            .is_focused()
    );
    press(&mut gallery, Key::ArrowDown);
    assert!(
        gallery
            .get_by_role_and_label(Role::MenuItem, "All projects")
            .is_focused()
    );
    press(&mut gallery, Key::Enter);
    assert_eq!(gallery.state().2, BTreeSet::from(["all".to_owned()]));
    assert!(
        gallery
            .get_by_role_and_label(Role::MenuItem, "Projects")
            .is_focused()
    );
    assert!(
        gallery
            .query_by_role_and_label(Role::MenuItem, "Recent")
            .is_none()
    );
    gallery.state_mut().1 = DropdownTrigger::Click;
    gallery.hover_at(compact.center());
    gallery.run_steps(5);
    assert!(
        gallery
            .query_by_role_and_label(Role::MenuItem, "Recent")
            .is_none()
    );
    gallery
        .get_by_role_and_label(Role::MenuItem, "Projects")
        .click();
    gallery.run_steps(4);
    assert_eq!(gallery.state().4, ["projects"]);
    assert!(
        gallery
            .query_by_role_and_label(Role::MenuItem, "Recent")
            .is_some()
    );
    gallery.get_by_label("Collapse menu").click();
    gallery.run_steps(4);
    assert_eq!(gallery.state().3, BTreeSet::from(["projects".to_owned()]));
    assert_eq!(
        gallery
            .get_by_role_and_label(Role::MenuItem, "Recent")
            .rect()
            .left(),
        expanded.left()
    );
}

/// Request open and selection updates while the caller controls which changes are accepted.
#[test]
fn inline_menu_emits_paths_and_controlled_selection_changes() {
    let mut gallery = Harness::builder()
        .with_size([390.0, 410.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (selected, open, options, accept, events)| {
                white_surface(ui);
                const ENTRIES: &[MenuEntry<'static>] = &[
                    MenuEntry::SubMenu {
                        key: "workspace",
                        label: "Workspace",
                        icon: None,
                        disabled: false,
                        children: &[
                            MenuEntry::SubMenu {
                                key: "projects",
                                label: "Projects",
                                icon: None,
                                disabled: false,
                                children: &[MenuEntry::item("recent", "Recent")],
                            },
                            MenuEntry::item("guide", "Guide"),
                        ],
                    },
                    MenuEntry::item("settings", "Settings"),
                ];
                let changes = inline_menu_with(
                    ui,
                    egui::Id::unique("controlled-menu"),
                    ENTRIES,
                    selected,
                    open,
                    *options,
                    MenuPresentation::default(),
                );
                if *accept {
                    if let Some(next) = &changes.open_keys {
                        *open = next.clone();
                    }
                    if let Some(next) = &changes.selection {
                        *selected = next.selected_keys.clone();
                    }
                }
                if changes != MenuChanges::default() {
                    events.push(changes);
                }
            },
            (
                BTreeSet::from(["settings".to_owned()]),
                BTreeSet::<String>::new(),
                InlineMenuOptions {
                    multiple: true,
                    ..InlineMenuOptions::default()
                },
                false,
                Vec::<MenuChanges<'static>>::new(),
            ),
        );
    gallery.run_steps(3);
    gallery.get_by_label("Workspace").click();
    gallery.run_steps(3);
    let attempted = gallery.state().4.last().unwrap();
    assert_eq!(attempted.title_click, Some("workspace"));
    assert_eq!(
        attempted.open_keys,
        Some(BTreeSet::from(["workspace".to_owned()]))
    );
    assert!(gallery.query_by_label("Projects").is_none());
    gallery.state_mut().3 = true;
    gallery.get_by_label("Workspace").click();
    gallery.run_steps(3);
    gallery.get_by_label("Projects").click();
    gallery.run_steps(3);
    gallery.get_by_label("Recent").focus();
    gallery.run_steps(2);
    press(&mut gallery, Key::Enter);
    let selected = gallery.state().4.last().unwrap();
    assert_eq!(
        selected.click.as_ref().unwrap().key_path,
        ["recent", "projects", "workspace"]
    );
    assert!(selected.selection.as_ref().unwrap().selected);
    assert_eq!(
        gallery.state().0,
        BTreeSet::from(["recent".to_owned(), "settings".to_owned()])
    );
    gallery.hover_at(pos2(350.0, 380.0));
    gallery.run_steps(3);
    capture(&mut gallery, "menu", "50-controlled-multiple");
    press(&mut gallery, Key::Space);
    let deselected = gallery.state().4.last().unwrap();
    assert!(!deselected.selection.as_ref().unwrap().selected);
    assert_eq!(gallery.state().0, BTreeSet::from(["settings".to_owned()]));
    gallery.state_mut().2.selectable = false;
    gallery.get_by_label("Guide").click();
    gallery.run_steps(3);
    let clicked = gallery.state().4.last().unwrap();
    assert_eq!(clicked.click.as_ref().unwrap().key, "guide");
    assert!(clicked.selection.is_none());
    gallery.get_by_label("Workspace").click();
    gallery.run_steps(3);
    assert_eq!(gallery.state().1, BTreeSet::from(["projects".to_owned()]));
    assert!(gallery.query_by_label("Recent").is_none());
}

/// Open a controlled hierarchy and move past a disabled child.
/// Example: Space opens Workspace and Down moves to Overview or Projects.
#[test]
fn inline_menu_expands_groups_and_skips_disabled_items() {
    let mut gallery = Harness::builder()
        .with_size([390.0, 410.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (selected, open)| {
                white_surface(ui);
                let children = [
                    MenuEntry::item("overview", "Overview"),
                    MenuEntry::Item {
                        key: "archive",
                        label: "Archive",
                        icon: None,
                        disabled: true,
                        danger: false,
                    },
                    MenuEntry::item("projects", "Projects"),
                ];
                let group = [MenuEntry::Group {
                    label: "Browse",
                    children: &children,
                }];
                let entries = [
                    MenuEntry::SubMenu {
                        key: "workspace",
                        label: "Workspace",
                        icon: OfficialIcon::find("appstore", IconStyle::Outlined),
                        disabled: false,
                        children: &group,
                    },
                    MenuEntry::Divider,
                    MenuEntry::item("settings", "Settings"),
                ];
                inline_menu(
                    ui,
                    egui::Id::unique("workspace-menu"),
                    &entries,
                    selected,
                    open,
                    256.0,
                );
            },
            (None, BTreeSet::new()),
        );
    gallery.run_steps(3);
    assert!(gallery.query_by_label("Projects").is_none());
    gallery
        .get_by_role_and_label(Role::MenuItem, "Workspace")
        .focus();
    gallery.run_steps(2);
    press(&mut gallery, Key::Enter);
    assert!(gallery.state().1.contains("workspace"));
    gallery.get_by_value("Browse");
    let disabled = gallery.get_by_role_and_label(Role::MenuItem, "Archive");
    assert!(disabled.accesskit_node().is_disabled());
    press(&mut gallery, Key::ArrowDown);
    assert!(
        gallery
            .get_by_role_and_label(Role::MenuItem, "Overview")
            .is_focused()
    );
    press(&mut gallery, Key::ArrowDown);
    assert!(
        gallery
            .get_by_role_and_label(Role::MenuItem, "Projects")
            .is_focused()
    );
    press(&mut gallery, Key::Enter);
    assert_eq!(gallery.state().0.as_deref(), Some("projects"));
    assert_eq!(
        gallery
            .get_by_role_and_label(Role::MenuItem, "Projects")
            .accesskit_node()
            .is_selected(),
        Some(true),
    );
    capture(&mut gallery, "menu", "40-inline-open-selected");
    gallery
        .get_by_role_and_label(Role::MenuItem, "Workspace")
        .click();
    gallery.run_steps(3);
    assert!(gallery.query_by_label("Projects").is_none());
    assert_eq!(gallery.state().0.as_deref(), Some("projects"));
    assert!(!gallery.state().1.contains("workspace"));
}

/// Open and dismiss an action list without touching the mouse. Example: Escape returns to Actions.
#[test]
fn dropdown_keyboard_open_selection_and_escape_restore_focus() {
    let mut menu_ui = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, state| {
                white_surface(ui);
                if let Some(index) = dropdown(ui, "Actions", &["Edit", "Copy", "Archive"]) {
                    *state = Some(index);
                }
            },
            None,
        );
    menu_ui.run_steps(3);
    menu_ui.get_by_label("Actions").focus();
    menu_ui.run_steps(2);
    press(&mut menu_ui, Key::ArrowDown);
    assert!(
        menu_ui
            .get_by_role_and_label(Role::MenuItem, "Edit")
            .is_focused()
    );
    press(&mut menu_ui, Key::End);
    assert!(
        menu_ui
            .get_by_role_and_label(Role::MenuItem, "Archive")
            .is_focused()
    );
    capture(&mut menu_ui, "dropdown", "30-keyboard-open");
    press(&mut menu_ui, Key::Escape);
    assert!(menu_ui.query_by_label("Edit").is_none());
    assert!(menu_ui.get_by_label("Actions").is_focused());
    assert_eq!(*menu_ui.state(), None);
    press(&mut menu_ui, Key::Enter);
    assert!(
        menu_ui
            .get_by_role_and_label(Role::MenuItem, "Edit")
            .is_focused()
    );
    press(&mut menu_ui, Key::ArrowDown);
    press(&mut menu_ui, Key::Enter);
    assert_eq!(*menu_ui.state(), Some(1));
    assert!(menu_ui.get_by_label("Actions").is_focused());
    menu_ui.get_by_label("Actions").click();
    menu_ui.run_steps(3);
    press(&mut menu_ui, Key::ArrowDown);
    assert!(
        menu_ui
            .get_by_role_and_label(Role::MenuItem, "Edit")
            .is_focused()
    );
}

/// Open a context menu at the pointer and skip disabled actions.
/// Example: right-clicking Actions opens the menu where the pointer was pressed.
#[test]
fn dropdown_context_menu_anchors_to_the_pointer_and_skips_disabled_items() {
    use egui_antd::{DropdownItem, DropdownOptions, DropdownTrigger, dropdown_on};

    let mut gallery = Harness::builder()
        .with_size([390.0, 320.0])
        .with_step_dt(0.016)
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, selected| {
                white_surface(ui);
                let (rect, trigger) =
                    ui.allocate_exact_size(egui::vec2(374.0, 160.0), egui::Sense::click());
                ui.painter().rect_filled(rect, 0, Color32::from_gray(245));
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "Context actions",
                    egui::FontId::proportional(14.0),
                    Color32::from_gray(140),
                );
                trigger.widget_info(|| {
                    egui::WidgetInfo::labeled(Role::Button, true, "Context actions")
                });
                let items = [
                    DropdownItem::new("Edit"),
                    DropdownItem {
                        enabled: false,
                        ..DropdownItem::new("Archive")
                    },
                    DropdownItem {
                        danger: true,
                        ..DropdownItem::new("Delete")
                    },
                ];
                if let Some(index) = dropdown_on(
                    ui,
                    &trigger,
                    &items,
                    DropdownOptions {
                        trigger: DropdownTrigger::ContextMenu,
                        ..DropdownOptions::default()
                    },
                    None,
                    DropdownSelection::None,
                    None,
                )
                .item
                {
                    *selected = Some(index);
                }
            },
            None,
        );
    gallery.run_steps(3);
    gallery.get_by_label("Context actions").click();
    gallery.run_steps(3);
    assert!(gallery.query_by_label("Edit").is_none());
    let position = pos2(100.0, 90.0);
    gallery.hover_at(position);
    for pressed in [true, false] {
        gallery.event(egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        gallery.step();
    }
    gallery.run_steps(3);
    let item = gallery.get_by_role_and_label(Role::MenuItem, "Edit").rect();
    assert!((item.left() - position.x - 4.0).abs() < 1.0);
    assert!((item.top() - position.y - 4.0).abs() < 1.0);
    assert!(
        gallery
            .get_by_label("Archive")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut gallery, "dropdown", "40-context-menu");
    gallery.get_by_label("Edit").focus();
    gallery.run_steps(3);
    press(&mut gallery, Key::ArrowDown);
    assert!(gallery.get_by_label("Delete").is_focused());
    press(&mut gallery, Key::Enter);
    assert_eq!(*gallery.state(), Some(2));
    assert!(gallery.query_by_label("Edit").is_none());
    assert!(gallery.get_by_label("Context actions").is_focused());
}

/// Keep a side-aligned dropdown open when the pointer crosses the arrow gap.
/// Example: moving from Actions to Inspect keeps both actions available.
#[test]
fn dropdown_hover_owns_the_gap_and_closes_after_leaving() {
    use egui_antd::{DropdownItem, DropdownOptions, dropdown_on};

    let mut gallery = Harness::builder()
        .with_size([390.0, 320.0])
        .with_step_dt(0.016)
        .with_theme(egui::Theme::Light)
        .build_ui(|ui| {
            white_surface(ui);
            let target = ui.add(Button::new("Actions"));
            dropdown_on(
                ui,
                &target,
                &[DropdownItem::new("Inspect"), DropdownItem::new("Copy")],
                DropdownOptions {
                    placement: egui::RectAlign::RIGHT_START,
                    arrow: true,
                    ..DropdownOptions::default()
                },
                None,
                DropdownSelection::None,
                None,
            )
            .item;
        });
    gallery.run_steps(3);
    let trigger = gallery.get_by_label("Actions").rect();
    gallery.hover_at(trigger.center());
    gallery.run_steps(4);
    let item = gallery.get_by_label("Inspect").rect();
    assert!(item.left() >= trigger.right() + 10.0);
    gallery.hover_at(pos2(trigger.right() + 4.0, trigger.center().y));
    gallery.run_steps(2);
    gallery.hover_at(item.center());
    gallery.run_steps(12);
    assert!(gallery.query_by_label("Inspect").is_some());
    capture(&mut gallery, "dropdown", "41-hover-placement");
    gallery.hover_at(pos2(350.0, 270.0));
    gallery.run_steps(12);
    assert!(gallery.query_by_label("Inspect").is_none());
}

/// Render the standard menu with a footer, then submit a custom close action.
#[test]
fn dropdown_custom_popup_places_menu_and_footer_inside_the_same_surface() {
    use egui_antd::{
        DropdownItem, DropdownOpenSource, DropdownOptions, DropdownSelection, DropdownTrigger,
        dropdown_on,
    };

    let mut gallery = Harness::builder()
        .with_size([390.0, 320.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (done, selected, closed_by)| {
                white_surface(ui);
                let trigger = ui.add(Button::new("Custom popup"));
                let changes = dropdown_on(
                    ui,
                    &trigger,
                    &[
                        DropdownItem::new("Edit"),
                        DropdownItem {
                            enabled: false,
                            ..DropdownItem::new("Archive")
                        },
                    ],
                    DropdownOptions {
                        trigger: DropdownTrigger::Click,
                        ..Default::default()
                    },
                    None,
                    DropdownSelection::None,
                    Some(&mut |ui, menu| {
                        menu(ui);
                        let width = ui.min_size().x;
                        let (separator, _) =
                            ui.allocate_exact_size(egui::vec2(width, 1.0), egui::Sense::hover());
                        ui.painter().hline(
                            separator.x_range(),
                            separator.center().y,
                            egui::Stroke::new(1.0, egui_antd::Theme::current(ui).hover_fill),
                        );
                        egui::Frame::new().inner_margin(4).show(ui, |ui| {
                            if ui.add(Button::primary("Done")).clicked() {
                                *done += 1;
                                ui.close();
                            }
                        });
                    }),
                );
                if let Some(item) = changes.item {
                    *selected = Some(item);
                }
                if let Some(change) = changes.open_change.filter(|change| !change.open) {
                    *closed_by = Some(change.source);
                }
            },
            (0_usize, None::<usize>, None::<DropdownOpenSource>),
        );
    gallery.run_steps(3);
    gallery.get_by_label("Custom popup").click();
    gallery.run_steps(3);
    let edit = gallery.get_by_role_and_label(Role::MenuItem, "Edit").rect();
    let footer = gallery.get_by_label("Done").rect();
    assert!(footer.top() > edit.bottom());
    assert!((footer.left() - edit.left() - 4.0).abs() < 1.0);
    assert!(
        gallery
            .get_by_label("Archive")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut gallery, "dropdown", "60-custom-footer");
    gallery.get_by_label("Done").focus();
    gallery.run_steps(2);
    press(&mut gallery, Key::Enter);
    assert_eq!(
        *gallery.state(),
        (1, None, Some(DropdownOpenSource::Trigger))
    );
    assert!(gallery.query_by_label("Edit").is_none());
    assert!(gallery.get_by_label("Custom popup").is_focused());
    press(&mut gallery, Key::ArrowDown);
    assert!(gallery.get_by_label("Edit").is_focused());
    press(&mut gallery, Key::Enter);
    assert_eq!(
        *gallery.state(),
        (1, Some(0), Some(DropdownOpenSource::Menu))
    );
    assert!(gallery.query_by_label("Done").is_none());
}

/// Exercise controlled visibility, trigger combinations and single or multiple selection.
#[test]
fn dropdown_controlled_requests_open_and_selection_changes() {
    use egui_antd::{
        DropdownItem, DropdownOpenChange, DropdownOpenSource, DropdownOptions, DropdownSelection,
        DropdownTrigger, dropdown_on,
    };

    let mut gallery = Harness::builder()
        .with_size([390.0, 320.0])
        .with_step_dt(0.02)
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (open, accept, multiple, selected, changes)| {
                white_surface(ui);
                let trigger = ui.add(Button::new("Controlled actions"));
                ui.add(Button::new("Outside"));
                let selection = if *multiple {
                    DropdownSelection::Multiple(selected)
                } else {
                    DropdownSelection::Single(selected.first().copied())
                };
                let update = dropdown_on(
                    ui,
                    &trigger,
                    &[DropdownItem::new("Edit"), DropdownItem::new("Copy")],
                    DropdownOptions {
                        triggers: Some(&[DropdownTrigger::Hover, DropdownTrigger::Click]),
                        ..Default::default()
                    },
                    Some(*open),
                    selection,
                    None,
                );
                if let Some(change) = update.open_change {
                    changes.push(change);
                    if *accept {
                        *open = change.open;
                        ui.ctx().request_repaint();
                    }
                }
                if let Some(next) = update.selected {
                    *selected = next;
                    ui.ctx().request_repaint();
                }
            },
            (
                false,
                false,
                true,
                BTreeSet::from([0_usize]),
                Vec::<DropdownOpenChange>::new(),
            ),
        );
    gallery.run_steps(3);
    let trigger = gallery.get_by_label("Controlled actions").rect();
    gallery.hover_at(trigger.center());
    gallery.run_steps(6);
    assert!(gallery.query_by_label("Edit").is_none());
    assert_eq!(gallery.state().4.len(), 1);
    assert_eq!(
        gallery.state().4.last(),
        Some(&DropdownOpenChange {
            open: true,
            source: DropdownOpenSource::Trigger
        })
    );
    gallery.state_mut().1 = true;
    gallery.get_by_label("Controlled actions").click();
    gallery.run_steps(3);
    assert!(gallery.state().0);
    assert_eq!(
        gallery.get_by_label("Edit").accesskit_node().is_selected(),
        Some(true)
    );
    gallery.get_by_label("Copy").click();
    gallery.run_steps(3);
    assert!(gallery.state().0);
    assert_eq!(gallery.state().3, BTreeSet::from([0, 1]));
    assert_eq!(gallery.state().4.len(), 2);
    capture(&mut gallery, "dropdown", "50-controlled-multiple");
    gallery.get_by_label("Edit").click();
    gallery.run_steps(3);
    assert_eq!(gallery.state().3, BTreeSet::from([1]));
    gallery.state_mut().2 = false;
    gallery.get_by_label("Edit").click();
    gallery.run_steps(4);
    assert!(!gallery.state().0);
    assert_eq!(gallery.state().3, BTreeSet::from([0]));
    assert_eq!(
        gallery.state().4.last(),
        Some(&DropdownOpenChange {
            open: false,
            source: DropdownOpenSource::Menu
        })
    );
    gallery.state_mut().0 = true;
    gallery.run_steps(3);
    assert!(gallery.query_by_label("Copy").is_some());
    press(&mut gallery, Key::Escape);
    assert!(!gallery.state().0);
    assert_eq!(
        gallery.state().4.last(),
        Some(&DropdownOpenChange {
            open: false,
            source: DropdownOpenSource::Trigger
        })
    );
}

/// Follow direct and five-page targets in the long sequence. Example: page 1 → 6 → 20.
#[test]
fn pagination_keeps_endpoints_and_jumps_five_pages() {
    let mut pager = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, current| {
                white_surface(ui);
                pagination(ui, 20, current);
            },
            1_usize,
        );
    pager.run_steps(3);
    assert!(
        pager
            .get_by_label("Previous page")
            .accesskit_node()
            .is_disabled()
    );
    for label in ["1", "2", "3", "4", "20", "Next 5 pages"] {
        pager.get_by_label(label);
    }
    assert!(pager.query_by_label("5").is_none());
    assert!(pager.query_by_label("6").is_none());
    let page_1 = pager.get_by_label("1").rect();
    let page_2 = pager.get_by_label("2").rect();
    assert_eq!(page_1.width(), 32.0);
    assert_eq!(page_2.left() - page_1.right(), 8.0);
    pager.get_by_label("Next 5 pages").focus();
    pager.run_steps(2);
    press(&mut pager, Key::Enter);
    assert_eq!(*pager.state(), 6);
    assert!(pager.query_by_label("Previous 5 pages").is_some());
    assert!(pager.query_by_label("Next 5 pages").is_some());
    assert!(pager.query_by_label("5").is_none());
    assert!(pager.query_by_label("7").is_none());
    capture(&mut pager, "pagination", "30-middle-with-jumps");
    pager.get_by_label("20").click();
    pager.run_steps(3);
    assert_eq!(*pager.state(), 20);
    assert!(
        pager
            .get_by_label("Next page")
            .accesskit_node()
            .is_disabled()
    );
    assert!(pager.query_by_label("Next 5 pages").is_none());
    capture(&mut pager, "pagination", "31-last-page");
}

/// Jump by typing and clamp the current page when a larger page size is selected.
/// Example: 999 jumps to page 12, then 50 items per page selects page 3.
#[test]
fn pagination_changes_size_and_commits_quick_jumps() {
    let mut gallery = Harness::builder()
        .with_size([740.0, 410.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, state| {
                white_surface(ui);
                pagination_with(
                    ui,
                    egui::Id::unique("sized-pagination"),
                    120,
                    state,
                    PaginationOptions {
                        show_quick_jumper: true,
                        ..PaginationOptions::default()
                    },
                );
                ui.add(Button::new("Outside"));
            },
            PaginationState::default(),
        );
    gallery.run_steps(3);
    let page = gallery.get_by_label("Jump to page");
    page.focus();
    gallery.run_steps(2);
    gallery.get_by_label("Jump to page").type_text("999");
    gallery.run_steps(2);
    press(&mut gallery, Key::Enter);
    assert_eq!(gallery.state().current, 12);
    assert!(
        gallery
            .get_by_label("Next page")
            .accesskit_node()
            .is_disabled()
    );
    gallery.get_by_label("Page size").click();
    gallery.run_steps(3);
    gallery
        .get_by_role_and_label(Role::ListBoxOption, "50 / page")
        .click();
    gallery.run_steps(3);
    assert_eq!(
        *gallery.state(),
        PaginationState {
            current: 3,
            page_size: 50
        }
    );
    capture(&mut gallery, "pagination", "40-size-and-quick-jump");
    gallery.get_by_label("Jump to page").focus();
    gallery.run_steps(2);
    gallery.get_by_label("Jump to page").type_text("2");
    gallery.run_steps(2);
    gallery.get_by_label("Outside").click();
    gallery.run_steps(3);
    assert_eq!(gallery.state().current, 2);
}

/// Verify the small geometry and require confirmation before a quick-jump draft changes the page.
#[test]
fn pagination_small_quick_jump_keeps_draft_until_confirmed() {
    use egui_antd::Size;

    let mut gallery = Harness::builder()
        .with_size([740.0, 330.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, state| {
                white_surface(ui);
                pagination_with(
                    ui,
                    egui::Id::unique("confirm-pagination"),
                    50,
                    state,
                    PaginationOptions {
                        size: Some(Size::Small),
                        quick_jump_button: Some("Go"),
                        show_size_changer: Some(false),
                        ..Default::default()
                    },
                );
                ui.add(Button::new("Outside"));
            },
            PaginationState::default(),
        );
    gallery.run_steps(3);
    let page = gallery.get_by_role_and_label(Role::Button, "1").rect();
    let next = gallery.get_by_role_and_label(Role::Button, "2").rect();
    assert_eq!(page.height(), 24.0);
    assert_eq!(next.left() - page.right(), 4.0);
    gallery.get_by_label("Jump to page").focus();
    gallery.run_steps(2);
    gallery.get_by_label("Jump to page").type_text("4");
    gallery.run_steps(2);
    gallery.get_by_label("Outside").click();
    gallery.run_steps(3);
    assert_eq!(gallery.state().current, 1);
    capture(&mut gallery, "pagination", "60-small-quick-jump-draft");
    gallery.get_by_label("Go").click();
    gallery.run_steps(3);
    assert_eq!(gallery.state().current, 4);
    gallery.get_by_label("Jump to page").focus();
    gallery.run_steps(2);
    gallery.get_by_label("Jump to page").type_text("2");
    gallery.run_steps(2);
    press(&mut gallery, Key::Enter);
    assert_eq!(gallery.state().current, 2);
    capture(&mut gallery, "pagination", "61-small-quick-jump-confirmed");
}

/// Commit a page number in the simple and read-only displays.
/// Example: the simple field accepts 6, then Down moves to 7.
#[test]
fn pagination_simple_editor_and_read_only_mode() {
    let mut gallery = Harness::builder()
        .with_size([390.0, 410.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (state, mode)| {
                white_surface(ui);
                pagination_with(
                    ui,
                    egui::Id::unique("simple-pagination"),
                    120,
                    state,
                    PaginationOptions {
                        mode: *mode,
                        ..PaginationOptions::default()
                    },
                );
            },
            (PaginationState::default(), PaginationMode::Simple),
        );
    gallery.run_steps(3);
    assert!(gallery.query_by_label("Page size").is_none());
    assert!(gallery.query_by_role_and_label(Role::Button, "2").is_none());
    gallery.get_by_label("Current page").focus();
    gallery.run_steps(2);
    gallery.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    gallery.get_by_label("Current page").type_text("6");
    gallery.run_steps(2);
    press(&mut gallery, Key::Enter);
    assert_eq!(gallery.state().0.current, 6);
    press(&mut gallery, Key::ArrowDown);
    assert_eq!(gallery.state().0.current, 7);
    capture(&mut gallery, "pagination", "41-simple-editable");
    gallery.state_mut().1 = PaginationMode::SimpleReadOnly;
    gallery.run_steps(3);
    assert!(gallery.query_by_label("Current page").is_none());
    gallery.get_by_label("Next page").click();
    gallery.run_steps(3);
    assert_eq!(gallery.state().0.current, 8);
}

/// Verify compact page jumps, item totals, and single-page hiding.
#[test]
fn pagination_compact_mode_reports_the_range_and_hides_single_pages() {
    let mut gallery = Harness::builder()
        .with_size([390.0, 320.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (state, total)| {
                white_surface(ui);
                pagination_with(
                    ui,
                    egui::Id::unique("pagination-less"),
                    *total,
                    state,
                    PaginationOptions {
                        show_less_items: true,
                        show_total: true,
                        hide_on_single_page: true,
                        show_size_changer: Some(false),
                        ..PaginationOptions::default()
                    },
                );
            },
            (
                PaginationState {
                    current: 4,
                    page_size: 10,
                },
                200,
            ),
        );
    gallery.run_steps(3);
    gallery.get_by_value("31–40 of 200 items");
    assert!(gallery.query_by_label("Next 5 pages").is_none());
    gallery.get_by_label("Next 3 pages").click();
    gallery.run_steps(3);
    assert_eq!(gallery.state().0.current, 7);
    gallery.get_by_value("61–70 of 200 items");
    capture(&mut gallery, "pagination", "50-compact-with-total");
    gallery.state_mut().1 = 10;
    gallery.run_steps(3);
    assert!(gallery.query_by_label("Next page").is_none());
    assert!(gallery.query_by_value("1–10 of 10 items").is_none());
    assert_eq!(gallery.state().0.current, 7);
}

/// Fill the available width or stack below the official responsive breakpoint.
/// Example: Confirm reaches the right edge at 740 points and moves below Review at 460.
#[test]
fn steps_grow_connectors_and_stack_on_small_screens() {
    for (width, capture_name) in [(740.0, "30-full-width"), (460.0, "31-narrow")] {
        let mut gallery = Harness::builder()
            .with_size([width, 610.0])
            .with_theme(egui::Theme::Light)
            .build_ui_state(
                |ui, state| {
                    white_surface(ui);
                    steps(ui, &["Account", "Review", "Confirm"], state);
                },
                1_usize,
            );
        gallery.run_steps(3);
        let first = gallery.get_by_label("1. Account").rect();
        let middle = gallery.get_by_label("2. Review").rect();
        let last = gallery.get_by_label("3. Confirm").rect();
        assert_eq!(first.height(), 32.0);
        let image = capture(&mut gallery, "steps", capture_name);
        if width > 576.0 {
            assert_eq!(last.top(), first.top());
            assert!((last.right() - (width - 8.0)).abs() <= 1.0);
            let x = (first.right() + middle.left()) * 0.5;
            assert_eq!(
                image.get_pixel(x as u32, first.center().y as u32).0,
                [22, 119, 255, 255]
            );
        } else {
            assert_eq!(first.left(), last.left());
            assert_eq!(middle.top() - first.bottom(), 16.0);
            assert_eq!(last.top() - middle.bottom(), 16.0);
        }
        gallery.get_by_label("3. Confirm").click();
        gallery.run_steps(3);
        assert_eq!(*gallery.state(), 2);
    }
}

/// Follow a breadcrumb link and activate a dropdown action using the keyboard.
#[test]
fn breadcrumb_custom_separators_links_and_menu() {
    use egui_antd::DropdownItem;

    const CHOICES: &[DropdownItem<'static>] = &[
        DropdownItem::new("General"),
        DropdownItem {
            enabled: false,
            ..DropdownItem::new("Layout")
        },
        DropdownItem::new("Navigation"),
    ];

    let mut gallery = Harness::builder()
        .with_size([540.0, 300.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, event| {
                white_surface(ui);
                let items = [
                    BreadcrumbItem::Page {
                        label: "Home",
                        icon: OfficialIcon::find("home", IconStyle::Outlined),
                        href: Some("/home"),
                        clickable: true,
                        menu: &[],
                    },
                    BreadcrumbItem::Separator(":"),
                    BreadcrumbItem::link("Applications", "/apps"),
                    BreadcrumbItem::Separator(">"),
                    BreadcrumbItem::Page {
                        label: "Components",
                        icon: None,
                        href: None,
                        clickable: false,
                        menu: CHOICES,
                    },
                    BreadcrumbItem::Separator(">"),
                    BreadcrumbItem::page("Breadcrumb"),
                ];
                if let Some(selection) = breadcrumb_with(
                    ui,
                    &items,
                    BreadcrumbOptions {
                        separator: "",
                        ..BreadcrumbOptions::default()
                    },
                    |_| None,
                ) {
                    *event = Some(selection);
                }
            },
            None::<BreadcrumbEvent<'static>>,
        );
    gallery.run_steps(3);
    let home = gallery.get_by_role_and_label(Role::Link, "Home").rect();
    let apps = gallery
        .get_by_role_and_label(Role::Link, "Applications")
        .rect();
    assert!(apps.left() - home.right() >= 8.0);
    capture(&mut gallery, "breadcrumb", "30-separators-and-icon");
    gallery.get_by_label("Applications").click();
    gallery.run_steps(3);
    assert_eq!(
        *gallery.state(),
        Some(BreadcrumbEvent::Page {
            index: 2,
            href: Some("/apps")
        })
    );
    gallery
        .get_by_role_and_label(Role::Button, "Components")
        .focus();
    gallery.run_steps(2);
    press(&mut gallery, Key::ArrowDown);
    assert!(gallery.get_by_label("General").is_focused());
    press(&mut gallery, Key::ArrowDown);
    assert!(gallery.get_by_label("Navigation").is_focused());
    capture(&mut gallery, "breadcrumb", "31-dropdown-keyboard");
    press(&mut gallery, Key::Enter);
    assert_eq!(
        *gallery.state(),
        Some(BreadcrumbEvent::Menu {
            index: 4,
            action: 2
        })
    );
    assert!(gallery.query_by_label("Navigation").is_none());
}

/// Verify cumulative routes, literal links and keyboard activation of the final crumb.
#[test]
fn breadcrumb_resolves_route_segments_and_keeps_literal_href() {
    let mut gallery = Harness::builder()
        .with_size([540.0, 300.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, event| {
                white_surface(ui);
                let trail = [
                    BreadcrumbItem::route("Users", "/users"),
                    BreadcrumbItem::route(":id", "/:id"),
                    BreadcrumbItem::link("Profile :id", "/profiles/:id"),
                    BreadcrumbItem::link("This page", ""),
                    BreadcrumbItem::route("Files for :id :id", "/files/:id/:id"),
                ];
                if let Some(selection) = breadcrumb_with(
                    ui,
                    &trail,
                    BreadcrumbOptions {
                        params: &[("id", "7")],
                        ..Default::default()
                    },
                    |_| None,
                ) {
                    *event = Some(selection);
                }
            },
            None::<BreadcrumbEvent<'static>>,
        );
    gallery.run_steps(3);
    for (label, expected) in [
        (
            "7",
            BreadcrumbEvent::Route {
                index: 1,
                href: "#/users/7".into(),
            },
        ),
        (
            "Profile 7",
            BreadcrumbEvent::Page {
                index: 2,
                href: Some("/profiles/:id"),
            },
        ),
        (
            "This page",
            BreadcrumbEvent::Page {
                index: 3,
                href: Some(""),
            },
        ),
    ] {
        gallery.get_by_role_and_label(Role::Link, label).click();
        gallery.run_steps(3);
        assert_eq!(gallery.state().as_ref(), Some(&expected));
    }
    gallery
        .get_by_role_and_label(Role::Link, "Files for 7 7")
        .focus();
    gallery.run_steps(2);
    press(&mut gallery, Key::Enter);
    assert_eq!(
        gallery.state().as_ref(),
        Some(&BreadcrumbEvent::Route {
            index: 4,
            href: "#/users/7/files/7/:id".into()
        })
    );
    capture(&mut gallery, "breadcrumb", "34-route-parameters");
}

/// Navigate from a breadcrumb through two submenu levels and accept a selected leaf.
#[test]
fn breadcrumb_grouped_menu_resolves_nested_leaf_destination() {
    use egui_antd::{
        BreadcrumbDestination, DropdownMenuOptions, DropdownOpenChange, DropdownOpenSource,
        DropdownOptions, DropdownTrigger,
    };

    const ENTRIES: &[MenuEntry<'static>] = &[MenuEntry::Group {
        label: "Account actions",
        children: &[MenuEntry::SubMenu {
            key: "reports",
            label: "Reports",
            icon: None,
            disabled: false,
            children: &[MenuEntry::SubMenu {
                key: "activity",
                label: "Activity",
                icon: None,
                disabled: false,
                children: &[
                    MenuEntry::Item {
                        key: "locked",
                        label: "Locked audit",
                        icon: None,
                        disabled: true,
                        danger: false,
                    },
                    MenuEntry::item("audit", "Audit log"),
                    MenuEntry::item("refresh", "Refresh"),
                ],
            }],
        }],
    }];
    let builder = Harness::builder()
        .with_size([540.0, 300.0])
        .with_theme(egui::Theme::Light);
    #[cfg(feature = "gallery")]
    let builder = builder.with_context_setup(ui::configure_gallery_fonts);
    let mut gallery = builder.build_ui_state(
        |ui, (open, selected, activated)| {
            white_surface(ui);
            let trail = [
                BreadcrumbItem::route("Users", "/users"),
                BreadcrumbItem::MenuTree {
                    label: "User :id",
                    icon: None,
                    destination: Some(BreadcrumbDestination::Path("/:id")),
                    entries: ENTRIES,
                    paths: &[("audit", "/audit")],
                    dropdown: DropdownMenuOptions {
                        popup: DropdownOptions {
                            trigger: DropdownTrigger::Click,
                            placement: egui::RectAlign::BOTTOM,
                            destroy_on_hidden: true,
                            ..Default::default()
                        },
                        open: Some(*open),
                        selectable: true,
                        selected_keys: Some(selected),
                        ..Default::default()
                    },
                },
                BreadcrumbItem::page("Details"),
            ];
            if let Some(BreadcrumbEvent::MenuTree {
                index,
                changes,
                action_href,
                title_clicked,
                title_href,
            }) = breadcrumb_with(
                ui,
                &trail,
                BreadcrumbOptions {
                    params: &[("id", "7")],
                    ..Default::default()
                },
                |_| None,
            ) {
                if let Some(click) = changes.click {
                    assert_eq!(index, 1);
                    assert!(!title_clicked);
                    assert!(title_href.is_none());
                    assert_eq!(
                        changes.open_change,
                        Some(DropdownOpenChange {
                            open: false,
                            source: DropdownOpenSource::Menu,
                        })
                    );
                    activated.push((
                        click.key.to_owned(),
                        click.key_path.into_iter().map(str::to_owned).collect(),
                        action_href,
                    ));
                }
                if let Some(change) = changes.open_change {
                    *open = change.open;
                }
                if let Some(selection) = changes.selection {
                    *selected = selection.selected_keys;
                }
            }
        },
        (
            false,
            BTreeSet::new(),
            Vec::<(String, Vec<String>, Option<String>)>::new(),
        ),
    );
    gallery.run_steps(3);
    gallery.get_by_role_and_label(Role::Link, "User 7").focus();
    gallery.run_steps(2);
    press(&mut gallery, Key::ArrowDown);
    assert!(gallery.get_by_label("Reports").is_focused());
    assert!(gallery.query_by_label("Account actions").is_some());
    press(&mut gallery, Key::ArrowRight);
    assert!(gallery.get_by_label("Activity").is_focused());
    press(&mut gallery, Key::ArrowRight);
    assert!(gallery.get_by_label("Audit log").is_focused());
    capture(&mut gallery, "breadcrumb", "48-grouped-route-menu");
    press(&mut gallery, Key::Enter);
    let (open, selected, activated) = gallery.state();
    assert!(!*open);
    assert_eq!(*selected, BTreeSet::from(["audit".to_owned()]));
    assert_eq!(
        activated.as_slice(),
        &[(
            "audit".to_owned(),
            vec![
                "audit".to_owned(),
                "activity".to_owned(),
                "reports".to_owned()
            ],
            Some("#/users/7/audit".to_owned())
        )]
    );
    assert!(gallery.query_by_label("Audit log").is_none());
    assert!(gallery.get_by_label("User 7").is_focused());
    press(&mut gallery, Key::ArrowDown);
    press(&mut gallery, Key::ArrowRight);
    press(&mut gallery, Key::ArrowRight);
    capture(&mut gallery, "breadcrumb", "50-grouped-route-menu-selected");
    press(&mut gallery, Key::ArrowDown);
    press(&mut gallery, Key::Enter);
    assert_eq!(
        gallery.state().2.last(),
        Some(&(
            "refresh".to_owned(),
            vec![
                "refresh".to_owned(),
                "activity".to_owned(),
                "reports".to_owned()
            ],
            None
        ))
    );
}

/// Check the status palette and disabled behavior in explicit horizontal and vertical layouts.
#[test]
fn steps_draw_error_details_and_respect_disabled_state() {
    let mut gallery = Harness::builder()
        .with_size([500.0, 330.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (current, orientation)| {
                white_surface(ui);
                let items = [
                    StepItem {
                        content: Some("Account ready"),
                        ..StepItem::new("Finished")
                    },
                    StepItem {
                        content: Some("Check the email"),
                        subtitle: Some("Retry"),
                        ..StepItem::new("In Process")
                    },
                    StepItem {
                        content: Some("Waiting for review"),
                        disabled: true,
                        ..StepItem::new("Waiting")
                    },
                ];
                if let Some(next) = steps_with(
                    ui,
                    &items,
                    *current,
                    StepsOptions {
                        orientation: *orientation,
                        responsive: false,
                        status: StepStatus::Error,
                        clickable: true,
                        initial: 4,
                        ..StepsOptions::default()
                    },
                    None,
                ) {
                    *current = next;
                }
            },
            (5_usize, StepsOrientation::Horizontal),
        );
    gallery.run_steps(3);
    let first = gallery.get_by_label("5. Finished").rect();
    let middle = gallery.get_by_label("6. In Process").rect();
    let last = gallery.get_by_label("7. Waiting").rect();
    assert_eq!(first.top(), last.top());
    assert_eq!(middle.height(), 54.0);
    assert_eq!(
        gallery
            .get_by_label("6. In Process")
            .accesskit_node()
            .description()
            .as_deref(),
        Some("Check the email")
    );
    let error = capture(&mut gallery, "steps", "40-horizontal-error-details");
    let sample = middle.left_top() + egui::vec2(16.0, 7.0);
    assert_eq!(
        error.get_pixel(sample.x as u32, sample.y as u32).0,
        [255, 77, 79, 255]
    );
    gallery.state_mut().1 = StepsOrientation::Vertical;
    gallery.run_steps(3);
    let middle = gallery.get_by_label("6. In Process").rect();
    let last = gallery.get_by_label("7. Waiting").rect();
    assert_eq!(middle.left(), last.left());
    assert_eq!(last.top() - middle.bottom(), 12.0);
    capture(&mut gallery, "steps", "41-vertical-error-details");
    gallery.hover_at(last.center());
    gallery.run_steps(2);
    for pressed in [true, false] {
        gallery.event(egui::Event::PointerButton {
            pos: last.center(),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        gallery.step();
    }
    gallery.run_steps(3);
    assert_eq!(gallery.state().0, 5);
    gallery.get_by_label("6. In Process").focus();
    gallery.run_steps(2);
    press(&mut gallery, Key::ArrowDown);
    assert!(gallery.get_by_label("5. Finished").is_focused());
    press(&mut gallery, Key::Enter);
    assert_eq!(gallery.state().0, 4);
}

/// Verify the native ring, outlined dots, and actionable inline steps.
#[test]
fn steps_render_progress_outlined_dots_and_inline_help() {
    let mut gallery = Harness::builder()
        .with_size([580.0, 290.0])
        .with_step_dt(0.1)
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (active, kind, percent)| {
                white_surface(ui);
                let items = [
                    StepItem {
                        content: Some("Account ready"),
                        ..StepItem::new("Finished")
                    },
                    StepItem {
                        content: Some("Check the email"),
                        ..StepItem::new("In Process")
                    },
                    StepItem {
                        content: Some("Waiting for review"),
                        ..StepItem::new("Waiting")
                    },
                ];
                if let Some(next) = steps_with(
                    ui,
                    &items,
                    *active,
                    StepsOptions {
                        clickable: true,
                        kind: *kind,
                        percent: Some(*percent),
                        variant: StepsVariant::Outlined,
                        ..StepsOptions::default()
                    },
                    None,
                ) {
                    *active = next;
                }
            },
            (1_usize, StepsType::Default, 25.0_f32),
        );
    gallery.run_steps(4);
    let progress = gallery.get_by_role_and_label(Role::ProgressIndicator, "Step progress");
    assert_eq!(progress.accesskit_node().numeric_value(), Some(25.0));
    let center = progress.rect().center();
    let frame = capture(&mut gallery, "steps", "50-outlined-progress");
    let right = center + egui::vec2(13.0, -13.0);
    let left = center + egui::vec2(-13.0, -13.0);
    let filled = frame.get_pixel(right.x as u32, right.y as u32).0;
    let empty = frame.get_pixel(left.x as u32, left.y as u32).0;
    assert!(filled[2] > filled[0] + 100);
    assert!(empty[2].abs_diff(empty[0]) < 16);
    gallery.state_mut().2 = 140.0;
    gallery.run_steps(6);
    assert_eq!(
        gallery
            .get_by_label("Step progress")
            .accesskit_node()
            .numeric_value(),
        Some(100.0)
    );
    gallery.state_mut().1 = StepsType::Dot;
    gallery.run_steps(3);
    assert!(gallery.query_by_label("Step progress").is_none());
    capture(&mut gallery, "steps", "51-outlined-dots");
    gallery.state_mut().1 = StepsType::Inline;
    gallery.run_steps(3);
    let middle = gallery.get_by_label("2. In Process").rect();
    gallery.hover_at(middle.center());
    gallery.run_steps(14);
    assert!(gallery.query_by_label("Check the email").is_some());
    capture(&mut gallery, "steps", "52-inline-help");
    gallery.get_by_label("2. In Process").focus();
    gallery.run_steps(2);
    press(&mut gallery, Key::ArrowRight);
    assert!(gallery.get_by_label("3. Waiting").is_focused());
    press(&mut gallery, Key::Enter);
    assert_eq!(gallery.state().0, 2);

    gallery.state_mut().0 = 1;
    gallery.state_mut().1 = StepsType::Navigation;
    gallery.hover_at(pos2(560.0, 240.0));
    gallery.run_steps(3);
    let current = gallery.get_by_label("2. In Process").rect();
    let nav = capture(&mut gallery, "steps", "56-navigation-active");
    let sample = current.center_bottom() - egui::vec2(0.0, 1.0);
    assert_eq!(
        nav.get_pixel(sample.x as u32, sample.y as u32).0,
        [22, 119, 255, 255]
    );

    gallery.state_mut().1 = StepsType::Panel;
    gallery.run_steps(3);
    let current = gallery.get_by_label("2. In Process").rect();
    let panel = capture(&mut gallery, "steps", "57-outlined-panels");
    let arrow = current.right_center() + egui::vec2(12.0, 0.0);
    assert_eq!(
        panel.get_pixel(arrow.x as u32, arrow.y as u32).0,
        [230, 244, 255, 255]
    );
    gallery.get_by_label("3. Waiting").click();
    gallery.run_steps(3);
    assert_eq!(gallery.state().0, 2);
}

/// Retain endpoints and original numbering when compacting, and render the centered progress marker.
#[test]
fn steps_collapse_hidden_ranges_and_place_the_title_below() {
    let mut gallery = Harness::builder()
        .with_size([740.0, 300.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (current, stacked)| {
                white_surface(ui);
                let items = [
                    "Step 1", "Step 2", "Step 3", "Step 4", "Step 5", "Step 6", "Step 7",
                ]
                .map(StepItem::new);
                if let Some(next) = steps_with(
                    ui,
                    &items,
                    *current,
                    StepsOptions {
                        initial: 4,
                        max_count: Some(5),
                        clickable: true,
                        percent: Some(60.0),
                        title_placement: if *stacked {
                            StepsTitlePlacement::Vertical
                        } else {
                            StepsTitlePlacement::Horizontal
                        },
                        ..StepsOptions::default()
                    },
                    None,
                ) {
                    *current = next;
                }
            },
            (7_usize, false),
        );
    gallery.run_steps(3);
    assert!(gallery.query_by_label("6. Step 2").is_none());
    assert!(gallery.query_by_label("10. Step 6").is_none());
    let first = gallery.get_by_label("5. Step 1").rect();
    let last = gallery.get_by_label("11. Step 7").rect();
    assert_eq!(first.top(), last.top());
    let active = gallery.get_by_label("8. Step 4");
    assert_eq!(active.accesskit_node().is_selected(), Some(true));
    capture(&mut gallery, "steps", "60-collapsed-ranges");
    gallery.get_by_label("11. Step 7").click();
    gallery.run_steps(3);
    assert_eq!(gallery.state().0, 10);
    assert!(gallery.get_by_label("11. Step 7").is_focused());
    assert!(gallery.query_by_label("10. Step 6").is_some());
    capture(&mut gallery, "steps", "61-collapsed-last-selected");
    gallery.state_mut().0 = 7;
    gallery.state_mut().1 = true;
    gallery.run_steps(3);
    let active = gallery.get_by_label("8. Step 4").rect();
    let ring = gallery.get_by_label("Step progress").rect();
    assert!((active.center().x - ring.center().x).abs() < 1.0);
    assert!(active.bottom() > ring.bottom() + 12.0);
    capture(&mut gallery, "steps", "62-title-below-progress");
}

/// Move a vertical carousel by dragging and using the arrow keys.
/// Example: dragging upward advances to slide 2 and Down advances to slide 3.
#[test]
fn carousel_drag_and_keyboard_respect_vertical_placement_and_bounds() {
    let mut gallery = Harness::builder()
        .with_size([390.0, 300.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, page| {
                white_surface(ui);
                carousel_with(
                    ui,
                    egui::Id::unique("vertical-carousel"),
                    3,
                    page,
                    CarouselOptions {
                        arrows: true,
                        draggable: true,
                        infinite: false,
                        dot_placement: CarouselDotPlacement::End,
                        speed: Duration::from_millis(100),
                        ..CarouselOptions::default()
                    },
                    None,
                    draw_demo_slide,
                )
                .0;
            },
            0_usize,
        );
    gallery.run_steps(3);
    assert!(gallery.query_by_label("Previous slide").is_none());
    let surface = gallery.get_by_label("Carousel").rect();
    let dot = gallery.get_by_label("Slide 1").rect();
    assert!((surface.right() - dot.center().x - 13.5).abs() < 0.01);
    assert!(dot.height() > dot.width());
    let from = surface.center() + egui::vec2(-40.0, 30.0);
    let to = from - egui::vec2(0.0, 68.0);
    gallery.hover_at(from);
    gallery.run_steps(2);
    gallery.drag_at(from);
    gallery.step();
    gallery.hover_at(to);
    gallery.step();
    gallery.drop_at(to);
    gallery.run_steps(3);
    assert_eq!(*gallery.state(), 1);
    gallery.get_by_label("Carousel").focus();
    gallery.run_steps(2);
    press(&mut gallery, Key::ArrowDown);
    assert_eq!(*gallery.state(), 2);
    press(&mut gallery, Key::ArrowDown);
    assert_eq!(*gallery.state(), 2);
    assert!(gallery.query_by_label("Next slide").is_none());
    capture(&mut gallery, "carousel", "30-vertical-end");
}

/// Freeze the timer during hover and inspect an in-progress fade.
/// Example: a two-second autoplay interval remains on slide 1 while the pointer is over it.
#[test]
fn carousel_autoplay_resumes_with_a_fade_after_hover() {
    let mut gallery = Harness::builder()
        .with_size([390.0, 300.0])
        .with_step_dt(0.1)
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, page| {
                white_surface(ui);
                carousel_with(
                    ui,
                    egui::Id::unique("fade-carousel"),
                    3,
                    page,
                    CarouselOptions {
                        effect: CarouselEffect::Fade,
                        dot_placement: CarouselDotPlacement::Top,
                        speed: Duration::from_millis(400),
                        autoplay: Some(CarouselAutoplay {
                            interval: Duration::from_secs(2),
                            dot_duration: true,
                        }),
                        ..CarouselOptions::default()
                    },
                    None,
                    draw_demo_slide,
                )
                .0;
            },
            0_usize,
        );
    let area = gallery.get_by_label("Carousel").rect();
    let surface_point = pos2(area.left() + 40.0, area.center().y);
    gallery.hover_at(area.center());
    gallery.run_steps(28);
    assert_eq!(*gallery.state(), 0);
    assert_eq!(
        gallery.get_by_label("Slide 1").rect().center().y,
        area.top() + 13.5
    );
    let resting = gallery.render().expect("render resting slide");
    assert_eq!(
        resting
            .get_pixel(surface_point.x as u32, surface_point.y as u32)
            .0,
        [54, 77, 121, 255]
    );
    gallery.hover_at(pos2(area.left() + 20.0, area.bottom() + 40.0));
    for _ in 0..30 {
        gallery.step();
        if *gallery.state() == 1 {
            break;
        }
    }
    assert_eq!(*gallery.state(), 1);
    gallery.step();
    let fade = capture(&mut gallery, "carousel", "31-autoplay-fade");
    let mixed = fade
        .get_pixel(surface_point.x as u32, surface_point.y as u32)
        .0;
    assert_ne!(mixed, [54, 77, 121, 255]);
    assert_ne!(mixed, [8, 151, 156, 255]);
    gallery.run_steps(5);
    let rest = capture(&mut gallery, "carousel", "32-autoplay-top-dots");
    assert_eq!(
        rest.get_pixel(surface_point.x as u32, surface_point.y as u32)
            .0,
        [8, 151, 156, 255]
    );
}

/// Drive a carousel through all dot placements and assert command completion once per change.
#[test]
fn carousel_programmatic_transitions_and_configurable_dots() {
    let mut gallery = Harness::builder()
        .with_size([390.0, 300.0])
        .with_step_dt(0.05)
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (page, options, command, before, after)| {
                white_surface(ui);
                let (
                    _,
                    CarouselChanges {
                        before_change,
                        after_change,
                    },
                ) = carousel_with(
                    ui,
                    egui::Id::unique("programmatic-carousel"),
                    3,
                    page,
                    *options,
                    command.take(),
                    draw_demo_slide,
                );
                before.extend(before_change);
                after.extend(after_change);
            },
            (
                0_usize,
                CarouselOptions {
                    speed: Duration::from_millis(400),
                    wait_for_animate: true,
                    arrows: true,
                    ..CarouselOptions::default()
                },
                None::<CarouselCommand>,
                Vec::<(usize, usize)>::new(),
                Vec::<usize>::new(),
            ),
        );
    gallery.run_steps(2);
    let surface = gallery.get_by_label("Carousel").rect();
    for (placement, center, sample) in [
        (
            CarouselDotPlacement::Bottom,
            pos2(surface.center().x, surface.bottom() - 13.5),
            "40-dots-bottom",
        ),
        (
            CarouselDotPlacement::Top,
            pos2(surface.center().x, surface.top() + 13.5),
            "41-dots-top",
        ),
        (
            CarouselDotPlacement::Start,
            pos2(surface.left() + 13.5, surface.center().y),
            "42-dots-start",
        ),
        (
            CarouselDotPlacement::End,
            pos2(surface.right() - 13.5, surface.center().y),
            "43-dots-end",
        ),
    ] {
        gallery.state_mut().1.dot_placement = placement;
        gallery.step();
        assert!(gallery.get_by_label("Slide 2").rect().contains(center));
        capture(&mut gallery, "carousel", sample);
    }
    gallery.state_mut().1.dots = false;
    gallery.step();
    assert!(gallery.query_by_label("Slide 1").is_none());
    capture(&mut gallery, "carousel", "44-dots-hidden");

    gallery.state_mut().2 = Some(CarouselCommand::Next);
    gallery.step();
    assert_eq!(gallery.state().0, 1);
    assert_eq!(gallery.state().3, [(0, 1)]);
    assert!(gallery.state().4.is_empty());
    gallery.get_by_label("Next slide").click();
    gallery.step();
    assert_eq!(gallery.state().0, 1);
    gallery.state_mut().2 = Some(CarouselCommand::Next);
    gallery.step();
    assert_eq!(gallery.state().0, 1);
    gallery.run_steps(10);
    assert_eq!(gallery.state().4, [1]);

    gallery.state_mut().1.wait_for_animate = false;
    gallery.state_mut().2 = Some(CarouselCommand::Next);
    gallery.step();
    assert_eq!(gallery.state().3, [(0, 1), (1, 2)]);
    assert_eq!(gallery.state().4, [1]);
    gallery.state_mut().2 = Some(CarouselCommand::GoTo {
        index: 0,
        animate: false,
    });
    gallery.step();
    assert_eq!(gallery.state().0, 0);
    assert_eq!(gallery.state().3, [(0, 1), (1, 2), (2, 0)]);
    assert_eq!(gallery.state().4, [1, 2, 0]);
    let immediate = capture(&mut gallery, "carousel", "45-control-jump-immediate");
    let sample = surface.left_center() + egui::vec2(40.0, 0.0);
    assert_eq!(
        immediate.get_pixel(sample.x as u32, sample.y as u32).0,
        [54, 77, 121, 255]
    );

    gallery.state_mut().0 = 2;
    gallery.step();
    assert_eq!(gallery.state().3.last(), Some(&(0, 2)));
    gallery.run_steps(10);
    assert_eq!(gallery.state().4, [1, 2, 0, 2]);
}

/// Lay out each slide at its own height and verify the selected transition curve from the frame.
#[test]
fn carousel_adapts_height_and_applies_scroll_easing() {
    let mut gallery = Harness::builder()
        .with_size([390.0, 300.0])
        .with_step_dt(0.1)
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (page, command)| {
                white_surface(ui);
                carousel_with(
                    ui,
                    egui::Id::unique("adaptive-carousel"),
                    2,
                    page,
                    CarouselOptions {
                        adaptive_height: true,
                        easing: CarouselEasing::EaseIn,
                        speed: Duration::from_millis(400),
                        ..CarouselOptions::default()
                    },
                    command.take(),
                    |ui, index| {
                        let height = [84.0, 148.0][index];
                        let (body, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), height),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect_filled(
                            body,
                            0,
                            [
                                Color32::from_rgb(54, 77, 121),
                                Color32::from_rgb(8, 151, 156),
                            ][index],
                        );
                        ui.painter().text(
                            body.center(),
                            egui::Align2::CENTER_CENTER,
                            (index + 1).to_string(),
                            egui::FontId::proportional(18.0),
                            Color32::WHITE,
                        );
                    },
                );
                ui.add(Button::new("Below carousel"));
            },
            (0_usize, None::<CarouselCommand>),
        );
    gallery.run_steps(3);
    let initial = gallery.get_by_label("Carousel").rect();
    let below = gallery.get_by_label("Below carousel").rect().top();
    assert_eq!(initial.height(), 84.0);
    capture(&mut gallery, "carousel", "60-adaptive-short");
    gallery.state_mut().1 = Some(CarouselCommand::Next);
    gallery.run_steps(3);
    let current = gallery.get_by_label("Carousel").rect();
    assert_eq!(current.height(), 148.0);
    assert_eq!(
        gallery.get_by_label("Below carousel").rect().top() - below,
        64.0
    );
    let frame = capture(&mut gallery, "carousel", "61-ease-in-midpoint");
    let point = current.center();
    assert_eq!(
        frame.get_pixel(point.x as u32, point.y as u32).0,
        [54, 77, 121, 255]
    );
    gallery.run_steps(4);
    let frame = capture(&mut gallery, "carousel", "62-adaptive-tall");
    let point = current.left_top() + egui::vec2(20.0, 100.0);
    assert_eq!(
        frame.get_pixel(point.x as u32, point.y as u32).0,
        [8, 151, 156, 255]
    );
}

/// Fill a slide with a color so the transition can be sampled without text interference.
fn draw_demo_slide(ui: &mut Ui, index: usize) {
    let fill = [
        Color32::from_rgb(54, 77, 121),
        Color32::from_rgb(8, 151, 156),
        Color32::from_rgb(114, 46, 209),
    ][index];
    ui.painter().rect_filled(ui.max_rect(), 0, fill);
    ui.vertical_centered(|ui| {
        ui.add_space(64.0);
        egui_antd::paint_text(
            ui,
            (index + 1).to_string(),
            egui::FontId::proportional(18.0),
            Color32::WHITE,
        );
    });
}

/// Follow a wheel-scrolled section and click its first link to return.
/// Example: a 210-point wheel movement highlights Usage even without a click.
#[test]
fn anchor_highlight_follows_document_scroll() {
    let mut gallery = Harness::builder()
        .with_size([610.0, 330.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, current| {
                white_surface(ui);
                let sections = ["Introduction", "Usage", "API reference"];
                ui.horizontal_top(|ui| {
                    let target = anchor_with_active(ui, &sections, *current);
                    ui.add_space(8.0);
                    let document = ui
                        .vertical(|ui| {
                            ui.spacing_mut().scroll.fade.strength = 0.0;
                            egui::ScrollArea::vertical()
                                .id_salt("document")
                                .max_height(210.0)
                                .animated(false)
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                )
                                .show(ui, |ui| {
                                    let mut headings = [0.0; 3];
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    let origin = ui.cursor().top();
                                    for (index, title) in sections.into_iter().enumerate() {
                                        let (surface, _) = ui.allocate_exact_size(
                                            egui::vec2(426.0, 200.0),
                                            egui::Sense::hover(),
                                        );
                                        headings[index] = surface.top() - origin;
                                        let color = [0xfffafa, 0xfafffa, 0xfafaff][index];
                                        ui.painter().rect_filled(
                                            surface,
                                            0,
                                            Color32::from_rgb(
                                                (color >> 16) as u8,
                                                (color >> 8) as u8,
                                                color as u8,
                                            ),
                                        );
                                        ui.painter().text(
                                            surface.left_top(),
                                            egui::Align2::LEFT_TOP,
                                            title,
                                            egui::FontId::proportional(20.0),
                                            Color32::from_gray(31),
                                        );
                                        if target == Some(index) {
                                            ui.scroll_to_rect(surface, Some(egui::Align::Min));
                                        }
                                    }
                                    ui.add_space(10.0);
                                    headings
                                })
                        })
                        .inner;
                    let active = target.or_else(|| {
                        active_anchor(&document.inner, document.state.clamped_offset().y, 0.0)
                    });
                    if active != *current {
                        *current = active;
                        ui.ctx().request_repaint();
                    }
                });
            },
            Some(0_usize),
        );
    gallery.run_steps(3);
    gallery.hover_at(pos2(320.0, 90.0));
    gallery.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -210.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    gallery.run_steps(3);
    assert_eq!(*gallery.state(), Some(1));
    let active = gallery.get_by_role_and_label(Role::Link, "Usage");
    let pixel = pos2(active.rect().left() + 1.0, active.rect().center().y);
    let image = capture(&mut gallery, "anchor", "30-wheel-updates-active");
    assert_eq!(
        image.get_pixel(pixel.x as u32, pixel.y as u32).0,
        [22, 119, 255, 255]
    );
    gallery
        .get_by_role_and_label(Role::Link, "Introduction")
        .click();
    gallery.run_steps(4);
    assert_eq!(*gallery.state(), Some(0));
}

/// Verify horizontal ink, keyboard activation, and a heading-specific scroll offset.
#[test]
fn anchor_horizontal_links_follow_per_target_offsets() {
    let mut gallery = Harness::builder()
        .with_size([450.0, 300.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, (active, offset)| {
                white_surface(ui);
                let sections = ["Introduction", "Usage", "Reference"];
                let offsets = [None, Some(28.0), None];
                let target = anchor_horizontal(ui, &sections, *active);
                ui.spacing_mut().scroll.fade.strength = 0.0;
                let document = egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .animated(false)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        let mut positions = [0.0; 3];
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let top = ui.cursor().top();
                        for (index, section) in sections.iter().enumerate() {
                            let (_, response) = ui.allocate_exact_size(
                                egui::vec2(400.0, 150.0),
                                egui::Sense::hover(),
                            );
                            positions[index] = response.rect.top() - top;
                            ui.painter().rect_filled(
                                response.rect,
                                0,
                                [
                                    Color32::from_rgb(250, 255, 250),
                                    Color32::from_rgb(250, 250, 255),
                                    Color32::from_rgb(255, 250, 235),
                                ][index],
                            );
                            ui.painter().text(
                                response.rect.left_top(),
                                egui::Align2::LEFT_TOP,
                                *section,
                                egui::FontId::proportional(20.0),
                                Color32::from_gray(31),
                            );
                            if target == Some(index) {
                                scroll_to_anchor_with_offset(
                                    ui,
                                    &response,
                                    offsets[index].unwrap_or(0.0),
                                );
                            }
                        }
                        ui.add_space(30.0);
                        positions
                    });
                *offset = document.state.clamped_offset().y;
                let next = target.or_else(|| {
                    active_anchor_with_offsets(&document.inner, *offset, 0.0, &offsets, 5.0)
                });
                if *active != next {
                    *active = next;
                    ui.ctx().request_repaint();
                }
            },
            (Some(0_usize), 0.0_f32),
        );
    gallery.run_steps(3);
    let first = gallery.get_by_role_and_label(Role::Link, "Introduction");
    let second = gallery.get_by_role_and_label(Role::Link, "Usage");
    assert_eq!(first.rect().top(), second.rect().top());
    first.focus();
    gallery.run_steps(2);
    press(&mut gallery, Key::ArrowRight);
    assert!(
        gallery
            .get_by_role_and_label(Role::Link, "Usage")
            .is_focused()
    );
    press(&mut gallery, Key::Enter);
    assert_eq!(gallery.state().0, Some(1));
    assert!(
        (gallery.state().1 - 122.0).abs() < 1.0,
        "scroll offset {}",
        gallery.state().1
    );
    let area = gallery.get_by_role_and_label(Role::Link, "Usage").rect();
    let image = capture(&mut gallery, "anchor", "40-horizontal-per-link-offset");
    let ink = area.center_bottom() - egui::vec2(0.0, 1.0);
    assert_eq!(
        image.get_pixel(ink.x as u32, ink.y as u32).0,
        [22, 119, 255, 255]
    );
    assert_eq!(
        active_anchor_with_offsets(&[0.0, 150.0], 120.0, 0.0, &[None, Some(28.0)], 1.0),
        Some(0)
    );
}

/// Draw a solid screenshot background. Example: an empty corner is white.
fn white_surface(ui: &Ui) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
}

/// Send keyboard input through the native event loop. Example: Enter activates the focused control.
fn press<State>(harness: &mut Harness<'_, State>, key: Key) {
    harness.key_press(key);
    harness.run_steps(3);
}

/// Save the rendered frame outside the tracked code. Example: `tabs/30-keyboard-activity.png`.
fn capture<State>(
    harness: &mut Harness<'_, State>,
    component: &str,
    name: &str,
) -> image::RgbaImage {
    let image = harness.render().expect("render navigation");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = PathBuf::from(root).join(component);
        fs::create_dir_all(&directory).expect("create component screenshot directory");
        let name = directory.join(format!("{name}.png"));
        let pending = name.with_extension("png.part");
        image
            .save_with_format(&pending, image::ImageFormat::Png)
            .expect("write navigation screenshot");
        fs::rename(pending, name).expect("publish navigation screenshot");
    }
    image
}
