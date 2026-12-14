use std::{collections::BTreeSet, env, fs, path::PathBuf};

use egui::{Color32, Key, Role, pos2};
use egui_antd::{
    Button, DropdownItem, DropdownMenuOptions, DropdownOpenSource, DropdownOptions,
    DropdownPopupState, DropdownTrigger, MenuAdornment, MenuEntry, MenuItemPresentation,
    MenuPresentation, Size, TabBarExtras, TabItem, TabsMore, TabsMorePopup, TabsOptions, TextKind,
    ThemeMetrics, dropdown_menu, dropdown_with_popup_state, tabs_with, typography,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

const ENTRIES: &[MenuEntry<'static>] = &[
    MenuEntry::Group {
        label: "Group title",
        children: &[
            MenuEntry::item("first", "1st menu item"),
            MenuEntry::item("second", "2nd menu item"),
        ],
    },
    MenuEntry::SubMenu {
        key: "sub",
        label: "sub menu",
        icon: None,
        disabled: false,
        children: &[
            MenuEntry::item("third", "3rd menu item"),
            MenuEntry::item("fourth", "4th menu item"),
            MenuEntry::SubMenu {
                key: "deep",
                label: "More actions",
                icon: None,
                disabled: false,
                children: &[MenuEntry::item("export", "Export")],
            },
        ],
    },
    MenuEntry::SubMenu {
        key: "disabled",
        label: "disabled sub menu",
        icon: None,
        disabled: true,
        children: &[MenuEntry::item("fifth", "5th menu item")],
    },
];

const CONTROLLED_ENTRIES: &[MenuEntry<'static>] = &[
    MenuEntry::SubMenu {
        key: "projects",
        label: "Projects",
        icon: None,
        disabled: false,
        children: &[
            MenuEntry::item("recent", "Recent"),
            MenuEntry::SubMenu {
                key: "reports",
                label: "Reports",
                icon: None,
                disabled: false,
                children: &[MenuEntry::item("annual", "Annual report")],
            },
        ],
    },
    MenuEntry::item("documents", "Documents"),
    MenuEntry::item("settings", "Settings"),
    MenuEntry::item("archive", "Archive"),
    MenuEntry::SubMenu {
        key: "exports",
        label: "Exports",
        icon: None,
        disabled: false,
        children: &[MenuEntry::item("csv", "CSV")],
    },
];

/// Caller-owned interaction state. Example: selecting Export records export/deep/sub.
#[derive(Default)]
struct State {
    /// Outer opening gesture.
    trigger: DropdownTrigger,
    /// Keep the cascade open when an item is selected.
    multiple: bool,
    /// Optional set of expanded titles, ordered from the root.
    path: Option<Vec<String>>,
    /// Accept proposed changes to the caller-owned expansion path.
    accept_path: bool,
    /// Most recent requested expansion path.
    requested_path: Option<Vec<String>>,
    /// Authoritative expanded submenu keys for the independent branches example.
    open_keys: Option<BTreeSet<String>>,
    /// Most recent requested independent submenu keys.
    requested_keys: Option<BTreeSet<String>>,
    /// Confirmed selected keys.
    selected: BTreeSet<String>,
    /// Most recent activation with its hierarchy.
    clicked: Vec<&'static str>,
    /// Most recent dismissal source.
    closed_by: Option<DropdownOpenSource>,
    /// Optional caller-controlled outer visibility.
    open: Option<bool>,
    /// Release the nested path when the outer menu closes.
    destroy: bool,
}

/// Draw the published hierarchy with the library's stock Ant Design button.
fn harness(state: State) -> Harness<'static, State> {
    Harness::builder()
        .with_size([600.0, 340.0])
        .with_step_dt(0.025)
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(configure_fonts)
        .build_ui_state(
            |ui, state| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                let trigger = ui
                    .with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.add(Button::new("Cascading menu"))
                    })
                    .inner;
                let controlled_path = state
                    .path
                    .as_ref()
                    .map(|path| path.iter().map(String::as_str).collect::<Vec<_>>());
                let changes = dropdown_menu(
                    ui,
                    &trigger,
                    if state.open_keys.is_some() {
                        CONTROLLED_ENTRIES
                    } else {
                        ENTRIES
                    },
                    DropdownMenuOptions {
                        popup: DropdownOptions {
                            trigger: state.trigger,
                            destroy_on_hidden: state.destroy,
                            ..Default::default()
                        },
                        open: state.open,
                        open_path: controlled_path.as_deref(),
                        open_keys: state.open_keys.as_ref(),
                        submenu_trigger: if state.trigger == DropdownTrigger::Click
                            && (state.open_keys.is_some() || state.open.is_some())
                        {
                            DropdownTrigger::Click
                        } else {
                            DropdownTrigger::Hover
                        },
                        selected_keys: Some(&state.selected),
                        selectable: state.multiple,
                        multiple: state.multiple,
                        ..Default::default()
                    },
                );
                if let Some(change) = changes.open_change
                    && !change.open
                {
                    state.closed_by = Some(change.source);
                }
                if let Some(path) = changes.open_path {
                    state.requested_path = Some(path.clone());
                    if state.path.is_some() && state.accept_path {
                        state.path = Some(path);
                        ui.ctx().request_repaint();
                    }
                }
                if let Some(keys) = changes.open_keys {
                    state.requested_keys = Some(keys.clone());
                    if state.accept_path {
                        state.open_keys = Some(keys);
                        ui.ctx().request_repaint();
                    }
                }
                if let Some(click) = changes.click {
                    state.clicked = click.key_path;
                }
                if let Some(selection) = changes.selection {
                    state.selected = selection.selected_keys;
                    ui.ctx().request_repaint();
                }
            },
            state,
        )
}

