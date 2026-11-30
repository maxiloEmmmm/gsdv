use std::{env, fs, path::PathBuf};

use egui::{Align2, Color32, FontId, Id, Role, Sense, Vec2, pos2, vec2};
use egui_antd::{
    AnchorAffixOptions, AnchorHeading, AnchorItem, active_anchor_item, anchor_items_in_scroll,
    scroll_to_anchor_with_offset,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

const ITEMS: &[AnchorItem<'static>] = &[
    AnchorItem::new("overview", "#overview", "Overview"),
    AnchorItem {
        children: &[AnchorItem {
            target_offset: Some(22.0),
            ..AnchorItem::new("storage", "#storage", "Storage")
        }],
        ..AnchorItem::new("settings", "#settings", "Settings")
    },
];

/// Observable layout and navigation in one scroll owner.
#[derive(Default)]
struct State {
    /// Placement mode and its top offset.
    options: AnchorAffixOptions,
    /// Whether to place the directory relative to a custom scroll viewport.
    custom_target: bool,
    /// Programmatic scroll for the next rendered frame.
    jump: Option<f32>,
    /// Whether the directory is pinned.
    affixed: bool,
    /// Last placement transition event.
    changes: Vec<bool>,
    /// Most recent selected link.
    clicked: Option<&'static str>,
    /// Active heading used to paint the directory.
    active: Option<&'static str>,
    /// Scroll offset reported by the current document.
    scroll: f32,
}

/// Draw the document and the directory inside the same scrolling container.
fn harness(state: State) -> Harness<'static, State> {
    Harness::builder()
        .with_size([520.0, 268.0])
        .with_step_dt(0.025)
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, state: &mut State| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.spacing_mut().scroll.fade.strength = 0.0;
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                let (_, caption) = ui.allocate_space(vec2(436.0, 28.0));
                ui.painter().text(
                    caption.left_top(),
                    Align2::LEFT_TOP,
                    "Scroll container",
                    FontId::proportional(16.0),
                    Color32::from_gray(31),
                );
                let target = egui::Rect::from_min_size(ui.cursor().min, vec2(436.0, 192.0));
                ui.painter().rect_filled(target, 0, Color32::from_gray(250));
                let mut options = state.options;
                options.target = state.custom_target.then_some(target);
                let mut scroll = egui::ScrollArea::vertical()
                    .id_salt("anchor-affix-document")
                    .animated(false)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .max_height(192.0);
                if let Some(jump) = state.jump.take() {
                    scroll = scroll.vertical_scroll_offset(jump);
                }
                let doc = scroll.show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    ui.set_min_width(436.0);
                    let (_, lead) = ui.allocate_space(vec2(436.0, 72.0));
                    ui.painter().rect_filled(lead, 0, Color32::from_gray(245));
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        let anchor = ui
                            .vertical(|ui| {
                                ui.set_width(146.0);
                                anchor_items_in_scroll(
                                    ui,
                                    Id::unique("directory"),
                                    ITEMS,
                                    state.active,
                                    options,
                                )
                            })
                            .inner;
                        state.affixed = anchor.affixed;
                        if anchor.changed {
                            state.changes.push(anchor.affixed);
                        }
                        if let Some(item) = anchor.inner {
                            state.clicked = Some(item.href);
                        }
                        ui.add_space(16.0);
                        let headings = ui
                            .vertical(|ui| {
                                let mut positions = Vec::new();
                                for (href, title, color) in [
                                    ("#overview", "Overview", Color32::from_rgb(255, 250, 250)),
                                    ("#settings", "Settings", Color32::from_rgb(250, 255, 250)),
                                    ("#storage", "Storage", Color32::from_rgb(250, 250, 255)),
                                ] {
                                    let (rect, response) =
                                        ui.allocate_exact_size(vec2(250.0, 140.0), Sense::hover());
                                    positions.push(AnchorHeading {
                                        href,
                                        top: rect.top() - lead.top(),
                                    });
                                    ui.painter().rect_filled(rect, 0, color);
                                    ui.painter().text(
                                        rect.left_top(),
                                        Align2::LEFT_TOP,
                                        title,
                                        FontId::proportional(16.0),
                                        Color32::from_gray(31),
                                    );
                                    if let Some(item) =
                                        anchor.inner.filter(|item| item.href == href)
                                    {
                                        scroll_to_anchor_with_offset(
                                            ui,
                                            &response,
                                            options.scroll_offset(item),
                                        );
                                    }
                                }
                                ui.add_space(320.0);
                                positions
                            })
                            .inner;
                        (anchor.inner, headings)
                    })
                    .inner
                });
                state.scroll = doc.state.clamped_offset().y;
                let next = doc.inner.0.map(|item| item.href).or_else(|| {
                    active_anchor_item(
                        ITEMS,
                        &doc.inner.1,
                        state.scroll,
                        options.target_offset.unwrap_or(options.offset_top),
                        5.0,
                    )
                });
                if state.active != next {
                    state.active = next;
                    ui.ctx().request_repaint();
                }
            },
            state,
        )
}

