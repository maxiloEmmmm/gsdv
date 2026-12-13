use egui::{Color32, Key, Pos2, pos2};
use egui_antd::{checkable_tag, pagination};
use egui_kittest::{Harness, kittest::Queryable};
use image::RgbaImage;

/// Ant `colorPrimaryBorder` in the light theme (`#91caff`).
const RING: [u8; 4] = [145, 202, 255, 255];
/// Canvas behind the controls.
const WHITE: [u8; 4] = [255, 255, 255, 255];

/// Keyboard focus draws Ant's `genFocusOutline`: 3pt `colorPrimaryBorder` at a 1pt offset.
/// Example: a focused checkable tag and pagination item share the same ring outside their box.
#[test]
fn keyboard_focus_ring_uses_ant_outline_width_color_and_offset() {
    let mut harness = Harness::builder()
        .with_size([360.0, 120.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, (checked, page): &mut (bool, usize)| {
                white_canvas(ui);
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    checkable_tag(ui, "Movies", checked);
                });
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    pagination(ui, 5, page);
                });
            },
            (false, 1),
        );
    harness.run_steps(2);

    harness.key_press(Key::Tab);
    harness.run_steps(2);
    let tag = harness.get_by_label("Movies");
    assert!(tag.is_focused());
    let tag = tag.rect();
    let image = harness.render().expect("render focused tag");
    assert_ring_left_of(&image, tag.left(), tag.center().y);

    // Tab past the previous-page arrow until page 1 has keyboard focus.
    let mut page = None;
    for _ in 0..3 {
        harness.key_press(Key::Tab);
        harness.run_steps(2);
        page = harness
            .get_all_by_label("1")
            .find(|node| node.is_focused())
            .map(|node| node.rect());
        if page.is_some() {
            break;
        }
    }
    let page = page.expect("page 1 has keyboard focus");
    let image = harness.render().expect("render focused page");
    assert_ring_left_of(&image, page.left(), page.center().y);
}

/// Check the ring band 1..4pt outside the left edge and the canvas past it.
/// Example: an edge at x=12 has ring pixels at x=9.5 and white at x=6.5.
fn assert_ring_left_of(image: &RgbaImage, left: f32, y: f32) {
    assert_eq!(pixel(image, pos2(left - 2.5, y)), RING, "3pt ring");
    assert_eq!(pixel(image, pos2(left - 5.5, y)), WHITE, "outside the ring");
}

/// Sample a 1x frame. Example: the canvas corner is white.
fn pixel(image: &RgbaImage, at: Pos2) -> [u8; 4] {
    image.get_pixel(at.x as u32, at.y as u32).0
}

/// Paint a white canvas. Example: untouched pixels stay white in a capture.
fn white_canvas(ui: &egui::Ui) {
    let viewport = ui.ctx().content_rect();
    ui.ctx()
        .layer_painter(ui.layer_id())
        .rect_filled(viewport, 0, Color32::WHITE);
}
