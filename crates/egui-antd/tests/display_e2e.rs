#![cfg(feature = "gallery")]

use egui_antd::gallery as ui;

use std::{env, fs, path::Path};

use egui::{
    Color32, Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, Role, TouchPhase, pos2, vec2,
};
use egui_antd::{
    CardOptions, ComponentDefaults, ComponentTokens, QrCode, QrCodeOptions, QrCodeStatus,
    TagOptions, TagPresentation, TextKind, card_with, checkable_tag, tag_with, typography,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use ui::Gallery;

/// Verify Ant's image lightbox controls. Example: rotating a landscape swaps the hit-region axes.
#[test]
fn image_lightbox_transforms_and_resets() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_step_dt(1.0 / 60.0)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("image")
        });
    harness.run_steps(3);
    harness.get_by_label("Open landscape preview").hover();
    harness.run_steps(20);
    capture(&mut harness, "image", "preview-cover");
    harness.get_by_label("Open landscape preview").click();
    harness.run_steps(24);

    let picture = harness.get_by_role_and_label(Role::Image, "Open landscape preview");
    let initial = picture.rect();
    assert_eq!(initial.size(), vec2(500.0, 300.0));
    assert_eq!(initial.center(), pos2(370.0, 305.0));
    let close = harness.get_by_label("Close").rect();
    let zoom = harness.get_by_label("Zoom in").rect();
    assert_eq!(close.right(), 728.0);
    assert_eq!(zoom.bottom(), 578.0);
    let before = capture(&mut harness, "image", "preview-fullscreen");

    harness.get_by_label("Flip horizontal").click();
    harness.run_steps(4);
    let mirrored = capture(&mut harness, "image", "preview-mirrored");
    assert_eq!(before.get_pixel(210, 280), mirrored.get_pixel(529, 280));
    assert_ne!(before.get_pixel(210, 280), mirrored.get_pixel(210, 280));
    harness.get_by_label("Rotate right").click();
    harness.run_steps(4);
    let rotated = harness
        .get_by_role_and_label(Role::Image, "Open landscape preview")
        .rect();
    assert_eq!(rotated.size(), vec2(300.0, 500.0));
    capture(&mut harness, "image", "preview-rotated");

    harness.hover_at(rotated.center());
    harness.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 54.0),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    harness.run_steps(4);
    let enlarged = harness
        .get_by_role_and_label(Role::Image, "Open landscape preview")
        .rect();
    assert!((enlarged.width() - 381.0).abs() < 0.1);
    let drag_start = enlarged.center();
    let drag_end = drag_start + vec2(68.0, 12.0);
    harness.hover_at(drag_start);
    harness.drag_at(drag_start);
    harness.step();
    harness.hover_at(drag_end);
    harness.step();
    harness.drop_at(drag_end);
    harness.run_steps(6);
    assert!(
        harness
            .get_by_role_and_label(Role::Image, "Open landscape preview")
            .rect()
            .center()
            .x
            > 410.0
    );
    capture(&mut harness, "image", "preview-zoomed-and-panned");

    harness.key_press(Key::Escape);
    harness.run_steps(6);
    assert!(
        harness
            .query_by_role_and_label(Role::Image, "Open landscape preview")
            .is_none()
    );
    harness.get_by_label("Open landscape preview").click();
    harness.run_steps(24);
    assert_eq!(
        harness
            .get_by_role_and_label(Role::Image, "Open landscape preview")
            .rect(),
        initial
    );
    let start = initial.center();
    harness.hover_at(start);
    for (delta, width) in [(54.0, 635.0), (-54.0, 500.0)] {
        harness.event(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, delta),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        });
        harness.run_steps(4);
        let bounds = harness
            .get_by_role_and_label(Role::Image, "Open landscape preview")
            .rect();
        assert!((bounds.width() - width).abs() < 0.1);
        if delta > 0.0 {
            capture(&mut harness, "image", "preview-wheel-54");
        }
    }
    let release = start + vec2(42.0, 16.0);
    harness.hover_at(start);
    harness.drag_at(start);
    harness.step();
    harness.hover_at(release);
    harness.run_steps(2);
    let moving = harness
        .get_by_role_and_label(Role::Image, "Open landscape preview")
        .rect();
    assert!((moving.center() - release).length() < 1.0);
    capture(&mut harness, "image", "preview-drag-small");
    harness.drop_at(release);
    harness.run_steps(5);
    assert_eq!(
        harness
            .get_by_role_and_label(Role::Image, "Open landscape preview")
            .rect(),
        initial
    );
    capture(&mut harness, "image", "preview-drag-rebound");
    harness.get_by_label("Close").click();
    harness.run_steps(6);
    assert!(
        harness
            .query_by_role_and_label(Role::Image, "Open landscape preview")
            .is_none()
    );
}

/// Verify boundary controls, arrow keys, focus restoration, and transform reset when changing images.
#[test]
fn image_preview_group_navigates_and_resets_transforms() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_step_dt(1.0 / 60.0)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("image")
        });
    harness.run_steps(3);
    harness.get_by_label("View the lake at dawn").click();
    harness.run_steps(24);
    harness.get_by_label("1 / 2");
    let image = harness
        .get_by_role_and_label(Role::Image, "View the lake at dawn")
        .rect();
    assert_eq!(image.size(), vec2(500.0, 300.0));
    assert!(
        harness
            .get_by_label("Previous image")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut harness, "image", "group-first");

    harness.key_press(Key::ArrowLeft);
    harness.run_steps(4);
    harness.get_by_label("1 / 2");
    harness.get_by_label("Rotate left").click();
    harness.run_steps(4);
    assert_eq!(
        harness
            .get_by_role_and_label(Role::Image, "View the lake at dawn")
            .rect()
            .size(),
        vec2(300.0, 500.0)
    );
    harness.get_by_label("Zoom in").click();
    harness.run_steps(4);
    assert_eq!(
        harness
            .get_by_role_and_label(Role::Image, "View the lake at dawn")
            .rect()
            .width(),
        450.0
    );

    harness.key_press(Key::ArrowRight);
    harness.run_steps(4);
    harness.get_by_label("2 / 2");
    let second = harness
        .get_by_role_and_label(Role::Image, "View the lake at dusk")
        .rect();
    assert_eq!(second, image);
    assert!(
        harness
            .get_by_label("Next image")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut harness, "image", "group-last");
    harness.key_press(Key::ArrowRight);
    harness.run_steps(4);
    harness.get_by_label("2 / 2");
    harness.get_by_label("Previous image").click();
    harness.run_steps(5);
    harness.get_by_label("1 / 2");
    harness.get_by_label("Next image").click();
    harness.run_steps(5);
    harness.get_by_label("2 / 2");

    harness.key_press(Key::Escape);
    harness.run_steps(5);
    assert!(
        harness
            .query_by_role_and_label(Role::Image, "View the lake at dusk")
            .is_none()
    );
    assert!(harness.get_by_label("View the lake at dawn").is_focused());
    harness.get_by_label("View the lake at dusk").click();
    harness.run_steps(24);
    harness.get_by_label("2 / 2");
}

/// Compare matching default and small card geometry. Example: a small header ends 38 points after its top.
#[test]
fn card_tokens_and_hover_elevation() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_step_dt(0.025)
        .with_render_cursor(false)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui(|ui| {
            let surface = ui.ctx().content_rect();
            ui.painter()
                .with_clip_rect(surface)
                .rect_filled(surface, 0, Color32::WHITE);
            ui.spacing_mut().item_spacing.y = 16.0;
            for (small, title, borderless) in [
                (false, "Default size card", false),
                (true, "Small size card", false),
                (false, "Borderless card", true),
            ] {
                card_with(
                    ui,
                    title,
                    CardOptions {
                        small,
                        width: Some(300.0),
                        hoverable: true,
                        borderless,
                        ..Default::default()
                    },
                    |ui| {
                        for line in ["First line", "Second line", "Third line"] {
                            typography(ui, TextKind::Body, line);
                        }
                    },
                );
            }
        });
    harness.run_steps(5);
    let first = harness.get_by_label("Default size card").rect();
    let small = harness.get_by_label("Small size card").rect();
    let borderless = harness.get_by_label("Borderless card").rect();
    let before = capture(&mut harness, "card", "default-and-small");
    let border = [240, 240, 240, 255];
    let left = first.left() - 1.0;
    let top = first.top() - 1.0;
    let small_top = small.top() - 1.0;
    assert_eq!(small.left(), first.left());
    assert!(
        before
            .get_pixel((left + 301.0) as u32, (borderless.top() + 30.0) as u32)
            .0[0]
            < 255,
        "the borderless card paints its resting shadow"
    );
    assert_eq!(
        before
            .get_pixel((left + 300.0 - 1.0) as u32, (top + 20.0) as u32)
            .0,
        border
    );
    assert_eq!(
        before
            .get_pixel((left + 100.0) as u32, (top + 56.0) as u32)
            .0,
        border
    );
    assert_eq!(
        before
            .get_pixel((left + 100.0) as u32, (small_top + 38.0) as u32)
            .0,
        border
    );
    harness.hover_at(pos2(left + 100.0, top + 30.0));
    harness.step();
    harness.run_steps(4);
    let midpoint = capture(&mut harness, "card", "hover-elevation-midpoint");
    harness.run_steps(4);
    let hovered = capture(&mut harness, "card", "hover-elevation");
    let shadow = |image: &image::RgbaImage| {
        image
            .get_pixel((left + 302.0) as u32, (top + 68.0) as u32)
            .0[0]
    };
    let border = |image: &image::RgbaImage| {
        image
            .get_pixel((left + 299.0) as u32, (top + 20.0) as u32)
            .0[0]
    };
    assert!(shadow(&hovered) < shadow(&midpoint) && shadow(&midpoint) < shadow(&before));
    assert!(border(&before) < border(&midpoint) && border(&midpoint) < border(&hovered));
    harness.hover_at(pos2(left + 350.0, top + 30.0));
    harness.step();
    harness.run_steps(8);
    let restored = harness.render().expect("render resting card");
    assert_eq!(shadow(&restored), shadow(&before));
    assert_eq!(border(&restored), border(&before));
}

