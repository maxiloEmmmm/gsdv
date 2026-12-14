use std::{collections::BTreeSet, env, fs, path::PathBuf};

use egui::{Align2, Color32, Id, Pos2, Rect, Sense, Ui, vec2};
use egui_antd::{
    AffixOptions, IconColors, IconStyle, InlineMenuOptions, LayoutSiderBehavior,
    LayoutSiderOptions, MenuEntry, MenuOptions, MenuOrientation, MenuPresentation, MenuTheme,
    OfficialIcon, SiderTrigger, Size, Theme, ThemeMetrics, affix_in_scroll, breadcrumb,
    inline_menu_with, layout_sider_with, menu_with,
};
use egui_kittest::{Harness, kittest::Queryable};

/// Current state of the official overlay Sider example.
struct Overlay {
    /// Sider collapse state driven by the trigger.
    collapsed: bool,
    /// Selected Sider menu items.
    selected: BTreeSet<String>,
    /// Most recent body rectangle, including its gap to the header.
    body: Rect,
    /// Pointer probe inside the part of the body covered by the expanded Sider.
    probe: Pos2,
    /// Number of body activations at the probe.
    body_clicks: usize,
}

/// Paint a fixed-height Layout region. Example: the Header takes 64 points.
fn region(
    ui: &mut Ui,
    height: f32,
    fill: Color32,
    caption: Option<(&str, Align2)>,
    radius: u8,
) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(rect, radius, fill);
    if let Some((text, align)) = caption {
        let position = if align == Align2::LEFT_TOP {
            rect.min + vec2(24.0, 24.0)
        } else {
            rect.center()
        };
        ui.painter().text(
            position,
            align,
            text,
            ThemeMetrics::current(ui).font(Size::Middle),
            Theme::current(ui).text,
        );
    }
    rect
}

/// Load the official outlined icon used for Sider navigation or the trigger.
fn icon(name: &str) -> OfficialIcon {
    OfficialIcon::find(name, IconStyle::Outlined).expect("official Sider icon")
}

/// Draw the overlay fixture. Example: nav 2 remains selectable while the body spans the full width.
fn overlay(ui: &mut Ui, state: &mut Overlay) {
    let surface = Color32::WHITE;
    let canvas = Color32::from_gray(245);
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, surface);
    egui::Frame::new()
        .inner_margin(8)
        .show(ui, |ui| overlay_content(ui, state, surface, canvas));
}

/// Render the Layout inside the fixture's 16-point page inset.
fn overlay_content(ui: &mut Ui, state: &mut Overlay, surface: Color32, canvas: Color32) {
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let selected = &mut state.selected;
    let body = &mut state.body;
    let probe = &mut state.probe;
    let body_clicks = &mut state.body_clicks;
    let mut trigger = |ui: &mut Ui, collapsed| {
        let glyph = if collapsed {
            "menu-unfold"
        } else {
            "menu-fold"
        };
        let rect = Rect::from_center_size(ui.max_rect().center(), vec2(18.0, 18.0));
        icon(glyph).paint(
            ui,
            rect,
            IconColors {
                primary: Color32::WHITE,
                secondary: Color32::WHITE,
            },
        );
    };
    let items = [
        ("1", "nav 1", "pie-chart"),
        ("2", "nav 2", "desktop"),
        ("3", "nav 3", "team"),
        ("4", "nav 4", "file"),
    ]
    .map(|(key, label, glyph)| MenuEntry::Item {
        key,
        label,
        icon: Some(icon(glyph)),
        disabled: false,
        danger: false,
    });
    layout_sider_with(
        ui,
        &mut state.collapsed,
        400.0,
        LayoutSiderOptions {
            collapsed_width: 0.0,
            collapsible: true,
            ..Default::default()
        },
        LayoutSiderBehavior {
            overlay: true,
            trigger: SiderTrigger::Custom {
                names: ["Collapse overlay", "Expand overlay"],
                draw: &mut trigger,
            },
            ..Default::default()
        },
        |ui| {
            let width = ui.available_width();
            let changes = inline_menu_with(
                ui,
                Id::unique("overlay navigation"),
                &items,
                selected,
                &BTreeSet::new(),
                InlineMenuOptions {
                    width,
                    ..Default::default()
                },
                MenuPresentation {
                    theme: Some(MenuTheme::Dark),
                    ..Default::default()
                },
            );
            if let Some(change) = changes.selection {
                *selected = change.selected_keys;
            }
        },
        |ui| {
            region(ui, 64.0, surface, None, 0);
            region(ui, 24.0, canvas, None, 0);
            egui::Frame::new()
                .fill(canvas)
                .inner_margin(egui::Margin::symmetric(16, 0))
                .show(ui, |ui| {
                    *body = region(
                        ui,
                        240.0,
                        surface,
                        Some((
                            "Content keeps its full width when the sider overlays it.",
                            Align2::LEFT_TOP,
                        )),
                        8,
                    );
                    *probe = body.left_top() + vec2(50.0, 164.0);
                    let clickable = Rect::from_center_size(*probe, vec2(20.0, 20.0));
                    if ui
                        .interact(clickable, Id::unique("covered content"), Sense::CLICK)
                        .clicked()
                    {
                        *body_clicks += 1;
                    }
                });
            region(
                ui,
                64.0,
                canvas,
                Some(("Ant Design ©2026 Created by Ant UED", Align2::CENTER_CENTER)),
                0,
            );
        },
    );
}

