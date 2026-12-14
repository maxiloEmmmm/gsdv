#![cfg(feature = "gallery")]

use egui_antd::gallery as ui;

use std::{env, fs, path::PathBuf};

use egui::{Pos2, Rect};
use egui_antd::{
    ComponentDefaults, ComponentTokens, ConfigProvider, NotificationPresentation, Size,
    SkeletonElement, SkeletonElementOptions, SkeletonOptions, SkeletonShape, SkeletonTokens, Theme,
    ThemeMetrics, skeleton_element, skeleton_with,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use image::RgbaImage;
use ui::Gallery;

/// Compare the outlined and filled Alert border pixels and try the disabled close control.
#[test]
fn alert_filled_and_disabled_close() {
    let mut harness = gallery("alert");
    let close = harness.get_by_label("Pinned alert");
    let close_rect = close.rect();
    assert!(close.accesskit_node().is_disabled());
    let title = harness.get_by_label("Info Text").rect();
    click(&mut harness, close_rect.center());
    harness.get_by_label("Info Text");
    let pixels = screenshot(&mut harness, "alert", "filled-disabled-close");
    let x = title.center().x.floor() as u32;
    let y = (title.top() - 8.0).floor() as u32;
    let at_edge: Vec<_> = (y.saturating_sub(4)..y + 10)
        .map(|y| pixels.get_pixel(x, y).0)
        .collect();
    assert!(at_edge.contains(&[230, 244, 255, 255]));
    assert!(!at_edge.contains(&[145, 202, 255, 255]));
}

/// Toggle Alert tokens and measure padding, per-alert radius, and detailed icon size.
#[test]
fn alert_component_tokens_update_simple_detailed_and_banner_layout() {
    use egui::{Color32, CornerRadius, Margin};
    use egui_antd::{
        AlertLoopOptions, AlertOptions, AlertTokens, Status, alert_loop_banner, alert_with, switch,
    };

    let mut harness = Harness::builder()
        .with_size([500.0, 360.0])
        .with_pixels_per_point(1.0)
        .build_ui_state(
            |ui, (custom, bounds): &mut (bool, [Rect; 4])| {
                ui.painter().rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                switch(ui, "Custom Alert tokens", custom);
                let provider = ConfigProvider::new(Theme::LIGHT);
                let outer = custom.then_some(AlertTokens {
                    container_border_radius: Some(CornerRadius::ZERO),
                    default_padding: Some(Margin { left: 28, right: 14, top: 14, bottom: 12 }),
                    ..Default::default()
                });
                provider.show_with(ui, ThemeMetrics::NORMAL, ComponentTokens { alert: outer, ..Default::default() }, ComponentDefaults::default(), |ui| {
                        let inner = custom.then_some(AlertTokens {
                            with_description_padding: Some(Margin::same(16)),
                            with_description_icon_size: Some(32.0),
                            ..Default::default()
                        });
                        provider.show_with(ui, ThemeMetrics::NORMAL, ComponentTokens { alert: inner, ..Default::default() }, ComponentDefaults::default(), |ui| {
                                let normal = AlertOptions { show_icon: true, ..Default::default() };
                                bounds[0] = ui.scope(|ui| alert_with(ui, "Informational notes", None, normal, |_| ())).response.rect;
                                bounds[1] = ui.scope(|ui| {
                                    alert_with(ui, "Success Tips", Some("Description and advice about successful copywriting."), AlertOptions {
                                        status: Status::Success,
                                        tokens: AlertTokens {
                                            container_border_radius: Some(CornerRadius::same(20)),
                                            ..Default::default()
                                        },
                                        ..normal
                                    }, |_| ())
                                }).response.rect;
                            });
                        bounds[2] = ui.scope(|ui| {
                            alert_with(ui, "Warning text", None, AlertOptions {
                                banner: true, status: Status::Warning, show_icon: true, ..Default::default()
                            }, |_| ())
                        }).response.rect;
                        bounds[3] = alert_loop_banner(ui, ui.scope_id().with("alert tokens loop"), "Rotating workspace notice", AlertLoopOptions {
                            speed: 0.0, ..Default::default()
                        }).rect;
                    });
            },
            (false, [Rect::NOTHING; 4]),
        );
    harness.run_steps(3);
    let before = harness.state().1;
    let baseline = screenshot(&mut harness, "alert", "component-tokens-default");
    let toggle = harness.get_by_label("Custom Alert tokens").rect().center();
    harness.hover_at(toggle);
    harness.drag_at(toggle);
    harness.step();
    harness.drop_at(toggle);
    harness.run_steps(5);
    let themed = screenshot(&mut harness, "alert", "component-tokens");
    let (custom, after) = *harness.state();
    assert!(custom);
    let heights = after.map(|rect| rect.height());
    let previous = before.map(|rect| rect.height());
    for (index, delta) in [10.0, -8.0, 10.0, 10.0].into_iter().enumerate() {
        assert!(
            (heights[index] - previous[index] - delta).abs() < 0.5,
            "height {index}: {previous:?} -> {heights:?}"
        );
    }
    let corner = |image: &RgbaImage, bounds: Rect| {
        image
            .get_pixel(bounds.left() as u32 + 1, bounds.top() as u32 + 1)
            .0
    };
    assert_eq!(corner(&baseline, before[0]), [255; 4]);
    assert_ne!(corner(&themed, after[0]), [255; 4]);
    assert_eq!(corner(&themed, after[1]), [255; 4]);
    assert_eq!(
        corner(&themed, after[2]),
        Theme::LIGHT.warning.background.to_array()
    );
    assert_eq!(
        corner(&themed, after[3]),
        Theme::LIGHT.warning.background.to_array()
    );
    let icon_width = |image: &RgbaImage, bounds: Rect| {
        let left = bounds.left() as u32;
        let top = bounds.top() as u32;
        let green = Theme::LIGHT.success.normal.to_array();
        (left..left + 55)
            .filter(|&x| (top..top + 55).any(|y| image.get_pixel(x, y).0 == green))
            .count()
    };
    assert!(icon_width(&themed, after[1]) >= icon_width(&baseline, before[1]) + 6);
}

/// Load a placeholder and exercise the disabled image and configured preview from pointer input.
#[test]
fn image_loading_fallback_and_guarded_preview() {
    let mut harness = gallery("image");
    let image_before = harness.get_by_label("Workspace image").rect();
    let pending = screenshot(&mut harness, "image", "loading-fallback");
    let point = image_before.center();
    let track = pending.get_pixel(point.x as u32 - 18, point.y as u32 - 8).0;
    let rail = pending.get_pixel(point.x as u32 + 26, point.y as u32 - 8).0;
    assert!(track[2] >= 220 && track[2] > track[0] + 45);
    assert!(rail[0] > track[0] + 55);
    let ink = pending
        .get_pixel(point.x as u32 - 36, point.y as u32 - 24)
        .0;
    assert!(ink[2] > ink[0] + 8);
    let finish = harness.get_by_label("Finish image").rect().center();
    click(&mut harness, finish);
    let loaded = screenshot(&mut harness, "image", "loaded-fallback");
    assert_ne!(
        pending.get_pixel(point.x as u32, point.y as u32),
        loaded.get_pixel(point.x as u32, point.y as u32)
    );
    click(&mut harness, point);
    assert!(harness.query_by_label("Zoom in").is_none());
    let guard = harness.get_by_label("Open guarded preview").rect().center();
    click(&mut harness, guard);
    harness.run_steps(24);
    let picture = harness
        .get_by_role_and_label(egui::Role::Image, "Open guarded preview")
        .rect();
    let center = picture.center();
    harness.hover_at(center);
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 100.0),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    });
    harness.run_steps(5);
    assert_eq!(
        harness
            .get_by_role_and_label(egui::Role::Image, "Open guarded preview")
            .rect(),
        picture
    );
    click(&mut harness, egui::pos2(30.0, 500.0));
    let zoom = harness.get_by_label("Zoom in").rect().center();
    click(&mut harness, zoom);
    assert!(
        harness
            .get_by_label("Zoom in")
            .accesskit_node()
            .is_disabled()
    );
    harness.get_by_label("ZoomIn: 1.25×, 0°");
    screenshot(&mut harness, "image", "configured-preview");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(5);
    assert!(harness.query_by_label("Zoom in").is_none());
    harness.get_by_label("Close: 1.00×, 0°");
}

/// Turn off the preview group, then restore keyboard navigation and zoom in its viewer.
#[test]
fn image_preview_group_can_be_disabled_and_restored() {
    let mut harness = gallery("image");
    let toggle = harness.get_by_label("Toggle group preview").rect().center();
    click(&mut harness, toggle);
    let dawn = harness
        .get_by_label("View the lake at dawn")
        .rect()
        .center();
    click(&mut harness, dawn);
    assert!(harness.query_by_label("Zoom in").is_none());
    screenshot(&mut harness, "image", "group-disabled");
    click(&mut harness, toggle);
    click(&mut harness, dawn);
    harness.run_steps(24);
    harness.get_by_label("Zoom in");
    harness.key_press(egui::Key::ArrowRight);
    harness.run_steps(5);
    harness.get_by_role_and_label(egui::Role::Image, "View the lake at dusk");
    harness.get_by_label("Next: 1.00×, 0°");
    screenshot(&mut harness, "image", "group-restored");
}