/// Check that the default encoding raises correction and keeps the original module size.
#[test]
fn qr_code_boosts_correction_without_growing_the_matrix() {
    use egui::Rect;
    use egui_antd::QrCodeCorrection;
    let code = QrCode::new(b"Test").expect("encode with automatic correction");
    let medium = QrCode::with_error_correction(b"Test", QrCodeCorrection::M).expect("encode M");
    let high = QrCode::with_error_correction(b"Test", QrCodeCorrection::H).expect("encode H");
    assert_eq!(code.error_correction(), QrCodeCorrection::H);
    assert_eq!(medium.error_correction(), QrCodeCorrection::M);

    let mut harness = Harness::builder()
        .with_size([520.0, 180.0])
        .with_pixels_per_point(1.0)
        .build_ui_state(
            move |ui, bounds: &mut [Rect; 3]| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.horizontal(|ui| {
                    for (rect, code) in bounds.iter_mut().zip([&code, &medium, &high]) {
                        *rect = code
                            .show_with(
                                ui,
                                147.0,
                                QrCodeOptions {
                                    bordered: false,
                                    ..Default::default()
                                },
                                None,
                                None,
                            )
                            .rect;
                    }
                });
            },
            [Rect::NOTHING; 3],
        );
    harness.run_steps(4);
    let [auto_rect, medium_rect, high_rect] = *harness.state();
    let frame = capture(&mut harness, "qr-code", "boost-correction");
    let sample = |rect: Rect, x, y| {
        frame
            .get_pixel(rect.left() as u32 + x, rect.top() as u32 + y)
            .0
    };
    // The outer finder patterns are fixed while the data modules between them change.
    for x in (0..49).chain(98..147) {
        assert_eq!(sample(auto_rect, x, 3), sample(medium_rect, x, 3));
    }
    let mut differs = false;
    for y in 0..147 {
        for x in 0..147 {
            assert_eq!(sample(auto_rect, x, y), sample(high_rect, x, y));
            differs |= sample(auto_rect, x, y) != sample(medium_rect, x, y);
        }
    }
    assert!(differs);
}

/// Center customized QRCode status content and refresh through the caller's action.
#[test]
fn qr_code_custom_status_is_centered_and_can_refresh() {
    let code = QrCode::new(b"https://ant.design").expect("encode the site URL");
    let mut harness = Harness::builder()
        .with_size([520.0, 220.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            move |ui, status: &mut QrCodeStatus| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                let response = code.show_with(
                    ui,
                    160.0,
                    QrCodeOptions {
                        status: *status,
                        ..Default::default()
                    },
                    None,
                    Some(&mut |ui, state| {
                        assert_eq!(state, QrCodeStatus::Expired);
                        typography(ui, TextKind::Body, "Link expired");
                        ui.add(
                            egui_antd::Button::primary("Refresh link")
                                .variant(egui_antd::ButtonVariant::Link),
                        )
                        .clicked()
                    }),
                );
                if response.changed() {
                    *status = QrCodeStatus::Active;
                }
            },
            QrCodeStatus::Expired,
        );
    harness.run_steps(4);
    let code = harness.get_by_role_and_label(Role::Image, "QR code").rect();
    let title = harness.get_by_label("Link expired").rect();
    let refresh = harness.get_by_label("Refresh link").rect();
    assert!(code.contains_rect(title.union(refresh)));
    assert!((title.center().x - code.center().x).abs() <= 1.0);
    assert!((title.union(refresh).center().y - code.center().y).abs() <= 1.0);
    capture(&mut harness, "qr-code", "custom-status");
    harness.get_by_label("Refresh link").click();
    harness.run_steps(3);
    assert_eq!(*harness.state(), QrCodeStatus::Active);
    assert!(harness.query_by_label("Link expired").is_none());
}

/// Exercise the default QRCode status overlay and Refresh action.
#[test]
fn qr_code_status_and_refresh() {
    let code = QrCode::new(b"https://ant.design").expect("encode the site URL");
    let mut status = QrCodeStatus::Expired;
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui(move |ui| {
            let window = ui.ctx().content_rect();
            ui.painter()
                .with_clip_rect(window)
                .rect_filled(window, 0, Color32::WHITE);
            let shown = code.show_with(
                ui,
                160.0,
                QrCodeOptions {
                    status,
                    refresh: true,
                    ..Default::default()
                },
                None,
                None,
            );
            if shown.changed() {
                status = QrCodeStatus::Active;
            }
        });
    harness.run_steps(5);
    let rect = harness.get_by_role_and_label(Role::Image, "QR code").rect();
    assert_eq!(rect.size(), vec2(160.0, 160.0));
    assert!(
        harness
            .get_by_label("QR code expired")
            .rect()
            .intersects(rect)
    );
    let expired = capture(&mut harness, "qr-code", "expired");
    harness.get_by_label("Refresh").click();
    harness.run_steps(5);
    assert!(harness.query_by_label("QR code expired").is_none());
    assert!(harness.query_by_label("Refresh").is_none());
    let active = capture(&mut harness, "qr-code", "active-after-refresh");
    let finder = pos2(rect.left() + 16.0, rect.top() + 16.0);
    assert_eq!(
        active.get_pixel(finder.x as u32, finder.y as u32).0,
        [31, 31, 31, 255]
    );
    assert_ne!(
        active.get_pixel(finder.x as u32, finder.y as u32),
        expired.get_pixel(finder.x as u32, finder.y as u32)
    );
}

/// Verify a custom count node. Example: a 16-point clock honors the anchor offset and shows its tooltip.
#[test]
fn badge_custom_count_uses_anchor_geometry_and_tooltip() {
    let mut harness = Harness::builder()
        .with_size([740.0, 650.0])
        .with_theme(egui::Theme::Light)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("badge")
        });
    harness.run_steps(5);
    let anchor = harness
        .get_by_role_and_label(Role::Button, "Scheduled deployment")
        .rect();
    let clock = harness
        .get_by_role_and_label(Role::Image, "Scheduled")
        .rect();
    assert_eq!(clock.size(), vec2(16.0, 16.0));
    assert_eq!(clock.center(), anchor.right_top() + vec2(-6.0, 3.0));
    let image = capture(&mut harness, "badge", "custom-count");
    assert!(
        image::imageops::crop_imm(&image, clock.left() as u32, clock.top() as u32, 16, 16)
            .to_image()
            .pixels()
            .any(|pixel| pixel.0 == [245, 34, 45, 255])
    );
    harness.hover_at(clock.center() - vec2(0.0, 3.0));
    harness.run_steps(40);
    harness.get_by_label("Deploys at 09:30");
    capture(&mut harness, "badge", "custom-count-tooltip");
}

/// Compare Badge motion frames. Example: increasing 28 to 29 rolls only the units column.
#[test]
fn badge_count_rolls_and_hides_through_intermediate_frames() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_step_dt(1.0 / 120.0)
        .with_theme(egui::Theme::Light)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("badge")
        });
    harness.run_steps(5);
    let count = harness.get_by_label("28").rect();
    let start = capture(&mut harness, "badge", "count-before-roll");
    harness.get_by_label("Add unread").click();
    harness.run_steps(6);
    let rolling = capture(&mut harness, "badge", "count-mid-roll");
    harness.run_steps(40);
    let stop = capture(&mut harness, "badge", "count-after-roll");
    let crop = |image: &image::RgbaImage| {
        image::imageops::crop_imm(
            image,
            count.left() as u32,
            count.top() as u32,
            count.width() as u32,
            count.height() as u32,
        )
        .to_image()
    };
    assert_ne!(crop(&start), crop(&rolling));
    assert_ne!(crop(&rolling), crop(&stop));
    harness.get_by_label("29");
    harness.get_by_label("Hide activity count").click();
    harness.run_steps(6);
    assert!(harness.query_by_label("29").is_none());
    let leaving = capture(&mut harness, "badge", "count-leaving");
    harness.run_steps(40);
    let hidden = capture(&mut harness, "badge", "count-hidden");
    assert_ne!(crop(&leaving), crop(&hidden));
    harness.get_by_label("Show activity count").click();
    harness.run_steps(6);
    let entering = capture(&mut harness, "badge", "count-entering");
    harness.run_steps(40);
    let visible = capture(&mut harness, "badge", "count-visible-again");
    assert_ne!(crop(&entering), crop(&visible));
    harness.get_by_label("29");
}

