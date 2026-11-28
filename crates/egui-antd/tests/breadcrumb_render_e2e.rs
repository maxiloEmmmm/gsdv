use std::{env, fs, path::PathBuf};

use egui::{Align2, Color32, FontId, Key, RectAlign, Role, vec2};
use egui_antd::{
    BreadcrumbContent, BreadcrumbDestination, BreadcrumbDropdownProps, BreadcrumbEvent,
    BreadcrumbItem, BreadcrumbMenuItem, BreadcrumbOptions, BreadcrumbRender,
    BreadcrumbRenderTarget, BreadcrumbSeparator, BreadcrumbSeparatorPaint, DropdownItem,
    DropdownOpenChange, DropdownOpenSource, DropdownTrigger, breadcrumb_with,
    breadcrumb_with_render,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

const ITEMS: &[BreadcrumbItem<'static>] = &[
    BreadcrumbItem::route("Home", "/users"),
    BreadcrumbItem::Menu {
        label: "User :id",
        icon: None,
        destination: Some(BreadcrumbDestination::Path("/:id")),
        items: &[
            BreadcrumbMenuItem::relative("General", "/general"),
            BreadcrumbMenuItem {
                item: DropdownItem {
                    enabled: false,
                    ..DropdownItem::new("Archive")
                },
                path: Some("/archive"),
            },
            BreadcrumbMenuItem::relative("Export path", "/export/:id"),
        ],
    },
    BreadcrumbItem::route("Details", "/details"),
];

/// Preserve the renderer inputs and the most recent navigation requested by the host.
#[derive(Default)]
struct State {
    /// Target returned by clicking the title or choosing a menu action.
    event: Option<BreadcrumbEvent<'static>>,
    /// Render parameters observed on the menu title.
    menu_render_context: Option<(usize, usize, Vec<String>)>,
}

/// Render the reference route using the library's custom content callback.
fn harness() -> Harness<'static, State> {
    Harness::builder()
        .with_size([470.0, 220.0])
        .with_step_dt(0.025)
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(configure_fonts)
        .build_ui_state(
            |ui, state: &mut State| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                if let Some(next) = breadcrumb_with_render(
                    ui,
                    ITEMS,
                    BreadcrumbOptions {
                        params: &[("id", "7")],
                        ..Default::default()
                    },
                    |item| {
                        let target = BreadcrumbRenderTarget::Link(
                            format!("/{}", item.paths.join("/")).into(),
                        );
                        match item.item {
                            BreadcrumbItem::Menu { .. } => {
                                state.menu_render_context = Some((
                                    item.index,
                                    item.trail.len(),
                                    item.paths.iter().map(|path| path.to_string()).collect(),
                                ));
                                let label = format!("User {}", item.params[0].1);
                                let marker_color = Color32::from_rgb(22, 104, 220);
                                Some(BreadcrumbRender {
                                    label: label.into(),
                                    target,
                                    content: Some(BreadcrumbContent {
                                        width: 51.0,
                                        paint: Box::new(move |ui, paint| {
                                            ui.painter().circle_filled(
                                                paint.rect.left_center() + vec2(3.0, 0.0),
                                                3.0,
                                                marker_color,
                                            );
                                            ui.painter().text(
                                                paint.rect.left_center() + vec2(10.0, 0.0),
                                                Align2::LEFT_CENTER,
                                                paint.label,
                                                FontId::proportional(14.0),
                                                paint.color,
                                            );
                                        }),
                                    }),
                                })
                            }
                            _ if item.current => Some(BreadcrumbRender {
                                label: "Details".into(),
                                target: BreadcrumbRenderTarget::Text,
                                content: None,
                            }),
                            _ => Some(BreadcrumbRender {
                                label: "Home".into(),
                                target,
                                content: None,
                            }),
                        }
                    },
                ) {
                    state.event = Some(next);
                }
            },
            State::default(),
        )
}

