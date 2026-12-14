#![cfg(feature = "gallery")]

#[path = "../gallery/demos/color_examples.rs"]
mod examples;

use std::{env, fs, path::PathBuf};

use egui::{Color32, Key, Pos2, Rect, pos2, vec2};
use egui_antd::{
    ColorFormat, ColorPickerOptions, ColorPickerTrigger, ComponentDefaults, ComponentTokens, Theme,
    color_picker_optional, color_picker_with,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use examples::{BLUE, ColorExamples};
use image::RgbaImage;

/// Open the basic picker, drag its saturation plane and close the popup with the keyboard.
#[test]
fn color_picker_official_basic() {
    let mut picker = color_fixture(
        |ui, color| {
            color_picker_with(ui, "Basic color", color, ColorPickerOptions::default());
        },
        BLUE,
    );
    click(&mut picker, "Basic color");
    let end = drag(&mut picker, vec2(24.0, -12.0));
    picker.drop_at(end);
    picker.run_steps(4);
    assert_ne!(*picker.state(), BLUE);
    capture(&mut picker, "50-official-base");
    picker.key_press(Key::Escape);
    picker.run_steps(3);
    assert!(picker.query_by_label("Hex color").is_none());
}

/// Compare the plain and labeled triggers at all three documented control and swatch sizes.
#[test]
fn color_picker_official_sizes() {
    let mut picker = documented("size");
    let frame = capture(&mut picker, "52-official-sizes");
    for (name, size) in [("Small", 24.0), ("Middle", 32.0), ("Large", 40.0)] {
        let plain = picker.get_by_label(name).rect();
        let text_label = format!("{name} with text");
        let labeled = picker.get_by_label(&text_label).rect();
        assert_eq!(plain.size(), vec2(size, size));
        assert_eq!(labeled.height(), size);
        assert!(labeled.width() > plain.width());
        for (label, bounds) in [(name, plain), (text_label.as_str(), labeled)] {
            assert_eq!(pixel(&frame, swatch_center(bounds)), BLUE);
            assert_eq!(
                pixel(&frame, bounds.min + vec2(3.0, size / 2.0)),
                Color32::WHITE
            );
            assert_eq!(pixel(&frame, bounds.min + vec2(5.0, size / 2.0)), BLUE);
            click(&mut picker, label);
            picker.get_by_label("Saturation and brightness");
            picker.key_press(Key::Escape);
            picker.run_steps(3);
            assert!(picker.query_by_label("Hex color").is_none());
        }
    }
}

/// Compare live updates to updates committed on release, sampling both rendered swatches while held.
#[test]
fn color_picker_official_controlled() {
    let mut picker = documented("controlled");
    click(&mut picker, "Live color");
    let end = drag(&mut picker, vec2(24.0, -12.0));
    let first = picker.state().shared;
    assert_ne!(first, BLUE);
    let live_at = swatch_center(picker.get_by_label("Live color").rect());
    let commit_at = swatch_center(picker.get_by_label("Committed color").rect());
    let live_frame = picker.render().expect("render live swatches");
    assert_eq!(pixel(&live_frame, live_at), first);
    assert_eq!(pixel(&live_frame, commit_at), first);
    picker.drop_at(end);
    picker.run_steps(4);
    click(&mut picker, "Committed color");
    let end = drag(&mut picker, vec2(-40.0, 26.0));
    assert_eq!(picker.state().shared, first);
    assert_ne!(picker.state().draft, first);
    let held_frame = capture(&mut picker, "54-official-controlled");
    assert_eq!(pixel(&held_frame, live_at), first);
    assert_eq!(pixel(&held_frame, commit_at), first);
    picker.drop_at(end);
    picker.run_steps(4);
    let committed = picker.state().shared;
    assert_ne!(committed, first);
    let settled = picker.render().expect("render committed swatches");
    assert_eq!(pixel(&settled, live_at), committed);
    assert_eq!(pixel(&settled, commit_at), committed);
}

/// Keep a custom label in sync, rotate the chevron with popup state, and clear the default description.
#[test]
fn color_picker_official_text() {
    let mut picker = documented("text-render");
    picker.get_by_label("Custom Text (#1677ff)");
    let down = picker.get_by_label("Color with chevron").rect();
    let closed = capture(&mut picker, "56-official-text-closed");
    click(&mut picker, "Color with chevron");
    assert!(picker.state().chevron.open);
    let open = capture(&mut picker, "58-official-text-open");
    let chevron_ink = |frame: &RgbaImage, upper: bool| {
        let center = down.center().y as u32;
        let rows = if upper {
            center - 5..center
        } else {
            center..center + 5
        };
        rows.flat_map(|y| {
            (down.left() as u32 + 37..down.right() as u32 - 2).map(move |x| frame.get_pixel(x, y).0)
        })
        .filter(|[r, g, b, _]| r == g && g == b && *r < 245)
        .count()
    };
    assert!(chevron_ink(&closed, true) > chevron_ink(&closed, false));
    assert!(chevron_ink(&open, false) > chevron_ink(&open, true));
    picker.key_press(Key::Escape);
    picker.run_steps(3);
    assert!(!picker.state().chevron.open);
    click(&mut picker, "Clearable color text");
    click(&mut picker, "Clear color");
    assert_eq!(picker.state().clearable, None);
    click(&mut picker, "Custom color text");
    let end = drag(&mut picker, vec2(24.0, -12.0));
    picker.drop_at(end);
    picker.run_steps(4);
    let text = ColorFormat::Hex
        .describe(picker.state().labels[0])
        .to_lowercase();
    picker.get_by_label(&format!("Custom Text ({text})"));
}

/// A disabled picker displays its original swatch with disabled ink and rejects pointer activation.
#[test]
fn color_picker_official_disabled() {
    let mut picker = documented("disabled");
    let trigger = picker.get_by_label("Disabled color");
    assert!(trigger.accesskit_node().is_disabled());
    let bounds = trigger.rect();
    trigger.click();
    picker.run_steps(3);
    assert!(picker.query_by_label("Saturation and brightness").is_none());
    let frame = capture(&mut picker, "60-official-disabled");
    assert_eq!(pixel(&frame, swatch_center(bounds)), BLUE);
    assert_eq!(
        pixel(&frame, bounds.min + vec2(4.0, 2.0)),
        Theme::LIGHT.disabled_fill
    );
}

/// Disable both opacity controls while keeping normal hue and saturation editing.
#[test]
fn color_picker_official_disabled_alpha() {
    let mut picker = documented("disabled-alpha");
    click(&mut picker, "Color without opacity");
    assert!(picker.query_by_label("Opacity").is_none());
    assert!(picker.query_by_label("Color opacity percent").is_none());
    picker.get_by_label("Hue");
    let end = drag(&mut picker, vec2(24.0, -12.0));
    picker.drop_at(end);
    picker.run_steps(3);
    assert_ne!(picker.state().opaque, BLUE);
    assert_eq!(picker.state().opaque.a(), 255);
    capture(&mut picker, "62-official-no-alpha");
}

/// Clear a solid color without adding a gradient mode switch, then choose a new solid value.
#[test]
fn color_picker_official_clear() {
    let mut picker = color_fixture(
        |ui, color| {
            color_picker_optional(
                ui,
                "Clearable color",
                color,
                ColorPickerOptions {
                    allow_clear: true,
                    ..Default::default()
                },
            );
        },
        Some(BLUE),
    );
    click(&mut picker, "Clearable color");
    assert!(picker.query_by_label("Gradient").is_none());
    click(&mut picker, "Clear color");
    assert_eq!(*picker.state(), None);
    capture(&mut picker, "64-official-clear");
    let end = drag(&mut picker, vec2(24.0, -12.0));
    picker.drop_at(end);
    picker.run_steps(3);
    assert!(picker.state().is_some());
}

/// Open a picker from a native Ant Design button and repaint its fill with the newly selected color.
#[test]
fn color_picker_official_trigger() {
    let mut picker = documented("trigger");
    let bounds = picker.get_by_label("open").rect();
    click(&mut picker, "open");
    let end = drag(&mut picker, vec2(24.0, -12.0));
    picker.drop_at(end);
    picker.run_steps(3);
    let changed = picker.state().custom;
    assert_ne!(changed, BLUE);
    let frame = capture(&mut picker, "66-official-trigger");
    assert_eq!(pixel(&frame, bounds.min + vec2(7.0, 16.0)), changed);
}

/// Hover for the opening delay and verify that leaving dismisses the popup after its delay.
#[test]
fn color_picker_official_hover() {
    let mut picker = color_fixture(
        |ui, color| {
            color_picker_with(
                ui,
                "Hover color",
                color,
                ColorPickerOptions {
                    trigger: ColorPickerTrigger::Hover,
                    ..Default::default()
                },
            );
        },
        BLUE,
    );
    picker.hover_at(picker.get_by_label("Hover color").rect().center());
    picker.run_steps(2);
    assert!(picker.query_by_label("Hex color").is_none());
    picker.run_steps(8);
    picker.get_by_label("Hex color");
    capture(&mut picker, "68-official-hover");
    picker.hover_at(pos2(560.0, 400.0));
    picker.run_steps(2);
    picker.get_by_label("Hex color");
    picker.run_steps(8);
    assert!(picker.query_by_label("Hex color").is_none());
}

/// Switch a controlled HSB panel to RGB while retaining the independent HSB description beside it.
#[test]
fn color_picker_official_format() {
    let mut picker = documented("format");
    picker.get_by_label("HEX: #1677ff");
    picker.get_by_label("RGB: rgb(22, 119, 255)");
    picker.get_by_label("HSB: hsb(215, 91%, 100%)");
    click(&mut picker, "HSB picker");
    picker.get_by_label("Color hue");
    click(&mut picker, "Color format");
    click(&mut picker, "RGB");
    assert_eq!(picker.state().notations[1].format, ColorFormat::Rgb);
    let end = drag(&mut picker, vec2(24.0, -12.0));
    picker.drop_at(end);
    picker.run_steps(3);
    assert_ne!(picker.state().formats[1], BLUE);
    let description = ColorFormat::Hsb.describe(picker.state().formats[1]);
    picker.get_by_label(&format!("HSB: {description}"));
    capture(&mut picker, "70-official-format");
}

/// Sample the popup outlines and measure the arrowless gap for both configured sizes.
#[test]
fn color_picker_official_styles() {
    let mut picker = documented("style-class");
    for (label, color, name) in [
        (
            "White panel border",
            Color32::WHITE,
            "72-official-style-white",
        ),
        (
            "Purple panel border",
            Color32::from_rgb(114, 46, 209),
            "74-official-style-purple",
        ),
    ] {
        click(&mut picker, label);
        let trigger = picker.get_by_label(label).rect();
        let plane = picker.get_by_label("Saturation and brightness").rect();
        assert!((plane.top() - trigger.bottom() - 17.0).abs() <= 1.0);
        let frame = capture(&mut picker, name);
        assert!(
            (11..=14).any(
                |offset| pixel(&frame, plane.center_top() - vec2(0.0, offset as f32)) == color
            ),
            "expected border pixel for {label}"
        );
    }
}

/// Select colors from the three documented palettes and confirm the selected swatch.
#[test]
fn color_picker_official_presets() {
    let mut picker = documented("presets");
    click(&mut picker, "Documented palettes");
    for label in ["primary", "red", "green"] {
        picker.get_by_label(label);
    }
    let green = Color32::from_rgb(82, 196, 26);
    click(&mut picker, "#52C41A");
    assert_eq!(picker.state().panels[0], green);
    assert_eq!(
        picker.get_by_label("#52C41A").accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True)
    );
    capture(&mut picker, "76-official-presets");
    click(&mut picker, "green");
    assert!(picker.query_by_label("#52C41A").is_none());
}

