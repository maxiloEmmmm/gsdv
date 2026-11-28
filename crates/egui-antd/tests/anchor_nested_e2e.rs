use std::{env, fs, path::PathBuf};

use egui::{Align2, Color32, FontId, Key, Role, Sense, pos2, vec2};
use egui_antd::{
    AnchorHeading, AnchorItem, active_anchor_item, anchor_items, scroll_to_anchor_with_offset,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

const ITEMS: &[AnchorItem<'static>] = &[
    AnchorItem::new("overview", "#overview", "Overview"),
    AnchorItem {
        children: &[AnchorItem {
            children: &[AnchorItem {
                target_offset: Some(22.0),
                ..AnchorItem::new("runtime", "#runtime", "Runtime")
            }],
            ..AnchorItem::new("install", "#install", "Installation")
        }],
        ..AnchorItem::new("start", "#start", "Getting started")
    },
    AnchorItem::new("reference", "#reference", "Reference"),
];

/// Record the user's selection and the active document heading in successive frames.
#[derive(Default)]
struct State {
    /// Selected target from click or keyboard activation.
    clicked: Option<AnchorItem<'static>>,
    /// Link highlighted according to the scroll viewport.
    active: Option<&'static str>,
    /// Current document scroll offset.
    scroll: f32,
}

/// Show the nested directory against a scrollable document with five headings.
fn harness() -> Harness<'static, State> {
    Harness::builder()
        .with_size([570.0, 245.0])
        .with_step_dt(0.025)
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(configure_fonts)
        .build_ui_state(
            |ui, state: &mut State| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let target = ui
                        .vertical(|ui| {
                            ui.set_width(160.0);
                            anchor_items(ui, egui::Id::unique("nested-doc"), ITEMS, state.active)
                        })
                        .inner;
                    if let Some(target) = target {
                        state.clicked = Some(target);
                    }
                    ui.add_space(8.0);
                    let scroll = ui
                        .vertical(|ui| {
                            ui.spacing_mut().scroll.fade.strength = 0.0;
                            egui::ScrollArea::vertical()
                                .max_height(168.0)
                                .animated(false)
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                )
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    let base = ui.cursor().top();
                                    let mut positions = Vec::new();
                                    let headings = [
                                        ("#overview", "Overview", Color32::from_rgb(255, 250, 250)),
                                        (
                                            "#start",
                                            "Getting started",
                                            Color32::from_rgb(250, 255, 250),
                                        ),
                                        (
                                            "#install",
                                            "Installation",
                                            Color32::from_rgb(250, 250, 255),
                                        ),
                                        ("#runtime", "Runtime", Color32::from_rgb(255, 249, 237)),
                                        (
                                            "#reference",
                                            "Reference",
                                            Color32::from_rgb(240, 250, 255),
                                        ),
                                    ];
                                    for (href, title, color) in headings {
                                        let (rect, response) = ui.allocate_exact_size(
                                            vec2(386.0, 128.0),
                                            Sense::hover(),
                                        );
                                        positions.push(AnchorHeading {
                                            href,
                                            top: rect.top() - base,
                                        });
                                        ui.painter().rect_filled(rect, 0, color);
                                        ui.painter().text(
                                            rect.left_top(),
                                            Align2::LEFT_TOP,
                                            title,
                                            FontId::proportional(20.0),
                                            Color32::from_gray(31),
                                        );
                                        if let Some(target) =
                                            target.filter(|target| target.href == href)
                                        {
                                            scroll_to_anchor_with_offset(
                                                ui,
                                                &response,
                                                target.target_offset.unwrap_or(0.0),
                                            );
                                        }
                                    }
                                    ui.add_space(40.0);
                                    positions
                                })
                        })
                        .inner;
                    state.scroll = scroll.state.clamped_offset().y;
                    let next = target.map(|target| target.href).or_else(|| {
                        active_anchor_item(ITEMS, &scroll.inner, state.scroll, 0.0, 5.0)
                    });
                    if state.active != next {
                        state.active = next;
                        ui.ctx().request_repaint();
                    }
                });
            },
            State::default(),
        )
}

/// Verify precise third-level activation, then highlight its parent after scrolling back.
#[test]
fn nested_anchor_clicks_deep_target_and_follows_document_scroll() {
    let mut ui = harness();
    ui.run_steps(4);
    assert_eq!(ui.state().active, Some("#overview"));
    for (title, x, y) in [
        ("Overview", 26.0, 12.0),
        ("Getting started", 26.0, 42.0),
        ("Installation", 42.0, 69.0),
        ("Runtime", 58.0, 96.0),
        ("Reference", 26.0, 130.0),
    ] {
        let node = ui.get_by_role_and_label(Role::Link, title);
        assert_eq!(node.rect().left_top(), pos2(x, y));
        assert_eq!(node.rect().height(), 22.0);
    }
    ui.get_by_label("Runtime").click();
    ui.run_steps(5);
    let clicked = ui.state().clicked.expect("deep link activated");
    assert_eq!(clicked.key, "runtime");
    assert_eq!(clicked.href, "#runtime");
    assert_eq!(clicked.target_offset, Some(22.0));
    assert!(
        (ui.state().scroll - 362.0).abs() < 0.1,
        "scroll {}",
        ui.state().scroll
    );
    let clicked_frame = capture(&mut ui, "50-nested-click");
    assert_eq!(clicked_frame.get_pixel(9, 106).0, [22, 119, 255, 255]);
    assert_ne!(
        ui.get_by_label("Installation")
            .accesskit_node()
            .is_selected(),
        Some(true)
    );

    ui.hover_at(pos2(300.0, 70.0));
    ui.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, 92.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    ui.run_steps(14);
    assert_eq!(ui.state().active, Some("#install"));
    assert!(
        (ui.state().scroll - 270.0).abs() < 1.0,
        "scroll {}",
        ui.state().scroll
    );
    let scrolled_frame = capture(&mut ui, "52-nested-scroll");
    assert_eq!(scrolled_frame.get_pixel(9, 79).0, [22, 119, 255, 255]);

    ui.get_by_label("Getting started").focus();
    ui.run_steps(3);
    ui.key_press(Key::ArrowDown);
    ui.run_steps(3);
    assert!(ui.get_by_label("Installation").is_focused());
    ui.key_press(Key::Enter);
    ui.run_steps(4);
    assert_eq!(ui.state().clicked.unwrap().href, "#install");
    assert_eq!(ui.state().scroll, 256.0);
}

/// Render the same system font as the real browser when it is available.
fn configure_fonts(ctx: &egui::Context) {
    if cfg!(target_os = "macos")
        && let Ok(bytes) = fs::read("/System/Library/Fonts/SFNS.ttf")
    {
        let mut fonts = egui::FontDefinitions::default();
        let name = "Ant Design platform UI".to_owned();
        fonts.font_data.insert(
            name.clone(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, name);
        ctx.set_fonts(fonts);
    }
}

/// Render the Anchor to the existing screenshot directory and return the sampled frame.
fn capture(ui: &mut Harness<'_, State>, name: &str) -> image::RgbaImage {
    let image = ui.render().expect("render nested anchor");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let dir = PathBuf::from(root).join("anchor");
        fs::create_dir_all(&dir).expect("create screenshot directory");
        let output = dir.join(format!("{name}.png"));
        let pending = output.with_extension("png.part");
        image
            .save_with_format(&pending, image::ImageFormat::Png)
            .expect("save screenshot");
        fs::rename(pending, output).expect("publish screenshot");
    }
    image
}