/// Check that each cover dims only its own strip, keyboard focus opens previews, and disabled covers stay hidden.
#[test]
fn image_cover_placement_hover_focus_and_disabled() {
    let mut harness = gallery("image");
    let quiet = egui::pos2(450.0, 450.0);
    harness.hover_at(quiet);
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -130.0),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    });
    harness.run_steps(24);
    let resting = screenshot(&mut harness, "image", "cover-resting");
    for (name, state, darken_top, darken_bottom) in [
        ("Center cover sample", "cover-center-hover", true, true),
        ("Top cover sample", "cover-top-hover", true, false),
        ("Bottom cover sample", "cover-bottom-hover", false, true),
        (
            "Disabled cover sample",
            "cover-disabled-hover",
            false,
            false,
        ),
    ] {
        let rect = harness.get_by_label(name).rect();
        harness.hover_at(rect.center());
        harness.run_steps(24);
        let hovered = screenshot(&mut harness, "image", state);
        let x = (rect.left() + 5.0) as u32;
        for (y, darkens) in [
            ((rect.top() + 7.0) as u32, darken_top),
            ((rect.bottom() - 7.0) as u32, darken_bottom),
        ] {
            let before = resting.get_pixel(x, y);
            let after = hovered.get_pixel(x, y);
            if darkens {
                assert!(
                    after[2].saturating_add(18) < before[2],
                    "{name} should dim row {y}"
                );
            } else {
                assert_eq!(before, after, "{name} should preserve row {y}");
            }
        }
    }
    let disabled = harness
        .get_by_role_and_label(egui::Role::Image, "Disabled cover sample")
        .rect();
    click(&mut harness, disabled.center());
    assert!(harness.query_by_label("Zoom in").is_none());

    harness.hover_at(quiet);
    harness.get_by_label("Top cover sample").focus();
    harness.run_steps(3);
    assert!(harness.get_by_label("Top cover sample").is_focused());
    harness.key_press(egui::Key::Tab);
    harness.run_steps(3);
    let focused = harness.get_by_label("Bottom cover sample");
    assert!(focused.accesskit_node().is_focused());
    let bounds = focused.rect();
    harness.run_steps(24);
    let frame = screenshot(&mut harness, "image", "cover-keyboard-focus");
    let point = egui::pos2(bounds.left() + 5.0, bounds.bottom() - 7.0);
    assert!(
        frame.get_pixel(point.x as u32, point.y as u32)[2]
            < resting.get_pixel(point.x as u32, point.y as u32)[2]
    );
    harness.key_press(egui::Key::Enter);
    harness.run_steps(24);
    harness.get_by_role_and_label(egui::Role::Image, "Bottom cover sample");
    harness.get_by_label("Zoom in");
}

/// Drive a replaced toolbar and inspect real blur across the underlying thumbnail edge.
#[test]
fn image_custom_toolbar_and_blurred_mask() {
    let mut harness = gallery("image");
    let dawn = harness.get_by_label("View the lake at dawn").rect();
    click(&mut harness, dawn.center());
    harness.run_steps(25);
    let sharp = screenshot(&mut harness, "image", "dim-mask");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(5);
    let enable = harness
        .get_by_label("Custom toolbar and blur")
        .rect()
        .center();
    click(&mut harness, enable);
    click(&mut harness, dawn.center());
    harness.run_steps(30);
    harness.get_by_label("Reset view");
    assert!(harness.query_by_label("Zoom in").is_none());
    let blurred = screenshot(&mut harness, "image", "custom-toolbar-blur");
    let x = dawn.left().round() as u32;
    let y = dawn.center().y.round() as u32;
    let edge_jump =
        |frame: &RgbaImage| frame.get_pixel(x - 1, y)[0].abs_diff(frame.get_pixel(x, y)[0]);
    assert!(edge_jump(&sharp) > 16);
    assert!(edge_jump(&blurred) + 12 < edge_jump(&sharp));
    for (button, result) in [
        ("Dusk", "Next: 1.00×, 0°"),
        ("Turn right", "RotateRight: 1.00×, 90°"),
        ("Enlarge", "ZoomIn: 1.50×, 90°"),
        ("Reset view", "Reset: 1.00×, 0°"),
        ("Close viewer", "Close: 1.00×, 0°"),
    ] {
        let trigger = harness.get_by_label(button).rect().center();
        click(&mut harness, trigger);
        harness.get_by_label(result);
    }
    assert!(harness.query_by_label("Reset view").is_none());
}

/// Verify three real exception illustrations and return to the success state with Back Home.
#[test]
fn result_exceptions_and_back_home() {
    let mut harness = gallery_with_size("result", [740.0, 730.0]);
    let mut artwork = Vec::new();
    for (code, detail) in [
        ("403", "Sorry, you are not authorized to access this page."),
        ("404", "Sorry, the page you visited does not exist."),
        ("500", "Sorry, something went wrong."),
    ] {
        let button = harness.get_by_label(code).rect().center();
        click(&mut harness, button);
        let subtitle = harness.get_by_label(detail).rect();
        let image = screenshot(&mut harness, "result", code);
        let x = subtitle.center().x as u32;
        let y = subtitle.top() as u32 - 40;
        let crop = image::imageops::crop_imm(&image, x - 125, y - 295, 250, 295).to_image();
        assert!(
            crop.pixels()
                .filter(|pixel| pixel[2] > pixel[0].saturating_add(12))
                .count()
                > 3000,
            "expected a rendered {code} illustration",
        );
        assert!(artwork.iter().all(|prior| prior != &crop));
        artwork.push(crop);
        let back = harness.get_by_label("Back Home").rect().center();
        click(&mut harness, back);
        harness.get_by_label("Project published");
    }
}

/// Change Result typography and action margins, then activate the shifted button.
#[test]
fn result_component_tokens_resize_typography_and_move_actions() {
    use egui::{Color32, Margin};
    use egui_antd::{
        Button, ResultOptions, ResultStatus, ResultTokens, Status, result_with, switch,
    };

    let mut harness = Harness::builder()
        .with_size([550.0, 410.0])
        .with_pixels_per_point(1.0)
        .build_ui_state(
            |ui, (custom, clicked, bounds): &mut (bool, bool, Rect)| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                switch(ui, "Custom Result tokens", custom);
                let provider = ConfigProvider::new(Theme::LIGHT);
                let outer = custom.then_some(ResultTokens {
                    title_font_size: Some(18.0),
                    icon_font_size: Some(48.0),
                    ..Default::default()
                });
                provider.show_with(
                    ui,
                    ThemeMetrics::NORMAL,
                    ComponentTokens {
                        result: outer,
                        ..Default::default()
                    },
                    ComponentDefaults::default(),
                    |ui| {
                        let inner = custom.then_some(ResultTokens {
                            subtitle_font_size: Some(16.0),
                            extra_margin: Some(Margin {
                                left: 36,
                                right: 12,
                                top: 12,
                                bottom: 16,
                            }),
                            ..Default::default()
                        });
                        *bounds = provider
                            .show_with(
                                ui,
                                ThemeMetrics::NORMAL,
                                ComponentTokens {
                                    result: inner,
                                    ..Default::default()
                                },
                                ComponentDefaults::default(),
                                |ui| {
                                    let action = result_with(
                                        ui,
                                        "Project published",
                                        Some("Your team can now access it."),
                                        ResultOptions {
                                            status: ResultStatus::Feedback(Status::Success),
                                            tokens: ResultTokens {
                                                subtitle_font_size: custom.then_some(20.0),
                                                ..Default::default()
                                            },
                                            ..Default::default()
                                        },
                                        Some(|ui: &mut egui::Ui| {
                                            ui.add(Button::primary("Continue")).clicked()
                                        }),
                                        None::<fn(&mut egui::Ui)>,
                                    );
                                    *clicked |= action.unwrap_or(false);
                                },
                            )
                            .response
                            .rect;
                    },
                );
            },
            (false, false, Rect::NOTHING),
        );
    harness.run_steps(3);
    let names = [
        "Project published",
        "Your team can now access it.",
        "Continue",
    ];
    let [base_title, base_subtitle, base_action] =
        names.map(|label| harness.get_by_label(label).rect());
    let base_bounds = harness.state().2;
    let baseline = screenshot(&mut harness, "result", "component-tokens-default");
    let toggle = harness.get_by_label("Custom Result tokens").rect().center();
    harness.hover_at(toggle);
    harness.drag_at(toggle);
    harness.step();
    harness.drop_at(toggle);
    harness.run_steps(5);
    let [title, subtitle, action] = names.map(|label| harness.get_by_label(label).rect());
    let custom_bounds = harness.state().2;
    let themed = screenshot(&mut harness, "result", "component-tokens");
    assert!(harness.state().0);
    assert!((base_title.height() - 32.0).abs() < 1.0);
    assert!((title.height() - 24.0).abs() < 1.0);
    assert!((base_subtitle.height() - 22.0).abs() < 1.0);
    assert!((subtitle.height() - 31.43).abs() < 1.0);
    assert!((base_action.top() - base_subtitle.bottom() - 24.0).abs() < 1.0);
    assert!((action.top() - subtitle.bottom() - 12.0).abs() < 1.0);
    assert!((action.center().x - base_action.center().x - 12.0).abs() < 1.0);
    let bottom_space = custom_bounds.bottom() - action.bottom();
    let base_bottom_space = base_bounds.bottom() - base_action.bottom();
    assert!((bottom_space - base_bottom_space - 16.0).abs() < 1.0);
    let icon_width = |frame: &RgbaImage, label: Rect| {
        let x = label.center().x as u32 - 45;
        let bottom = label.top() as u32;
        let green = Theme::LIGHT.success.normal.to_array();
        (x..x + 90)
            .filter(|&x| ((bottom - 100)..bottom).any(|y| frame.get_pixel(x, y).0 == green))
            .count()
    };
    let before = icon_width(&baseline, base_title);
    let after = icon_width(&themed, title);
    assert!(
        (before as i32 - after as i32 - 24).abs() <= 2,
        "icon widths {before} and {after}"
    );
    let point = action.center();
    harness.hover_at(point);
    harness.drag_at(point);
    harness.step();
    harness.drop_at(point);
    harness.run_steps(5);
    assert!(harness.state().1);
}