/// Sample preset pixels in both themes. Example: Blue uses #1677ff in light mode.
#[test]
fn tag_and_badge_presets_follow_light_and_dark_tokens() {
    for (dark, theme, expected) in [
        (
            false,
            egui::Theme::Light,
            [
                [230, 244, 255, 255],
                [145, 202, 255, 255],
                [22, 119, 255, 255],
                [235, 47, 150, 255],
            ],
        ),
        (
            true,
            egui::Theme::Dark,
            [
                [17, 26, 44, 255],
                [21, 50, 91, 255],
                [22, 104, 220, 255],
                [203, 43, 131, 255],
            ],
        ),
    ] {
        let palette = if dark {
            egui_antd::Theme::DARK
        } else {
            egui_antd::Theme::LIGHT
        };
        let provider = egui_antd::ConfigProvider::new(palette);
        let mut tag_gallery = Gallery::for_component("tag");
        let mut tag = Harness::builder()
            .with_size([740.0, 610.0])
            .with_theme(theme)
            .with_context_setup(ui::configure_gallery_fonts)
            .build_ui(move |ui| {
                provider.show(ui, |ui| tag_gallery.show(ui));
            });
        tag.run_steps(4);
        let boxes: Vec<_> = tag
            .get_all_by_label("blue")
            .map(|node| node.rect())
            .collect();
        assert_eq!(boxes.len(), 3);
        let name = if dark {
            "presets-dark"
        } else {
            "presets-light"
        };
        let pixels = capture(&mut tag, "tag", name);
        let sample = |rect: egui::Rect, inset: f32| {
            pixels
                .get_pixel((rect.left() - inset) as u32, rect.center().y as u32)
                .0
        };
        assert_eq!(sample(boxes[0], 4.0), expected[0]);
        assert_eq!(sample(boxes[0], 8.0), expected[1]);
        assert_eq!(sample(boxes[1], 4.0), expected[0]);
        assert_eq!(sample(boxes[2], 4.0), expected[2]);
        let magenta = tag.get_all_by_label("magenta").nth(2).unwrap().rect();
        let pink = tag.get_all_by_label("pink").nth(2).unwrap().rect();
        assert_eq!(sample(magenta, 4.0), expected[3]);
        assert_eq!(sample(pink, 4.0), expected[3]);

        let mut badge_gallery = Gallery::for_component("badge");
        let mut badge = Harness::builder()
            .with_size([740.0, 610.0])
            .with_theme(theme)
            .with_context_setup(ui::configure_gallery_fonts)
            .build_ui(move |ui| {
                provider.show(ui, |ui| badge_gallery.show(ui));
            });
        badge.run_steps(4);
        let blue = badge.get_by_label("blue").rect();
        let pixels = capture(&mut badge, "badge", name);
        assert!(
            (blue.left() as u32 - 25..blue.left() as u32)
                .any(|x| pixels.get_pixel(x, blue.center().y as u32).0 == expected[2])
        );
    }
}

/// Verify controlled selections. Example: pressing Space on the selected single option clears it.
#[test]
fn checkable_tag_group_toggles_single_multiple_and_disabled() {
    use egui::accesskit::Toggled;

    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("tag")
        });
    harness.run_steps(5);
    let movies: Vec<_> = harness.get_all_by_label("Movies").collect();
    let books: Vec<_> = harness.get_all_by_label("Books").collect();
    assert_eq!(movies.len(), 2);
    assert_eq!(books[0].rect().left() - movies[0].rect().right(), 8.0);
    assert_eq!(books[0].accesskit_node().toggled(), Some(Toggled::True));
    assert_eq!(movies[1].accesskit_node().toggled(), Some(Toggled::True));
    let initial = capture(&mut harness, "tag", "checkable-groups");
    let books_bounds = harness.get_all_by_label("Books").next().unwrap().rect();
    assert_eq!(
        initial
            .get_pixel(
                (books_bounds.left() + 4.0) as u32,
                books_bounds.center().y as u32
            )
            .0,
        [22, 119, 255, 255]
    );

    harness.get_all_by_label("Movies").next().unwrap().click();
    harness.run_steps(4);
    assert_eq!(
        harness
            .get_all_by_label("Books")
            .next()
            .unwrap()
            .accesskit_node()
            .toggled(),
        Some(Toggled::False)
    );
    assert_eq!(
        harness
            .get_all_by_label("Movies")
            .next()
            .unwrap()
            .accesskit_node()
            .toggled(),
        Some(Toggled::True)
    );
    harness.key_press(Key::Space);
    harness.run_steps(4);
    assert_eq!(
        harness
            .get_all_by_label("Movies")
            .next()
            .unwrap()
            .accesskit_node()
            .toggled(),
        Some(Toggled::False)
    );

    harness.get_all_by_label("Sports").nth(1).unwrap().click();
    harness.run_steps(4);
    harness.get_all_by_label("Music").nth(1).unwrap().click();
    harness.run_steps(4);
    for (label, checked) in [
        ("Movies", Toggled::True),
        ("Sports", Toggled::True),
        ("Music", Toggled::False),
    ] {
        assert_eq!(
            harness
                .get_all_by_label(label)
                .nth(1)
                .unwrap()
                .accesskit_node()
                .toggled(),
            Some(checked)
        );
    }
    capture(&mut harness, "tag", "checkable-groups-changed");
    harness.get_by_label("Disable groups").click();
    harness.run_steps(4);
    let sports = harness.get_all_by_label("Sports").nth(1).unwrap();
    assert!(sports.accesskit_node().is_disabled());
    let point = sports.rect().center();
    harness.hover_at(point);
    harness.drag_at(point);
    harness.step();
    harness.drop_at(point);
    harness.run_steps(4);
    assert_eq!(
        harness
            .get_all_by_label("Sports")
            .nth(1)
            .unwrap()
            .accesskit_node()
            .toggled(),
        Some(Toggled::True)
    );
    capture(&mut harness, "tag", "checkable-groups-disabled");
}

/// Exercise the Tag close affordance and the checked hover transition on an Ant palette.
#[test]
fn tag_close_and_checked_hover() {
    let mut checked = false;
    let mut open = true;
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui(move |ui| {
            let window = ui.ctx().content_rect();
            ui.painter()
                .with_clip_rect(window)
                .rect_filled(window, 0, Color32::WHITE);
            ui.horizontal(|ui| {
                if open
                    && tag_with(
                        ui,
                        "Draft",
                        TagOptions {
                            close_label: Some("Remove Draft"),
                            ..Default::default()
                        },
                        TagPresentation::default(),
                    )
                {
                    open = false;
                }
                tag_with(
                    ui,
                    "Archive",
                    TagOptions {
                        close_label: Some("Remove Archive"),
                        disabled: true,
                        ..Default::default()
                    },
                    TagPresentation::default(),
                );
                checkable_tag(ui, "Design", &mut checked);
            });
        });
    harness.run_steps(5);
    let close = harness
        .get_by_role_and_label(Role::Button, "Remove Draft")
        .rect();
    assert_eq!(close.height(), 22.0);
    capture(&mut harness, "tag", "disabled-and-closable");
    harness.get_by_label("Design").click();
    harness.run_steps(5);
    let check = harness
        .get_by_role_and_label(Role::CheckBox, "Design")
        .rect();
    let hovered = capture(&mut harness, "tag", "checked-hover");
    let sample = pos2(check.left() + 4.0, check.center().y);
    assert_eq!(
        hovered.get_pixel(sample.x as u32, sample.y as u32).0,
        [64, 150, 255, 255]
    );
    harness.get_by_label("Remove Draft").click();
    harness.run_steps(5);
    assert!(harness.query_by_label("Remove Draft").is_none());
    let archive = harness.get_by_label("Remove Archive").rect().center();
    harness.hover_at(archive);
    harness.drag_at(archive);
    harness.drop_at(archive);
    harness.run_steps(5);
    assert!(harness.query_by_label("Remove Archive").is_some());
}

