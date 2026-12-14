use std::{collections::BTreeSet, env, fs, path::PathBuf, time::Duration};

use egui::{Align2, Color32, FontId, Key, Role, pos2, vec2};
use egui_antd::{
    DropdownTrigger, IconColors, IconStyle, InlineMenuOptions, MENU_OVERFLOW_KEY, MenuAdornment,
    MenuEntry, MenuExpandContext, MenuItemPresentation, MenuOptions, MenuOrientation,
    MenuPopupContext, MenuPresentation, MenuTheme, MenuTooltip, OfficialIcon, PopupOptions,
    TextKind, inline_menu_with, menu_with, typography,
};
use egui_kittest::{Harness, kittest::Queryable};

const ENTRIES: &[MenuEntry<'static>] = &[
    MenuEntry::SubMenu {
        key: "projects",
        label: "Projects",
        icon: None,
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
            MenuEntry::SubMenu {
                key: "reports",
                label: "Reports",
                icon: None,
                disabled: false,
                children: &[
                    MenuEntry::item("yearly", "Yearly report"),
                    MenuEntry::SubMenu {
                        key: "quarterly",
                        label: "Quarterly",
                        icon: None,
                        disabled: false,
                        children: &[MenuEntry::item("current", "Current quarter")],
                    },
                ],
            },
            MenuEntry::SubMenu {
                key: "exports",
                label: "Exports",
                icon: None,
                disabled: false,
                children: &[MenuEntry::item("csv", "CSV")],
            },
        ],
    },
    MenuEntry::item("settings", "Settings"),
];

/// Interactions emitted by the rendered menu. Example: selecting Current quarter records all four keys.
#[derive(Debug, Default)]
struct MenuState {
    /// Pointer mode tested on the rendered menu.
    trigger: DropdownTrigger,
    /// Caller-owned selected row keys.
    selected: BTreeSet<String>,
    /// Last leaf and its ancestors, in event order.
    path: Vec<&'static str>,
}

/// Build a collapsed menu with three popup depths. Example: Reports contains Quarterly.
fn harness(trigger: DropdownTrigger) -> Harness<'static, MenuState> {
    Harness::builder()
        .with_size([650.0, 340.0])
        .with_step_dt(0.025)
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(configure_fonts)
        .build_ui_state(
            |ui, state| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                let changes = inline_menu_with(
                    ui,
                    egui::Id::unique("cascade"),
                    ENTRIES,
                    &state.selected,
                    &BTreeSet::new(),
                    InlineMenuOptions {
                        collapsed: true,
                        collapsed_trigger: state.trigger,
                        ..Default::default()
                    },
                    MenuPresentation::default(),
                );
                if let Some(click) = changes.click {
                    state.path = click.key_path;
                    ui.ctx().request_repaint();
                }
                if let Some(selection) = changes.selection {
                    state.selected = selection.selected_keys;
                    ui.ctx().request_repaint();
                }
            },
            MenuState {
                trigger,
                ..Default::default()
            },
        )
}

/// Use the browser reference's platform font when installed. Example: macOS uses SFNS.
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

/// Verify hover passages, leaf activation and sibling replacement across floating panels.
#[test]
fn collapsed_hover_cascade_preserves_ancestors_and_switches_siblings() {
    let mut ui = harness(DropdownTrigger::Hover);
    ui.run_steps(3);
    ui.get_by_label("Projects").hover();
    ui.run_steps(4);
    let reports = ui.get_by_label("Reports").rect();
    ui.get_by_label("Reports").hover();
    ui.run_steps(4);
    let quarterly = ui.get_by_label("Quarterly").rect();
    assert!(quarterly.left() > reports.right());
    ui.hover_at(pos2(
        (reports.right() + quarterly.left()) * 0.5,
        reports.center().y,
    ));
    ui.run_steps(2);
    ui.get_by_label("Quarterly").hover();
    ui.run_steps(5);
    let current = ui.get_by_label("Current quarter").rect();
    assert!(current.left() > quarterly.right());
    capture(&mut ui, "75-collapsed-cascade");
    ui.get_by_label("Exports").hover();
    ui.run_steps(4);
    assert!(ui.query_by_label("Current quarter").is_none());
    assert!(ui.query_by_label("CSV").is_some());
    ui.get_by_label("Reports").hover();
    ui.run_steps(4);
    ui.get_by_label("Quarterly").hover();
    ui.run_steps(4);
    ui.get_by_label("Current quarter").click();
    ui.run_steps(4);
    assert_eq!(
        ui.state().path,
        ["current", "quarterly", "reports", "projects"]
    );
    assert!(ui.state().selected.contains("current"));
    assert!(ui.query_by_label("Reports").is_none());
}