/// Inspect the configured beams, then prove the painted animation stops and resumes.
#[test]
fn border_beam_overrides_and_pause() {
    let mut harness = gallery("border-beam");
    let count = harness.get_by_label("Three beams").rect().center();
    click(&mut harness, count);
    let top = harness.get_by_label("Configured beams").rect().top() as u32;
    let area =
        |frame: &RgbaImage| image::imageops::crop_imm(frame, 16, top - 18, 410, 100).to_image();
    let source = screenshot(&mut harness, "border-beam", "configured");
    let initial = area(&source);
    assert!(
        initial
            .pixels()
            .filter(|p| p[2] > 180 && p[0] < 140)
            .count()
            > 30
    );
    assert!(
        initial
            .pixels()
            .filter(|p| p[0] > 200 && p[1] < 145 && p[2] < 100)
            .count()
            > 80
    );
    let orange = |pixel: &[u8; 4]| pixel[0] > 240 && pixel[1] < 130 && pixel[2] < 85;
    let (right, bottom) = initial
        .enumerate_pixels()
        .filter(|(_, _, pixel)| orange(&pixel.0))
        .fold((0, 0), |(right, bottom), (x, y, _)| {
            (right.max(x), bottom.max(y))
        });
    assert!(orange(&initial.get_pixel(right, bottom).0));
    assert!(orange(&initial.get_pixel(right - 2, bottom - 2).0));
    let toggle = harness.get_by_label("Toggle animation").rect().center();
    click(&mut harness, toggle);
    harness.run_steps(28);
    let advanced = area(&screenshot(&mut harness, "border-beam", "advanced"));
    assert_ne!(initial, advanced);
    click(&mut harness, toggle);
    harness.hover_at(egui::pos2(710.0, 590.0));
    harness.run_steps(8);
    let paused = area(&screenshot(&mut harness, "border-beam", "paused"));
    harness.run_steps(25);
    assert_eq!(
        paused,
        area(&harness.render().expect("render paused beams"))
    );
    click(&mut harness, toggle);
    harness.run_steps(24);
    let resumed = area(&screenshot(&mut harness, "border-beam", "resumed"));
    assert_ne!(paused, resumed);
}

/// Check the beam's hover fade and verify that leaving pauses the phase during its fade-out.
#[test]
fn border_beam_shows_on_hover_and_pauses_on_leave() {
    let mut harness = gallery("border-beam");
    let title = harness.get_by_label("Hover over the card").rect();
    let area = |frame: &RgbaImage| {
        image::imageops::crop_imm(frame, 16, title.top() as u32 - 16, 385, 85).to_image()
    };
    let blue_pixels = |frame: &RgbaImage| {
        frame
            .pixels()
            .filter(|pixel| {
                pixel[2] > 200
                    && i16::from(pixel[2]) - i16::from(pixel[0]) > 35
                    && i16::from(pixel[2]) - i16::from(pixel[1]) > 12
            })
            .count()
    };
    let idle = area(&screenshot(&mut harness, "border-beam", "30-hover-idle"));
    assert_eq!(blue_pixels(&idle), 0);
    harness.hover_at(title.center());
    harness.run_steps(6);
    let fading = area(&screenshot(&mut harness, "border-beam", "31-hover-enter"));
    assert!(blue_pixels(&fading) > 8);
    harness.run_steps(15);
    let active = area(&screenshot(&mut harness, "border-beam", "32-hover-running"));
    assert!(blue_pixels(&active) > 20);
    assert_ne!(active, fading);
    harness.hover_at(egui::pos2(710.0, 590.0));
    harness.run_steps(4);
    let leaving = area(&screenshot(&mut harness, "border-beam", "33-hover-exit"));
    assert!(blue_pixels(&leaving) > 8);
    harness.run_steps(16);
    let hidden = area(&screenshot(&mut harness, "border-beam", "34-hover-hidden"));
    assert_eq!(idle, hidden);
}

/// Switch between styled lines and a rotated image, then interact through the watermark.
#[test]
fn watermark_multiline_image_and_passthrough() {
    let mut harness = gallery("watermark");
    let lines = screenshot(&mut harness, "watermark", "multiline");
    let panel = harness.get_by_label("Protected content area").rect();
    let colors = |frame: &RgbaImage| {
        let color = image::imageops::crop_imm(
            frame,
            panel.left() as u32 + 2,
            panel.top() as u32 + 2,
            panel.width() as u32 - 4,
            panel.height() as u32 - 4,
        )
        .to_image();
        color
            .pixels()
            .filter(|p| p[2] > p[0].saturating_add(15))
            .count()
    };
    let text_pixels = colors(&lines);
    assert!(text_pixels > 50);
    let image = harness.get_by_label("Image mark").rect().center();
    click(&mut harness, image);
    let patterned = screenshot(&mut harness, "watermark", "image-mark");
    assert!(colors(&patterned) > text_pixels * 4);
    let action = harness.get_by_label("Open draft").rect().center();
    click(&mut harness, action);
    harness.get_by_label("Draft opened: 1");
}

/// Replace a visible message or notice in place and dismiss only the matching key.
#[test]
fn feedback_key_replaces_and_dismisses_in_place() {
    for (slug, pending, complete) in [
        ("message", "Saving the workspace", "Workspace saved"),
        (
            "notification",
            "Refreshing the workspace",
            "Workspace refreshed",
        ),
    ] {
        let mut harness = gallery(slug);
        let point =
            |harness: &Harness<'_, Gallery>, text| harness.get_by_label(text).rect().center();
        let start = point(&harness, "Start update");
        click(&mut harness, start);
        if slug == "message" {
            harness.run_steps(14);
        }
        let before = harness.get_by_label(pending).rect();
        screenshot(&mut harness, slug, "key-pending");
        let resolve = point(&harness, "Resolve update");
        click(&mut harness, resolve);
        let updated = harness.get_by_label(complete).rect();
        assert_eq!(updated.top(), before.top());
        assert!(harness.query_by_label(pending).is_none());
        assert_eq!(harness.query_all_by_label(complete).count(), 1);
        screenshot(&mut harness, slug, "key-updated");
        let dismiss = point(&harness, "Dismiss update");
        click(&mut harness, dismiss);
        assert!(harness.query_by_label(complete).is_none());
        harness.run_steps(25);
        assert!(harness.query_by_label(complete).is_none());
    }
}

/// Open three entries and verify the configured offset and limit for both queue types.
#[test]
fn feedback_queue_limits_and_positions() {
    for (slug, default_offset) in [("message", 40.0), ("notification", 48.0)] {
        let mut harness = gallery(slug);
        let trigger = harness.get_by_label("Show queue limit").rect().center();
        click(&mut harness, trigger);
        if slug == "message" {
            harness.run_steps(14);
        }
        assert!(harness.query_by_label("Queue entry 1").is_none());
        let first = harness.get_by_label("Queue entry 2").rect();
        let second = harness.get_by_label("Queue entry 3").rect();
        assert!(
            (first.top() - default_offset - if slug == "message" { 9.0 } else { 20.0 }).abs()
                <= 1.0
        );
        assert!(second.top() > first.bottom());
        screenshot(&mut harness, slug, "queue-limit");
    }
}

/// Collapse four entries and expand the notification stack by hovering its front card.
#[test]
fn feedback_collapses_and_expands_stacks() {
    for slug in ["message", "notification"] {
        let mut harness = gallery(slug);
        let trigger = harness
            .get_by_label("Show stacked feedback")
            .rect()
            .center();
        click(&mut harness, trigger);
        if slug == "message" {
            harness.run_steps(14);
        }
        assert!(harness.query_by_label("Stack entry 1").is_none());
        let front = harness.get_by_label("Stack entry 4").rect().center();
        let collapsed = screenshot(&mut harness, slug, "stack-collapsed");
        harness.hover_at(front);
        harness.run_steps(5);
        if slug == "notification" {
            let entering = harness.get_by_label("Stack entry 1").rect();
            let during_motion = screenshot(&mut harness, slug, "stack-expanding");
            harness.run_steps(18);
            let expanded = harness.get_by_label("Stack entry 1").rect();
            assert!(expanded.top() > entering.top() + 24.0);
            let settled = screenshot(&mut harness, slug, "stack-expanded");
            assert_ne!(collapsed, during_motion);
            assert_ne!(during_motion, settled);
            harness.hover_at(egui::pos2(240.0, 530.0));
            harness.run_steps(5);
            let leaving = harness.get_by_label("Stack entry 1").rect();
            assert!(leaving.top() + 12.0 < expanded.top());
            screenshot(&mut harness, slug, "stack-collapsing");
            harness.run_steps(20);
        }
        assert!(harness.query_by_label("Stack entry 1").is_none());
        harness.get_by_label("Stack entry 4");
    }
}

/// Use the notification body, action buttons, and custom close control.
#[test]
fn notification_actions_and_events() {
    let mut harness = gallery("notification");
    let show = harness.get_by_label("Show notice actions").rect().center();
    click(&mut harness, show);
    harness.get_by_role(egui::Role::Status);
    let body = harness.get_by_label("Review ready").rect().center();
    click(&mut harness, body);
    harness.get_by_label("Notice activated");
    let action = harness.get_by_label("Open review").rect().center();
    click(&mut harness, action);
    harness.get_by_label("Review opened");
    screenshot(&mut harness, "notification", "actions");
    let later = harness.get_by_label("Later").rect().center();
    click(&mut harness, later);
    harness.get_by_label("Notice closed");
    assert!(harness.query_by_label("Open review").is_none());
    click(&mut harness, show);
    let dismiss = harness.get_by_label("Dismiss").rect().center();
    click(&mut harness, dismiss);
    assert!(harness.query_by_label("Review ready").is_none());
}