/// Resize the Avatar gallery across its group breakpoints and check the picture and text fallback.
#[test]
fn avatar_group_responds_to_viewport_and_opens_overflow() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_step_dt(1.0 / 60.0)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("avatar")
        });
    harness.run_steps(5);
    let square = harness
        .get_by_role_and_label(Role::Image, "Mountain lake photo")
        .rect();
    let fallback = harness.get_by_role_and_label(Role::Image, "ABC").rect();
    assert_eq!(square.size(), vec2(32.0, 32.0));
    assert_eq!(fallback.size(), vec2(32.0, 32.0));
    let closed = capture(&mut harness, "avatar", "group-compact");
    let square_center = square.center();
    assert_ne!(
        closed
            .get_pixel(square_center.x as u32, square_center.y as u32)
            .0,
        [191, 191, 191, 255]
    );
    let fallback_sample = fallback.center() + vec2(0.0, -11.0);
    assert_eq!(
        closed
            .get_pixel(fallback_sample.x as u32, fallback_sample.y as u32)
            .0,
        [191, 191, 191, 255]
    );
    assert_eq!(
        harness
            .get_by_role_and_label(Role::Image, "K")
            .rect()
            .width(),
        32.0
    );
    assert!(harness.query_by_label("L").is_none());
    harness.get_by_label("+3").click();
    harness.run_steps(16);
    harness.get_by_role_and_label(Role::Image, "L");
    harness.get_by_role_and_label(Role::Image, "M");
    capture(&mut harness, "avatar", "group-overflow");
    harness.key_press(Key::Escape);
    harness.run_steps(10);
    assert!(harness.query_by_label("L").is_none());
    harness.set_size(vec2(840.0, 610.0)).run_steps(10);
    assert_eq!(
        harness
            .get_by_role_and_label(Role::Image, "K")
            .rect()
            .width(),
        40.0
    );
    harness.get_by_role_and_label(Role::Image, "L");
    harness.get_by_label("+1");
    assert!(harness.query_by_label("+3").is_none());
    capture(&mut harness, "avatar", "group-wide");
}

/// Compare responsive Descriptions columns, filled spans, and vertical label geometry.
#[test]
fn descriptions_span_and_density() {
    let mut harness = Harness::builder()
        .with_size([840.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_step_dt(1.0 / 60.0)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("descriptions")
        });
    harness.run_steps(5);
    let middle = harness.get_by_label("Visibility").rect();
    let summary = harness
        .get_by_label("Design assets and review notes")
        .rect();
    assert_eq!(middle.height(), 46.0);
    assert_eq!(
        harness.get_by_label("Workspace only").rect().right(),
        harness.get_by_label("Review status").rect().left()
    );
    assert!(summary.width() > 600.0);
    let wide = capture(&mut harness, "descriptions", "bordered-and-vertical");
    let label_fill = middle.left_top() + vec2(5.0, 6.0);
    assert_eq!(
        wide.get_pixel(label_fill.x as u32, label_fill.y as u32).0,
        [250, 250, 250, 255]
    );
    harness.set_size(vec2(740.0, 610.0)).run_steps(8);
    let compact = harness.get_by_label("Workspace only").rect();
    assert_eq!(
        compact.right(),
        harness
            .get_by_label("Design assets and review notes")
            .rect()
            .right()
    );
    assert!(harness.get_by_label("Review status").rect().top() > compact.top());
    capture(&mut harness, "descriptions", "two-column");
    harness.set_size(vec2(1040.0, 610.0)).run_steps(8);
    let title = harness.get_by_label("Project details").rect();
    let edit = harness.get_by_label("Edit project details").rect();
    let visibility = harness.get_by_label("Workspace only").rect();
    assert_eq!(title.center().y, edit.center().y);
    assert_eq!(edit.right(), 1016.0);
    assert!(harness.get_by_label("Review status").rect().top() > visibility.top());
    assert_eq!(
        harness
            .get_by_label("Design assets and review notes")
            .rect()
            .right(),
        visibility.right()
    );
    harness.get_by_label("Edit project details").click();
    harness.run_steps(4);
    harness.get_by_label("Editing project details");
    capture(&mut harness, "descriptions", "responsive-span-and-extra");
}

/// Follow Ant's column widths and keep a text input focused when its spanning cell changes rows.
#[test]
fn descriptions_intrinsic_columns_and_editing() {
    use egui_antd::{
        Button, DescriptionItem, DescriptionNode, DescriptionSpan, DescriptionsOptions, Input,
        Size, descriptions_with,
    };

    const LONG_VALUE: &str = "A very long description with several words and complete sentences to verify wrapping behavior.";
    const LONG_TOKEN: &str =
        "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    const COLUMNS: &[(f32, usize)] = &[(768.0, 3)];
    const SPAN: DescriptionSpan<'static> = DescriptionSpan::Responsive(&[(768.0, 2)]);

    let mut draft = String::new();
    let mut saved = String::new();
    let mut harness = Harness::builder()
        .with_size([840.0, 1550.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(|ctx| {
            ui::configure_gallery_fonts(ctx);
            ctx.all_styles_mut(|style| style.visuals.panel_fill = Color32::WHITE);
        })
        .build_ui(move |ui| {
            let ctx = ui.ctx();
            ctx.layer_painter(egui::LayerId::background()).rect_filled(
                ctx.content_rect(),
                0.0,
                Color32::WHITE,
            );
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.set_max_width(if ui.ctx().content_rect().width() >= 1000.0 {
                540.0
            } else {
                430.0
            });
            for (variant, bordered, vertical) in [
                ("bordered", true, false),
                ("plain", false, false),
                ("vertical", false, true),
            ] {
                descriptions_with(
                    ui,
                    egui::Id::unique(variant),
                    &[
                        DescriptionItem::new("Project name", "Ant Design"),
                        DescriptionItem {
                            span: SPAN,
                            ..DescriptionItem::new("Summary", LONG_VALUE)
                        },
                        DescriptionItem::new("ID", "A1"),
                        DescriptionItem::new("Reference", LONG_TOKEN),
                        DescriptionItem {
                            span: DescriptionSpan::Fill,
                            ..DescriptionItem::new("Status", "Ready")
                        },
                    ],
                    DescriptionsOptions {
                        columns: 2,
                        responsive_columns: COLUMNS,
                        bordered,
                        vertical,
                        size: Size::Small,
                        ..Default::default()
                    },
                    &mut [],
                );
                ui.add_space(12.0);
            }
            descriptions_with(
                ui,
                egui::Id::unique("single"),
                &[DescriptionItem::new("Name", "Ant Design")],
                DescriptionsOptions {
                    bordered: true,
                    size: Size::Small,
                    ..Default::default()
                },
                &mut [],
            );
            ui.add_space(12.0);
            descriptions_with(
                ui,
                egui::Id::unique("labels"),
                &[
                    DescriptionItem::new("Extremelylonglabel", LONG_VALUE),
                    DescriptionItem::new("Owner", "Devin"),
                ],
                DescriptionsOptions {
                    columns: 2,
                    colon: false,
                    size: Size::Small,
                    ..Default::default()
                },
                &mut [],
            );
            ui.add_space(12.0);
            ui.set_max_width(520.0);

            let mut save_clicked = false;
            let mut edit_note = |ui: &mut egui::Ui| {
                ui.add(
                    Input::new(&mut draft)
                        .placeholder("Project note")
                        .width(122.0),
                );
            };
            let mut save_note = |ui: &mut egui::Ui| {
                save_clicked = ui.add(Button::new("Save")).clicked();
            };
            descriptions_with(
                ui,
                egui::Id::unique("interactive"),
                &[
                    DescriptionItem::new("Project name", "Ant Design"),
                    DescriptionItem::new("Category", "Design"),
                    DescriptionItem {
                        span: SPAN,
                        ..DescriptionItem::new("Note", "")
                    },
                    DescriptionItem::new("Action", ""),
                    DescriptionItem {
                        span: DescriptionSpan::Fill,
                        ..DescriptionItem::new(
                            "Saved note",
                            if saved.is_empty() { "None" } else { &saved },
                        )
                    },
                ],
                DescriptionsOptions {
                    columns: 2,
                    responsive_columns: COLUMNS,
                    bordered: true,
                    size: Size::Small,
                    ..Default::default()
                },
                &mut [
                    DescriptionNode {
                        item: 2,
                        label: false,
                        size: vec2(122.0, 32.0),
                        render: &mut edit_note,
                    },
                    DescriptionNode {
                        item: 3,
                        label: false,
                        size: vec2(63.0, 32.0),
                        render: &mut save_note,
                    },
                ],
            );
            if save_clicked {
                saved.clone_from(&draft);
            }
        });
    harness.run_steps(5);

    for (viewport, expected) in [
        (740.0, [85.81, 54.72, 98.47, 189.0, 173.19]),
        (840.0, [80.31, 46.22, 98.47, 85.59, 173.19]),
        (1040.0, [85.27, 53.88, 98.47, 179.06, 217.70]),
    ] {
        harness.set_size(vec2(viewport, 1550.0)).run_steps(5);
        let first_rect = |label| {
            harness
                .query_all_by_label(label)
                .map(|node| node.rect())
                .min_by(|a, b| a.top().total_cmp(&b.top()))
                .expect("descriptions cell")
        };
        let actual = [
            "Project name",
            "Ant Design",
            "Reference",
            LONG_TOKEN,
            "Name",
        ]
        .map(|label| first_rect(label).width());
        for (width, reference) in actual.into_iter().zip(expected) {
            assert!(
                (width - reference).abs() < 3.0,
                "{viewport}: {actual:?} vs {expected:?}"
            );
        }
        if viewport == 740.0 {
            harness.get_by_role(Role::TextInput).click();
            harness.run_steps(3);
            harness.event(Event::Text("Ready to ".to_owned()));
            harness.run_steps(3);
            assert!(harness.get_by_role(Role::TextInput).is_focused());
        }
        if viewport == 840.0 {
            assert!(harness.get_by_role(Role::TextInput).is_focused());
            harness.event(Event::Text("review".to_owned()));
            harness.run_steps(3);
            harness.key_press(Key::Tab);
            harness.run_steps(3);
            assert!(harness.get_by_label("Save").is_focused());
            harness.key_press(Key::Enter);
            harness.run_steps(3);
            harness.get_by_label("Ready to review");
        }
        capture(
            &mut harness,
            "descriptions",
            &format!("intrinsic-{viewport}"),
        );
    }
}

/// Verify Statistic formatting, affix positions, and hiding the loading value.
#[test]
fn statistic_formats_and_aligns_affixes() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui(|ui| {
            use egui_antd::{StatisticOptions, statistic_with};

            let window = ui.ctx().content_rect();
            ui.painter()
                .with_clip_rect(window)
                .rect_filled(window, 0, Color32::WHITE);
            statistic_with(
                ui,
                "Account balance",
                "-112893.459",
                StatisticOptions {
                    prefix: "$",
                    suffix: "USD",
                    precision: Some(2),
                    value_color: Some(Color32::from_rgb(63, 134, 0)),
                    ..Default::default()
                },
            );
            statistic_with(
                ui,
                "Pending amount",
                "12345",
                StatisticOptions {
                    loading: true,
                    ..Default::default()
                },
            );
            statistic_with(
                ui,
                "Custom separators",
                "1234.5",
                StatisticOptions {
                    precision: Some(2),
                    group_separator: ".",
                    decimal_separator: ",",
                    ..Default::default()
                },
            );
        });
    harness.run_steps(6);
    let prefix = harness.get_by_label("$").rect();
    let value = harness.get_by_label("-112,893.45").rect();
    let suffix = harness.get_by_label("USD").rect();
    let title = harness.get_by_label("Account balance").rect();
    assert_eq!(value.left() - prefix.right(), 4.0);
    assert_eq!(suffix.left() - value.right(), 4.0);
    assert_eq!(value.top() - title.bottom(), 4.0);
    assert_eq!(value.height(), 38.0);
    assert!(harness.query_by_label("12,345").is_none());
    harness.get_by_label("1.234,50");
    capture(&mut harness, "statistic", "balance-and-loading");
}

/// Drive the Empty footer and verify that the official illustration reaches the renderer.
#[test]
fn empty_artwork_and_action() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("empty")
        });
    harness.run_steps(5);
    let description = harness
        .get_by_label("No projects match your filters")
        .rect();
    let create = harness.get_by_label("Create project").rect();
    assert_eq!(create.top() - description.bottom(), 16.0);
    let resting = capture(&mut harness, "empty", "default-and-simple");
    assert!(resting.get_pixel(370, (description.top() - 33.0) as u32).0[0] < 248);
    harness.get_by_label("Create project").click();
    harness.run_steps(5);
    harness.get_by_label("Project created");
    capture(&mut harness, "empty", "footer-activated");
}