/// Route keys to one panel at a time and close a click-triggered stack from outside.
#[test]
fn collapsed_cascade_routes_keys_and_dismisses_click_stack() {
    let mut ui = harness(DropdownTrigger::Click);
    ui.run_steps(3);
    ui.get_by_role_and_label(Role::MenuItem, "Projects").focus();
    ui.run_steps(3);
    ui.key_press(Key::ArrowRight);
    ui.run_steps(4);
    assert!(ui.get_by_label("Recent").is_focused());
    ui.key_press(Key::ArrowDown);
    ui.run_steps(4);
    assert!(ui.get_by_label("Reports").is_focused());
    ui.key_press(Key::ArrowRight);
    ui.run_steps(4);
    assert!(ui.get_by_label("Yearly report").is_focused());
    ui.key_press(Key::ArrowDown);
    ui.run_steps(4);
    ui.key_press(Key::ArrowRight);
    ui.run_steps(4);
    assert!(ui.get_by_label("Current quarter").is_focused());
    ui.key_press(Key::ArrowLeft);
    ui.run_steps(4);
    assert!(ui.get_by_label("Quarterly").is_focused());
    assert!(ui.query_by_label("Current quarter").is_none());
    ui.key_press(Key::Escape);
    ui.run_steps(4);
    assert!(ui.get_by_label("Reports").is_focused());
    assert!(ui.query_by_label("Quarterly").is_none());
    ui.get_by_label("Reports").click();
    ui.run_steps(4);
    assert!(ui.query_by_label("Quarterly").is_some());
    let outside = pos2(620.0, 310.0);
    for pressed in [true, false] {
        ui.event(egui::Event::PointerButton {
            pos: outside,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        });
        ui.run_steps(2);
    }
    assert!(ui.query_by_label("Reports").is_none());
}

/// Publish the rendered canvas outside tracked files. Example: the cascade goes in the Menu folder.
fn capture<State>(harness: &mut Harness<'_, State>, name: &str) {
    let image = harness.render().expect("render cascade");
    save_capture(&image, name);
}

/// Publish a previously rendered image. Example: reuse the canvas inspected by pixel assertions.
fn save_capture(image: &image::RgbaImage, name: &str) {
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = PathBuf::from(root).join("menu");
        fs::create_dir_all(&folder).expect("create screenshot folder");
        let output = folder.join(format!("{name}.png"));
        let pending = output.with_extension("png.part");
        image
            .save_with_format(&pending, image::ImageFormat::Png)
            .expect("write screenshot");
        fs::rename(pending, output).expect("publish screenshot");
    }
}

const PRESENTED_ENTRIES: &[MenuEntry<'static>] = &[
    MenuEntry::SubMenu {
        key: "projects",
        label: "Projects",
        icon: None,
        disabled: false,
        children: &[
            MenuEntry::item("recent", "Recent"),
            MenuEntry::DashedDivider,
            MenuEntry::item("archive", "Archive"),
            MenuEntry::Divider,
            MenuEntry::SubMenu {
                key: "reports",
                label: "Reports",
                icon: None,
                disabled: false,
                children: &[MenuEntry::item("annual", "Annual report")],
            },
        ],
    },
    MenuEntry::item("settings", "Settings"),
];