/// Verify the custom link, disabled menu item, and source route used for relative destinations.
#[test]
fn breadcrumb_custom_item_and_relative_menu_keep_separate_destinations() {
    let mut ui = harness();
    ui.run_steps(4);
    assert_eq!(
        ui.state().menu_render_context,
        Some((1, 3, vec!["users".into(), "7".into()]))
    );
    assert!(ui.query_by_role_and_label(Role::Link, "Details").is_none());
    assert!(ui.query_by_role_and_label(Role::Label, "Details").is_some());
    capture(&mut ui, "40-custom-item");

    ui.get_by_role_and_label(Role::Link, "User 7").hover();
    ui.run_steps(5);
    let archive = ui.get_by_role_and_label(Role::MenuItem, "Archive");
    assert!(archive.accesskit_node().is_disabled());
    archive.click();
    ui.run_steps(5);
    assert_eq!(ui.state().event, None);
    ui.get_by_label("User 7").hover();
    ui.run_steps(4);
    capture(&mut ui, "42-relative-menu");
    ui.get_by_label("General").click();
    ui.run_steps(5);
    assert_eq!(
        ui.state().event,
        Some(BreadcrumbEvent::MenuLink {
            index: 1,
            action: 0,
            href: "#/users/7/general".into(),
        })
    );

    ui.hover_at(egui::pos2(400.0, 100.0));
    ui.run_steps(6);
    ui.get_by_role_and_label(Role::Link, "User 7").click();
    ui.run_steps(4);
    assert_eq!(
        ui.state().event,
        Some(BreadcrumbEvent::Route {
            index: 1,
            href: "/users/7".into(),
        })
    );

    ui.get_by_role_and_label(Role::Link, "User 7").focus();
    ui.run_steps(3);
    for key in [Key::ArrowDown, Key::ArrowDown, Key::Enter] {
        ui.key_press(key);
        ui.run_steps(5);
    }
    assert_eq!(
        ui.state().event,
        Some(BreadcrumbEvent::MenuLink {
            index: 1,
            action: 2,
            href: "#/users/7/export/:id".into(),
        })
    );
}

/// A controlled dropdown reports gestures before the caller accepts them.
#[derive(Default)]
struct DropdownState {
    /// Visibility supplied to the configured crumb.
    open: bool,
    /// Apply requests immediately when enabled.
    accept: bool,
    /// Last event from an explicit dropdown.
    event: Option<BreadcrumbEvent<'static>>,
}

/// Paint the fixture's right-pointing divider. Example: the 10-point artwork uses a 26-point slot.
fn draw_chevron(ui: &egui::Ui, separator: BreadcrumbSeparatorPaint) {
    let center = separator.rect.center();
    ui.painter().line(
        vec![
            center + vec2(-2.0, -4.0),
            center + vec2(2.0, 0.0),
            center + vec2(-2.0, 4.0),
        ],
        egui::Stroke::new(1.0, separator.color),
    );
}