/// Save a native overlay state beside the browser comparison.
fn capture<T>(ui: &mut Harness<'_, T>, name: &str) {
    let frame = ui.render().expect("render overlay Sider");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let file = PathBuf::from(root)
            .join("layout")
            .join(format!("official-{name}.png"));
        let pending = file.with_extension("png.part");
        fs::create_dir_all(file.parent().unwrap()).expect("create Layout capture directory");
        frame
            .save_with_format(&pending, image::ImageFormat::Png)
            .expect("save Layout screenshot");
        fs::rename(pending, file).expect("publish Layout screenshot");
    }
}

/// Send a physical pointer click to the same point before and after folding the Sider.
fn click_probe(ui: &mut Harness<'_, Overlay>) {
    let point = ui.state().probe;
    ui.hover_at(point);
    ui.run_steps(2);
    ui.drag_at(point);
    ui.run_steps(2);
    ui.drop_at(point);
    ui.run_steps(2);
}

/// Verify that an overlay Sider owns covered pointer input and keeps its body geometry while folding.
#[test]
fn layout_official_overlay_collapses_without_reflow() {
    let mut ui = Harness::builder()
        .with_size([760.0, 430.0])
        .with_theme(egui::Theme::Light)
        .with_step_dt(0.025)
        .with_render_cursor(false)
        .build_ui_state(
            overlay,
            Overlay {
                collapsed: false,
                selected: BTreeSet::from(["1".to_owned()]),
                body: Rect::NOTHING,
                probe: Pos2::ZERO,
                body_clicks: 0,
            },
        );
    ui.run_steps(5);
    let initial_body = ui.state().body;
    assert!(
        (initial_body.width() - 696.0).abs() < 0.5,
        "{initial_body:?}"
    );
    click_probe(&mut ui);
    assert_eq!(ui.state().body_clicks, 0, "the open Sider covers the probe");
    ui.get_by_label("nav 2").click();
    ui.run_steps(4);
    assert_eq!(ui.state().selected, BTreeSet::from(["2".to_owned()]));
    ui.ctx.memory_mut(|memory| {
        if let Some(id) = memory.focused() {
            memory.surrender_focus(id);
        }
    });
    ui.remove_cursor();
    ui.run_steps(8);
    capture(&mut ui, "overlay-expanded");

    ui.get_by_label("Collapse overlay").click();
    ui.run_steps(12);
    assert!(ui.state().collapsed);
    assert!(ui.query_by_label("nav 2").is_none());
    assert_eq!(ui.state().body, initial_body);
    click_probe(&mut ui);
    assert_eq!(
        ui.state().body_clicks,
        1,
        "the collapsed Sider reveals the probe"
    );
    capture(&mut ui, "overlay-collapsed");

    ui.get_by_label("Expand overlay").click();
    ui.run_steps(12);
    assert!(!ui.state().collapsed);
    ui.get_by_label("nav 2");
    assert_eq!(ui.state().body, initial_body);
}