/// Paint a 14 pt glyph in the disclosure slot. Example: open Projects receives a minus.
fn presented_expand(ui: &egui::Ui, state: MenuExpandContext<'_>) {
    let glyph = if state.expanded { "minus" } else { "plus" };
    OfficialIcon::find(glyph, IconStyle::Outlined)
        .expect("disclosure glyph")
        .paint(
            ui,
            state.rect,
            IconColors {
                primary: state.color,
                secondary: Color32::TRANSPARENT,
            },
        );
}

/// Wrap Projects while preserving its interactive list. Example: the Recent hit target stays reachable.
fn presented_wrapper(
    ui: &mut egui::Ui,
    popup: MenuPopupContext<'_>,
    menu: &mut dyn FnMut(&mut egui::Ui),
) {
    assert_eq!(popup.keys, ["projects"]);
    assert_eq!(popup.label, "Projects");
    assert_eq!(popup.entries.len(), 5);
    typography(ui, TextKind::Strong, "Project tools");
    menu(ui);
}

/// Replace the nested menu with custom content. Example: Annual report is reachable elsewhere.
fn presented_replacement(
    ui: &mut egui::Ui,
    popup: MenuPopupContext<'_>,
    _: &mut dyn FnMut(&mut egui::Ui),
) {
    assert_eq!(popup.keys, ["projects", "reports"]);
    typography(ui, TextKind::Body, "Report tools");
}

/// Set light project content and an offset. Example: Reports replaces its own popup.
fn presented_item(key: &str) -> MenuItemPresentation<'static> {
    match key {
        "projects" => MenuItemPresentation {
            theme: Some(MenuTheme::Light),
            popup_offset: vec2(18.0, 6.0),
            ..Default::default()
        },
        "reports" => MenuItemPresentation {
            popup_render: Some(&presented_replacement),
            ..Default::default()
        },
        "recent" => MenuItemPresentation {
            extra: Some(MenuAdornment {
                width: 20.0,
                paint: &|ui, rect, color| {
                    ui.painter().text(
                        rect.right_center(),
                        Align2::RIGHT_CENTER,
                        "⌘R",
                        FontId::proportional(14.0),
                        color,
                    );
                },
            }),
            ..Default::default()
        },
        "settings" => MenuItemPresentation {
            tooltip_title: Some("Open settings"),
            ..Default::default()
        },
        _ => MenuItemPresentation::default(),
    }
}

/// Check mixed palettes, floating offsets, two popup renderers and selection through the wrapper.
#[test]
fn presented_menu_wraps_and_replaces_nested_popups() {
    let mut ui = Harness::builder()
        .with_size([550.0, 340.0])
        .with_step_dt(0.025)
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(configure_fonts)
        .build_ui_state(
            |ui, (open, last)| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                let changes = menu_with(
                    ui,
                    egui::Id::unique("presented-menu"),
                    PRESENTED_ENTRIES,
                    &BTreeSet::new(),
                    MenuOptions {
                        width: Some(180.0),
                        open_keys: Some(open),
                        ..Default::default()
                    },
                    MenuPresentation {
                        theme: Some(MenuTheme::Dark),
                        expand_icon_render: Some(&presented_expand),
                        popup_render: Some(&presented_wrapper),
                        item: Some(&presented_item),
                        ..Default::default()
                    },
                );
                if let Some(keys) = changes.open_keys {
                    *open = keys;
                    ui.ctx().request_repaint();
                }
                if let Some(click) = changes.click {
                    *last = click.key_path;
                }
            },
            (BTreeSet::from(["projects".to_owned()]), Vec::new()),
        );
    ui.run_steps(5);
    let projects = ui.get_by_label("Projects").rect();
    let recent = ui.get_by_label("Recent").rect();
    let archive = ui.get_by_label("Archive").rect();
    let reports = ui.get_by_label("Reports").rect();
    assert!(recent.left() - projects.right() >= 25.0);
    assert!(ui.query_by_label("Project tools").is_some());
    let image = ui.render().expect("render mixed themes");
    let rgb = |x: u32, y: u32| image.get_pixel(x, y).0[..3].to_vec();
    let navy = vec![0, 21, 41];
    let white = vec![255, 255, 255];
    assert_eq!(rgb(12, 12), navy);
    assert_eq!(
        rgb(recent.left() as u32 + 8, recent.top() as u32 + 4),
        white
    );
    let divider_colors = |first: egui::Rect, second: egui::Rect| {
        let y = ((first.bottom() + second.top()) * 0.5) as u32;
        (recent.left() as u32 + 15..recent.left() as u32 + 135)
            .map(|x| rgb(x, y))
            .collect::<Vec<_>>()
    };
    assert!(divider_colors(recent, archive).contains(&white));
    assert!(
        divider_colors(recent, archive)
            .iter()
            .any(|color| *color != white)
    );
    assert!(
        divider_colors(archive, reports)
            .iter()
            .all(|color| *color != white)
    );
    save_capture(&image, "86-presentation-mixed");

    ui.get_by_label("Reports").focus();
    ui.run_steps(3);
    ui.key_press(Key::ArrowRight);
    ui.run_steps(5);
    assert!(ui.query_by_label("Report tools").is_some());
    assert!(ui.query_by_label("Annual report").is_none());
    capture(&mut ui, "88-popup-render");
    ui.key_press(Key::Escape);
    ui.run_steps(4);
    assert!(ui.get_by_label("Reports").is_focused());
    assert!(ui.query_by_label("Report tools").is_none());
    ui.get_by_label("Recent").click();
    ui.run_steps(4);
    assert_eq!(ui.state().1, ["recent", "projects"]);
}