/// Exercise delayed, nested and fullscreen loading through the native gallery.
#[test]
fn spin_delay_nested_and_fullscreen() {
    let mut harness = gallery("spin");
    let delayed = harness
        .get_by_label("Start delayed loading")
        .rect()
        .center();
    click(&mut harness, delayed);
    assert!(harness.query_by_label("Delayed loading").is_none());
    harness.run_steps(25);
    harness.get_by_label("Delayed loading");
    let blocked = harness.get_by_label("Open workspace").rect().center();
    click(&mut harness, blocked);
    assert!(harness.query_by_label("Workspace opened 1").is_none());
    screenshot(&mut harness, "spin", "delay-and-nested");

    let fullscreen = harness
        .get_by_label("Start fullscreen loading")
        .rect()
        .center();
    click(&mut harness, fullscreen);
    harness.get_by_label("Syncing workspace");
    let masked = screenshot(&mut harness, "spin", "fullscreen");
    assert_eq!(masked.get_pixel(700, 500).0, [140, 140, 140, 255]);
    let finish = harness.get_by_label("Finish loading").rect().center();
    click(&mut harness, finish);
    assert!(harness.query_by_label("Project loaded").is_none());
    harness.run_steps(80);
    assert!(harness.query_by_label("Syncing workspace").is_none());
    click(&mut harness, finish);
    harness.get_by_label("Project loaded");
    let active = harness.get_by_label("Open workspace").rect().center();
    click(&mut harness, active);
    harness.get_by_label("Workspace opened 1");
}

/// Toggle the component theme and compare the realized size of each progress ring.
#[test]
fn spin_component_tokens_resize_each_indicator() {
    let mut harness = gallery("spin");
    let labels = ["Small indicator", "Medium indicator", "Large indicator"];
    let before = labels.map(|label| harness.get_by_label(label).rect());
    let toggle = harness.get_by_label("Custom Spin sizes").rect().center();
    click(&mut harness, toggle);
    harness.hover_at(egui::pos2(700.0, 570.0));
    harness.run_steps(2);
    let after = labels.map(|label| harness.get_by_label(label).rect());
    let frame = screenshot(&mut harness, "spin", "component-tokens");
    for (index, (default, customized)) in [(14, 23), (20, 38), (32, 52)].into_iter().enumerate() {
        let increase = (customized - default) as f32;
        assert_eq!(after[index].height() - before[index].height(), increase);
        let x = after[index].center().x + customized as f32 * 0.38;
        let y = after[index].top() + customized as f32 * 0.5;
        assert_eq!(frame.get_pixel(x as u32, y as u32).0, [22, 119, 255, 255]);
    }
}

/// Inherit missing sizes from the containing provider and apply a widget override above both scopes.
#[test]
fn spin_inherits_scoped_sizes_including_fullscreen() {
    use egui_antd::{SpinOptions, SpinProgress, SpinTokens, spin_fullscreen, spin_with};

    let mut harness = Harness::builder()
        .with_size([380.0, 300.0])
        .with_pixels_per_point(1.0)
        .build_ui_state(
            |ui, (bounds, fullscreen): &mut ([Rect; 4], bool)| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, egui::Color32::WHITE);
                let provider = ConfigProvider::new(Theme::LIGHT);
                let id = ui.scope_id().with("scoped spin");
                provider.show_with(
                    ui,
                    ThemeMetrics::NORMAL,
                    ComponentTokens {
                        spin: Some(SpinTokens {
                            dot_size_sm: Some(23.0),
                            dot_size: Some(38.0),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    ComponentDefaults::default(),
                    |ui| {
                        provider.show_with(
                            ui,
                            ThemeMetrics::NORMAL,
                            ComponentTokens {
                                spin: Some(SpinTokens {
                                    dot_size_lg: Some(52.0),
                                    ..Default::default()
                                }),
                                ..Default::default()
                            },
                            ComponentDefaults::default(),
                            |ui| {
                                ui.horizontal(|ui| {
                                    for (index, size) in [Size::Small, Size::Middle, Size::Large]
                                        .into_iter()
                                        .enumerate()
                                    {
                                        bounds[index] = spin_with(
                                            ui,
                                            id.with(index),
                                            SpinOptions {
                                                size,
                                                progress: SpinProgress::Fraction(1.0),
                                                tokens: SpinTokens {
                                                    dot_size_lg: Some(59.0),
                                                    ..Default::default()
                                                },
                                                ..Default::default()
                                            },
                                        )
                                        .unwrap()
                                        .rect;
                                    }
                                });
                            },
                        );
                        spin_fullscreen(
                            ui.ctx(),
                            id.with("fullscreen"),
                            SpinOptions {
                                spinning: *fullscreen,
                                description: "Scoped fullscreen",
                                progress: SpinProgress::Fraction(1.0),
                                ..Default::default()
                            },
                        );
                    },
                );
                bounds[3] = spin_with(ui, id.with("outside"), SpinOptions::default())
                    .unwrap()
                    .rect;
            },
            ([Rect::NOTHING; 4], false),
        );
    harness.run_steps(4);
    assert_eq!(
        harness.state().0.map(|rect| rect.width()),
        [23.0, 38.0, 59.0, 20.0]
    );
    harness.state_mut().1 = true;
    harness.run_steps(4);
    let fullscreen = harness.get_by_label("Scoped fullscreen").rect();
    let frame = screenshot(&mut harness, "spin", "scoped-fullscreen-size");
    let x = fullscreen.center().x + 15.0;
    let y = fullscreen.top() + 19.0;
    assert_eq!(frame.get_pixel(x as u32, y as u32).0, [255; 4]);
}

/// Verify round, butt, and square endpoints through their rendered pixels.
#[test]
fn progress_ring_line_caps_match_the_svg_geometry() {
    let mut harness = gallery("progress");
    harness.set_size(egui::vec2(740.0, 740.0));
    harness.run_steps(3);
    let frame = screenshot(&mut harness, "progress", "linecaps");
    let blue = |name| {
        let rect = harness.get_by_label(name).rect();
        let center = rect.center();
        [
            egui::pos2(center.x - 4.0, rect.top() + 7.0),
            egui::pos2(center.x - 6.0, rect.top() + 1.0),
            egui::pos2(rect.left() + 7.0, center.y - 4.0),
        ]
        .map(|pos| {
            let color = frame.get_pixel(pos.x as u32, pos.y as u32);
            color[0] < 80 && color[2] > 225
        })
    };
    assert_eq!(blue("Round cap, 75%"), [true, false, false]);
    assert_eq!(blue("Butt cap, 75%"), [false, false, false]);
    assert_eq!(blue("Square cap, 75%"), [true, true, true]);
}

/// Switch a caller-painted placeholder to real content from a pointer click.
#[test]
fn skeleton_custom_placeholder_switches_to_content() {
    use egui::Color32;
    use egui_antd::{Button, skeleton_loading_with, skeleton_node};

    let highlight = Color32::from_rgb(82, 196, 26);
    let mut harness = Harness::builder().with_size([440.0, 230.0]).build_ui_state(
        |ui, (loading, bounds, ready): &mut (bool, Rect, bool)| {
            ui.painter()
                .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
            if ui.add(Button::new("Finish workspace load")).clicked() {
                *loading = false;
            }
            *ready = skeleton_loading_with(
                ui,
                *loading,
                |ui| {
                    *bounds = skeleton_node(
                        ui,
                        SkeletonElementOptions {
                            width: Some(144.0),
                            height: Some(92.0),
                            ..Default::default()
                        },
                        |painter, rect| {
                            painter.rect_filled(
                                Rect::from_center_size(rect.center(), egui::vec2(7.0, 32.0)),
                                3,
                                highlight,
                            );
                        },
                    )
                    .rect;
                },
                |ui| {
                    egui_antd::typography(ui, egui_antd::TextKind::Body, "Workspace ready");
                    true
                },
            )
            .unwrap_or(false);
        },
        (true, Rect::NOTHING, false),
    );
    harness.run_steps(4);
    let before = screenshot(&mut harness, "skeleton", "custom-placeholder");
    let center = harness.state().1.center();
    assert_eq!(
        before.get_pixel(center.x as u32, center.y as u32).0,
        highlight.to_array()
    );
    assert!(!harness.state().2);
    harness.get_by_label("Finish workspace load").click();
    harness.run_steps(4);
    harness.get_by_label("Workspace ready");
    let after = screenshot(&mut harness, "skeleton", "custom-placeholder-loaded");
    assert_ne!(
        after.get_pixel(center.x as u32, center.y as u32).0,
        highlight.to_array()
    );
    assert!(harness.state().2);
}

/// Change Progress tokens by pointer and measure the resulting bars and ring labels.
#[test]
fn progress_component_tokens_change_panels() {
    use egui::Color32;
    use egui_antd::{
        ProgressOptions, ProgressPresentation, ProgressStatus, ProgressStyle, ProgressTokens,
        progress_with, switch,
    };

    let track = Color32::from_rgb(186, 224, 255);
    let rail = Color32::from_rgb(245, 34, 45);
    let text = Color32::from_rgb(82, 196, 26);
    let override_rail = Color32::from_rgb(250, 209, 78);
    let mut harness = Harness::builder()
        .with_size([380.0, 260.0])
        .with_pixels_per_point(1.0)
        .build_ui_state(
            |ui, (custom, bounds): &mut (bool, [Rect; 5])| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                switch(ui, "Custom Progress tokens", custom);
                let provider = ConfigProvider::new(Theme::LIGHT);
                let tokens = custom.then_some(ProgressTokens {
                    default_color: Some(track),
                    remaining_color: Some(rail),
                    line_border_radius: Some(0.0),
                    ..Default::default()
                });
                provider.show_with(
                    ui,
                    ThemeMetrics::NORMAL,
                    ComponentTokens {
                        progress: tokens,
                        ..Default::default()
                    },
                    ComponentDefaults::default(),
                    |ui| {
                        let line = ProgressOptions {
                            width: 260.0,
                            show_info: false,
                            ..Default::default()
                        };
                        let segmented = ProgressOptions {
                            stroke_width: 6.0,
                            steps: Some(4),
                            ..line
                        };
                        let rounded = ProgressOptions {
                            stroke_width: 20.0,
                            trail_color: Some(override_rail),
                            ..line
                        };
                        for (index, options) in [line, segmented, rounded].into_iter().enumerate() {
                            bounds[index] = progress_with(
                                ui,
                                0.5,
                                options,
                                ProgressPresentation {
                                    tokens: ProgressTokens {
                                        line_border_radius: (index == 2).then_some(60.0),
                                        ..Default::default()
                                    },
                                    ..Default::default()
                                },
                            )
                            .rect;
                        }
                        let ring = custom.then_some(ProgressTokens {
                            circle_text_color: Some(text),
                            circle_text_font_size: Some(32.0),
                            circle_icon_font_size: Some(15.0),
                            ..Default::default()
                        });
                        provider.show_with(
                            ui,
                            ThemeMetrics::NORMAL,
                            ComponentTokens {
                                progress: ring,
                                ..Default::default()
                            },
                            ComponentDefaults::default(),
                            |ui| {
                                ui.horizontal(|ui| {
                                    for (index, status) in
                                        [ProgressStatus::Normal, ProgressStatus::Exception]
                                            .into_iter()
                                            .enumerate()
                                    {
                                        bounds[index + 3] = progress_with(
                                            ui,
                                            0.5,
                                            ProgressOptions {
                                                style: ProgressStyle::Circle,
                                                width: 120.0,
                                                status,
                                                ..Default::default()
                                            },
                                            ProgressPresentation::default(),
                                        )
                                        .rect;
                                    }
                                });
                            },
                        );
                    },
                );
            },
            (false, [Rect::NOTHING; 5]),
        );
    harness.run_steps(3);
    let baseline = screenshot(&mut harness, "progress", "component-tokens-default");
    let toggle = harness
        .get_by_label("Custom Progress tokens")
        .rect()
        .center();
    harness.hover_at(toggle);
    harness.drag_at(toggle);
    harness.step();
    harness.drop_at(toggle);
    harness.run_steps(5);
    let themed = screenshot(&mut harness, "progress", "component-tokens");
    let (enabled, [line, steps, rounded, circle, exception]) = *harness.state();
    assert!(enabled);
    assert_eq!(
        [line.height(), steps.height(), rounded.height()],
        [8.0, 6.0, 20.0]
    );
    let sample = |frame: &RgbaImage, point: Pos2| frame.get_pixel(point.x as u32, point.y as u32).0;
    for bar in [line, steps] {
        for (fraction, color) in [(0.2, track), (0.7, rail)] {
            let x = bar.left() + bar.width() * fraction;
            assert_eq!(
                sample(&themed, egui::pos2(x, bar.center().y)),
                color.to_array()
            );
        }
    }
    let corner = line.left_top() + egui::vec2(0.5, 0.5);
    assert_eq!(sample(&themed, corner), track.to_array());
    assert_eq!(sample(&baseline, corner), Color32::WHITE.to_array());
    let overridden_corner = rounded.left_top() + egui::vec2(0.5, 0.5);
    assert_eq!(
        sample(&themed, overridden_corner),
        Color32::WHITE.to_array()
    );
    let trailing = rounded.right_center() - egui::vec2(20.0, 0.0);
    assert_eq!(sample(&themed, trailing), override_rail.to_array());
    let ring_rail = circle.left_center() + egui::vec2(4.0, 0.0);
    assert_eq!(sample(&themed, ring_rail), rail.to_array());
    let glyph_width = |frame: &RgbaImage, bounds: Rect, color: Color32| {
        let center = bounds.center();
        let x_start = center.x as u32 - 42;
        let y_start = center.y as u32 - 25;
        let target = color.to_array();
        (x_start..x_start + 84)
            .filter(|&x| {
                // Thin strokes can be antialiased across all pixels at 15 points.
                (y_start..y_start + 50).any(|y| {
                    frame
                        .get_pixel(x, y)
                        .0
                        .iter()
                        .zip(target)
                        .all(|(value, target)| value.abs_diff(target) <= 56)
                })
            })
            .count()
    };
    let base_width = glyph_width(&baseline, circle, Theme::LIGHT.text);
    let token_width = glyph_width(&themed, circle, text);
    assert!(
        token_width > base_width + 8,
        "label widths {base_width}, {token_width}"
    );
    let base_marker = glyph_width(&baseline, exception, Theme::LIGHT.error.normal);
    let token_marker = glyph_width(&themed, exception, Theme::LIGHT.error.normal);
    assert!(
        token_marker > 0 && token_marker < base_marker,
        "icon widths {base_marker}, {token_marker}"
    );
}

