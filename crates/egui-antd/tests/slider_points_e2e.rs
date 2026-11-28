use std::{env, fs, path::PathBuf};

use egui::{Color32, Event, Key, Modifiers, PointerButton, Pos2, Role};
use egui_antd::{SliderOptions, SliderPointsOptions, slider_points};
use egui_kittest::{Harness, kittest::Queryable};

/// Exercise editable points. Example: 20,80 → click 50 → delete 50 → drag 20 beyond 80.
#[test]
fn slider_points_insert_cross_and_delete_with_count_limits() {
    let mut harness = points_harness(false, false, true, &[]);
    let left = center(&harness, 1);
    let right = center(&harness, 2);
    let fifty = left.lerp(right, 0.5);
    click(&mut harness, fifty);
    assert_eq!(harness.state(), &[20.0, 50.0, 80.0]);
    assert!(harness.get_by_label("Threshold 2").is_focused());
    let seventy = left.lerp(right, 5.0 / 6.0);
    click(&mut harness, seventy);
    assert_eq!(harness.state(), &[20.0, 50.0, 70.0]);
    assert!(harness.get_by_label("Threshold 3").is_focused());
    capture(&mut harness, "50-editable-added-and-capped");
    harness.key_press(Key::Delete);
    harness.run_steps(3);
    assert_eq!(harness.state(), &[20.0, 50.0]);
    assert!(harness.get_by_label("Threshold 2").is_focused());

    let ninety = left.lerp(right, 7.0 / 6.0);
    pointer(&mut harness, left, true);
    harness.hover_at(ninety);
    harness.run_steps(3);
    assert_eq!(harness.state(), &[50.0, 90.0]);
    let outside = ninety + egui::vec2(0.0, 145.0);
    harness.hover_at(outside);
    harness.run_steps(3);
    assert_eq!(harness.state(), &[50.0]);
    capture(&mut harness, "51-editable-deletion-preview");
    harness.hover_at(ninety);
    harness.run_steps(3);
    assert_eq!(harness.state(), &[50.0, 90.0]);
    harness.hover_at(outside);
    harness.run_steps(2);
    pointer(&mut harness, outside, false);
    assert_eq!(harness.state(), &[50.0]);
    assert!(harness.get_by_label("Threshold 1").is_focused());
    harness.key_press(Key::Backspace);
    harness.run_steps(2);
    assert_eq!(harness.state(), &[50.0]);
    capture(&mut harness, "52-editable-minimum");
}

/// Verify the vertical reversed geometry and disabled barrier. Example: the high point stays at 80.
#[test]
fn slider_points_reverse_vertical_and_respect_disabled_handles() {
    let mut harness = points_harness(true, true, true, &[false, true]);
    let low = center(&harness, 1);
    let high = center(&harness, 2);
    assert!(low.y < high.y);
    click(&mut harness, high);
    assert_eq!(harness.state(), &[20.0, 80.0]);
    assert!(!harness.get_by_label("Threshold 2").is_focused());
    let sixty = low.lerp(high, 2.0 / 3.0);
    click(&mut harness, sixty);
    assert_eq!(harness.state(), &[60.0, 80.0]);
    assert!(harness.get_by_label("Threshold 1").is_focused());
    harness.key_press(Key::End);
    harness.run_steps(2);
    assert_eq!(harness.state(), &[80.0, 80.0]);
    harness.key_press(Key::Backspace);
    harness.run_steps(2);
    assert_eq!(harness.state(), &[80.0, 80.0]);
    harness.key_press(Key::ArrowUp);
    harness.run_steps(2);
    assert_eq!(harness.state(), &[75.0, 80.0]);
    capture(&mut harness, "53-editable-reversed-disabled");
}

/// Verify the fixed point count. Example: clicking 40 moves the existing 50 point.
#[test]
fn slider_points_keep_the_point_count_in_fixed_mode() {
    let mut harness = points_harness(false, false, false, &[]);
    *harness.state_mut() = vec![20.0, 50.0, 80.0];
    harness.run_steps(3);
    let left = center(&harness, 1);
    let right = center(&harness, 3);
    click(&mut harness, left.lerp(right, 1.0 / 3.0));
    assert_eq!(harness.state(), &[20.0, 40.0, 80.0]);
    harness.key_press(Key::Delete);
    harness.run_steps(2);
    assert_eq!(harness.state(), &[20.0, 40.0, 80.0]);
    capture(&mut harness, "58-fixed-multiple");
}

/// Open an isolated, white slider canvas. Example: an editable slider starts at 20 and 80.
fn points_harness(
    vertical: bool,
    reverse: bool,
    editable: bool,
    disabled: &'static [bool],
) -> Harness<'static, Vec<f64>> {
    Harness::builder()
        .with_size([350.0, 360.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            move |ui, values| {
                ui.ctx().layer_painter(ui.layer_id()).rect_filled(
                    ui.ctx().content_rect(),
                    0,
                    Color32::WHITE,
                );
                ui.add_space(if vertical { 40.0 } else { 165.0 });
                slider_points(
                    ui,
                    "Threshold",
                    values,
                    0.0..=100.0,
                    SliderPointsOptions {
                        slider: SliderOptions {
                            vertical,
                            reverse,
                            length: Some(if vertical { 140.0 } else { 252.0 }),
                            step: Some(5.0),
                            tooltip: false,
                            ..Default::default()
                        },
                        editable,
                        min_count: 1,
                        max_count: Some(3),
                        disabled_points: disabled,
                    },
                );
            },
            vec![20.0, 80.0],
        )
}

/// Read the rendered handle coordinates. Example: index one is the low-order handle.
fn center(harness: &Harness<'_, Vec<f64>>, index: usize) -> Pos2 {
    harness
        .get_by_role_and_label(Role::Slider, &format!("Threshold {index}"))
        .rect()
        .center()
}

/// Send a primary-button transition. Example: pressing the rail starts insertion.
fn pointer(harness: &mut Harness<'_, Vec<f64>>, pos: Pos2, pressed: bool) {
    harness.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    harness.run_steps(2);
}

/// Click a screen coordinate. Example: click between two handles to add a point.
fn click(harness: &mut Harness<'_, Vec<f64>>, pos: Pos2) {
    harness.hover_at(pos);
    harness.step();
    pointer(harness, pos, true);
    pointer(harness, pos, false);
}

/// Publish the real rendering. Example: slider/52-editable-minimum.png.
fn capture(harness: &mut Harness<'_, Vec<f64>>, name: &str) {
    let image = harness.render().expect("render editable slider");
    if let Some(directory) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = PathBuf::from(directory).join("slider");
        fs::create_dir_all(&directory).expect("create slider capture directory");
        let output = directory.join(format!("{name}.png"));
        let temporary = output.with_extension("png.part");
        image
            .save_with_format(&temporary, image::ImageFormat::Png)
            .expect("save slider capture");
        fs::rename(temporary, output).expect("publish slider capture");
    }
}