/// Validate delayed pointer entry, canceled opening, held descendants and immediate keyboard access.
#[test]
fn presented_menu_delays_only_pointer_transitions() {
    let mut ui = Harness::builder()
        .with_size([650.0, 340.0])
        .with_step_dt(0.025)
        .with_theme(egui::Theme::Light)
        .build_ui(|ui| {
            menu_with(
                ui,
                egui::Id::unique("delayed-menu"),
                ENTRIES,
                &BTreeSet::new(),
                MenuOptions::default(),
                MenuPresentation {
                    open_delay: Duration::from_millis(150),
                    close_delay: Duration::from_millis(200),
                    ..Default::default()
                },
            );
        });
    let outside = pos2(630.0, 300.0);
    ui.get_by_label("Projects").hover();
    ui.run_steps(4);
    assert!(ui.query_by_label("Recent").is_none());
    ui.hover_at(outside);
    ui.run_steps(8);
    assert!(ui.query_by_label("Recent").is_none());
    ui.get_by_label("Projects").hover();
    ui.run_steps(10);
    assert!(ui.query_by_label("Recent").is_some());
    ui.hover_at(outside);
    ui.run_steps(4);
    assert!(ui.query_by_label("Recent").is_some());
    ui.get_by_label("Reports").hover();
    ui.run_steps(10);
    ui.get_by_label("Yearly report").hover();
    ui.run_steps(10);
    assert!(ui.query_by_label("Recent").is_some());
    ui.hover_at(outside);
    ui.run_steps(12);
    assert!(ui.query_by_label("Recent").is_none());
    ui.get_by_label("Projects").focus();
    ui.run_steps(3);
    ui.key_press(Key::ArrowRight);
    ui.run_steps(4);
    assert!(ui.get_by_label("Recent").is_focused());
}