/// Selection and geometry used by the header trigger and sticky layout examples.
struct PinnedLayout {
    /// Current controlled sidebar state.
    collapsed: bool,
    /// Active navigation keys.
    selected: BTreeSet<String>,
    /// Current navigation region.
    nav: Rect,
    /// Position of the body copy as the view scrolls.
    content: Rect,
}

/// Draw a dark navigation menu with the requested orientation and maintain its selection.
fn location_menu(ui: &mut Ui, selected: &mut BTreeSet<String>, horizontal: bool, collapsed: bool) {
    let entries = [
        ("1", "nav 1", "user"),
        ("2", "nav 2", "video-camera"),
        ("3", "nav 3", "upload"),
        ("4", "nav 4", "bar-chart"),
        ("5", "nav 5", "cloud"),
        ("6", "nav 6", "appstore"),
        ("7", "nav 7", "team"),
        ("8", "nav 8", "shop"),
    ]
    .map(|(key, label, glyph)| MenuEntry::Item {
        key,
        label,
        icon: (!horizontal).then(|| icon(glyph)),
        disabled: false,
        danger: false,
    });
    let presentation = MenuPresentation {
        theme: Some(MenuTheme::Dark),
        ..Default::default()
    };
    let width = ui.available_width();
    let id = ui.make_persistent_id("Layout navigation");
    let changes = if horizontal {
        menu_with(
            ui,
            id,
            &entries[..3],
            selected,
            MenuOptions {
                orientation: MenuOrientation::Horizontal,
                width: Some(width),
                ..Default::default()
            },
            presentation,
        )
    } else {
        inline_menu_with(
            ui,
            id,
            if collapsed { &entries[..3] } else { &entries },
            selected,
            &BTreeSet::new(),
            InlineMenuOptions {
                width,
                collapsed,
                ..Default::default()
            },
            presentation,
        )
    };
    if let Some(change) = changes.selection {
        *selected = change.selected_keys;
    }
}

/// Draw an external header toggle beside a Sider with its built-in trigger hidden.
fn custom_header_trigger(ui: &mut Ui, state: &mut PinnedLayout) {
    let collapsed = state.collapsed;
    let selected = &mut state.selected;
    let body = &mut state.content;
    let mut next = collapsed;
    let mut local = false;
    layout_sider_with(
        ui,
        &mut local,
        392.0,
        LayoutSiderOptions {
            collapsible: true,
            ..Default::default()
        },
        LayoutSiderBehavior {
            collapsed: Some(collapsed),
            trigger: SiderTrigger::Hidden,
            ..Default::default()
        },
        |ui| location_menu(ui, selected, false, collapsed),
        |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            ui.painter()
                .rect_filled(ui.max_rect(), 0, Color32::from_gray(245));
            let (header, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
            ui.painter().rect_filled(header, 0, Color32::WHITE);
            let button = Rect::from_min_size(header.min, vec2(64.0, 64.0));
            let response = ui.interact(
                button,
                ui.make_persistent_id("external header trigger"),
                Sense::click(),
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, "Toggle navigation")
            });
            if response.hovered() {
                ui.painter()
                    .rect_filled(button, 6, Theme::current(ui).hover_fill);
            }
            icon(if collapsed {
                "menu-unfold"
            } else {
                "menu-fold"
            })
            .paint(
                ui,
                Rect::from_center_size(button.center(), vec2(16.0, 16.0)),
                IconColors {
                    primary: Theme::current(ui).text,
                    secondary: Color32::WHITE,
                },
            );
            if response.clicked() {
                next = !collapsed;
            }
            ui.add_space(24.0);
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(16, 0))
                .show(ui, |ui| {
                    *body = region(
                        ui,
                        280.0,
                        Color32::WHITE,
                        Some(("Content", Align2::LEFT_TOP)),
                        8,
                    );
                });
        },
    );
    state.collapsed = next;
}