/// Validate Listy's programmatic and pointer scrolling against 10,000 real virtual rows.
#[test]
fn listy_scrolls_to_a_virtual_row_and_tracks_hover() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("listy")
        });
    harness.run_steps(5);
    assert!(harness.query_by_label("Activity 05001").is_none());
    harness.get_by_label("Show entry 5001").click();
    harness.run_steps(5);
    let target = harness.get_by_label("Activity 05001").rect();
    assert!(harness.query_by_label("Activity 00001").is_none());
    assert!(target.top() < 200.0);
    harness.hover_at(target.center());
    harness.run_steps(5);
    let image = capture(&mut harness, "listy", "jump-and-hover");
    assert_eq!(
        image.get_pixel(500, target.center().y as u32).0,
        [240, 240, 240, 255]
    );
    let thumb = pos2(712.0, target.top() + 122.0);
    assert!(image.get_pixel(thumb.x as u32, thumb.y as u32).0[0] < 250);
    harness.hover_at(thumb);
    harness.drag_at(thumb);
    harness.step();
    let end = thumb + vec2(0.0, 100.0);
    harness.hover_at(end);
    harness.run_steps(3);
    harness.drop_at(end);
    harness.run_steps(5);
    assert!(harness.query_by_label("Activity 05001").is_none());
    let rows: Vec<_> = harness
        .query_all_by_label_contains("Activity ")
        .filter_map(|node| {
            node.accesskit_node()
                .value()
                .and_then(|label| label.strip_prefix("Activity ")?.parse::<usize>().ok())
        })
        .collect();
    assert!(
        rows.iter().any(|&index| index > 8_000),
        "visible rows: {rows:?}"
    );
    capture(&mut harness, "listy", "dragged-scrollbar");
}

/// Scroll grouped contacts. Example: B pins at the same position as A after crossing the group boundary.
#[test]
fn listy_grouping_pins_visible_heading() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("listy")
        });
    harness.run_steps(4);
    harness.get_by_label("Show grouped contacts").click();
    harness.run_steps(4);
    let top = harness.get_by_role_and_label(Role::Label, "A").rect().top();
    harness.get_by_label("Aaron Baker");
    assert!(harness.query_by_label("Julia Turner").is_none());
    harness.hover_at(pos2(420.0, top + 70.0));
    harness.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, -60.0),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    harness.run_steps(25);
    assert_eq!(
        harness.get_by_role_and_label(Role::Label, "A").rect().top(),
        top
    );
    assert!(harness.query_by_label("Aaron Baker").is_none());
    harness.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, -105.0),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    harness.run_steps(25);
    let heading = harness.get_by_role_and_label(Role::Label, "B").rect();
    assert_eq!(heading.top(), top);
    assert!(harness.query_by_role_and_label(Role::Label, "A").is_none());
    let image = capture(&mut harness, "listy", "grouped-sticky-heading");
    assert_eq!(
        image.get_pixel(500, heading.center().y as u32).0,
        [250, 250, 250, 255]
    );
}

/// Switch independent controlled Card tabs. Example: selecting Tab 2 leaves App selected in the second Card.
#[test]
fn card_tabs_switch_panels_and_keep_extras() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("card")
        });
    harness.run_steps(4);
    harness.get_by_label("Show Card Tabs").click();
    harness.run_steps(5);
    let title = harness
        .get_by_role_and_label(Role::Label, "Card title")
        .rect();
    let tab = harness.get_by_role_and_label(Role::Tab, "Tab 1").rect();
    let panel = harness.get_by_label("First tab content").rect();
    assert!(title.bottom() <= tab.top() + 1.0, "{title:?} {tab:?}");
    assert_eq!(panel.top() - tab.bottom(), 24.0);
    harness.get_by_role_and_label(Role::Tab, "Tab 2").click();
    harness.run_steps(4);
    harness.get_by_label("Second tab content");
    harness.get_by_label("Application content");
    assert!(harness.query_by_label("First tab content").is_none());
    harness.get_by_role_and_label(Role::Tab, "Project").click();
    harness.run_steps(4);
    harness.get_by_label("Project content");
    harness.get_by_label("More").click();
    harness.run_steps(4);
    harness.get_by_label("More selected");
    capture(&mut harness, "card", "controlled-tabs");
}