/// Check that collapsed hints use the per-item title and More receives its own painted icon.
#[test]
fn presented_menu_renders_collapsed_hint_and_overflow_icon() {
    let mut ui = Harness::builder()
        .with_size([440.0, 265.0])
        .with_step_dt(0.025)
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(configure_fonts)
        .build_ui_state(
            |ui, (hint, more)| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                inline_menu_with(
                    ui,
                    egui::Id::unique("hint-menu"),
                    PRESENTED_ENTRIES,
                    &BTreeSet::new(),
                    &BTreeSet::new(),
                    InlineMenuOptions {
                        collapsed: true,
                        ..Default::default()
                    },
                    MenuPresentation {
                        theme: Some(MenuTheme::Dark),
                        tooltip: Some(if *hint {
                            MenuTooltip::Text {
                                text: None,
                                popup: PopupOptions {
                                    placement: egui::emath::RectAlign::RIGHT,
                                    ..Default::default()
                                },
                            }
                        } else {
                            MenuTooltip::Hidden
                        }),
                        item: Some(&presented_item),
                        ..Default::default()
                    },
                );
                ui.add_space(30.0);
                let paint_more = |ui: &egui::Ui, state: MenuExpandContext<'_>| {
                    assert_eq!(state.key, MENU_OVERFLOW_KEY);
                    more.set(true);
                    presented_expand(ui, state);
                };
                menu_with(
                    ui,
                    egui::Id::unique("icon-menu"),
                    PRESENTED_ENTRIES,
                    &BTreeSet::new(),
                    MenuOptions {
                        width: Some(135.0),
                        orientation: MenuOrientation::Horizontal,
                        ..Default::default()
                    },
                    MenuPresentation {
                        overflow_icon_render: Some(&paint_more),
                        ..Default::default()
                    },
                );
            },
            (true, std::cell::Cell::new(false)),
        );
    ui.run_steps(3);
    assert!(ui.state().1.get());
    assert!(ui.query_by_label("More menu items").is_some());
    ui.get_by_label("Settings").hover();
    ui.run_steps(10);
    assert!(ui.query_by_label("Open settings").is_some());
    capture(&mut ui, "90-collapsed-tooltip-overflow");
    ui.state_mut().0 = false;
    ui.run_steps(4);
    assert!(ui.query_by_label("Open settings").is_none());
    ui.get_by_label("More menu items").hover();
    ui.run_steps(5);
    assert_eq!(ui.query_all_by_label("Settings").count(), 2);
}

const NORMAL_ENTRIES: &[MenuEntry<'static>] = &[
    MenuEntry::item("overview", "Overview"),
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
                children: &[
                    MenuEntry::Item {
                        key: "archive",
                        label: "Archive",
                        icon: None,
                        disabled: true,
                        danger: false,
                    },
                    MenuEntry::item("annual", "Annual report"),
                ],
            },
        ],
    },
    MenuEntry::item("settings", "Settings"),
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
    MenuEntry::item("overview", "Overview"),
    MenuEntry::item("documents", "Workspace documents"),
    MenuEntry::item("settings", "General settings"),
    MenuEntry::SubMenu {
        key: "exports",
        label: "Exports",
        icon: None,
        disabled: false,
        children: &[MenuEntry::item("csv", "CSV")],
    },
];

/// Caller-owned expansion and last proposal. Example: rejecting a close keeps Reports visible.
struct ControlledMenuState {
    /// Width of the menubar before applying overflow.
    width: f32,
    /// Caller accepts a requested change to open keys.
    accept: bool,
    /// Keys rendered as open.
    keys: BTreeSet<String>,
    /// Last replacement requested by the menu.
    proposed: Option<BTreeSet<String>>,
}

/// Render a menubar with two branch panels. Example: Exports can coexist with Projects.
fn controlled_menu(width: f32, keys: &[&str]) -> Harness<'static, ControlledMenuState> {
    Harness::builder()
        .with_size([636.0, 300.0])
        .with_step_dt(0.025)
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(configure_fonts)
        .build_ui_state(
            |ui, state| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                let changes = menu_with(
                    ui,
                    egui::Id::unique("controlled-menubar"),
                    CONTROLLED_ENTRIES,
                    &BTreeSet::new(),
                    MenuOptions {
                        orientation: MenuOrientation::Horizontal,
                        trigger: DropdownTrigger::Click,
                        width: Some(state.width),
                        open_keys: Some(&state.keys),
                        ..Default::default()
                    },
                    MenuPresentation::default(),
                );
                if let Some(keys) = changes.open_keys {
                    if state.accept {
                        state.keys = keys.clone();
                        ui.ctx().request_repaint();
                    }
                    state.proposed = Some(keys);
                }
            },
            ControlledMenuState {
                width,
                accept: false,
                keys: open_keys(keys),
                proposed: None,
            },
        )
}