/// The custom target holds the directory at its own inset and a nested link can still scroll.
#[test]
fn anchor_affix_pins_to_custom_target_and_routes_nested_link() {
    let mut ui = harness(State {
        custom_target: true,
        options: AnchorAffixOptions {
            offset_top: 18.0,
            ..Default::default()
        },
        ..Default::default()
    });
    ui.run_steps(4);
    assert_eq!(
        ui.get_by_role_and_label(Role::Link, "Overview")
            .rect()
            .top(),
        112.0
    );
    assert!(!ui.state().affixed);

    ui.state_mut().jump = Some(112.0);
    ui.run_steps(5);
    let anchor = ui.get_by_role_and_label(Role::Link, "Overview");
    assert_eq!(anchor.rect().top(), 58.0);
    assert!(ui.state().affixed);
    assert_eq!(ui.state().changes, [true]);
    assert_eq!(anchor.accesskit_node().is_selected(), Some(true));
    capture(&mut ui, "54-anchor-affixed");
    ui.get_by_role_and_label(Role::Link, "Storage").click();
    ui.run_steps(5);
    assert_eq!(ui.state().clicked, Some("#storage"));
    assert_eq!(ui.state().active, Some("#storage"));
    assert!(
        (ui.state().scroll - 330.0).abs() < 1.0,
        "scroll {}",
        ui.state().scroll
    );
    assert_eq!(
        ui.get_by_role_and_label(Role::Link, "Overview")
            .rect()
            .top(),
        58.0
    );

    ui.state_mut().options.inline = true;
    ui.state_mut().jump = Some(112.0);
    ui.run_steps(5);
    assert!(!ui.state().affixed);
    assert_eq!(ui.state().changes, [true, false]);
    assert!(
        !ui.get_by_role_and_label(Role::Link, "Overview")
            .rect()
            .contains(pos2(58.0, 58.0))
    );
    capture(&mut ui, "56-anchor-static");
}

/// The default directory sticks at the root, and the zero-offset custom target sticks to its own top.
#[test]
fn anchor_affix_defaults_to_the_root_viewport_or_custom_container() {
    let mut ui = harness(State::default());
    ui.run_steps(3);
    ui.state_mut().jump = Some(140.0);
    ui.run_steps(5);
    assert!(ui.state().affixed);
    assert_eq!(
        ui.get_by_role_and_label(Role::Link, "Overview")
            .rect()
            .top(),
        4.0
    );
    ui.state_mut().custom_target = true;
    ui.state_mut().jump = Some(112.0);
    ui.run_steps(5);
    assert_eq!(
        ui.get_by_role_and_label(Role::Link, "Overview")
            .rect()
            .top(),
        40.0
    );
    ui.state_mut().jump = Some(0.0);
    ui.run_steps(5);
    assert!(!ui.state().affixed);
    assert_eq!(
        ui.get_by_role_and_label(Role::Link, "Overview")
            .rect()
            .top(),
        112.0
    );
}

/// Save the rendered Anchor frame outside the tracked tree.
fn capture(ui: &mut Harness<'_, State>, name: &str) {
    let image = ui.render().expect("render affixed directory");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = PathBuf::from(root).join("anchor");
        fs::create_dir_all(&folder).expect("create directory");
        let path = folder.join(format!("{name}.png"));
        let temporary = path.with_extension("png.part");
        image
            .save_with_format(&temporary, image::ImageFormat::Png)
            .expect("write screenshot");
        fs::rename(temporary, path).expect("publish screenshot");
    }
}