/// Verify the inner label and the ring segments change with real gallery actions.
#[test]
fn progress_success_segments_and_dashboard_gap() {
    let mut harness = gallery("progress");
    let advance = harness.get_by_label("Advance progress").rect().center();
    click(&mut harness, advance);
    let progress = |harness: &Harness<'_, Gallery>, width: f32, top: f32| {
        harness
            .query_all_by_role(egui::Role::ProgressIndicator)
            .map(|node| node.rect())
            .find(|rect| {
                (rect.width() - width).abs() < 1.0 && rect.top() >= top && rect.height() > 0.0
            })
            .expect("expected progress indicator")
    };
    let inner = progress(&harness, 300.0, 200.0);
    let before = screenshot(&mut harness, "progress", "segments-inner");
    let sample =
        |img: &RgbaImage, x: f32, y: f32| img.get_pixel(x.round() as u32, y.round() as u32).0;
    assert_eq!(
        sample(&before, inner.left() + 50.0, inner.center().y),
        [82, 196, 26, 255]
    );
    assert_eq!(
        sample(&before, inner.left() + 125.0, inner.center().y),
        [22, 119, 255, 255]
    );
    assert_eq!(
        sample(&before, inner.left() + 230.0, inner.center().y),
        [240, 240, 240, 255]
    );
    let steps: Vec<_> = harness
        .query_all_by_role(egui::Role::ProgressIndicator)
        .map(|node| node.rect())
        .filter(|rect| (rect.width() - 98.0).abs() < 1.0 && rect.top() > inner.bottom())
        .collect();
    assert_eq!(steps.len(), 2);
    let dashboard = steps[1];
    let y = dashboard.bottom() - 7.0;
    assert_eq!(
        sample(&before, dashboard.center().x, y),
        [255, 255, 255, 255]
    );
    let toggle = harness.get_by_label("Move dashboard gap").rect().center();
    click(&mut harness, toggle);
    let moved = screenshot(&mut harness, "progress", "dashboard-gap-top");
    let axis_covered = (3..18).any(|offset| {
        sample(&moved, dashboard.center().x + offset as f32, y) != [255, 255, 255, 255]
    });
    assert!(
        axis_covered,
        "the dashboard opens at the top after toggling"
    );
}

/// Verify both gradient directions and read the formatted micro-circle hint by hovering.
#[test]
fn progress_gradients_and_micro_circle_hint() {
    let mut harness = gallery_with_size("progress", [740.0, 780.0]);
    let nodes: Vec<_> = harness
        .query_all_by_role(egui::Role::ProgressIndicator)
        .map(|node| node.rect())
        .collect();
    let line = nodes
        .iter()
        .copied()
        .filter(|rect| rect.width() == 300.0)
        .last()
        .expect("gradient line");
    let ring = nodes
        .iter()
        .copied()
        .find(|rect| rect.width() == 96.0)
        .expect("gradient ring");
    let micro = nodes
        .iter()
        .copied()
        .find(|rect| rect.width() == 14.0)
        .expect("micro circle");
    let frame = screenshot(&mut harness, "progress", "gradients");
    let sample = |pos: Pos2| frame.get_pixel(pos.x as u32, pos.y as u32).0;
    let begin = sample(line.left_center() + egui::vec2(8.0, 0.0));
    let end = sample(line.left_center() + egui::vec2(108.0, 0.0));
    assert!(begin[2] > end[2] + 50 && begin[0] + 50 < end[0]);
    let radius = (ring.width() - 7.0) / 2.0;
    let at = |angle: f32| sample(ring.center() + egui::Vec2::angled(angle) * radius);
    let top = at(-1.4);
    let right = at(0.6);
    assert!(top[2] > right[2] + 25 && top[0] + 25 < right[0]);
    harness.hover_at(micro.center());
    harness.run_steps(35);
    harness.get_by_role_and_label(egui::Role::Label, "In progress, 45% complete");
    screenshot(&mut harness, "progress", "micro-circle-hint");
}