/// Construct a key set for assertions. Example: `["reports"]` keeps one title open.
fn open_keys(keys: &[&str]) -> BTreeSet<String> {
    keys.iter().map(|key| (*key).to_owned()).collect()
}

/// Render three controlled panels, reject a pointer change, then consume Escape at one depth.
#[test]
fn menubar_controlled_keys_keep_independent_branches_open() {
    let mut ui = controlled_menu(620.0, &["projects", "reports", "exports"]);
    ui.run_steps(5);
    assert!(ui.query_by_label("Annual report").is_some());
    assert!(ui.query_by_label("CSV").is_some());
    for label in ["Projects", "Reports", "Exports", "CSV", "Annual report"] {
        println!("Menu {label} {:?}", ui.get_by_label(label).rect());
    }
    let exports = ui.get_by_label("Exports").rect();
    let csv = ui.get_by_label("CSV").rect();
    let title_padding = 16.0;
    let popup_row_padding = 4.0;
    assert!((csv.right() - (exports.right() - title_padding - popup_row_padding)).abs() < 1.0);
    capture(&mut ui, "84-horizontal-controlled-branches");

    ui.get_by_label("Projects").click();
    ui.run_steps(5);
    assert_eq!(ui.state().proposed, Some(open_keys(&["exports"])));
    assert!(ui.query_by_label("Annual report").is_some());
    ui.state_mut().accept = true;

    ui.get_by_label("Annual report").focus();
    ui.run_steps(3);
    ui.key_press(Key::Escape);
    ui.run_steps(5);
    assert_eq!(ui.state().keys, open_keys(&["projects", "exports"]));
    assert!(ui.get_by_label("Reports").is_focused());
    assert!(ui.query_by_label("Annual report").is_none());
    assert!(ui.query_by_label("CSV").is_some());

    ui.key_press(Key::ArrowRight);
    ui.run_steps(5);
    assert!(ui.get_by_label("Annual report").is_focused());
    ui.get_by_label("Projects").click();
    ui.run_steps(5);
    assert_eq!(ui.state().keys, open_keys(&["exports"]));
    assert!(ui.query_by_label("Annual report").is_none());
    assert!(ui.query_by_label("CSV").is_some());
}

/// Open the controlled More panel and activate an overflow item by keyboard.
#[test]
fn menubar_controlled_keys_route_through_overflow() {
    let mut ui = controlled_menu(240.0, &[]);
    ui.state_mut().accept = true;
    ui.run_steps(5);
    ui.get_by_label("More menu items").focus();
    ui.run_steps(3);
    ui.key_press(Key::ArrowDown);
    ui.run_steps(5);
    assert_eq!(ui.state().keys, open_keys(&[MENU_OVERFLOW_KEY]));
    assert!(ui.get_by_label("Workspace documents").is_focused());
    ui.key_press(Key::Enter);
    ui.run_steps(5);
    assert!(ui.state().keys.is_empty());
    assert!(ui.get_by_label("More menu items").is_focused());
}

/// State reported by regular floating menus. Example: Projects → Reports opens both keys.
struct NormalMenuState {
    /// Selection used to highlight rows and ancestor titles.
    selected: BTreeSet<String>,
    /// Projected open keys from the latest event.
    open_keys: BTreeSet<String>,
    /// Last activated leaf and its parents.
    selected_path: Vec<&'static str>,
}

/// Render the browser reference in the chosen orientation. Example: the vertical root uses 180 points.
fn normal_harness(orientation: MenuOrientation, width: f32) -> Harness<'static, NormalMenuState> {
    Harness::builder()
        .with_size([636.0, 300.0])
        .with_step_dt(0.025)
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(configure_fonts)
        .build_ui_state(
            move |ui, state: &mut NormalMenuState| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                let changes = menu_with(
                    ui,
                    egui::Id::unique("normal-menu"),
                    NORMAL_ENTRIES,
                    &state.selected,
                    MenuOptions {
                        orientation,
                        width: Some(width),
                        ..Default::default()
                    },
                    MenuPresentation::default(),
                );
                if let Some(keys) = changes.open_keys {
                    state.open_keys = keys;
                }
                if let Some(click) = changes.click {
                    state.selected_path = click.key_path;
                    ui.ctx().request_repaint();
                }
                if let Some(selection) = changes.selection {
                    state.selected = selection.selected_keys;
                    ui.ctx().request_repaint();
                }
            },
            NormalMenuState {
                selected: BTreeSet::from(["overview".to_owned()]),
                open_keys: BTreeSet::new(),
                selected_path: Vec::new(),
            },
        )
}