/// Draw the scrollable page with an affixed header or a separately affixed navigation Sider.
fn fixed_layout(ui: &mut Ui, state: &mut PinnedLayout, sider: bool) {
    let viewport = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 360.0));
    let width = viewport.width();
    ui.spacing_mut().scroll.fade.strength = 0.0;
    egui::ScrollArea::vertical()
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .max_height(360.0)
        .min_scrolled_height(360.0)
        .show(ui, |ui| {
            ui.set_min_width(width);
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            let selected = &mut state.selected;
            let nav = &mut state.nav;
            let target = AffixOptions {
                target: Some(viewport),
                ..Default::default()
            };
            let navy = Color32::from_rgb(0, 21, 41);
            if sider {
                let mut collapsed = false;
                layout_sider_with(
                    ui,
                    &mut collapsed,
                    720.0,
                    Default::default(),
                    LayoutSiderBehavior {
                        trigger: Default::default(),
                        ..Default::default()
                    },
                    |ui| {
                        let id = ui.make_persistent_id("affixed Sider");
                        affix_in_scroll(ui, id, vec2(200.0, 360.0), target, |ui| {
                            *nav = ui.max_rect();
                            ui.painter().rect_filled(*nav, 0, navy);
                            location_menu(ui, selected, false, false);
                        });
                    },
                    |ui| {
                        region(ui, 64.0, Color32::WHITE, None, 0);
                        state.content = region(
                            ui,
                            640.0,
                            Color32::from_gray(245),
                            Some(("long content", Align2::LEFT_TOP)),
                            0,
                        );
                    },
                );
            } else {
                let id = ui.make_persistent_id("affixed Header");
                affix_in_scroll(ui, id, vec2(width, 64.0), target, |ui| {
                    *nav = ui.max_rect();
                    ui.painter().rect_filled(*nav, 0, navy);
                    ui.add_space(12.0);
                    location_menu(ui, selected, true, false);
                });
                egui::Frame::new()
                    .fill(Color32::from_gray(245))
                    .inner_margin(egui::Margin::symmetric(48, 16))
                    .show(ui, |ui| {
                        breadcrumb(ui, &["Home", "List", "App"]);
                        ui.add_space(16.0);
                        state.content = region(
                            ui,
                            520.0,
                            Color32::WHITE,
                            Some(("Content", Align2::LEFT_TOP)),
                            8,
                        );
                    });
            }
        });
}

/// Drive a physical wheel event through the fixed Layout's scroll viewport.
fn scroll_body(ui: &mut Harness<'_, PinnedLayout>) {
    ui.hover_at(egui::pos2(640.0, 280.0));
    ui.run_steps(2);
    ui.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -180.0),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    });
    ui.run_steps(15);
}

/// Verify the official header toggle and both scrolling examples against rendered navigation geometry.
#[test]
fn layout_official_external_trigger_and_sticky_regions() {
    for (demo, selected) in [
        ("custom-trigger", "1"),
        ("fixed", "2"),
        ("fixed-sider", "4"),
    ] {
        let mut ui = Harness::builder()
            .with_size([760.0, 430.0])
            .with_theme(egui::Theme::Light)
            .with_step_dt(0.025)
            .with_render_cursor(false)
            .build_ui_state(
                move |ui, state| {
                    ui.painter()
                        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                    egui::Frame::new().inner_margin(8).show(ui, |ui| {
                        if demo == "custom-trigger" {
                            custom_header_trigger(ui, state);
                        } else {
                            fixed_layout(ui, state, demo == "fixed-sider");
                        }
                    });
                },
                PinnedLayout {
                    collapsed: false,
                    selected: BTreeSet::from([selected.to_owned()]),
                    nav: Rect::NOTHING,
                    content: Rect::NOTHING,
                },
            );
        ui.run_steps(5);
        capture(&mut ui, demo);
        let content_start = ui.state().content;
        if demo == "custom-trigger" {
            ui.get_by_label("Toggle navigation").click();
            ui.run_steps(12);
            assert!(ui.state().collapsed);
            assert!((content_start.left() - ui.state().content.left() - 120.0).abs() < 0.1);
            assert!(ui.query_by_label("Collapse sider").is_none());
        } else {
            let nav_start = ui.state().nav;
            scroll_body(&mut ui);
            assert!((ui.state().nav.top() - nav_start.top()).abs() < 0.1);
            assert!(content_start.top() - ui.state().content.top() > 80.0);
        }
        capture(&mut ui, &format!("{demo}-active"));
    }
}