/// Verify Meta geometry and Grid hover. Example: cell two keeps its border while cell one elevates.
#[test]
fn card_meta_and_grid_match_geometry_and_hover() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_step_dt(0.025)
        .with_render_cursor(false)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("card")
        });
    harness.run_steps(4);
    harness.get_by_label("Show Meta and Grid").click();
    harness.run_steps(5);
    let avatar = harness.get_by_role_and_label(Role::Image, "AL").rect();
    let title = harness.get_by_label("Card title").rect();
    let description = harness.get_by_label("This is the description").rect();
    assert_eq!(title.left() - avatar.right(), 16.0);
    assert_eq!(description.top() - title.bottom(), 8.0);
    let first = harness.get_by_label("Content 1").rect();
    let second = harness.get_by_label("Content 2").rect();
    let fifth = harness.get_by_label("Content 5").rect();
    assert_eq!(first.top(), second.top());
    assert!((fifth.center().x - first.center().x).abs() < 0.1);
    assert_eq!(fifth.top() - first.top(), 70.0);
    let plain = capture(&mut harness, "card", "meta-and-grid");
    let border_x = ((first.center().x + second.center().x) * 0.5) as u32;
    let border_y = first.center().y as u32;
    harness.hover_at(second.center());
    harness.run_steps(5);
    let flat = capture(&mut harness, "card", "grid-flat-cell");
    assert_eq!(
        flat.get_pixel(border_x + 2, border_y),
        plain.get_pixel(border_x + 2, border_y)
    );
    harness.hover_at(first.center());
    harness.step();
    harness.run_steps(4);
    let midpoint = capture(&mut harness, "card", "grid-elevation-midpoint");
    harness.run_steps(4);
    let raised = capture(&mut harness, "card", "grid-hovered-cell");
    let shadow = |image: &image::RgbaImage| image.get_pixel(border_x + 2, border_y).0[0];
    assert!(shadow(&raised) < shadow(&midpoint) && shadow(&midpoint) < shadow(&plain));
    harness.hover_at(second.center());
    harness.step();
    harness.run_steps(8);
    let restored = harness.render().expect("render resting grid");
    assert_eq!(shadow(&restored), shadow(&plain));
}

/// Exercise Card cover loading, right-side extra, and the independent action rail.
#[test]
fn card_cover_loading_and_actions() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("card")
        });
    harness.run_steps(5);
    let cover = harness
        .get_by_role_and_label(Role::Image, "Lake at dawn")
        .rect();
    assert_eq!(cover.size(), vec2(298.0, 120.0));
    let edit = harness.get_by_label("Edit project").rect();
    let settings = harness.get_by_label("Project settings").rect();
    assert_eq!(edit.width(), settings.width());
    assert_eq!(edit.width(), 149.0);
    capture(&mut harness, "card", "cover-and-actions");
    let top = harness.get_by_label("Show card loading").rect();
    harness.get_by_label("Show card loading").click();
    harness.run_steps(5);
    assert!(harness.query_by_label("Workspace description").is_none());
    harness.get_by_label("Edit project");
    capture(&mut harness, "card", "cover-loading");
    harness.get_by_label("Show card content").click();
    harness.run_steps(5);
    harness.get_by_label("Workspace description");
    assert_eq!(
        harness.get_by_label("Show card loading").rect().top(),
        top.top()
    );
    harness.get_by_label("More").click();
    harness.run_steps(5);
    let _ = harness.get_by_label("More selected");
    harness.get_by_label("Edit project").click();
    harness.run_steps(5);
    let _ = harness.get_by_label("Edit selected");
}

/// The QR icon excavates only a center block and keeps the finder patterns intact.
#[test]
fn qr_code_center_mark_keeps_finder_patterns() {
    use egui_antd::{IconStyle, OfficialIcon, QrCodeCorrection, QrCodeIcon};

    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_ui(|ui| {
            let window = ui.ctx().content_rect();
            ui.painter()
                .with_clip_rect(window)
                .rect_filled(window, 0, Color32::WHITE);
            let code = QrCode::with_error_correction(b"https://ant.design/", QrCodeCorrection::H)
                .expect("encode project URL");
            let icon = OfficialIcon::find("ant-design", IconStyle::Outlined).expect("Ant icon");
            code.show_with(
                ui,
                160.0,
                QrCodeOptions::default(),
                Some(QrCodeIcon {
                    icon,
                    size: 40.0,
                    color: Some(Color32::from_rgb(22, 119, 255)),
                }),
                None,
            );
        });
    harness.run_steps(5);
    let bounds = harness.get_by_role_and_label(Role::Image, "QR code").rect();
    let snapshot = capture(&mut harness, "qr-code", "centered-ant-icon");
    let left = bounds.left() as u32;
    let top = bounds.top() as u32;
    assert_eq!(snapshot.get_pixel(left + 16, top + 16).0, [31, 31, 31, 255]);
    assert!(snapshot.enumerate_pixels().any(|(x, y, pixel)| {
        (left + 60..left + 100).contains(&x)
            && (top + 60..top + 100).contains(&y)
            && pixel.0 == [22, 119, 255, 255]
    }));
}

/// Check Timeline's two content columns. Example: reversing retains placement overrides.
#[test]
fn timeline_modes_and_per_item_placement() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("timeline")
        });
    harness.run_steps(4);
    let left = |harness: &Harness<'_, Gallery>, label: &str| {
        harness.get_by_label(label).rect().center().x < 370.0
    };
    let sides = |harness: &Harness<'_, Gallery>| {
        [
            "Create a services site",
            "Solve initial network problems",
            "Technical testing",
            "Network problems being solved",
        ]
        .map(|label| left(harness, label))
    };
    assert_eq!(sides(&harness), [false, false, true, false]);
    assert!(left(&harness, "2015-09-01"));
    assert!(!left(&harness, "2015-09-03"));
    capture(&mut harness, "timeline", "placement-start");
    harness.get_by_label("End").click();
    harness.run_steps(4);
    assert_eq!(sides(&harness), [true, true, true, false]);
    capture(&mut harness, "timeline", "placement-end");
    harness.get_by_label("Alternate").click();
    harness.run_steps(4);
    assert_eq!(sides(&harness), [false, true, true, false]);
    let first = harness.get_by_label("Create a services site").rect();
    let second = harness
        .get_by_label("Solve initial network problems")
        .rect();
    assert!(first.top() < second.top());
    let screenshot = capture(&mut harness, "timeline", "placement-alternate");
    let first_rail_start = (first.top() + 17.0) as u32;
    assert_eq!(
        screenshot
            .get_pixel(370, (first.center().y + second.center().y) as u32 / 2)
            .0,
        [240, 240, 240, 255]
    );
    assert_eq!(
        screenshot.get_pixel(370, first_rail_start).0,
        [240, 240, 240, 255]
    );
    assert_eq!(
        screenshot.get_pixel(370, (second.top() + 5.0) as u32).0,
        [240, 240, 240, 255]
    );
    harness.get_by_label("Reverse order").click();
    harness.run_steps(4);
    assert_eq!(sides(&harness), [false, true, true, false]);
    assert!(
        harness.get_by_label("Create a services site").rect().top()
            > harness
                .get_by_label("Solve initial network problems")
                .rect()
                .top()
    );
    harness.get_by_label("Reverse order").click();
    harness.get_by_label("Start").click();
    harness.run_steps(4);
    harness.get_by_label("Show title span").click();
    harness.run_steps(4);
    let first = harness.get_by_label("Create a services site").rect();
    assert_eq!(first.left(), 144.0);
    for label in ["2015-09-01", "2015-09-03"] {
        let width = harness.ctx.fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(
                    label.to_owned(),
                    egui_antd::ThemeMetrics::NORMAL.font(egui_antd::Size::Middle),
                    Color32::BLACK,
                )
                .size()
                .x
        });
        // Some platform font metrics place the dates on either side of this 80-point boundary.
        let expected = if width > 80.0 { 44.0 } else { 22.0 };
        assert_eq!(
            harness.get_by_label(label).rect().height(),
            expected,
            "{label}"
        );
    }
    assert_eq!(
        harness
            .get_by_label("Solve initial network problems")
            .rect()
            .top()
            - first.top(),
        44.0
    );
    capture(&mut harness, "timeline", "title-span-100");
    harness.get_by_label("Use percentage span").click();
    harness.run_steps(4);
    assert_eq!(
        harness.get_by_label("Create a services site").rect().left(),
        217.0
    );
    harness.get_by_label("Use point span").click();
    harness.run_steps(4);
    harness.get_by_label("End").click();
    harness.run_steps(4);
    assert_eq!(harness.get_by_label("2015-09-01").rect().left(), 217.0);
    capture(&mut harness, "timeline", "title-span-end");
    harness.get_by_label("Alternate").click();
    harness.run_steps(4);
    assert_eq!(
        harness.get_by_label("Create a services site").rect().left(),
        390.0
    );
    harness.get_by_label("Use percentage span").click();
    harness.run_steps(4);
    harness.get_by_label("End").click();
    harness.run_steps(4);
    harness.set_size(vec2(370.0, 740.0)).run_steps(8);
    assert_eq!(
        harness.get_by_label("Synchronizing").rect().top()
            - harness.get_by_label("Draft").rect().top(),
        48.0
    );
    let first_title = harness.get_by_label("2015-09-01").rect();
    let second_title = harness.get_by_label("2015-09-02").rect();
    assert_eq!(first_title.height(), 44.0);
    assert_eq!(second_title.top() - first_title.top(), 64.0);
    capture(&mut harness, "timeline", "title-span-narrow");
}