/// Verify standalone element measurements, rounded shape pixels and motion preferences.
#[test]
fn skeleton_elements_measure_and_respect_motion() {
    for motion in [false, true] {
        let mut harness = Harness::builder()
            .with_size([480.0, 280.0])
            .with_pixels_per_point(1.0)
            .with_theme(egui::Theme::Light)
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(
                move |ui, measured| {
                    ConfigProvider::new(Theme::LIGHT).show_with(
                        ui,
                        ThemeMetrics {
                            motion,
                            ..ThemeMetrics::NORMAL
                        },
                        ComponentTokens::current(ui),
                        ComponentDefaults::default(),
                        |ui| {
                            let options = SkeletonElementOptions {
                                active: true,
                                size: Size::Large,
                                ..Default::default()
                            };
                            let all = ui
                                .horizontal(|ui| {
                                    [
                                        skeleton_element(
                                            ui,
                                            SkeletonElement::Button(SkeletonShape::Round),
                                            options,
                                        )
                                        .rect,
                                        skeleton_element(
                                            ui,
                                            SkeletonElement::Avatar(SkeletonShape::Circle),
                                            options,
                                        )
                                        .rect,
                                        skeleton_element(ui, SkeletonElement::Input, options).rect,
                                    ]
                                })
                                .inner;
                            let available = ui.available_width();
                            let block = skeleton_element(
                                ui,
                                SkeletonElement::Input,
                                SkeletonElementOptions {
                                    block: true,
                                    ..options
                                },
                            );
                            *measured = (all, block.rect.width(), available);
                        },
                    );
                },
                ([Rect::NOTHING; 3], 0.0, 0.0),
            );
        let baseline = harness.render().expect("render Skeleton elements");
        let (elements, block, available) = *harness.state();
        assert_eq!(elements[0].size(), egui::vec2(80.0, 40.0));
        assert_eq!(elements[1].size(), egui::vec2(40.0, 40.0));
        assert_eq!(elements[2].size(), egui::vec2(200.0, 40.0));
        assert!((block - available).abs() < 0.5);
        let input = elements[2];
        let avatar = elements[1];
        let background = baseline.get_pixel(avatar.left() as u32 + 1, avatar.top() as u32 + 1);
        let outside = baseline.get_pixel(avatar.left() as u32 - 2, avatar.top() as u32 + 1);
        assert_eq!(background, outside);

        harness.run_steps(20);
        let later = harness
            .render()
            .expect("render Skeleton gradient advancement");
        let changed = (input.left() as u32 + 5..input.right() as u32 - 5)
            .filter(|x| {
                baseline.get_pixel(*x, input.center().y as u32)
                    != later.get_pixel(*x, input.center().y as u32)
            })
            .count();
        if motion {
            assert!(changed > 30, "only {changed} shimmer pixels changed");
        } else {
            assert_eq!(changed, 0);
        }
    }
}

/// Toggle size, silhouette, shimmer and loading from the visible gallery controls.
#[test]
fn skeleton_gallery_controls_and_loading_content() {
    let mut harness = gallery("skeleton");
    let initial = screenshot(&mut harness, "skeleton", "elements");
    for label in ["Large", "Circle", "Square avatar", "Full-width elements"] {
        let position = harness.get_by_label(label).rect().center();
        click(&mut harness, position);
    }
    harness.hover_at(egui::pos2(700.0, 580.0));
    harness.run_steps(2);
    let controls = screenshot(&mut harness, "skeleton", "large-and-block");
    assert_ne!(controls, initial);

    let toggle = harness.get_by_label("Animate placeholders").rect().center();
    click(&mut harness, toggle);
    harness.hover_at(egui::pos2(700.0, 580.0));
    harness.run_steps(12);
    let shimmer = screenshot(&mut harness, "skeleton", "active");
    harness.run_steps(12);
    let moved = screenshot(&mut harness, "skeleton", "active-advanced");
    assert_ne!(shimmer, moved);

    let load = harness.get_by_label("Load content").rect().center();
    assert!(harness.query_by_label("North Studio summary").is_none());
    click(&mut harness, load);
    harness.get_by_label("North Studio summary");
    click(&mut harness, load);
    assert!(harness.query_by_label("North Studio summary").is_none());
}

/// Check that Skeleton dimensions and shimmer follow the custom values drawn in the gallery.
#[test]
fn skeleton_component_tokens_change_geometry_and_shimmer() {
    let mut harness = gallery("skeleton");
    let custom = harness
        .get_by_label("Custom skeleton tokens")
        .rect()
        .center();
    click(&mut harness, custom);
    harness.hover_at(egui::pos2(700.0, 580.0));
    harness.run_steps(2);
    let frame = screenshot(&mut harness, "skeleton", "component-tokens");
    let x = 160;
    let ink = [34, 34, 34, 255];
    let runs = (100..360).fold(Vec::<(u32, u32)>::new(), |mut runs, y| {
        if frame.get_pixel(x, y).0 == ink {
            if let Some((_, end)) = runs.last_mut().filter(|(_, end)| *end == y) {
                *end += 1;
            } else {
                runs.push((y, y + 1));
            }
        }
        runs
    });
    assert_eq!(runs.len(), 3, "{runs:?}");
    assert_eq!(runs[0].1 - runs[0].0, 50);
    assert_eq!(runs[1].0 - runs[0].1, 30);
    assert_eq!(runs[1].1 - runs[1].0, 30);
    let title_left = 80;
    assert_eq!(frame.get_pixel(title_left + 1, runs[0].0 + 1).0, [255; 4]);
    let animate = harness.get_by_label("Animate placeholders").rect().center();
    click(&mut harness, animate);
    harness.hover_at(egui::pos2(700.0, 580.0));
    harness.run_steps(14);
    let shimmer = screenshot(&mut harness, "skeleton", "component-tokens-active");
    assert!((x..300).any(|x| {
        let pixel = shimmer.get_pixel(x, runs[0].0 + 20);
        pixel[0] > 34 && pixel[0] <= 68 && pixel[0] == pixel[1] && pixel[1] == pixel[2]
    }));
}