/// Open a vertical branch beside each title, then choose its deepest enabled item.
#[test]
fn normal_menu_vertical_opens_sideways_and_reports_leaf_path() {
    let mut ui = normal_harness(MenuOrientation::Vertical, 180.0);
    ui.run_steps(4);
    let projects = ui.get_by_label("Projects").rect();
    ui.get_by_label("Projects").hover();
    ui.run_steps(4);
    let reports = ui.get_by_label("Reports").rect();
    assert!(reports.left() > projects.right());
    ui.get_by_label("Reports").hover();
    ui.run_steps(6);
    let leaf = ui.get_by_label("Annual report").rect();
    assert!(leaf.left() > reports.right());
    assert_eq!(
        ui.state().open_keys,
        BTreeSet::from(["projects".to_owned(), "reports".to_owned()])
    );
    capture(&mut ui, "80-vertical-cascade");
    ui.get_by_label("Annual report").click();
    ui.run_steps(5);
    assert_eq!(ui.state().selected_path, ["annual", "reports", "projects"]);
    assert!(ui.state().open_keys.is_empty());
    assert!(ui.query_by_label("Reports").is_none());
}

/// Open below a menubar title, then enter a side panel and return focus on Escape.
#[test]
fn normal_menu_horizontal_opens_below_and_routes_keyboard_focus() {
    let mut ui = normal_harness(MenuOrientation::Horizontal, 620.0);
    ui.run_steps(4);
    let projects = ui.get_by_label("Projects").rect();
    ui.get_by_label("Projects").hover();
    ui.run_steps(4);
    assert!(ui.get_by_label("Recent").rect().top() > projects.bottom());
    let reports = ui.get_by_label("Reports").rect();
    ui.get_by_label("Reports").hover();
    ui.run_steps(6);
    assert!(ui.get_by_label("Annual report").rect().left() > reports.right());
    capture(&mut ui, "82-horizontal-cascade");

    ui.hover_at(pos2(600.0, 230.0));
    ui.run_steps(8);
    ui.get_by_label("Projects").focus();
    ui.run_steps(3);
    for key in [Key::ArrowDown, Key::ArrowDown, Key::ArrowRight] {
        ui.key_press(key);
        ui.run_steps(4);
    }
    assert!(ui.get_by_label("Annual report").is_focused());
    ui.key_press(Key::Escape);
    ui.run_steps(4);
    assert!(ui.get_by_label("Reports").is_focused());
    ui.key_press(Key::Escape);
    ui.run_steps(4);
    assert!(ui.get_by_label("Projects").is_focused());
    assert!(ui.query_by_label("Recent").is_none());
}

/// A narrow menubar keeps nested actions in the overflow panel with their original identities.
#[test]
fn normal_menu_horizontal_overflow_keeps_nested_entries() {
    let mut ui = normal_harness(MenuOrientation::Horizontal, 130.0);
    ui.run_steps(4);
    let more = ui.get_by_label("More menu items").rect();
    ui.get_by_label("More menu items").hover();
    ui.run_steps(5);
    let projects = ui.get_by_label("Projects").rect();
    assert!(projects.top() > more.bottom());
    ui.get_by_label("Projects").hover();
    ui.run_steps(5);
    ui.get_by_label("Reports").hover();
    ui.run_steps(6);
    ui.get_by_label("Annual report").click();
    ui.run_steps(5);
    assert_eq!(ui.state().selected_path, ["annual", "reports", "projects"]);
    assert!(ui.query_by_label("Projects").is_none());
}