/// Verify the title column uses the same text wrapping for either item placement.
/// Example: 05:10 fits in 80 points, while an explicit two-word title wraps.
#[test]
fn timeline_wraps_at_fixed_title_span() {
    use egui_antd::{
        TimelineItem, TimelineOptions, TimelinePlacement, TimelineTitleSpan, timeline_with,
    };

    let mut harness = Harness::builder()
        .with_size([740.0, 300.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui(|ui| {
            ui.painter()
                .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
            timeline_with(
                ui,
                &[
                    TimelineItem {
                        title: "05:10",
                        content: "Site created",
                        ..Default::default()
                    },
                    TimelineItem {
                        title: "Planned outage",
                        content: "Planned downtime",
                        placement: Some(TimelinePlacement::End),
                        ..Default::default()
                    },
                ],
                TimelineOptions {
                    title_span: Some(TimelineTitleSpan::Points(100.0)),
                    ..Default::default()
                },
            );
        });
    harness.run_steps(4);
    let short = harness.get_by_label("05:10").rect();
    let long = harness.get_by_label("Planned outage").rect();
    assert_eq!(short.height(), 22.0);
    assert_eq!(long.height(), 44.0);
    assert!(short.width() <= 80.0 && long.width() <= 80.0);
    assert!(short.right() < harness.get_by_label("Site created").rect().left());
    assert!(long.left() > harness.get_by_label("Planned downtime").rect().right());
    capture(&mut harness, "timeline", "title-span-wrap");
}

/// Compare the official pending example at two animation phases and reverse its visible order.
#[test]
fn timeline_loading_marker_rotates_and_preserves_custom_icon() {
    use egui_antd::{
        Button, ConfigProvider, IconStyle, OfficialIcon, Theme, ThemeMetrics, TimelineItem,
        TimelineOptions, timeline_with,
    };

    let mut harness = Harness::builder()
        .with_size([740.0, 395.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(|ctx| {
            ui::configure_gallery_fonts(ctx);
            ctx.all_styles_mut(|style| style.visuals.panel_fill = Color32::WHITE);
        })
        .build_ui_state(
            |ui, (reverse, motion)| {
                let ctx = ui.ctx();
                ctx.layer_painter(egui::LayerId::background()).rect_filled(
                    ctx.content_rect(),
                    0,
                    Color32::WHITE,
                );
                ui.spacing_mut().item_spacing.y = 0.0;
                ConfigProvider::new(Theme::LIGHT).show_with(
                    ui,
                    ThemeMetrics {
                        motion: *motion,
                        ..ThemeMetrics::NORMAL
                    },
                    ComponentTokens::current(ui),
                    ComponentDefaults::default(),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        timeline_with(
                            ui,
                            &[
                                TimelineItem {
                                    content: "Create a services site 2015-09-01",
                                    ..Default::default()
                                },
                                TimelineItem {
                                    content: "Solve initial network problems 2015-09-01",
                                    ..Default::default()
                                },
                                TimelineItem {
                                    content: "Technical testing 2015-09-01",
                                    ..Default::default()
                                },
                                TimelineItem {
                                    content: "Recording...",
                                    loading: true,
                                    ..Default::default()
                                },
                            ],
                            TimelineOptions {
                                reverse: *reverse,
                                ..Default::default()
                            },
                        );
                        if ui.add(Button::primary("Toggle Reverse")).clicked() {
                            *reverse = !*reverse;
                        }
                        ui.add_space(12.0);
                        timeline_with(
                            ui,
                            &[
                                TimelineItem {
                                    content: "Ready",
                                    ..Default::default()
                                },
                                TimelineItem {
                                    content: "Custom pending",
                                    loading: true,
                                    icon: OfficialIcon::find("close", IconStyle::Outlined),
                                    color: Some(Color32::from_rgb(245, 34, 45)),
                                    ..Default::default()
                                },
                                TimelineItem {
                                    content: "Loading",
                                    loading: true,
                                    color: Some(Color32::from_rgb(82, 196, 26)),
                                    ..Default::default()
                                },
                                TimelineItem {
                                    content: "Complete",
                                    ..Default::default()
                                },
                            ],
                            TimelineOptions {
                                horizontal: true,
                                filled: true,
                                ..Default::default()
                            },
                        );
                    },
                );
            },
            (false, true),
        );
    harness.input_mut().time = Some(4.0);
    harness.step();
    let first = capture(&mut harness, "timeline", "loading-start");
    harness.input_mut().time = Some(4.25);
    harness.step();
    let quarter = capture(&mut harness, "timeline", "loading-quarter-turn");
    let blue_arc = |image: &image::RgbaImage, lower: bool| {
        let range = if lower { 164..171 } else { 157..164 };
        range
            .flat_map(|y| (11..21).map(move |x| image.get_pixel(x, y).0))
            .filter(|&[r, g, b, _]| b.saturating_sub(r) > 40 && b.saturating_sub(g) > 15)
            .count()
    };
    assert!(blue_arc(&first, false) > blue_arc(&first, true));
    assert!(blue_arc(&quarter, true) > blue_arc(&quarter, false));
    let custom = harness.get_by_label("Custom pending").rect();
    let icon_top = (custom.top() - 20.0) as u32;
    let icon = image::imageops::crop_imm(&first, 273, icon_top, 15, 18).to_image();
    assert!(
        icon.pixels()
            .any(|&image::Rgba([r, g, b, _])| r > 210 && g < 110 && b < 110)
    );
    assert_eq!(
        icon,
        image::imageops::crop_imm(&quarter, 273, icon_top, 15, 18).to_image()
    );
    assert!(icon.pixels().any(|pixel| pixel.0 == [22, 119, 255, 255]));

    harness.state_mut().1 = false;
    harness.input_mut().time = Some(5.25);
    harness.step();
    let still = harness.render().expect("render disabled Timeline motion");
    assert_eq!(
        image::imageops::crop_imm(&still, 6, 157, 15, 14).to_image(),
        image::imageops::crop_imm(&first, 6, 157, 15, 14).to_image(),
    );
    harness.get_by_label("Toggle Reverse").click();
    harness.run_steps(3);
    let recording = harness.get_by_label("Recording...").rect();
    let created = harness
        .get_by_label("Create a services site 2015-09-01")
        .rect();
    assert!(recording.top() < created.top());
    capture(&mut harness, "timeline", "loading-reversed");
}

/// Verify that Ribbon sits on its card and Timeline markers form distinct rails.
#[test]
fn ribbon_and_timeline_render() {
    for slug in ["badge", "timeline", "list"] {
        let mut harness = Harness::builder()
            .with_size([740.0, 610.0])
            .with_theme(egui::Theme::Light)
            .build_eframe(move |context| {
                ui::configure_gallery_fonts(&context.egui_ctx);
                Gallery::for_component(slug)
            });
        harness.run_steps(5);
        match slug {
            "badge" => {
                let bounds = harness.get_by_label("New").rect();
                let title = harness.get_by_label("Project updates").rect();
                assert_eq!(bounds.height(), 22.0);
                assert_eq!(bounds.right() - title.left(), 257.0);
                capture(&mut harness, slug, "ribbon");
            }
            "timeline" => {
                let draft = harness.get_by_label("Draft").rect();
                let pending = harness.get_by_label("Synchronizing").rect();
                assert_eq!(draft.top(), pending.top());
                assert!(draft.right() < pending.left());
                capture(&mut harness, slug, "vertical-and-horizontal");
            }
            _ => {
                let header = harness.get_by_label("Projects").rect();
                let footer = harness.get_by_label("4 projects").rect();
                assert_eq!(header.left(), footer.left());
                assert!(footer.top() > header.bottom());
                capture(&mut harness, slug, "bordered-with-header");
            }
        }
    }
}

/// Exercise List pagination and responsive grid. Example: page two opens Open Workshop.
#[test]
fn list_paginates_actions_and_responsive_grid() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("list")
        });
    harness.run_steps(5);
    let first = harness.get_by_label("Cedar House").rect();
    let action = harness
        .get_all_by_label("Open project")
        .next()
        .unwrap()
        .rect();
    let pager = harness.get_by_label("Next page").rect();
    assert!(action.left() > first.right());
    assert_eq!(pager.right(), 691.0);
    assert!(harness.get_by_label("Previous page").rect().right() < pager.left());
    capture(&mut harness, "list", "metadata-and-pagination");

    harness.get_by_label("Next page").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Cedar House").is_none());
    harness.get_by_label("Open Workshop");
    harness
        .get_all_by_label("Open project")
        .next()
        .unwrap()
        .click();
    harness.run_steps(3);
    harness.get_by_label("Opened Open Workshop");
    capture(&mut harness, "list", "page-two-action");

    harness.get_by_label("Show grid").click();
    harness.run_steps(3);
    let workshop = harness.get_by_label("Open Workshop").rect();
    let garden = harness.get_by_label("Garden District").rect();
    assert_eq!(workshop.top(), garden.top());
    assert!(workshop.right() < garden.left());
    capture(&mut harness, "list", "responsive-grid");

    harness.set_size(vec2(460.0, 610.0));
    harness.run_steps(3);
    let workshop = harness.get_by_label("Open Workshop").rect();
    let garden = harness.get_by_label("Garden District").rect();
    assert_eq!(workshop.left(), garden.left());
    assert!(workshop.bottom() < garden.top());
    capture(&mut harness, "list", "responsive-grid-narrow");
}