/// Edit the titled panel, then select a cyan swatch in the left pane and check the color editor.
#[test]
fn color_picker_official_panel_render() {
    let mut picker = documented("panel-render");
    click(&mut picker, "Titled panel");
    let title = picker.get_by_label("Color Picker").rect();
    let plane = picker.get_by_label("Saturation and brightness").rect();
    assert_eq!(title.left(), plane.left());
    assert!(title.bottom() < plane.top());
    let end = drag(&mut picker, vec2(24.0, -12.0));
    picker.drop_at(end);
    picker.run_steps(3);
    assert_ne!(picker.state().panels[1], BLUE);
    capture(&mut picker, "78-official-panel-title");
    picker.key_press(Key::Escape);
    picker.run_steps(3);

    click(&mut picker, "Horizontal panel");
    let presets = picker.get_by_label("primary").rect();
    let plane = picker.get_by_label("Saturation and brightness").rect();
    assert!(presets.right() < plane.left());
    assert_eq!(presets.top(), plane.top());
    for label in ["red", "green", "cyan"] {
        picker.get_by_label(label);
    }
    click(&mut picker, "#13C2C2");
    assert_eq!(picker.state().panels[2], Color32::from_rgb(19, 194, 194));
    assert!(
        picker
            .get_by_label("Hex color")
            .value()
            .unwrap()
            .contains("13C2C2")
    );
    capture(&mut picker, "80-official-panel-split");
}

