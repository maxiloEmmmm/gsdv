#![cfg(feature = "gallery")]

#[path = "../gallery/demos/button_examples.rs"]
mod examples;

use egui::{Color32, Pos2, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use std::{env, fs, path::PathBuf};

/// Compare the resting gradient against the official hover color and activate it by pointer.
#[test]
fn gradient_fades_into_primary_hover() {
    let mut ui = fixture(
        |ui, count| *count += usize::from(examples::gradient(ui).clicked()),
        0usize,
    );
    let bounds = ui.get_by_label(examples::GRADIENT_LABEL).rect();
    let first = bounds.min + vec2(6.0, 12.0);
    let last = bounds.max - vec2(6.0, 12.0);
    let frame = capture(&mut ui, "60-official-gradient");
    let [r, g, _, _] = pixel(&frame, first);
    let [last_red, last_green, _, _] = pixel(&frame, last);
    assert!(r > last_red + 40 && last_green > g + 40);
    ui.hover_at(bounds.center());
    ui.run_steps(26);
    let hovered = capture(&mut ui, "62-official-gradient-hover");
    assert_eq!(pixel(&hovered, first), [64, 150, 255, 255]);
    assert_eq!(pixel(&hovered, last), [64, 150, 255, 255]);
    ui.get_by_label(examples::GRADIENT_LABEL).click();
    ui.run_steps(4);
    assert_eq!(*ui.state(), 1);
}

/// Open the compact split menu through its hover trigger and select a row.
#[test]
fn compact_multiple_actions_keep_the_two_buttons_independent() {
    let mut ui = fixture(
        |ui, chosen| {
            if let Some(selected) = examples::multiple(ui) {
                *chosen = Some(selected);
            }
        },
        None,
    );
    let main = ui.get_by_label("Actions").rect();
    let menu = ui.get_by_label("Actions menu").rect();
    assert!((main.right() - menu.left() - 1.0).abs() <= 1.0);
    ui.get_by_label("Actions").click();
    ui.run_steps(4);
    assert!(ui.query_by_label("2nd item").is_none());
    ui.hover_at(menu.center());
    ui.run_steps(22);
    let row = ui.get_by_label("2nd item").rect();
    assert!(row.top() >= menu.bottom());
    capture(&mut ui, "64-official-compact-actions");
    ui.get_by_label("2nd item").click();
    ui.run_steps(4);
    assert_eq!(*ui.state(), Some(1));
}

/// Sample the style-specific surface and border colors while keeping both controls actionable.
#[test]
fn semantic_button_styles_apply_root_and_content() {
    let mut ui = fixture(
        |ui, _| {
            let _ = examples::styles(ui);
        },
        (),
    );
    let light = ui.get_by_label("Object").rect();
    let dark = ui.get_by_label("Function").rect();
    assert!(light.height() >= 38.0);
    assert_eq!(light.height(), dark.height());
    let frame = capture(&mut ui, "66-official-semantic-style");
    assert_eq!(
        pixel(&frame, light.left_center() + vec2(4.0, 0.0)),
        [255; 4]
    );
    assert_eq!(
        pixel(&frame, dark.left_center() + vec2(4.0, 0.0)),
        [23, 23, 23, 255]
    );
    assert!((0..=1).any(
        |offset| pixel(&frame, dark.left_center() + vec2(offset as f32, 0.0))
            == [217, 217, 217, 255]
    ));
}

/// Switch all documented control families through Large, Medium and Small.
#[test]
fn radio_size_updates_every_button_variant() {
    let mut ui = fixture(examples::sizes, 0);
    for (choice, size, file) in [
        ("Large", 40.0, "68-official-size-large"),
        ("Medium", 32.0, "70-official-size-middle"),
        ("Small", 24.0, "72-official-size-small"),
    ] {
        ui.get_by_label(choice).click();
        ui.run_steps(4);
        for label in [
            "Primary",
            "Default",
            "Dashed",
            "Link",
            "Square download",
            "Circle download",
            "Round download",
            "Download",
        ] {
            assert!(
                ui.query_all_by_label(label)
                    .all(|node| node.rect().height() == size),
                "{label} was not {size} points"
            );
        }
        capture(&mut ui, file);
    }
}

/// Move the icon across the label, exercise tooltip hover, and follow the external action.
#[test]
fn radio_icon_position_updates_text_actions_and_loading() {
    let mut ui = fixture(examples::icon_placement, 1);
    for (index, label, file) in [
        (1, "end", "74-official-icon-end"),
        (0, "start", "76-official-icon-start"),
    ] {
        ui.get_by_label(label).click();
        ui.run_steps(4);
        assert_eq!(*ui.state(), index);
        let bounds = ui.query_all_by_label("Search").next().unwrap().rect();
        let image = capture(&mut ui, file);
        let ink = |start: bool| {
            let x = if start {
                bounds.left() + 23.0
            } else {
                bounds.right() - 23.0
            };
            (x as u32 - 6..x as u32 + 6)
                .flat_map(|x| {
                    let top = bounds.center().y as u32 - 5;
                    let bottom = bounds.center().y as u32 + 5;
                    (top..bottom).map(move |y| (x, y))
                })
                .filter(|&(x, y)| image.get_pixel(x, y).0[0] > 85)
                .count()
        };
        assert_ne!(ink(true), ink(false));
    }
    let icon = ui.get_by_label("Search icon 1 1").rect().center();
    ui.hover_at(icon);
    ui.run_steps(35);
    assert!(ui.query_by_label("search").is_some() || ui.query_by_value("search").is_some());
    ui.get_by_label("Search website").click();
    ui.step();
    assert!(ui.output().platform_output.commands.iter().any(|cmd| matches!(cmd, egui::OutputCommand::OpenUrl(url) if url.url == "https://www.google.com" && url.new_tab)));
}

/// Sample all four Ghost surfaces and verify hover leaves the background visible.
#[test]
fn ghost_variants_preserve_the_parent_background() {
    let mut ui = fixture(|ui, _| examples::ghost(ui), ());
    let fill = [190, 200, 200, 255];
    let frame = capture(&mut ui, "78-official-ghost");
    for label in ["Primary", "Default", "Dashed", "Danger"] {
        let rect = ui.get_by_label(label).rect();
        let point = rect.left_center() + vec2(5.0, 0.0);
        assert_eq!(pixel(&frame, point), fill);
        ui.hover_at(rect.center());
        ui.run_steps(4);
        assert_eq!(pixel(&ui.render().unwrap(), point), fill);
    }
}

/// Prepare a white native viewport and stable animation clock for the compared examples.
fn fixture<S: 'static>(
    mut draw: impl FnMut(&mut egui::Ui, &mut S) + 'static,
    initial: S,
) -> Harness<'static, S> {
    let mut ui = Harness::builder()
        .with_size([480.0, 250.0])
        .with_step_dt(1.0 / 60.0)
        .with_pixels_per_point(1.0)
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            move |ui, state| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                draw(ui, state);
            },
            initial,
        );
    ui.run_steps(4);
    ui
}

/// Save a native Button render under the existing artifact root.
fn capture<S>(ui: &mut Harness<'_, S>, name: &str) -> image::RgbaImage {
    let frame = ui.render().expect("render Button example");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = PathBuf::from(root).join("button");
        fs::create_dir_all(&directory).expect("create button screenshot directory");
        frame
            .save(directory.join(format!("{name}.png")))
            .expect("save button screenshot");
    }
    frame
}

/// Read a device pixel near a button's unlabeled padding.
fn pixel(image: &image::RgbaImage, position: Pos2) -> [u8; 4] {
    image.get_pixel(position.x as u32, position.y as u32).0
}
