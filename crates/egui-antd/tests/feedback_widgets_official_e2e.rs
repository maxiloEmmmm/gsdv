#![cfg(feature = "gallery")]

#[path = "../gallery/demos/loading_extras.rs"]
mod loading_extras;
#[path = "../gallery/demos/progress_extras.rs"]
mod progress_extras;
#[path = "../gallery/demos/result_extras.rs"]
mod result_extras;

use egui::{Color32, Rect, pos2, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use std::{env, fs, path::PathBuf};

/// Render line, circle, step and custom progress examples at their official dimensions.
#[test]
fn official_progress_geometry_and_colors() {
    for (name, count, file) in [
        ("line", 5, "30-official-line"),
        ("line-mini", 4, "32-official-line-mini"),
        ("circle", 3, "34-official-circle"),
        ("circle-mini", 3, "36-official-circle-mini"),
        ("steps", 4, "38-official-steps"),
        ("size", 13, "40-official-size"),
        ("style-class", 6, "42-official-style"),
    ] {
        let mut h = fixture(
            520.0,
            move |ui, rects| *rects = progress_extras::show(ui, name),
            Vec::<Rect>::new(),
        );
        let rects = h.state().clone();
        assert_eq!(rects.len(), count);
        let frame = capture(&mut h, "progress", file);
        match name {
            "line-mini" => assert!(rects.iter().all(|r| r.width() == 180.0)),
            "circle" => assert!(rects.iter().all(|r| r.width() == 120.0)),
            "circle-mini" => assert!(rects.iter().all(|r| r.width() == 80.0)),
            "steps" => {
                let y = rects[3].center().y as u32;
                let colors = [4, 20, 36].map(|x| frame.get_pixel(rects[3].left() as u32 + x, y).0);
                assert_eq!(
                    colors,
                    [[56, 158, 13, 255], [56, 158, 13, 255], [245, 34, 45, 255]]
                );
            }
            "size" => assert_eq!(
                [rects[3].width(), rects[4].width(), rects[5].width()],
                [120.0, 60.0, 20.0]
            ),
            "style-class" => {
                let pixel = |row: usize| {
                    frame
                        .get_pixel(rects[row].left() as u32 + 12, rects[row].center().y as u32)
                        .0
                };
                assert_ne!(pixel(0), pixel(5));
            }
            _ => {}
        }
    }
}

/// Check the basic dot animation, custom icon rotation, and per-size indicator styling.
#[test]
fn official_spin_indicator_paints_and_rotates() {
    for (name, widths, file) in [
        ("basic", &[20.0][..], "30-official-basic"),
        (
            "custom-indicator",
            &[14.0, 20.0, 32.0, 48.0][..],
            "32-official-custom-indicator",
        ),
        ("style-class", &[36.0, 30.0][..], "34-official-style"),
    ] {
        let mut h = fixture(
            160.0,
            move |ui, rects| *rects = loading_extras::spin(ui, name),
            Vec::<Rect>::new(),
        );
        assert_eq!(
            h.state().iter().map(Rect::width).collect::<Vec<_>>(),
            widths
        );
        let frame = capture(&mut h, "spin", file);
        h.run_steps(11);
        let next = h.render().expect("render animated Spin");
        assert_ne!(frame, next);
        if name == "style-class" {
            // A dot's animated opacity composites its tint over the white canvas.
            let rects = h.state();
            for (rect, tint) in rects.iter().zip([[0u8, 212, 255], [114, 46, 209]]) {
                assert!(
                    frame.enumerate_pixels().any(|(x, y, pixel)| {
                        let [r, g, b, _] = pixel.0;
                        let red = 255.0 - f32::from(r);
                        let green = 255.0 - f32::from(g);
                        let blue = 255.0 - f32::from(b);
                        let opacity = red / (255.0 - f32::from(tint[0]));
                        rect.contains(pos2(x as f32, y as f32))
                            && opacity > 0.18
                            && (green - (255.0 - f32::from(tint[1])) * opacity).abs() <= 3.0
                            && (blue - (255.0 - f32::from(tint[2])) * opacity).abs() <= 3.0
                    }),
                    "missing animated tint {tint:?}"
                );
            }
        }
    }
}

/// Draw regular and styled placeholders, then switch the three virtual rows to real content.
#[test]
fn official_skeleton_list_replaces_loading_rows() {
    for (name, file) in [
        ("basic", "30-official-basic"),
        ("complex", "32-official-complex"),
        ("style-class", "34-official-style"),
        ("list", "36-official-list-loading"),
    ] {
        let mut h = fixture(
            560.0,
            move |ui, loaded| loading_extras::skeleton(ui, name, loaded),
            false,
        );
        let frame = capture(&mut h, "skeleton", file);
        assert!(frame.pixels().any(|p| p.0 != [255; 4]));
        if name == "list" {
            assert!(h.query_by_label("ant design part 1").is_none());
            h.get_by_label("Load articles").click();
            h.run_steps(4);
            assert!(*h.state());
            for title in [
                "ant design part 1",
                "ant design part 2",
                "ant design part 3",
            ] {
                h.get_by_label(title);
            }
            capture(&mut h, "skeleton", "38-official-list-ready");
            h.get_by_label("Load articles").click();
            h.run_steps(4);
            assert!(!*h.state());
        }
    }
}

/// Activate documented summary actions and verify result-specific messaging and artwork.
#[test]
fn official_result_status_and_actions() {
    for (name, title, action, file, selected) in [
        (
            "info",
            "Your operation has been executed",
            "Go Console",
            "30-official-info",
            0,
        ),
        (
            "warning",
            "There are some problems with your operation.",
            "Go Console",
            "32-official-warning",
            0,
        ),
        (
            "error",
            "Submission Failed",
            "Buy Again",
            "34-official-error",
            1,
        ),
        (
            "customIcon",
            "Great, we have done all the operations!",
            "Next",
            "36-official-custom-icon",
            0,
        ),
        (
            "success",
            "Successfully Purchased Cloud Server ECS!",
            "Buy Again",
            "38-official-success",
            1,
        ),
        (
            "style-class",
            "classNames Object",
            "Action",
            "40-official-style",
            0,
        ),
    ] {
        let mut h = fixture(
            660.0,
            move |ui, action| {
                if let Some(selected) = result_extras::show(ui, name) {
                    *action = Some(selected);
                }
            },
            None,
        );
        let heading = h.get_by_label(title).rect();
        assert!((heading.center().x - 330.0).abs() < 4.0);
        capture(&mut h, "result", file);
        if name == "error" {
            h.get_by_label("Thaw immediately >");
            h.get_by_label("Apply Unlock >");
        }
        h.query_all_by_label(action)
            .next()
            .expect("Result action")
            .click();
        h.run_steps(4);
        assert_eq!(*h.state(), Some(selected));
    }
}

/// Render a white native canvas with the browser reference's eight-point margins.
fn fixture<T: 'static>(
    height: f32,
    mut f: impl FnMut(&mut egui::Ui, &mut T) + 'static,
    initial: T,
) -> Harness<'static, T> {
    let mut h = Harness::builder()
        .with_size([660.0, height])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_step_dt(1.0 / 60.0)
        .with_pixels_per_point(1.0)
        .build_ui_state(
            move |ui, state| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                f(ui, state);
            },
            initial,
        );
    h.hover_at(pos2(650.0, height - 10.0));
    h.run_steps(5);
    h
}

/// Save a real renderer frame in the corresponding component directory.
fn capture<T>(h: &mut Harness<'_, T>, component: &str, frame: &str) -> image::RgbaImage {
    let image = h.render().expect("render official feedback example");
    if let Some(directory) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = PathBuf::from(directory).join(component);
        fs::create_dir_all(&directory).expect("create feedback capture directory");
        image
            .save(directory.join(format!("{frame}.png")))
            .expect("save feedback capture");
    }
    image
}