/// Build a 580×620 ColorPicker fixture with 24-point padding, aligned with the Chrome fixture.
fn color_fixture<S: 'static>(
    draw: impl FnMut(&mut egui::Ui, &mut S) + 'static,
    state: S,
) -> Harness<'static, S> {
    let mut draw = draw;
    let mut picker = Harness::builder()
        .with_size([580.0, 620.0])
        .with_step_dt(1.0 / 60.0)
        .with_theme(egui::Theme::Light)
        .with_pixels_per_point(1.0)
        .with_render_cursor(false)
        .build_ui_state(
            move |ui, state| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.add_space(16.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    ui.add_space(16.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                        let metrics = egui_antd::ThemeMetrics {
                            motion: false,
                            ..egui_antd::ThemeMetrics::NORMAL
                        };
                        egui_antd::ConfigProvider::new(Theme::LIGHT).show_with(
                            ui,
                            metrics,
                            ComponentTokens::current(ui),
                            ComponentDefaults::default(),
                            |ui| draw(ui, state),
                        );
                    });
                });
            },
            state,
        );
    picker.run_steps(3);
    picker
}

/// Reuse the gallery's implementation of the matching official example.
fn documented(example: &'static str) -> Harness<'static, ColorExamples> {
    color_fixture(
        move |ui, examples: &mut ColorExamples| examples.show(ui, example),
        ColorExamples::default(),
    )
}

/// Click a named trigger and let its popup settle. Example: `click(&mut picker, "HSB picker")`.
fn click<S>(picker: &mut Harness<'_, S>, label: &str) {
    picker.get_by_label(label).click();
    picker.run_steps(4);
}

/// Begin a saturation and brightness drag. The caller releases at the returned point.
fn drag<S>(picker: &mut Harness<'_, S>, delta: egui::Vec2) -> Pos2 {
    let origin = picker
        .get_by_label("Saturation and brightness")
        .rect()
        .center();
    picker.hover_at(origin);
    picker.step();
    picker.drag_at(origin);
    picker.step();
    let end = origin + delta;
    picker.hover_at(end);
    picker.run_steps(3);
    end
}

/// Render an actual frame and save it in the component directory. Example: `color-picker/50-official-base.png`.
fn capture<S>(picker: &mut Harness<'_, S>, name: &str) -> RgbaImage {
    let frame = picker.render().expect("render ColorPicker");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = PathBuf::from(root).join("color-picker");
        fs::create_dir_all(&directory).expect("create color-picker screenshots directory");
        frame
            .save(directory.join(format!("{name}.png")))
            .expect("save ColorPicker frame");
    }
    frame
}

/// Find the center of a trigger's square color swatch. Example: a 32-point control uses an offset of 16.
fn swatch_center(rect: Rect) -> Pos2 {
    pos2(rect.left() + rect.height() / 2.0, rect.center().y)
}

/// Read one opaque displayed pixel. Example: the canvas is `Color32::WHITE`.
fn pixel(image: &RgbaImage, position: Pos2) -> Color32 {
    let [r, g, b, a] = image.get_pixel(position.x as u32, position.y as u32).0;
    Color32::from_rgba_unmultiplied(r, g, b, a)
}