/// Cover drawn separators, distinct per-item triggers, controlled visibility and relative links.
#[test]
fn breadcrumb_painted_separators_and_per_item_dropdown_props() {
    const PROJECT_ITEMS: &[BreadcrumbMenuItem<'static>] =
        &[BreadcrumbMenuItem::relative("Archive", "/archive")];
    const REPORT_ITEMS: &[BreadcrumbMenuItem<'static>] =
        &[BreadcrumbMenuItem::relative("Monthly", "#monthly")];

    let mut gallery = Harness::builder()
        .with_size([480.0, 242.0])
        .with_step_dt(0.025)
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(configure_fonts)
        .build_ui_state(
            |ui, state: &mut DropdownState| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.add_space(64.0);
                let separator = BreadcrumbSeparator {
                    width: 10.0,
                    paint: &draw_chevron,
                };
                let items = [
                    BreadcrumbItem::page("Home"),
                    BreadcrumbItem::PaintedSeparator(separator),
                    BreadcrumbItem::Dropdown {
                        label: "Projects",
                        icon: None,
                        destination: Some(BreadcrumbDestination::Href("#projects")),
                        items: PROJECT_ITEMS,
                        dropdown: BreadcrumbDropdownProps {
                            popup: egui_antd::DropdownOptions {
                                trigger: DropdownTrigger::Click,
                                placement: RectAlign::TOP_START,
                                arrow: true,
                                auto_adjust_overflow: false,
                                ..Default::default()
                            },
                            open: Some(state.open),
                            ..Default::default()
                        },
                    },
                    BreadcrumbItem::PaintedSeparator(separator),
                    BreadcrumbItem::Menu {
                        label: "Reports",
                        icon: None,
                        destination: None,
                        items: REPORT_ITEMS,
                    },
                    BreadcrumbItem::PaintedSeparator(separator),
                    BreadcrumbItem::page("Settings"),
                ];
                if let Some(event) = breadcrumb_with(
                    ui,
                    &items,
                    BreadcrumbOptions {
                        separator: "",
                        ..Default::default()
                    },
                ) {
                    if let BreadcrumbEvent::Dropdown { changes, .. } = &event
                        && let Some(change) = changes.open_change
                        && state.accept
                    {
                        state.open = change.open;
                        ui.ctx().request_repaint();
                    }
                    state.event = Some(event);
                }
            },
            DropdownState::default(),
        );
    gallery.run_steps(4);
    let home = gallery.get_by_label("Home").rect();
    let projects = gallery.get_by_label("Projects").rect();
    assert!((projects.left() - home.right() - 22.0).abs() < 0.1);
    capture(&mut gallery, "44-painted-separators");

    gallery.get_by_label("Projects").hover();
    gallery.run_steps(14);
    assert!(gallery.query_by_label("Archive").is_none());
    gallery.get_by_label("Projects").click();
    gallery.run_steps(5);
    assert!(matches!(
        &gallery.state().event,
        Some(BreadcrumbEvent::Dropdown {
            index: 2,
            changes: egui_antd::DropdownChanges {
                open_change: Some(DropdownOpenChange { open: true, source: DropdownOpenSource::Trigger }),
                ..
            },
            title_clicked: true,
            title_href: Some(href),
            ..
        }) if href == "#projects"
    ));
    assert!(gallery.query_by_label("Archive").is_none());
    gallery.state_mut().accept = true;
    gallery.get_by_label("Projects").click();
    gallery.run_steps(6);
    let archive = gallery.get_by_label("Archive").rect();
    assert!(archive.bottom() < projects.top() - 8.0);
    capture(&mut gallery, "46-item-dropdown-props");

    gallery.get_by_label("Archive").click();
    gallery.run_steps(6);
    assert!(matches!(
        &gallery.state().event,
        Some(BreadcrumbEvent::Dropdown {
            index: 2,
            changes: egui_antd::DropdownChanges {
                item: Some(0),
                open_change: Some(DropdownOpenChange { open: false, source: DropdownOpenSource::Menu }),
                ..
            },
            action_href: Some(href),
            ..
        }) if href == "#projects/archive"
    ));
    assert!(gallery.query_by_label("Archive").is_none());
    gallery.get_by_label("Reports").hover();
    gallery.run_steps(14);
    let reports = gallery.get_by_label("Reports").rect();
    assert!(gallery.get_by_label("Monthly").rect().top() > reports.bottom());
    assert!(gallery.query_by_label("Archive").is_none());
}

/// Match the browser's platform font when installed.
fn configure_fonts(ctx: &egui::Context) {
    if cfg!(target_os = "macos")
        && let Ok(bytes) = fs::read("/System/Library/Fonts/SFNS.ttf")
    {
        let mut fonts = egui::FontDefinitions::default();
        let name = "Ant Design platform UI".to_owned();
        // Ant's system font uses the text optical design at 14 points.
        let font = egui::FontData::from_owned(bytes).tweak(egui::FontTweak {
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

/// Render the current frame to the shared Breadcrumb screenshot folder.
fn capture<State>(ui: &mut Harness<'_, State>, name: &str) {
    let frame = ui.render().expect("draw breadcrumb");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let dir = PathBuf::from(root).join("breadcrumb");
        fs::create_dir_all(&dir).expect("create screenshot directory");
        let destination = dir.join(format!("{name}.png"));
        let temporary = destination.with_extension("png.part");
        frame
            .save_with_format(&temporary, image::ImageFormat::Png)
            .expect("save screenshot");
        fs::rename(temporary, destination).expect("publish screenshot");
    }
}
