#![cfg(feature = "gallery")]
#[path = "../gallery/demos/float_examples.rs"]
mod examples;

use egui::{Color32, Pos2, Rect, pos2, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use examples::FloatExamples;
use std::{env, fs, path::PathBuf};

/// Render the default action and activate it by pointer and keyboard.
#[test]
fn floating_official_basic() {
    let mut ui = example("basic");
    let action = ui.get_by_label("Quick action").rect();
    assert_eq!(action.right_bottom(), pos2(716.0, 562.0));
    assert_eq!(action.size(), vec2(40.0, 40.0));
    capture(&mut ui, "30-official-basic");
    click(&mut ui, "Quick action");
    assert_eq!(ui.state().activations, 1);
    ui.get_by_label("Quick action").focus();
    ui.run_steps(2);
    ui.key_press(egui::Key::Enter);
    ui.run_steps(3);
    assert_eq!(ui.state().activations, 2);
}

/// Check the color, round or square silhouette, and two-line description bounds.
#[test]
fn floating_official_types_shapes_and_content() {
    let mut ui = example("type");
    let primary = ui.get_by_label("Primary action").rect();
    let default = ui.get_by_label("Default action").rect();
    assert_eq!(primary.left() - default.left(), 70.0);
    let image = capture(&mut ui, "32-official-type");
    assert_eq!(
        pixel(&image, primary.center() + vec2(0.0, 14.0)),
        [22, 119, 255, 255]
    );
    assert_eq!(pixel(&image, default.center() + vec2(0.0, 14.0)), [255; 4]);
    let mut ui = example("shape");
    let square = ui.get_by_label("Square action").rect();
    let round = ui.get_by_label("Round action").rect();
    let image = capture(&mut ui, "34-official-shape");
    assert_eq!(
        pixel(&image, square.min + vec2(4.0, 4.0)),
        [22, 119, 255, 255]
    );
    assert_ne!(
        pixel(&image, round.min + vec2(4.0, 4.0)),
        [22, 119, 255, 255]
    );
    let mut ui = example("content");
    let long = ui.get_by_label("Help icon and description").rect();
    let short = ui.get_by_label("Help icon and short description").rect();
    assert!(long.height() > short.height());
    assert_eq!(long.bottom(), short.bottom());
    capture(&mut ui, "36-official-content");
    click(&mut ui, "Help description");
    assert_eq!(ui.state().activations, 1);
}

/// Reveal both tooltip variants using native pointer hover events.
#[test]
fn floating_official_tooltips() {
    let mut ui = example("tooltip");
    for (trigger, text, file) in [
        ("Version help", "Since 5.25.0+", "38-official-tooltip-blue"),
        ("Documents help", "Documents", "40-official-tooltip-default"),
    ] {
        hover(&mut ui, trigger, 35);
        assert!(
            ui.query_all_by_label(text).next().is_some()
                || ui.query_all_by_value(text).next().is_some()
        );
        capture(&mut ui, file);
        ui.hover_at(pos2(10.0, 10.0));
        ui.run_steps(35);
    }
}

/// Confirm square groups share a surface and circular groups maintain individual gaps.
#[test]
fn floating_official_stacks() {
    let mut ui = example("group");
    let gap = |ui: &Harness<'_, FloatExamples>, upper, lower| {
        ui.get_by_label(lower).rect().top() - ui.get_by_label(upper).rect().bottom()
    };
    assert_eq!(gap(&ui, "Square question", "Square document"), 0.0);
    assert_eq!(gap(&ui, "Round question", "Round document"), 16.0);
    capture(&mut ui, "42-official-group");
    click(&mut ui, "Square sync");
    assert_eq!(ui.state().activations, 1);
}

/// Open the click and hover menus, then drive both grouped controls through one external switch.
#[test]
fn floating_official_menu_and_controlled() {
    let mut ui = example("group-menu");
    click(&mut ui, "Click floating menu");
    ui.get_by_label("Right comment");
    capture(&mut ui, "44-official-menu-click");
    hover(&mut ui, "Second floating menu", 10);
    ui.get_by_label("Left comment");
    hover(&mut ui, "Left comment", 8);
    assert!(ui.state().menus[1]);
    capture(&mut ui, "46-official-menu-hover");
    ui.hover_at(pos2(10.0, 10.0));
    ui.run_steps(8);
    assert!(!ui.state().menus[1]);
    let mut ui = example("controlled");
    capture(&mut ui, "48-official-controlled");
    ui.get_by_label("Right comment");
    ui.get_by_label("Left comment");
    click(&mut ui, "Both floating menus");
    assert!(!ui.state().open);
    assert!(ui.query_by_label("Left comment").is_none());
    click(&mut ui, "Click floating menu");
    assert!(!ui.state().open);
    click(&mut ui, "Both floating menus");
    assert!(ui.state().open);
    ui.get_by_label("Right comment");
    ui.get_by_label("Left comment");
}

