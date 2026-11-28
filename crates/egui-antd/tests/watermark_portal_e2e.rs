#![cfg(feature = "gallery")]

use egui_antd::gallery as ui;

use egui::{Key, Pos2};
use egui_kittest::{Harness, kittest::Queryable};
use image::{GenericImageView, RgbaImage};
use std::{env, fs, path::PathBuf};
use ui::Gallery;

/// Exercise watermarked modal and drawer panels, then compare the drawer with inheritance disabled.
#[test]
fn watermark_inherits_into_dialogs_and_keeps_controls_clickable() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_pixels_per_point(1.0)
        .with_theme(egui::Theme::Light)
        .with_step_dt(1.0 / 60.0)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("watermark")
        });
    harness.run_steps(3);

    click(&mut harness, "Show in Modal");
    let center = harness.get_by_label("A mock height").rect().center();
    let modal = capture(&mut harness, "portal-modal");
    assert!(mark_pixels(&modal, center) > 100);
    assert_eq!(modal.get_pixel(2, 2).0, [140, 140, 140, 255]);
    click(&mut harness, "OK");
    assert!(harness.query_by_label("A mock height").is_none());

    click(&mut harness, "Show in Drawer");
    let center = harness.get_by_label("A mock height").rect().center();
    let drawer = capture(&mut harness, "portal-drawer");
    assert!(mark_pixels(&drawer, center) > 100);
    harness.key_press(Key::Escape);
    harness.run_steps(24);
    assert!(harness.query_by_label("A mock height").is_none());

    click(&mut harness, "Not Show in Drawer");
    assert_eq!(
        harness.get_by_label("A mock height").rect().center(),
        center
    );
    let drawer = capture(&mut harness, "portal-drawer-inherit-disabled");
    assert_eq!(mark_pixels(&drawer, center), 0);
    click(&mut harness, "Close");
    assert!(harness.query_by_label("A mock height").is_none());
}

/// Activate a named control with pointer input and settle the panel's transition.
fn click(harness: &mut Harness<'_, Gallery>, name: &str) {
    let center = harness.get_by_label(name).rect().center();
    harness.hover_at(center);
    harness.drag_at(center);
    harness.step();
    harness.drop_at(center);
    harness.run_steps(30);
}

/// Count watermark ink in an area above the label on the solid gray body surface.
fn mark_pixels(image: &RgbaImage, center: Pos2) -> usize {
    let x = center.x as u32 - 80;
    let y = center.y as u32 - 125;
    image::imageops::crop_imm(image, x, y, 160, 92)
        .pixels()
        .filter(|(_, _, pixel)| {
            let [red, green, blue, alpha] = pixel.0;
            alpha == 255 && red == green && red == blue && (160..225).contains(&red)
        })
        .count()
}

/// Publish a panel screenshot alongside the other Watermark examples when capture is active.
fn capture(harness: &mut Harness<'_, Gallery>, name: &str) -> RgbaImage {
    let image = harness.render().expect("render Watermark panel");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = PathBuf::from(root).join("watermark");
        fs::create_dir_all(&folder).expect("create Watermark capture directory");
        image
            .save(folder.join(format!("{name}.png")))
            .expect("save Watermark capture");
    }
    image
}