/// A declined close leaves both submenu levels mounted. An accepted close applies destroyOnHidden.
#[test]
fn dropdown_cascade_destroys_only_after_accepted_close() {
    for destroy in [false, true] {
        let mut ui = harness(State {
            open: Some(true),
            destroy,
            trigger: DropdownTrigger::Click,
            ..Default::default()
        });
        ui.run_steps(5);
        ui.get_by_label("sub menu").click();
        ui.run_steps(5);
        ui.get_by_label("More actions").click();
        ui.run_steps(5);
        ui.get_by_label("Export").click();
        ui.run_steps(5);
        assert_eq!(ui.state().closed_by, Some(DropdownOpenSource::Menu));
        ui.get_by_label("Export");
        ui.state_mut().open = Some(false);
        ui.run_steps(5);
        assert!(ui.query_by_label("Export").is_none());
        ui.state_mut().open = Some(true);
        ui.run_steps(5);
        assert_eq!(ui.query_by_label("Export").is_none(), destroy);
    }
}

/// Align the menu surface to the center arrow and place shortcut glyphs in the row hit target.
#[test]
fn dropdown_center_arrow_and_extra_share_the_official_layout() {
    let mut ui = Harness::builder()
        .with_size([480.0, 300.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(configure_fonts)
        .build_ui_state(
            |ui, selected| {
                ui.ctx()
                    .layer_painter(egui::LayerId::background())
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.horizontal(|ui| {
                    ui.add_space(100.0);
                    let trigger = ui.add(Button::new("Account actions"));
                    let paint = |ui: &egui::Ui, rect: egui::Rect, color| {
                        ui.painter().text(
                            rect.right_center(),
                            egui::Align2::RIGHT_CENTER,
                            "⌘P",
                            ThemeMetrics::current(ui).font(Size::Small),
                            color,
                        );
                    };
                    let lookup = |key: &str| MenuItemPresentation {
                        extra: (key == "profile").then_some(MenuAdornment {
                            width: 22.0,
                            paint: &paint,
                        }),
                        ..Default::default()
                    };
                    let changes = dropdown_menu(
                        ui,
                        &trigger,
                        &[
                            MenuEntry::item("account", "My Account"),
                            MenuEntry::item("profile", "Profile"),
                            MenuEntry::item("billing", "Billing"),
                        ],
                        DropdownMenuOptions {
                            popup: DropdownOptions {
                                trigger: DropdownTrigger::Click,
                                arrow: true,
                                arrow_point_at_center: true,
                                ..Default::default()
                            },
                            presentation: MenuPresentation {
                                item: Some(&lookup),
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                    );
                    if let Some(click) = changes.click {
                        *selected = Some(click.key);
                    }
                });
            },
            None::<&'static str>,
        );
    ui.get_by_label("Account actions").click();
    ui.run_steps(5);
    let trigger = ui.get_by_label("Account actions").rect();
    let profile = ui.get_by_role_and_label(Role::MenuItem, "Profile").rect();
    assert!((profile.left() - (trigger.center().x - 16.0)).abs() <= 1.0);
    let point = pos2(profile.right() - 16.0, profile.center().y);
    capture(&mut ui, "84-centered-arrow-and-extra");
    ui.hover_at(point);
    ui.drag_at(point);
    ui.step();
    ui.drop_at(point);
    ui.run_steps(5);
    assert_eq!(*ui.state(), Some("profile"));
}

/// Store the popup values independently under each actual trigger, including one hosted by Tabs More.
#[test]
fn dropdown_owned_content_survives_rejected_close_and_scopes_nested_popups() {
    let mut ui = Harness::builder()
        .with_size([500.0, 380.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            |ui,
             (open, retained, nested): &mut (
                bool,
                DropdownPopupState<usize>,
                DropdownPopupState<usize>,
            )| {
                let trigger = ui.add(Button::new("Controlled dropdown"));
                dropdown_with_popup_state(
                    ui,
                    &trigger,
                    &[DropdownItem::new("Request close")],
                    DropdownOptions {
                        trigger: DropdownTrigger::Click,
                        destroy_on_hidden: true,
                        ..Default::default()
                    },
                    Some(*open),
                    Default::default(),
                    retained,
                    || 0,
                    |ui, count, menu| {
                        if ui.add(Button::new("Change controlled")).clicked() {
                            *count += 1;
                        }
                        typography(ui, TextKind::Body, format!("Controlled count {count}"));
                        menu(ui);
                    },
                );
                let nested = std::cell::RefCell::new(nested);
                let render = |ui: &mut egui::Ui, _: &mut TabsMorePopup<'_>| {
                    let trigger = ui.add(Button::new("Secondary dropdown"));
                    dropdown_with_popup_state(
                        ui,
                        &trigger,
                        &[DropdownItem::new("Nested item")],
                        DropdownOptions {
                            trigger: DropdownTrigger::Click,
                            destroy_on_hidden: true,
                            ..Default::default()
                        },
                        None,
                        Default::default(),
                        &mut **nested.borrow_mut(),
                        || 0,
                        |ui, count, menu| {
                            if ui.add(Button::new("Change nested")).clicked() {
                                *count += 1;
                            }
                            typography(ui, TextKind::Body, format!("Nested count {count}"));
                            menu(ui);
                        },
                    );
                };
                ui.vertical(|ui| {
                    ui.set_max_width(250.0);
                    tabs_with(
                        ui,
                        &[
                            TabItem::new("1", "Project overview"),
                            TabItem::new("2", "Team activity"),
                            TabItem::new("3", "Project settings"),
                            TabItem::new("4", "Customer feedback"),
                            TabItem::new("5", "Usage reports"),
                        ],
                        Some("1"),
                        TabsOptions {
                            more: TabsMore {
                                triggers: &[egui_antd::PopupTrigger::Click],
                                popup_render: Some(&render),
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                        TabBarExtras::default(),
                        |_, _| {},
                    );
                });
            },
            (
                true,
                DropdownPopupState::default(),
                DropdownPopupState::default(),
            ),
        );
    ui.run_steps(5);
    ui.get_by_label("Change controlled").click();
    ui.run_steps(5);
    ui.get_by_label("Request close").click();
    ui.run_steps(5);
    ui.get_by_label("Controlled count 1");
    assert_eq!(ui.state().1.get().copied(), Some(1));
    ui.state_mut().0 = false;
    ui.run_steps(5);
    assert!(ui.state().1.get().is_none());
    ui.get_by_label("More tabs").click();
    ui.run_steps(6);
    ui.get_by_label("Secondary dropdown").click();
    ui.run_steps(6);
    ui.get_by_label("Change nested").click();
    ui.run_steps(6);
    ui.get_by_label("Nested count 1");
    ui.get_by_label("Secondary dropdown");
    capture(&mut ui, "85-more-secondary-dropdown");
    ui.get_by_label("Nested item").click();
    ui.run_steps(6);
    assert!(ui.query_by_label("Nested item").is_none());
    assert!(ui.state().2.get().is_none());
    ui.get_by_label("Secondary dropdown").click();
    ui.run_steps(6);
    ui.get_by_label("Nested count 0");
    ui.get_by_label("Change nested").click();
    ui.run_steps(5);
    ui.get_by_label("Nested count 1");
    ui.get_by_label("More tabs").click();
    ui.run_steps(6);
    assert!(ui.query_by_label("Secondary dropdown").is_none());
    ui.get_by_label("More tabs").click();
    ui.run_steps(6);
    assert!(ui.query_by_label("Nested item").is_none());
    assert!(ui.state().2.get().is_none());
    ui.get_by_label("Secondary dropdown").click();
    ui.run_steps(6);
    ui.get_by_label("Nested count 0");
}

/// Hover through the whole branch and verify the disabled title and path of the actionable leaf.
#[test]
fn dropdown_cascade_hover_selection_closes_all_layers() {
    let mut ui = harness(State::default());
    ui.run_steps(3);
    ui.get_by_label("Cascading menu").hover();
    ui.run_steps(5);
    let group = ui.get_by_label("Group title").rect();
    let first = ui.get_by_label("1st menu item").rect();
    assert_eq!(first.left() - group.left(), 8.0);
    assert_eq!(first.height(), 32.0);
    let disabled = ui.get_by_label("disabled sub menu");
    assert!(disabled.accesskit_node().is_disabled());
    disabled.hover();
    ui.run_steps(7);
    assert!(ui.query_by_label("5th menu item").is_none());
    ui.get_by_label("sub menu").hover();
    ui.run_steps(5);
    let parent = ui.get_by_label("sub menu").rect();
    assert!(ui.get_by_label("3rd menu item").rect().left() >= parent.right());
    ui.get_by_label("More actions").hover();
    ui.run_steps(5);
    ui.get_by_label("Export").hover();
    ui.run_steps(8);
    assert!(ui.query_by_label("1st menu item").is_some());
    assert!(ui.query_by_label("3rd menu item").is_some());
    ui.get_by_label("More actions").hover();
    ui.run_steps(2);
    capture(&mut ui, "80-cascade");
    ui.get_by_label("Export").click();
    ui.run_steps(5);
    assert_eq!(ui.state().clicked, ["export", "deep", "sub"]);
    assert_eq!(ui.state().closed_by, Some(DropdownOpenSource::Menu));
    assert!(ui.query_by_label("Group title").is_none());
    assert!(ui.get_by_label("Cascading menu").is_focused());
}

/// Keep all levels open for multiple selection, then dismiss only the deepest level on Escape.
#[test]
fn dropdown_cascade_keyboard_multiple_and_focus_return() {
    let mut ui = harness(State {
        trigger: DropdownTrigger::Click,
        multiple: true,
        ..Default::default()
    });
    ui.run_steps(3);
    ui.get_by_role_and_label(Role::Button, "Cascading menu")
        .focus();
    ui.run_steps(3);
    for key in [Key::ArrowDown, Key::ArrowDown, Key::ArrowDown] {
        ui.key_press(key);
        ui.run_steps(4);
    }
    assert!(ui.get_by_label("sub menu").is_focused());
    ui.key_press(Key::ArrowRight);
    ui.run_steps(5);
    assert!(ui.get_by_label("3rd menu item").is_focused());
    ui.key_press(Key::Enter);
    ui.run_steps(4);
    assert!(ui.state().selected.contains("third"));
    assert!(ui.get_by_label("3rd menu item").is_focused());
    assert!(ui.query_by_label("Group title").is_some());
    ui.key_press(Key::Enter);
    ui.run_steps(4);
    assert!(ui.state().selected.is_empty());
    ui.key_press(Key::Escape);
    ui.run_steps(4);
    assert!(ui.query_by_label("3rd menu item").is_none());
    assert!(ui.get_by_label("sub menu").is_focused());
    ui.key_press(Key::Escape);
    ui.run_steps(4);
    assert!(ui.query_by_label("sub menu").is_none());
    assert!(ui.get_by_label("Cascading menu").is_focused());
    assert_eq!(ui.state().closed_by, Some(DropdownOpenSource::Trigger));
}

/// Wait for a controlled path to be accepted, and dismiss from outside its floating layers.
#[test]
fn dropdown_cascade_waits_for_controlled_branch_and_dismisses_outside() {
    let mut ui = harness(State {
        trigger: DropdownTrigger::Click,
        path: Some(Vec::new()),
        ..Default::default()
    });
    ui.run_steps(3);
    ui.get_by_label("Cascading menu").click();
    ui.run_steps(5);
    ui.get_by_label("sub menu").hover();
    ui.run_steps(5);
    assert_eq!(ui.state().requested_path, Some(vec!["sub".to_owned()]));
    assert!(ui.query_by_label("3rd menu item").is_none());
    ui.state_mut().path = Some(vec!["sub".to_owned()]);
    ui.state_mut().accept_path = true;
    ui.run_steps(5);
    assert!(ui.query_by_label("3rd menu item").is_some());
    ui.get_by_label("sub menu").focus();
    ui.run_steps(3);
    ui.key_press(Key::ArrowRight);
    ui.run_steps(4);
    assert!(ui.get_by_label("3rd menu item").is_focused());
    let outside = pos2(560.0, 306.0);
    for pressed in [true, false] {
        ui.event(egui::Event::PointerButton {
            pos: outside,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        });
        ui.run_steps(2);
    }
    assert!(ui.query_by_label("sub menu").is_none());
    assert_eq!(ui.state().closed_by, Some(DropdownOpenSource::Trigger));
    assert_eq!(ui.state().path, Some(Vec::new()));
}

/// Validate independent hover and keyboard paths, and keep a selectable dropdown open on activation.
#[test]
fn dropdown_controlled_keys_keep_independent_branches_open() {
    let initial = open_keys(&["projects", "reports", "exports"]);
    let mut ui = harness(State {
        trigger: DropdownTrigger::Click,
        multiple: true,
        open_keys: Some(initial.clone()),
        ..Default::default()
    });
    ui.run_steps(3);
    ui.get_by_label("Cascading menu").click();
    ui.run_steps(5);
    assert!(ui.query_by_label("Annual report").is_some());
    assert!(ui.query_by_label("CSV").is_some());
    for label in [
        "Cascading menu",
        "Projects",
        "Reports",
        "CSV",
        "Annual report",
    ] {
        println!("Dropdown {label} {:?}", ui.get_by_label(label).rect());
    }
    capture(&mut ui, "82-controlled-branches");

    ui.get_by_label("Annual report").focus();
    ui.run_steps(3);
    ui.key_press(Key::Escape);
    ui.run_steps(5);
    assert_eq!(
        ui.state().requested_keys,
        Some(open_keys(&["projects", "exports"]))
    );
    assert!(ui.query_by_label("Annual report").is_some());
    assert!(ui.get_by_label("Reports").is_focused());
    ui.state_mut().accept_path = true;
    ui.get_by_label("Annual report").focus();
    ui.run_steps(3);
    ui.key_press(Key::Escape);
    ui.run_steps(5);
    assert!(ui.query_by_label("Annual report").is_none());
    assert!(ui.query_by_label("CSV").is_some());

    ui.key_press(Key::ArrowRight);
    ui.run_steps(5);
    assert!(ui.get_by_label("Annual report").is_focused());
    ui.key_press(Key::Enter);
    ui.run_steps(5);
    assert_eq!(ui.state().clicked, ["annual", "reports", "projects"]);
    assert_eq!(ui.state().selected, open_keys(&["annual"]));
    assert_eq!(ui.state().open_keys, Some(initial.clone()));
    assert!(ui.query_by_label("CSV").is_some());

    let outside = pos2(560.0, 305.0);
    ui.event(egui::Event::PointerMoved(outside));
    for pressed in [true, false] {
        ui.event(egui::Event::PointerButton {
            pos: outside,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        });
        ui.run_steps(2);
    }
    assert_eq!(ui.state().closed_by, Some(DropdownOpenSource::Trigger));
    assert_eq!(ui.state().open_keys, Some(initial));
    assert!(ui.query_by_label("CSV").is_none());
    ui.get_by_label("Cascading menu").click();
    ui.run_steps(5);
    assert!(ui.query_by_label("CSV").is_some());
}

/// Moving into a separate controlled child keeps the hover-triggered outer dropdown visible.
#[test]
fn dropdown_hover_persists_over_controlled_child() {
    let mut ui = harness(State {
        open_keys: Some(open_keys(&["exports"])),
        accept_path: true,
        ..Default::default()
    });
    ui.run_steps(3);
    ui.get_by_label("Cascading menu").hover();
    ui.run_steps(5);
    ui.get_by_label("CSV").hover();
    ui.run_steps(12);
    assert!(ui.query_by_label("CSV").is_some());
    assert!(ui.query_by_label("Projects").is_some());
    assert!(ui.state().closed_by.is_none());
}

/// Convert fixture keys to a set. Example: `["exports"]` opens a single branch.
fn open_keys(keys: &[&str]) -> BTreeSet<String> {
    keys.iter().map(|key| (*key).to_owned()).collect()
}

/// Match the browser's platform font when it is installed. Example: macOS uses SFNS.
fn configure_fonts(ctx: &egui::Context) {
    if cfg!(target_os = "macos")
        && let Ok(bytes) = fs::read("/System/Library/Fonts/SFNS.ttf")
    {
        let mut fonts = egui::FontDefinitions::default();
        let name = "Ant Design platform UI".to_owned();
        // The system chooses the 17-point optical design for 14-point UI text.
        let font = egui::FontData::from_owned(bytes).tweak(egui::epaint::text::FontTweak {
            coords: egui::epaint::text::VariationCoords::new([(b"opsz", 17.0)]),
            ..Default::default()
        });
        fonts
            .font_data
            .insert(name.clone(), std::sync::Arc::new(font));
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, name);
        ctx.set_fonts(fonts);
    }
}

/// Publish the rendered frame to the Dropdown screenshot directory.
fn capture<State>(harness: &mut Harness<'_, State>, name: &str) {
    let image = harness.render().expect("render cascade");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let dir = PathBuf::from(root).join("dropdown");
        fs::create_dir_all(&dir).expect("create screenshot directory");
        let destination = dir.join(format!("{name}.png"));
        let temporary = destination.with_extension("png.part");
        image
            .save_with_format(&temporary, image::ImageFormat::Png)
            .expect("write screenshot");
        fs::rename(temporary, destination).expect("publish screenshot");
    }
}

/// Right-click a row and choose a nested command. Example: Effort -> High closes both menus.
#[test]
fn context_action_submenu_dispatches_once_and_closes() {
    let mut harness = Harness::builder().with_size([460.0, 300.0]).build_ui_state(
        |ui, invoked: &mut usize| {
            let row = ui.add(Button::new("Agent"));
            egui_antd::context_menu(ui, &row, |ui| {
                egui_antd::menu_action(ui, "Restart");
                egui_antd::submenu(ui, "Effort", |ui| {
                    if egui_antd::menu_option(ui, false, "High").clicked() {
                        *invoked += 1;
                        ui.close();
                    }
                });
            });
        },
        0,
    );
    harness.run_steps(3);
    let pointer = harness.get_by_label("Agent").rect().center();
    harness.hover_at(pointer);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: pointer,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
    }
    harness.run_steps(3);
    harness
        .get_by_role_and_label(Role::MenuItem, "Effort")
        .hover();
    harness.run_steps(5);
    capture(&mut harness, "86-context-submenu");
    harness
        .get_by_role_and_label(Role::MenuItem, "High")
        .click();
    harness.run_steps(4);
    assert_eq!(*harness.state(), 1);
    assert!(harness.query_by_label("Effort").is_none());
}