/// Validate each menu's declared direction and item order after pointer activation.
#[test]
fn floating_official_placement() {
    let mut ui = example("placement");
    for (direction, axis, sign, file) in [
        ("top", 1, -1.0, "50-official-placement-top"),
        ("right", 0, 1.0, "52-official-placement-right"),
        ("bottom", 1, 1.0, "54-official-placement-bottom"),
        ("left", 0, -1.0, "56-official-placement-left"),
    ] {
        let trigger = format!("{direction} placement");
        click(&mut ui, &trigger);
        let middle = ui.get_by_label(&trigger).rect().center();
        let document = ui
            .get_by_label(&format!("{direction} document"))
            .rect()
            .center();
        let comment = ui
            .get_by_label(&format!("{direction} comment"))
            .rect()
            .center();
        let distance = |from: Pos2, to: Pos2| {
            if axis == 0 {
                (to.x - from.x) * sign
            } else {
                (to.y - from.y) * sign
            }
        };
        assert_eq!(
            distance(middle, document),
            if sign < 0.0 { 112.0 } else { 56.0 }
        );
        assert_eq!(
            distance(middle, comment),
            if sign < 0.0 { 56.0 } else { 112.0 }
        );
        capture(&mut ui, file);
        click(&mut ui, &trigger);
    }
}

/// Suppress small motion and retain the final drag offset after releasing a moved button.
#[test]
fn floating_official_drag() {
    let mut ui = example("draggable");
    let start = ui.get_by_label("Draggable action").rect().center();
    ui.hover_at(start);
    ui.run_steps(2);
    ui.drag_at(start);
    ui.step();
    ui.hover_at(start - vec2(4.0, 2.0));
    ui.step();
    assert_eq!(ui.state().offset, egui::Vec2::ZERO);
    let end = start - vec2(120.0, 72.0);
    ui.hover_at(end);
    ui.run_steps(3);
    ui.drop_at(end);
    ui.run_steps(3);
    assert_eq!(ui.state().offset, end - start);
    assert_eq!(ui.get_by_label("Draggable action").rect().center(), end);
    assert_eq!(ui.state().activations, 0);
    capture(&mut ui, "58-official-draggable");
}

/// Drive the scroll viewport with wheel events and return to the top through both shapes.
#[test]
fn floating_official_back_top_and_progress() {
    for (name, file) in [
        ("back-top", "60-official-back-top"),
        ("progress-ring", "62-official-progress"),
    ] {
        let mut ui = example(name);
        assert_eq!(
            ui.query_by_label("Square back to top").is_some(),
            name == "progress-ring"
        );
        ui.hover_at(pos2(300.0, 250.0));
        ui.step();
        ui.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -610.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
        });
        ui.run_steps(30);
        assert!(
            ui.state().scroll > 400.0,
            "scroll was {}",
            ui.state().scroll
        );
        ui.get_by_label("Round back to top");
        ui.get_by_label("Square back to top");
        capture(&mut ui, file);
        click(&mut ui, "Square back to top");
        ui.run_steps(40);
        assert!(ui.state().scroll <= 1.0);
    }
}

/// Sample native badge and style colors, including the white-on-dark semantic override.
#[test]
fn floating_official_badge_and_styles() {
    let mut ui = example("badge");
    let image = capture(&mut ui, "64-official-badge");
    for (name, color) in [
        ("Dot badge", [255, 77, 79, 255]),
        ("Blue five", [22, 119, 255, 255]),
    ] {
        let bounds = ui.get_by_label(name).rect();
        let region = Rect::from_center_size(bounds.right_top(), vec2(32.0, 32.0));
        assert!(
            image
                .enumerate_pixels()
                .any(|(x, y, pixel)| region.contains(pos2(x as f32, y as f32)) && pixel.0 == color),
            "badge color {name}"
        );
    }
    let mut ui = example("style-class");
    let bounds = ui.get_by_label("Function styled float").rect();
    let frame = capture(&mut ui, "66-official-style");
    assert_eq!(
        pixel(&frame, bounds.center() + vec2(0.0, 14.0)),
        [23, 23, 23, 255]
    );
    assert_eq!(pixel(&frame, bounds.left_center()), [217, 217, 217, 255]);
}

/// Construct a renderer with the same white viewport and timing as the Chrome examples.
fn example(name: &'static str) -> Harness<'static, FloatExamples> {
    let mut ui = Harness::builder()
        .with_size([740.0, 610.0])
        .with_pixels_per_point(1.0)
        .with_step_dt(1.0 / 60.0)
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            move |ui, state: &mut FloatExamples| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                state.example = name;
                state.show(ui, state.example);
            },
            FloatExamples::default(),
        );
    ui.run_steps(4);
    ui
}

/// Dispatch activation and settle the layout. Example: `click(ui, "Quick action")`.
fn click(ui: &mut Harness<'_, FloatExamples>, name: &str) {
    ui.get_by_label(name).click();
    ui.run_steps(4);
}

/// Dispatch a native hover event at a semantic target.
fn hover(ui: &mut Harness<'_, FloatExamples>, name: &str, frames: usize) {
    ui.hover_at(ui.get_by_label(name).rect().center());
    ui.run_steps(frames);
}

/// Save a real native renderer frame in the FloatButton screenshot directory.
fn capture(ui: &mut Harness<'_, FloatExamples>, name: &str) -> image::RgbaImage {
    let frame = ui.render().expect("render floating example");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let dir = PathBuf::from(root).join("float-button");
        fs::create_dir_all(&dir).expect("create floating example directory");
        frame
            .save(dir.join(format!("{name}.png")))
            .expect("save native frame");
    }
    frame
}

/// Sample the RGBA output at the given viewport point.
fn pixel(image: &image::RgbaImage, point: Pos2) -> [u8; 4] {
    image.get_pixel(point.x as u32, point.y as u32).0
}