/// A local Skeleton height overrides the provider while its fill still inherits.
#[test]
fn skeleton_inherits_provider_tokens_and_restores_the_outer_scope() {
    let parent_fill = egui::Color32::from_rgb(20, 70, 120);
    let child_fill = egui::Color32::from_rgb(130, 60, 25);
    let mut harness = Harness::builder()
        .with_size([440.0, 400.0])
        .with_pixels_per_point(1.0)
        .build_ui_state(
            move |ui, bounds: &mut [Rect; 4]| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, egui::Color32::WHITE);
                let provider = ConfigProvider::new(Theme::LIGHT);
                provider.show_with(
                    ui,
                    ThemeMetrics::NORMAL,
                    ComponentTokens {
                        skeleton: Some(SkeletonTokens {
                            gradient_from_color: Some(parent_fill),
                            title_height: Some(34.0),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    ComponentDefaults::default(),
                    |ui| {
                        provider.show_with(
                            ui,
                            ThemeMetrics::NORMAL,
                            ComponentTokens {
                                skeleton: Some(SkeletonTokens {
                                    gradient_from_color: Some(child_fill),
                                    ..Default::default()
                                }),
                                ..Default::default()
                            },
                            ComponentDefaults::default(),
                            |ui| {
                                bounds[0] = skeleton_with(
                                    ui,
                                    SkeletonOptions {
                                        paragraph: false,
                                        ..Default::default()
                                    },
                                )
                                .rect;
                                bounds[1] = skeleton_with(
                                    ui,
                                    SkeletonOptions {
                                        paragraph: false,
                                        tokens: SkeletonTokens {
                                            title_height: Some(22.0),
                                            ..Default::default()
                                        },
                                        ..Default::default()
                                    },
                                )
                                .rect;
                            },
                        );
                        bounds[2] = skeleton_element(
                            ui,
                            SkeletonElement::Input,
                            SkeletonElementOptions::default(),
                        )
                        .rect;
                    },
                );
                bounds[3] = skeleton_with(
                    ui,
                    SkeletonOptions {
                        paragraph: false,
                        ..Default::default()
                    },
                )
                .rect;
            },
            [Rect::NOTHING; 4],
        );
    harness.run_steps(4);
    let [inherited, local, standalone, outside] = *harness.state();
    assert_eq!(inherited.height(), 34.0);
    assert_eq!(local.height(), 22.0);
    assert_eq!(outside.height(), 16.0);
    let frame = screenshot(&mut harness, "skeleton", "scoped-component-tokens");
    let at = |rect: Rect| {
        frame
            .get_pixel((rect.left() + 25.0) as u32, rect.center().y as u32)
            .0
    };
    assert_eq!(at(inherited), child_fill.to_array());
    assert_eq!(at(local), child_fill.to_array());
    assert_eq!(at(standalone), parent_fill.to_array());
    assert_ne!(at(outside), parent_fill.to_array());
}

/// Open a real message, then check its compact layout and finite lifetime.
#[test]
fn message_pauses_on_hover() {
    let mut harness = gallery("message");
    let trigger = harness.get_by_label("Show message").rect().center();
    click(&mut harness, trigger);
    harness.run_steps(14);
    let text = harness.get_by_label("Changes saved").rect();
    assert!((text.min.y - 17.0).abs() <= 1.0, "message body: {text:?}");
    assert!(harness.query_by_label("Dismiss").is_none());
    let visible = screenshot(&mut harness, "message", "status-icon");
    assert_icon_color(&visible, text, 24.0, 16.0, [82, 196, 26]);

    harness.hover_at(text.center());
    harness.run_steps(205);
    harness.get_by_label("Changes saved");

    harness.hover_at(egui::pos2(24.0, 180.0));
    harness.run_steps(205);
    assert!(harness.query_by_label("Changes saved").is_none());
}

/// Follow the entering message, activate its body and verify a single close event.
#[test]
fn message_entrance_exit_and_events() {
    let mut harness = gallery("message");
    let trigger = harness
        .get_by_label("Show clickable message")
        .rect()
        .center();
    click(&mut harness, trigger);
    let entering = harness.get_by_label("Click to acknowledge").rect();
    harness.run_steps(3);
    let motion = screenshot(&mut harness, "message", "entering");
    harness.run_steps(14);
    let settled = harness.get_by_label("Click to acknowledge").rect();
    assert!(entering.top() + 20.0 < settled.top());
    let stable = screenshot(&mut harness, "message", "clickable");
    let sample = |frame: &RgbaImage| {
        let x = (settled.left() - 14.0) as u32;
        let y = settled.center().y as u32;
        frame.get_pixel(x, y).0
    };
    assert_ne!(sample(&motion), sample(&stable));
    click(&mut harness, settled.center());
    harness.get_by_label("Message clicks: 1");
    let close = harness.get_by_label("Close message").rect().center();
    click(&mut harness, close);
    assert!(harness.query_by_label("Click to acknowledge").is_none());
    let leaving = screenshot(&mut harness, "message", "leaving");
    harness.run_steps(16);
    let closed = screenshot(&mut harness, "message", "closed");
    assert_ne!(leaving, closed);
    assert!(harness.query_by_label("Message closes: 1").is_none());
    let timed = harness.get_by_label("Show timed message").rect().center();
    click(&mut harness, timed);
    harness.get_by_label("Message expires in one second");
    harness.run_steps(82);
    harness.get_by_label("Message closes: 1");
    assert!(
        harness
            .query_by_label("Message expires in one second")
            .is_none()
    );
    screenshot(&mut harness, "message", "expired");
    harness.run_steps(25);
    harness.get_by_label("Message closes: 1");
}

/// Change independent Message and Notification theme tokens while both overlays are open.
#[test]
fn feedback_component_tokens_theme_bubbles_and_notices() {
    use egui::{Color32, Margin};
    use egui_antd::{
        Button, Feedback, FeedbackOptions, MessageOptions, MessageTokens, NoticePlacement,
        NotificationOptions, NotificationProgressFill, NotificationTokens, Status, switch,
    };
    use std::time::Duration;

    let message_bg = Color32::from_rgb(229, 221, 255);
    let info_bg = Color32::from_rgb(219, 238, 255);
    let warning_bg = Color32::from_rgb(255, 242, 202);
    let success_bg = Color32::from_rgb(224, 245, 223);
    let error_bg = Color32::from_rgb(255, 220, 233);
    let solid = Color32::from_rgb(147, 51, 234);
    let stops = [
        Color32::from_rgb(147, 99, 236),
        Color32::from_rgb(102, 21, 170),
    ];
    let mut harness = Harness::builder()
        .with_size([900.0, 520.0])
        .with_pixels_per_point(1.0)
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, (feedback, custom, gradient): &mut (Feedback, bool, bool)| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.horizontal(|ui| {
                    let show = ui.add(Button::new("Show themed feedback")).clicked();
                    switch(ui, "Custom feedback tokens", custom);
                    switch(ui, "Gradient countdown", gradient);
                    if show {
                        feedback.message_with(
                            ui.ctx(),
                            None,
                            Status::Success,
                            "Changes saved",
                            MessageOptions {
                                duration: None,
                                ..Default::default()
                            },
                        );
                        for (status, placement, title) in [
                            (
                                Status::Info,
                                NoticePlacement::TopLeft,
                                "Information available",
                            ),
                            (
                                Status::Warning,
                                NoticePlacement::TopRight,
                                "Check the changes",
                            ),
                            (
                                Status::Success,
                                NoticePlacement::BottomLeft,
                                "Synchronization complete",
                            ),
                            (
                                Status::Error,
                                NoticePlacement::BottomRight,
                                "Workspace unavailable",
                            ),
                        ] {
                            let progress = matches!(status, Status::Success);
                            feedback.notification_with(
                                ui.ctx(),
                                None,
                                status,
                                title,
                                "Review the workspace.",
                                NotificationOptions {
                                    placement,
                                    duration: progress.then(|| Duration::from_secs(60)),
                                    show_progress: progress,
                                    ..Default::default()
                                },
                                NotificationPresentation::default(),
                            );
                        }
                    }
                });
                let provider = ConfigProvider::new(Theme::LIGHT);
                provider.show_with(
                    ui,
                    ThemeMetrics::NORMAL,
                    ComponentTokens {
                        message: custom.then_some(MessageTokens {
                            content_bg: Some(message_bg),
                            ..Default::default()
                        }),
                        notification: custom.then_some(NotificationTokens {
                            width: Some(280.0),
                            info_bg: Some(info_bg),
                            warning_bg: Some(warning_bg),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    ComponentDefaults::default(),
                    |ui| {
                        provider.show_with(
                            ui,
                            ThemeMetrics::NORMAL,
                            ComponentTokens {
                                message: custom.then_some(MessageTokens {
                                    content_padding: Some(Margin::symmetric(22, 15)),
                                    ..Default::default()
                                }),
                                notification: custom.then_some(NotificationTokens {
                                    success_bg: Some(success_bg),
                                    error_bg: Some(error_bg),
                                    progress_bg: Some(if *gradient {
                                        NotificationProgressFill::Linear(stops)
                                    } else {
                                        NotificationProgressFill::Solid(solid)
                                    }),
                                    ..Default::default()
                                }),
                                ..Default::default()
                            },
                            ComponentDefaults::default(),
                            |ui| {
                                feedback.show(ui.ctx(), egui::Id::unique("feedback tokens fixture"))
                            },
                        );
                    },
                );
            },
            (
                Feedback::with_options(FeedbackOptions {
                    message_top: 46.0,
                    notification_top: 114.0,
                    ..Default::default()
                }),
                false,
                false,
            ),
        );
    harness.run_steps(3);
    let click = |harness: &mut Harness<'_, (Feedback, bool, bool)>, label| {
        let point = harness.get_by_label(label).rect().center();
        harness.hover_at(point);
        harness.drag_at(point);
        harness.step();
        harness.drop_at(point);
        harness.run_steps(17);
    };
    click(&mut harness, "Show themed feedback");
    let baseline = harness.get_by_label("Changes saved").rect();
    let base_notification = harness.get_by_label("Check the changes").rect();
    click(&mut harness, "Custom feedback tokens");
    let message = harness.get_by_label("Changes saved").rect();
    let sample = |image: &RgbaImage, point: Pos2| image.get_pixel(point.x as u32, point.y as u32).0;
    assert!((message.top() - baseline.top() - 6.0).abs() <= 1.0);
    let frame = screenshot(&mut harness, "message", "component-tokens");
    assert_eq!(
        sample(&frame, message.left_bottom() + egui::vec2(0.0, 5.0)),
        message_bg.to_array()
    );
    let frame = screenshot(&mut harness, "notification", "component-tokens");
    for (title, fill) in [
        ("Information available", info_bg),
        ("Check the changes", warning_bg),
        ("Synchronization complete", success_bg),
        ("Workspace unavailable", error_bg),
    ] {
        let title = harness.get_by_label(title).rect();
        assert_eq!(
            sample(&frame, title.left_top() - egui::vec2(47.0, 8.0)),
            fill.to_array()
        );
    }
    let notification = harness.get_by_label("Check the changes").rect();
    assert!((notification.left() - base_notification.left() - 104.0).abs() <= 1.0);
    let y = 495;
    let start = 39;
    let end = 278;
    assert_eq!(frame.get_pixel(start, y).0, solid.to_array());
    assert_eq!(frame.get_pixel(end, y).0, solid.to_array());
    click(&mut harness, "Gradient countdown");
    let gradient = screenshot(&mut harness, "notification", "component-tokens-gradient");
    let left = gradient.get_pixel(start, y).0;
    let right = gradient.get_pixel(end, y).0;
    assert!(
        left[0] > right[0] + 30 && left[2] > right[2] + 45,
        "{left:?} -> {right:?}"
    );
}

/// Verify the notification uses the right-edge card and dismisses from its close glyph.
#[test]
fn notification_status_and_close() {
    let mut harness = gallery("notification");
    let trigger = harness.get_by_label("Show notification").rect().center();
    click(&mut harness, trigger);
    harness.run_steps(14);
    let title = harness.get_by_label("Review requested").rect();
    let description = harness
        .get_by_label("Ada Lee shared the North Studio draft.")
        .rect();
    let close = harness.get_by_label("Dismiss").rect();
    assert!(
        (title.min.x - 392.0).abs() <= 1.0,
        "notification title: {title:?}"
    );
    assert!(
        (close.max.x - 692.0).abs() <= 1.0,
        "notification close: {close:?}"
    );
    assert_eq!(close.width(), 22.0);
    assert_eq!(description.min.x, title.min.x);
    assert!((description.min.y - title.max.y - 8.0).abs() <= 1.0);

    let visible = screenshot(&mut harness, "notification", "status-icon");
    assert_icon_color(&visible, title, 36.0, 24.0, [22, 119, 255]);
    harness.hover_at(close.center());
    harness.run_steps(280);
    harness.get_by_label("Review requested");
    click(&mut harness, close.center());
    assert!(harness.query_by_label("Review requested").is_none());
}

/// Follow corner and centered Notification transitions through real clicks and rendered pixels.
#[test]
fn notification_transitions_follow_the_placement_axis() {
    use egui_antd::{Button, Feedback, NoticePlacement, NotificationOptions, Status};

    for (placement, slug, axis) in [
        (NoticePlacement::TopLeft, "top-left", egui::vec2(-1.0, 0.0)),
        (NoticePlacement::TopRight, "top-right", egui::vec2(1.0, 0.0)),
        (NoticePlacement::Bottom, "bottom", egui::vec2(0.0, 1.0)),
    ] {
        let mut harness = Harness::builder()
            .with_size([530.0, 380.0])
            .with_pixels_per_point(1.0)
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(
                |ui, feedback: &mut Feedback| {
                    ui.painter()
                        .rect_filled(ui.ctx().content_rect(), 0, egui::Color32::WHITE);
                    if ui.add(Button::new("Show notification motion")).clicked() {
                        feedback.notification_with(
                            ui.ctx(),
                            None,
                            Status::Info,
                            "Workspace synced",
                            "New files are ready.",
                            NotificationOptions {
                                placement,
                                duration: None,
                                pause_on_hover: false,
                                ..Default::default()
                            },
                            NotificationPresentation::default(),
                        );
                    }
                    feedback.show(ui.ctx(), egui::Id::unique("notification transition"));
                },
                Feedback::default(),
            );
        harness.run_steps(3);
        let open = harness
            .get_by_label("Show notification motion")
            .rect()
            .center();
        harness.hover_at(open);
        harness.drag_at(open);
        harness.step();
        harness.drop_at(open);
        harness.run_steps(7);
        let entering = harness.get_by_label("Workspace synced").rect().center();
        screenshot(
            &mut harness,
            "notification",
            &format!("motion-{slug}-entering"),
        );
        harness.run_steps(13);
        let title = harness.get_by_label("Workspace synced").rect().center();
        assert!(
            (entering - title).dot(axis) > 15.0,
            "{placement:?}: {entering:?} -> {title:?}"
        );
        assert!((entering - title).dot(axis.rot90()).abs() < 1.0);
        let settled = screenshot(
            &mut harness,
            "notification",
            &format!("motion-{slug}-settled"),
        );
        let dismiss = harness.get_by_label("Dismiss").rect().center();
        harness.hover_at(dismiss);
        harness.drag_at(dismiss);
        harness.step();
        harness.drop_at(dismiss);
        harness.run_steps(7);
        assert!(harness.query_by_label("Workspace synced").is_none());
        let leaving = screenshot(
            &mut harness,
            "notification",
            &format!("motion-{slug}-leaving"),
        );
        let icon_center = |image: &RgbaImage| {
            let (sum, count) = image
                .enumerate_pixels()
                .filter(|(_, _, pixel)| {
                    pixel[2] > 231
                        && pixel[2].saturating_sub(pixel[0]) > 42
                        && pixel[1].saturating_sub(pixel[0]) > 17
                })
                .fold((egui::Vec2::ZERO, 0), |(sum, count), (x, y, _)| {
                    (sum + egui::vec2(x as f32, y as f32), count + 1)
                });
            (count > 20).then(|| sum / count as f32)
        };
        let settled_center = icon_center(&settled).expect("settled icon");
        let leaving_center = icon_center(&leaving).expect("leaving icon");
        assert!(
            (leaving_center - settled_center).dot(axis) > 15.0,
            "{placement:?}: {settled_center:?} -> {leaving_center:?}"
        );
        harness.run_steps(14);
        let closed = harness.render().expect("closed notification");
        assert!(icon_center(&closed).is_none());
    }
}

/// Verify timed progress at the lower edge and a separate persistent notification.
#[test]
fn notification_placement_progress_and_persistence() {
    let mut harness = gallery("notification");
    let timed = harness.get_by_label("Show sync progress").rect().center();
    let persistent = harness
        .get_by_label("Show persistent notice")
        .rect()
        .center();
    click(&mut harness, persistent);
    click(&mut harness, timed);
    harness.run_steps(14);
    let title = harness.get_by_label("Workspace is syncing").rect();
    let pinned = harness.get_by_label("Review needed").rect();
    assert!((title.left() - 84.0).abs() <= 1.0, "timed title: {title:?}");
    assert!(
        (pinned.left() - 84.0).abs() <= 1.0,
        "persistent title: {pinned:?}"
    );
    let detail = harness
        .get_by_label("New changes will appear here after the next refresh.")
        .rect();
    assert!((pinned.top() - 44.0).abs() <= 1.0, "top card: {pinned:?}");
    assert!((title.height() - 24.0).abs() <= 1.0, "title: {title:?}");
    assert!((detail.top() - title.bottom() - 8.0).abs() <= 1.0);
    assert!(
        (detail.bottom() - 566.0).abs() <= 1.0,
        "bottom card: {detail:?}"
    );

    let current = screenshot(&mut harness, "notification", "placement-progress");
    let colored_pixels = |image: &RgbaImage| {
        (32..400)
            .filter(|x| {
                let [red, green, blue, _] = image.get_pixel(*x, 585).0;
                blue > 240 && red < 128 && green < 200
            })
            .count()
    };
    let start = colored_pixels(&current);
    assert!(start > 300, "initial progress width: {start}");
    harness.run_steps(110);
    let reduced = screenshot(&mut harness, "notification", "placement-progress-countdown");
    let progressed = colored_pixels(&reduced);
    assert!(
        progressed > 100 && progressed < start - 50,
        "remaining progress width: {progressed}"
    );

    harness.hover_at(title.center());
    harness.run_steps(280);
    harness.get_by_label("Workspace is syncing");
    let paused = screenshot(&mut harness, "notification", "placement-progress-paused");
    assert!((colored_pixels(&paused) as f32 - progressed as f32).abs() < 12.0);
    harness.hover_at(egui::pos2(500.0, 250.0));
    harness.run_steps(280);
    assert!(harness.query_by_label("Workspace is syncing").is_none());
    harness.get_by_label("Review needed");
}

/// Open the destructive confirmation, verify the official warning glyph, and cancel by pointer.
#[test]
fn popconfirm_uses_warning_icon_and_compact_footer() {
    let mut harness = gallery("popconfirm");
    let trigger = harness.get_by_label("Delete draft").rect().center();
    click(&mut harness, trigger);
    let title = harness
        .get_by_label("Delete the North Studio draft?")
        .rect();
    let cancel = harness.get_by_label("Cancel").rect();
    let confirm = harness.get_by_label("Confirm").rect();
    assert_eq!(cancel.height(), 24.0);
    assert_eq!(confirm.height(), 24.0);
    assert!((confirm.max.x - title.max.x).abs() <= 2.0);

    let visible = screenshot(&mut harness, "popconfirm", "warning-compact");
    assert_icon_color(&visible, title, 22.0, 14.0, [250, 173, 20]);
    click(&mut harness, cancel.center());
    assert!(harness.query_by_label("Confirm").is_none());
    assert!(harness.query_by_label("Draft deleted").is_none());
}

/// Verify the highlight reveals and preserves the target while the mask blocks other controls.
#[test]
fn tour_highlight_and_keyboard_navigation() {
    let mut harness = gallery("tour");
    let start = harness.get_by_label("Start tour").rect().center();
    click(&mut harness, start);
    let target = harness.get_by_label("Overview").rect();
    let invite = harness.get_by_label("Invite").rect();
    let other = harness.get_by_label("Other actions").rect().center();
    let first = harness.get_by_label("Project overview").rect();
    assert!((first.min.y - target.max.y - 34.0).abs() <= 1.0);
    let visible = screenshot(&mut harness, "tour", "highlight-first");
    assert_eq!(visible.get_pixel(400, 400).0, [127, 127, 127, 255]);
    assert_eq!(
        visible.get_pixel(5, first.min.y as u32).0,
        [255, 255, 255, 255]
    );
    assert_eq!(
        visible
            .get_pixel(target.min.x as u32 - 3, target.center().y as u32)
            .0,
        [255, 255, 255, 255],
    );

    click(&mut harness, other);
    assert!(harness.query_by_label("Target activations: 1").is_none());
    click(&mut harness, target.center());
    harness.get_by_label("Target activations: 1");
    harness.get_by_label("Project overview");

    harness.key_press(egui::Key::ArrowRight);
    harness.run_steps(4);
    let second = harness.get_by_label("Invite teammates").rect();
    assert!(second.min.x > first.min.x);
    let moving = screenshot(&mut harness, "tour", "highlight-moving");
    assert_ne!(
        moving
            .get_pixel(invite.min.x as u32 - 3, invite.center().y as u32)
            .0,
        [255; 4],
    );
    harness.run_steps(20);
    let visible = screenshot(&mut harness, "tour", "highlight-second");
    let gap = visible.get_pixel(invite.min.x as u32 - 3, invite.center().y as u32);
    assert!(gap.0[..3].iter().all(|channel| *channel > 235));
    harness.key_press(egui::Key::ArrowLeft);
    harness.run_steps(4);
    harness.get_by_label("Project overview");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(4);
    harness.get_by_label("Tour closed");
}

/// Open a standard gallery component with a stable viewport and animation clock.
fn gallery(slug: &'static str) -> Harness<'static, Gallery> {
    gallery_with_size(slug, [740.0, 610.0])
}

/// Open the Gallery with enough room for the requested interaction. Example: a taller viewport exposes Back Home below Result artwork.
fn gallery_with_size(slug: &'static str, size: [f32; 2]) -> Harness<'static, Gallery> {
    let mut harness = Harness::builder()
        .with_size(size)
        .with_pixels_per_point(1.0)
        .with_theme(egui::Theme::Light)
        .with_step_dt(1.0 / 60.0)
        .build_eframe(move |context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component(slug)
        });
    harness.run_steps(3);
    harness
}

/// Dispatch a real pointer press and release over a visible control.
fn click(harness: &mut Harness<'_, Gallery>, position: Pos2) {
    harness.hover_at(position);
    harness.drag_at(position);
    harness.step();
    harness.drop_at(position);
    harness.run_steps(5);
}

/// Check the expected status color in the icon region left of the text.
fn assert_icon_color(image: &RgbaImage, title: Rect, distance: f32, size: f32, color: [u8; 3]) {
    let x = (title.min.x - distance).round() as u32;
    let y = title.min.y.round() as u32;
    let size = size as u32;
    let matching_pixels = (x..x + size)
        .flat_map(|x| (y..y + size + 4).map(move |y| image.get_pixel(x, y)))
        .filter(|pixel| pixel.0[..3] == color)
        .count();
    assert!(
        matching_pixels >= 12,
        "only {matching_pixels} status-colored pixels"
    );
}

/// Render the current interaction and publish a PNG below its component folder.
fn screenshot(harness: &mut Harness<'_, impl Sized>, component: &str, state: &str) -> RgbaImage {
    let pixels = harness.render().expect("render feedback interaction");
    if let Some(directory) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = PathBuf::from(directory).join(component);
        fs::create_dir_all(&directory).expect("create feedback screenshot directory");
        pixels
            .save(directory.join(format!("{state}.png")))
            .expect("save feedback screenshot");
    }
    pixels
}