/// Verify List custom nodes. Example: loading blocks the Cedar House link.
#[test]
fn list_loads_masks_items_and_restores_from_empty() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("list")
        });
    harness.run_steps(4);
    harness.get_by_label("Show vertical").click();
    harness.run_steps(4);
    let title = harness
        .get_by_role_and_label(Role::Button, "Cedar House")
        .rect();
    let preview = harness.get_by_label("Project preview").rect();
    assert!(preview.left() > title.right());
    capture(&mut harness, "list", "vertical-custom-meta");
    harness
        .get_by_role_and_label(Role::Button, "Cedar House")
        .click();
    harness.run_steps(3);
    harness.get_by_label("Opened Cedar House");
    harness.set_size(vec2(460.0, 610.0));
    harness.run_steps(4);
    let title = harness
        .get_by_role_and_label(Role::Button, "Cedar House")
        .rect();
    let preview = harness.get_by_label("Project preview").rect();
    assert!(preview.bottom() < title.top());
    capture(&mut harness, "list", "vertical-custom-meta-narrow");

    harness.set_size(vec2(740.0, 610.0));
    harness.run_steps(4);
    harness.get_by_label("Load projects").click();
    harness.run_steps(5);
    harness.get_all_by_label("Loading projects").next().unwrap();
    assert!(
        harness
            .get_by_role_and_label(Role::Button, "Cedar House")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut harness, "list", "loading-projects");
    harness.get_by_label("Clear results").click();
    harness.run_steps(4);
    assert!(harness.query_by_label("No matching projects").is_none());
    assert!(harness.query_by_label("Cedar House").is_none());
    harness.get_by_label("Finish loading").click();
    harness.run_steps(4);
    assert!(harness.query_by_label("Loading projects").is_none());
    harness.get_by_label("No matching projects");
    capture(&mut harness, "list", "custom-empty");
    harness.get_by_label("Reset project filters").click();
    harness.run_steps(4);
    harness.get_by_label("Cedar House");
    assert!(harness.query_by_label("No matching projects").is_none());
}

/// Verify the custom values, affixes, and loading branch. Example: the displayed 1,128 has a leading icon.
#[test]
fn statistic_renders_custom_values_and_affixes() {
    let mut harness = Harness::builder()
        .with_size([740.0, 680.0])
        .with_theme(egui::Theme::Light)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("statistic")
        });
    harness.run_steps(4);
    let like = harness.get_by_role_and_label(Role::Image, "Likes").rect();
    let feedback = harness.get_by_label("1,128").rect();
    let unmerged = harness.get_by_label("93").rect();
    let total = harness.get_by_label("/ 100").rect();
    assert_eq!(like.width(), 24.0);
    assert_eq!(feedback.top(), unmerged.top());
    assert_eq!(feedback.left() - like.right(), 4.0);
    assert!(total.left() > unmerged.right());
    capture(&mut harness, "statistic", "custom-nodes");
}

/// Exercise a real countdown and restart. Example: the third second shows 00.000 s.
#[test]
fn statistic_timer_completes_once_and_restarts() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_step_dt(0.25)
        .with_theme(egui::Theme::Light)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("statistic")
        });
    harness.run_steps(3);
    harness.get_by_label("03.000 s");
    harness.get_by_label("Elapsed time");
    harness.get_by_label("Start countdown").click();
    harness.run_steps(4);
    assert!(harness.query_by_label("03.000 s").is_none());
    assert!(harness.query_by_label("Countdown completed (1)").is_none());
    capture(&mut harness, "statistic", "timer-running");
    harness.run_steps(18);
    harness.get_by_label("00.000 s");
    harness.get_by_label("Countdown completed (1)");
    capture(&mut harness, "statistic", "timer-completed");

    harness.get_by_label("Start countdown").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Countdown completed (1)").is_none());
    harness.run_steps(18);
    harness.get_by_label("Countdown completed (1)");
    assert!(harness.query_by_label("Countdown completed (2)").is_none());
}

/// Drive an interactive Descriptions value and inspect the native URL action emitted by a linked Tag.
#[test]
fn badge_tag_and_descriptions_custom_content() {
    use egui_antd::{
        BadgeContent, BadgeOptions, Button, DescriptionItem, DescriptionNode, DescriptionsOptions,
        IconStyle, OfficialIcon, TagPresentation, TagVariant, badge_on, descriptions_with,
        tag_with,
    };

    let mut pressed = false;
    let mut show_tag = true;
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui(move |ui| {
            let anchor = ui.add(Button::new("Deployments"));
            badge_on(
                ui,
                &anchor,
                BadgeContent::Text("NEW"),
                BadgeOptions::default(),
            );
            ui.add_space(12.0);
            if show_tag
                && tag_with(
                    ui,
                    "Ant Design",
                    TagOptions {
                        variant: TagVariant::Solid,
                        close_label: Some("Remove Ant Design"),
                        ..Default::default()
                    },
                    TagPresentation {
                        color: Some(Color32::from_rgb(9, 88, 217)),
                        icon: OfficialIcon::find("link", IconStyle::Outlined),
                        href: Some("https://ant.design/"),
                        new_tab: true,
                        ..Default::default()
                    },
                )
            {
                show_tag = false;
            }
            let mut render = |ui: &mut egui::Ui| {
                if ui.add(Button::new("Inspect access")).clicked() {
                    pressed = true;
                }
            };
            descriptions_with(
                ui,
                egui::Id::unique("descriptions-node-e2e"),
                &[DescriptionItem::new("Permissions", "Replacing this value")],
                DescriptionsOptions {
                    columns: 1,
                    bordered: true,
                    ..Default::default()
                },
                &mut [DescriptionNode {
                    item: 0,
                    label: false,
                    size: vec2(120.0, 32.0),
                    render: &mut render,
                }],
            );
            if pressed {
                typography(ui, TextKind::Body, "Access inspected");
            }
        });
    harness.run_steps(5);
    assert_eq!(harness.get_by_label("NEW").rect().height(), 20.0);
    assert!(harness.query_by_label("Replacing this value").is_none());
    harness.get_by_label("Inspect access").click();
    harness.run_steps(2);
    harness.get_by_label("Access inspected");
    capture(&mut harness, "descriptions", "interactive-cell");

    harness
        .get_by_role_and_label(Role::Link, "Ant Design")
        .click();
    harness.step();
    assert!(harness.output().platform_output.commands.iter().any(|command| {
        matches!(command, egui::OutputCommand::OpenUrl(url) if url.new_tab && url.url == "https://ant.design/")
    }));
    harness.get_by_label("Remove Ant Design").click();
    harness.step();
    assert!(
        !harness
            .output()
            .platform_output
            .commands
            .iter()
            .any(|command| matches!(command, egui::OutputCommand::OpenUrl(_)))
    );
    harness.run_steps(2);
    assert!(
        harness
            .query_by_role_and_label(Role::Link, "Ant Design")
            .is_none()
    );
}

/// Verify arbitrary Skeleton.Node content. Example: the gradient moves behind a static chart glyph.
#[test]
fn skeleton_node_paints_custom_content_and_shimmers() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_step_dt(1.0 / 60.0)
        .with_theme(egui::Theme::Light)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("skeleton")
        });
    harness.run_steps(5);
    let node = harness.get_by_label("Chart placeholder").rect();
    assert_eq!(node.size(), vec2(96.0, 96.0));
    let static_image = capture(&mut harness, "skeleton", "custom-node");
    let sample = node.center() + vec2(-20.0, 5.0);
    assert_eq!(
        static_image.get_pixel(sample.x as u32, sample.y as u32).0,
        [191, 191, 191, 255]
    );
    harness.get_by_label("Animate placeholders").click();
    harness.run_steps(26);
    let active = capture(&mut harness, "skeleton", "custom-node-active");
    let backdrop = node.min + vec2(28.0, 14.0);
    assert_ne!(
        active.get_pixel(backdrop.x as u32, backdrop.y as u32),
        static_image.get_pixel(backdrop.x as u32, backdrop.y as u32)
    );
    assert_eq!(
        active.get_pixel(sample.x as u32, sample.y as u32),
        static_image.get_pixel(sample.x as u32, sample.y as u32)
    );
}

/// Save the current renderer output. Example: "preview-cover" becomes an image gallery PNG.
fn capture<State>(harness: &mut Harness<'_, State>, slug: &str, name: &str) -> image::RgbaImage {
    let image = harness.render().expect("display screenshot");
    if let Some(path) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = Path::new(&path).join(slug);
        fs::create_dir_all(&directory).expect("create display screenshot directory");
        image
            .save(directory.join(format!("{name}.png")))
            .expect("save display screenshot");
    }
    image
}