/// Geometry of the four introductory Layout arrangements.
#[derive(Default)]
struct BasicLayout {
    /// Layout backgrounds in draw order.
    surfaces: Vec<Rect>,
    /// Sidebar pane rectangles for the three examples that include one.
    siders: Vec<Rect>,
}

/// Draw the introductory colored layout examples in a two-column Flex.
fn basic_layouts(ui: &mut Ui, state: &mut BasicLayout) {
    use egui_antd::{GridColumn, GridRowOptions, grid_row};

    state.surfaces.clear();
    state.siders.clear();
    let column = GridColumn {
        span: 12,
        ..Default::default()
    };
    grid_row(
        ui,
        &[column; 4],
        GridRowOptions {
            gutter: vec2(16.0, 16.0),
            row_height: 238.0,
            ..Default::default()
        },
        |index, ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            state.surfaces.push(ui.max_rect());
            let width = ui.available_width() * 0.25;
            let header =
                |ui: &mut Ui| colored_region(ui, "Header", 64.0, Color32::from_rgb(64, 150, 255));
            let content =
                |ui: &mut Ui| colored_region(ui, "Content", 120.0, Color32::from_rgb(9, 88, 217));
            let footer =
                |ui: &mut Ui| colored_region(ui, "Footer", 54.0, Color32::from_rgb(64, 150, 255));
            let mut sider = |ui: &mut Ui| {
                state.siders.push(ui.max_rect());
                colored_region(
                    ui,
                    "Sider",
                    ui.max_rect().height(),
                    Color32::from_rgb(22, 119, 255),
                );
            };
            if index == 3 {
                layout_sider_with(
                    ui,
                    &mut false,
                    238.0,
                    LayoutSiderOptions {
                        width,
                        ..Default::default()
                    },
                    LayoutSiderBehavior {
                        trigger: Default::default(),
                        ..Default::default()
                    },
                    sider,
                    |ui| {
                        header(ui);
                        content(ui);
                        footer(ui);
                    },
                );
            } else {
                header(ui);
                if index == 0 {
                    content(ui);
                } else {
                    layout_sider_with(
                        ui,
                        &mut false,
                        120.0,
                        LayoutSiderOptions {
                            width,
                            end: index == 2,
                            ..Default::default()
                        },
                        LayoutSiderBehavior {
                            trigger: Default::default(),
                            ..Default::default()
                        },
                        &mut sider,
                        content,
                    );
                }
                footer(ui);
            }
        },
    );
}

/// Paint demo colors for Header, Content, Footer and Sider labels.
fn colored_region(ui: &mut Ui, text: &str, height: f32, fill: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(rect, 0, fill);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        ThemeMetrics::current(ui).font(Size::Middle),
        Color32::WHITE,
    );
}

/// Selection, disclosure and position for the combined top and side examples.
struct CombinedLayout {
    /// Header navigation selection.
    top_selected: BTreeSet<String>,
    /// Sidebar navigation selection.
    selected: BTreeSet<String>,
    /// Expanded sidebar submenu keys.
    open: BTreeSet<String>,
    /// Current sidebar width mode.
    collapsed: bool,
    /// Main content position.
    content: Rect,
}

/// Render the browser's light inline submenu groups.
fn section_menu(ui: &mut Ui, state: &mut CombinedLayout) {
    let children = [
        [
            MenuEntry::item("1", "option1"),
            MenuEntry::item("2", "option2"),
            MenuEntry::item("3", "option3"),
            MenuEntry::item("4", "option4"),
        ],
        [
            MenuEntry::item("5", "option5"),
            MenuEntry::item("6", "option6"),
            MenuEntry::item("7", "option7"),
            MenuEntry::item("8", "option8"),
        ],
        [
            MenuEntry::item("9", "option9"),
            MenuEntry::item("10", "option10"),
            MenuEntry::item("11", "option11"),
            MenuEntry::item("12", "option12"),
        ],
    ];
    let entries = [
        ("sub1", "subnav 1", "user", &children[0]),
        ("sub2", "subnav 2", "laptop", &children[1]),
        ("sub3", "subnav 3", "notification", &children[2]),
    ]
    .map(|(key, label, glyph, children)| MenuEntry::SubMenu {
        key,
        label,
        icon: Some(icon(glyph)),
        disabled: false,
        children,
    });
    combined_menu(ui, &entries, state, MenuTheme::Light, false);
}

