#![cfg(feature = "gallery")]

#[path = "../gallery/demos/button_usage_examples.rs"]
mod examples;

use egui::{Color32, Key};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use std::{env, fs, path::PathBuf};

/// Render each usage row and activate its first button by keyboard. Example: Ghost Primary responds to Space.
#[test]
fn button_usage_rows_support_keyboard_activation() {
    for (example, label, screenshot) in [
        (1, "Primary Button", "70-official-usage-basic"),
        (2, "Primary", "72-official-usage-danger"),
        (3, "Primary", "74-official-usage-ghost"),
    ] {
        let mut ui = fixture(example, 100.0);
        capture(&mut ui, screenshot);
        ui.key_press(Key::Tab);
        ui.run_steps(3);
        assert!(ui.get_by_label(label).is_focused());
        ui.key_press(Key::Space);
        ui.run_steps(3);
        assert_eq!(*ui.state(), 1);
    }
}

/// Skip disabled actions in keyboard navigation and suppress pointer activation.
#[test]
fn button_disabled_groups_skip_disabled_targets() {
    let mut ui = fixture(4, 525.0);
    capture(&mut ui, "76-official-usage-disabled");
    for label in [
        "Primary(disabled)",
        "Href Primary(disabled)",
        "Ghost(disabled)",
    ] {
        let target = ui.get_by_label(label);
        assert!(target.accesskit_node().is_disabled());
        target.click();
        ui.run_steps(3);
    }
    assert_eq!(*ui.state(), 0);
    ui.key_press(Key::Tab);
    ui.run_steps(3);
    assert!(ui.get_by_label("Primary").is_focused());
    ui.key_press(Key::Tab);
    ui.run_steps(3);
    assert!(ui.get_by_label("Default").is_focused());
    ui.key_press(Key::Enter);
    ui.run_steps(3);
    assert_eq!(*ui.state(), 1);
}

/// Draw the official sample on a stable white canvas.
fn fixture(example: usize, height: f32) -> Harness<'static, usize> {
    Harness::builder()
        .with_size([740.0, height])
        .with_theme(egui::Theme::Light)
        .with_context_setup(egui_antd::gallery::configure_gallery_fonts)
        .with_render_cursor(false)
        .build_ui_state(
            move |ui, activations| {
                ui.ctx()
                    .layer_painter(egui::LayerId::background())
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                examples::button_usage(ui, example, activations);
            },
            0,
        )
}

/// Save the rendered image in the existing per-component screenshot directory.
fn capture(ui: &mut Harness<'_, usize>, name: &str) {
    let frame = ui.render().expect("render Button example");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = PathBuf::from(root).join("button");
        fs::create_dir_all(&folder).expect("create button capture directory");
        frame
            .save(folder.join(format!("{name}.png")))
            .expect("save Button frame");
    }
}