/// Draw the User and Team branches in the collapsible side-only example.
fn side_menu(ui: &mut Ui, state: &mut CombinedLayout, collapsed: bool) {
    let users = [
        MenuEntry::item("3", "Tom"),
        MenuEntry::item("4", "Bill"),
        MenuEntry::item("5", "Alex"),
    ];
    let teams = [
        MenuEntry::item("6", "Team 1"),
        MenuEntry::item("8", "Team 2"),
    ];
    let leaf = |key, label, glyph| MenuEntry::Item {
        key,
        label,
        icon: Some(icon(glyph)),
        disabled: false,
        danger: false,
    };
    let entries = [
        leaf("1", "Option 1", "pie-chart"),
        leaf("2", "Option 2", "desktop"),
        MenuEntry::SubMenu {
            key: "sub1",
            label: "User",
            icon: Some(icon("user")),
            disabled: false,
            children: &users,
        },
        MenuEntry::SubMenu {
            key: "sub2",
            label: "Team",
            icon: Some(icon("team")),
            disabled: false,
            children: &teams,
        },
        leaf("9", "Files", "file"),
    ];
    combined_menu(ui, &entries, state, MenuTheme::Dark, collapsed);
}

/// Persist selection and open keys from a Layout's inline sidebar.
fn combined_menu(
    ui: &mut Ui,
    entries: &[MenuEntry<'_>],
    state: &mut CombinedLayout,
    theme: MenuTheme,
    collapsed: bool,
) {
    let id = ui.make_persistent_id("combined layout menu");
    let width = ui.available_width();
    let changes = inline_menu_with(
        ui,
        id,
        entries,
        &state.selected,
        &state.open,
        InlineMenuOptions {
            width,
            collapsed,
            ..Default::default()
        },
        MenuPresentation {
            theme: Some(theme),
            ..Default::default()
        },
    );
    if let Some(selection) = changes.selection {
        state.selected = selection.selected_keys;
    }
    if let Some(open) = changes.open_keys {
        state.open = open;
    }
}

/// Draw either official header-and-side navigation placement.
fn combined_header_side(ui: &mut Ui, state: &mut CombinedLayout, full_width: bool) {
    let canvas = Color32::from_gray(245);
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    egui::Frame::new()
        .fill(Color32::from_rgb(0, 21, 41))
        .inner_margin(egui::Margin::symmetric(48, 12))
        .show(ui, |ui| {
            location_menu(ui, &mut state.top_selected, true, false)
        });
    let margin = if full_width { 0 } else { 48 };
    egui::Frame::new()
        .fill(canvas)
        .inner_margin(egui::Margin::symmetric(margin, 0))
        .show(ui, |ui| {
            if !full_width {
                ui.add_space(16.0);
                breadcrumb(ui, &["Home", "List", "App"]);
                ui.add_space(16.0);
            }
            let content = &mut state.content;
            // Keep the viewport geometry independent of menu selection and submenu disclosure.
            let mut menu_state = CombinedLayout {
                top_selected: BTreeSet::new(),
                selected: std::mem::take(&mut state.selected),
                open: std::mem::take(&mut state.open),
                collapsed: false,
                content: Rect::NOTHING,
            };
            layout_sider_with(
                ui,
                &mut false,
                328.0,
                LayoutSiderOptions {
                    dark: false,
                    ..Default::default()
                },
                LayoutSiderBehavior {
                    trigger: Default::default(),
                    ..Default::default()
                },
                |ui| section_menu(ui, &mut menu_state),
                |ui| {
                    if full_width {
                        ui.add_space(16.0);
                        breadcrumb(ui, &["Home", "List", "App"]);
                        ui.add_space(16.0);
                    }
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(24, 0))
                        .show(ui, |ui| {
                            *content = region(
                                ui,
                                280.0,
                                Color32::WHITE,
                                Some(("Content", Align2::LEFT_TOP)),
                                8,
                            );
                        });
                },
            );
            state.selected = menu_state.selected;
            state.open = menu_state.open;
        });
    if !full_width {
        region(
            ui,
            64.0,
            canvas,
            Some(("Ant Design ©2026 Created by Ant UED", Align2::CENTER_CENTER)),
            0,
        );
    }
}

/// Draw the sidebar-driven layout with the standard collapse trigger below the menu.
fn combined_side(ui: &mut Ui, state: &mut CombinedLayout) {
    let collapsed = state.collapsed;
    let mut content = Rect::NOTHING;
    let mut next = collapsed;
    let canvas = Color32::from_gray(245);
    layout_sider_with(
        ui,
        &mut next,
        536.0,
        LayoutSiderOptions {
            collapsible: true,
            ..Default::default()
        },
        LayoutSiderBehavior {
            trigger: Default::default(),
            ..Default::default()
        },
        |ui| side_menu(ui, state, collapsed),
        |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            ui.painter().rect_filled(ui.max_rect(), 0, canvas);
            region(ui, 64.0, Color32::WHITE, None, 0);
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(16, 0))
                .show(ui, |ui| {
                    ui.add_space(16.0);
                    breadcrumb(ui, &["User", "Bill"]);
                    ui.add_space(16.0);
                    content = region(
                        ui,
                        360.0,
                        Color32::WHITE,
                        Some(("Bill is a cat.", Align2::LEFT_TOP)),
                        8,
                    );
                });
            region(
                ui,
                64.0,
                canvas,
                Some(("Ant Design ©2026 Created by Ant UED", Align2::CENTER_CENTER)),
                0,
            );
        },
    );
    state.collapsed = next;
    state.content = content;
}

/// Assert basic Sider placement and composition.
#[test]
fn layout_official_basic_sider_positions() {
    let mut ui = Harness::builder()
        .with_size([760.0, 550.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(basic_layouts, BasicLayout::default());
    ui.run_steps(5);
    let state = ui.state();
    assert_eq!(state.surfaces.len(), 4);
    assert_eq!(state.siders.len(), 3);
    assert_eq!(state.siders[0].left(), state.surfaces[1].left());
    assert_eq!(state.siders[1].right(), state.surfaces[2].right());
    assert_eq!(state.siders[2].height(), state.surfaces[3].height());
    capture(&mut ui, "basic");
}

/// Test navigation and disclosure in the official sidebar compositions.
#[test]
fn layout_official_combined_navigation() {
    for demo in ["top-side", "top-side-2", "side"] {
        let mut ui = Harness::builder()
            .with_size([760.0, 580.0])
            .with_theme(egui::Theme::Light)
            .with_step_dt(0.025)
            .with_render_cursor(false)
            .build_ui_state(
                move |ui, state| {
                    ui.painter()
                        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                    if demo == "side" {
                        combined_side(ui, state);
                    } else {
                        combined_header_side(ui, state, demo == "top-side-2");
                    }
                },
                CombinedLayout {
                    top_selected: BTreeSet::from(["2".to_owned()]),
                    selected: BTreeSet::from(["1".to_owned()]),
                    open: if demo == "side" {
                        BTreeSet::new()
                    } else {
                        BTreeSet::from(["sub1".to_owned()])
                    },
                    collapsed: false,
                    content: Rect::NOTHING,
                },
            );
        ui.run_steps(5);
        capture(&mut ui, demo);
        if demo == "side" {
            assert!(ui.query_by_label("Tom").is_none());
            ui.get_by_role_and_label(egui::Role::MenuItem, "User")
                .click();
            ui.run_steps(5);
            ui.get_by_label("Tom").click();
            ui.run_steps(6);
            assert_eq!(ui.state().selected, BTreeSet::from(["3".to_owned()]));
            let start = ui.state().content;
            ui.get_by_label("Collapse sider").click();
            ui.run_steps(12);
            assert!(ui.state().collapsed);
            assert!(ui.state().content.left() < start.left());
        } else {
            ui.get_by_label("nav 3").click();
            ui.run_steps(5);
            assert_eq!(ui.state().top_selected, BTreeSet::from(["3".to_owned()]));
            ui.get_by_label("subnav 2").click();
            ui.run_steps(6);
            ui.get_by_label("option5").click();
            ui.run_steps(6);
            assert!(ui.state().open.contains("sub2"));
            assert_eq!(ui.state().selected, BTreeSet::from(["5".to_owned()]));
        }
        capture(&mut ui, &format!("{demo}-active"));
    }
}
