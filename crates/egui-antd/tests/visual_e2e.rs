#![cfg(feature = "gallery")]

use egui_antd::gallery as ui;

use std::{env, fs, path::PathBuf};

use egui::{Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, Role, TouchPhase, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use ui::Gallery;

/// Drive stateful display samples and verify their reached states before saving images.
#[test]
fn visual_controls() {
    for (slug, trigger, expected, capture) in [
        (
            "affix",
            "Pinned action",
            "Pinned activations: 1",
            "activated",
        ),
        ("alert", "Dismiss alert", "Warning dismissed", "dismissed"),
        ("alert", "Retry sync", "Retry requested", "banner"),
        ("badge", "Add unread", "9", "incremented"),
        (
            "border-beam",
            "Toggle animation",
            "Animation running",
            "animated",
        ),
        ("flex", "Change direction", "Column layout", "column"),
        (
            "float-button",
            "Quick action",
            "Quick activations: 1",
            "activated",
        ),
        ("progress", "Advance progress", "Progress: 60%", "advanced"),
        ("result", "Done", "Publication acknowledged", "acknowledged"),
        ("skeleton", "Load content", "North Studio summary", "loaded"),
        ("spin", "Finish loading", "Project loaded", "loaded"),
        ("tag", "Remove Draft", "Draft tag removed", "removed"),
        ("tag", "Design", "Design filter enabled", "checked"),
        ("watermark", "Open draft", "Draft opened: 1", "activated"),
    ] {
        let mut harness = gallery(slug);
        click(&mut harness, trigger);
        if trigger == "Dismiss alert" {
            assert!(harness.query_by_label("Dismiss alert").is_none());
            assert!(harness.query_by_label("Warning dismissed").is_none());
            let collapsing = screenshot(&mut harness, slug, "closing");
            harness.run_steps(20);
            let settled = screenshot(&mut harness, slug, capture);
            assert_ne!(collapsing.get_pixel(35, 300), settled.get_pixel(35, 300));
        }
        harness.get_by_label(expected);
        screenshot(&mut harness, slug, capture);
    }
}

/// Verify guarded dismiss policies, drawer edges, configurable popups, and ring color states.
#[test]
fn configurable_visual_states() {
    let mut modal = gallery("modal");
    click(&mut modal, "Open guarded modal");
    modal.run_steps(20);
    modal.get_by_label("Review protected changes");
    modal.key_press(Key::Escape);
    modal.run_steps(2);
    modal.get_by_label("Review protected changes");
    let backdrop = egui::pos2(20.0, 555.0);
    modal.hover_at(backdrop);
    modal.drag_at(backdrop);
    modal.drop_at(backdrop);
    modal.run_steps(4);
    modal.get_by_label("Review protected changes");
    screenshot(&mut modal, "modal", "guarded");
    click(&mut modal, "Apply change");
    modal.get_by_label("Change applied");

    let mut drawer = gallery("drawer");
    click(&mut drawer, "Open bottom drawer");
    let entering = drawer.get_by_label("Bottom inspector").rect();
    drawer.run_steps(20);
    let title = drawer.get_by_label("Bottom inspector").rect();
    assert!(
        title.center().y > 350.0,
        "drawer title should anchor near the bottom"
    );
    assert!(
        entering.top() > title.top() + 2.0,
        "drawer should move upward from the bottom edge"
    );
    let open_frame = screenshot(&mut drawer, "drawer", "bottom");
    drawer.get_by_label("Close").click();
    drawer.step();
    drawer.step();
    let first_exit = screenshot(&mut drawer, "drawer", "exit-start");
    assert_eq!(
        first_exit.get_pixel(500, 100),
        open_frame.get_pixel(500, 100)
    );
    assert!(drawer.query_by_label("Bottom inspector").is_none());
    drawer.run_steps(10);
    let leaving = screenshot(&mut drawer, "drawer", "leaving");
    drawer.run_steps(20);
    let gone = screenshot(&mut drawer, "drawer", "bottom-closed");
    assert_ne!(leaving.get_pixel(500, 100), gone.get_pixel(500, 100));
    assert_ne!(leaving.get_pixel(700, 400), open_frame.get_pixel(700, 400));

    let mut confirmation = gallery("popconfirm");
    click(&mut confirmation, "Publish draft");
    confirmation.get_by_label("Everyone on the team can view this draft.");
    assert!(confirmation.query_by_label("Cancel").is_none());
    screenshot(&mut confirmation, "popconfirm", "description");
    click(&mut confirmation, "Publish now");
    confirmation.get_by_label("Draft published");

    let mut popover = gallery("popover");
    click(&mut popover, "Show review details");
    let anchor = popover.get_by_label("Show review details").rect();
    let text = popover.get_by_label("Review details").rect();
    assert!(text.left() > anchor.right());
    screenshot(&mut popover, "popover", "right");

    let mut tooltip = gallery("tooltip");
    tooltip.get_by_label("Hover for billing help").hover();
    tooltip.run_steps(35);
    tooltip.get_by_label("Manage your plan and invoices");
    let frame = screenshot(&mut tooltip, "tooltip", "colored");
    assert!(frame.pixels().any(|pixel| pixel.0 == [47, 84, 235, 255]));

    let mut badge = gallery("badge");
    let anchor = badge.get_by_label("Workspace activity").rect();
    let attached = badge.get_by_label("28").rect();
    assert!(attached.center().distance(anchor.right_top()) < 1.0);
    badge.get_by_label("0");
    badge.get_by_label("10+");
    badge.get_by_label("Syncing");
    screenshot(&mut badge, "badge", "variants");

    let mut progress = gallery("progress");
    let frame = screenshot(&mut progress, "progress", "shapes");
    for expected in [[22, 119, 255, 255], [82, 196, 26, 255], [255, 77, 79, 255]] {
        assert!(
            frame.pixels().any(|pixel| pixel.0 == expected),
            "missing progress color {expected:?}"
        );
    }
}

/// Confirm retained Drawer pixels keep animating without running the closed content or losing reopen position.
#[test]
fn drawer_reopen_preserves_position_and_result() {
    /// Controlled harness state for programmatic Drawer transitions.
    struct DrawerState {
        /// Whether the next frame should display live Drawer content.
        open: bool,
        /// Number of live content passes.
        draws: u64,
        /// Whether the public return value is present.
        has_result: bool,
    }
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, state: &mut DrawerState| {
                state.has_result = egui_antd::drawer_with(
                    ui.ctx(),
                    egui::Id::unique("stateful drawer"),
                    &mut state.open,
                    "Reversible inspector",
                    egui_antd::DrawerPlacement::Bottom,
                    egui_antd::DialogOptions {
                        size: 220.0,
                        ..Default::default()
                    },
                    egui_antd::DrawerPresentation::default(),
                    |ui| {
                        state.draws += 1;
                        ui.label("Drawer payload");
                    },
                )
                .is_some();
            },
            DrawerState {
                open: true,
                draws: 0,
                has_result: false,
            },
        );
    harness.run_steps(24);
    assert!(harness.state().has_result);
    let settled = harness.get_by_label("Reversible inspector").rect().top();
    let draws = harness.state().draws;
    harness.state_mut().open = false;
    harness.run_steps(12);
    assert!(!harness.state().has_result);
    assert_eq!(harness.state().draws, draws);
    assert!(harness.query_by_label("Reversible inspector").is_none());
    let leaving = harness.render().expect("draw exiting drawer");
    assert_eq!(leaving.get_pixel(700, 550).0, [255, 255, 255, 255]);
    harness.state_mut().open = true;
    harness.step();
    assert!(harness.state().has_result);
    let reversed = harness.get_by_label("Reversible inspector").rect().top();
    assert!(reversed > settled + 2.0);
    assert!(reversed < settled + 220.0);
    harness.run_steps(20);
    assert_eq!(
        harness.get_by_label("Reversible inspector").rect().top(),
        settled
    );
}

/// Confirm the alert loop updates its pixels and pauses when hovered.
#[test]
fn alert_banner_pauses_on_hover() {
    let mut harness = gallery("alert");
    let banner = "Scheduled maintenance starts at 18:00. Your workspace stays available.";
    let rect = harness.get_by_label(banner).rect();
    let before = screenshot(&mut harness, "alert", "loop");
    harness.run_steps(12);
    let later = harness.render().expect("render moving banner");
    let region = egui::Rect::from_min_max(rect.min + vec2(34.0, 4.0), rect.max - vec2(12.0, 4.0));
    assert!(pixels_differ(&before, &later, region));
    harness.hover_at(rect.left_center() + vec2(4.0, 0.0));
    harness.run_steps(3);
    let paused = screenshot(&mut harness, "alert", "loop-paused");
    harness.run_steps(12);
    let later = harness.render().expect("render paused banner");
    assert!(!pixels_differ(&paused, &later, region));
}

/// Compare two native screenshots in one component region.
fn pixels_differ(first: &image::RgbaImage, second: &image::RgbaImage, rect: egui::Rect) -> bool {
    (rect.top() as u32..rect.bottom() as u32).any(|y| {
        (rect.left() as u32..rect.right() as u32)
            .any(|x| first.get_pixel(x, y) != second.get_pixel(x, y))
    })
}

/// Open the overlays, exercise escape and confirmation, and save the intermediate states.
#[test]
fn overlay_states() {
    for (slug, trigger, title, closed) in [
        ("drawer", "Open drawer", "Project details", "Drawer closed"),
        ("modal", "Open modal", "Review changes", "Modal closed"),
    ] {
        let mut harness = gallery(slug);
        click(&mut harness, trigger);
        harness.run_steps(20);
        harness.get_by_label(title);
        screenshot(&mut harness, slug, "open");
        harness.key_press(Key::Escape);
        harness.run_steps(2);
        harness.get_by_label(closed);
        assert!(harness.query_by_label(title).is_none());
        let leaving = (slug == "modal").then(|| screenshot(&mut harness, slug, "leaving"));
        harness.run_steps(20);
        let closed = screenshot(&mut harness, slug, "closed");
        if let Some(leaving) = leaving {
            assert_ne!(leaving.get_pixel(700, 550), closed.get_pixel(700, 550));
        }
    }

    let mut preview = gallery("image");
    click(&mut preview, "Open landscape preview");
    preview.run_steps(20);
    preview.get_by_label("Close");
    screenshot(&mut preview, "image", "preview");
    click(&mut preview, "Close");
    assert!(preview.query_by_label("Close").is_none());

    let mut confirm = gallery("popconfirm");
    click(&mut confirm, "Delete draft");
    confirm.get_by_label("Delete the North Studio draft?");
    screenshot(&mut confirm, "popconfirm", "prompt");
    click(&mut confirm, "Cancel");
    assert!(confirm.query_by_label("Draft deleted").is_none());
    click(&mut confirm, "Delete draft");
    click(&mut confirm, "Confirm");
    confirm.get_by_label("Draft deleted");
    screenshot(&mut confirm, "popconfirm", "confirmed");

    let mut popover = gallery("popover");
    click(&mut popover, "Show project details");
    popover.get_by_label("North Studio details");
    screenshot(&mut popover, "popover", "open");

    let mut tooltip = gallery("tooltip");
    tooltip.get_by_label("Hover for a shortcut").hover();
    tooltip.run_steps(35);
    tooltip.get_by_label("Press Command + K to search");
    screenshot(&mut tooltip, "tooltip", "hover");

    let mut tour = gallery("tour");
    click(&mut tour, "Start tour");
    tour.run_steps(20);
    tour.get_by_label("Project overview");
    screenshot(&mut tour, "tour", "step-1");
    click(&mut tour, "Next");
    tour.get_by_label("Invite teammates");
    screenshot(&mut tour, "tour", "step-2");
    click(&mut tour, "Finish");
    tour.get_by_label("Tour closed");
    screenshot(&mut tour, "tour", "closed");
}

/// Check Modal zoom, independent mask coverage, keyboard focus, and a pointer hit on the entering panel.
#[test]
fn modal_motion_preserves_visible_hits() {
    let mut harness = gallery("modal");
    let trigger = harness.get_by_label("Open modal");
    let origin = trigger.rect().center();
    trigger.click();
    harness.run_steps(2);
    let early_close = harness.get_by_label("Close").rect();
    let entering = screenshot(&mut harness, "modal", "entering");
    harness.run_steps(13);
    let settled_close = harness.get_by_label("Close").rect();
    let settled = screenshot(&mut harness, "modal", "open");
    let size_ratio = early_close.width() / settled_close.width();
    assert!((0.2..0.85).contains(&size_ratio));
    let expected_center = origin + size_ratio * (settled_close.center() - origin);
    assert!(early_close.center().distance(expected_center) < 1.0);

    harness.key_press(Key::Tab);
    harness.run_steps(2);
    assert!(harness.get_by_label("Close").is_focused());
    harness.key_press(Key::Escape);
    harness.run_steps(2);
    assert!(harness.query_by_label("Close").is_none());
    harness.run_steps(6);
    let exiting = screenshot(&mut harness, "modal", "exit-midpoint");
    harness.run_steps(12);
    let closed = screenshot(&mut harness, "modal", "closed");
    for (x, y) in [(10, 25), (720, 25), (720, 570)] {
        let mask = |image: &image::RgbaImage| image.get_pixel(x, y).0[0];
        assert!(mask(&settled) < mask(&exiting));
        assert!(mask(&exiting) < mask(&entering));
        assert!(mask(&entering) < mask(&closed));
    }
    let upper_right = settled_close.center() - vec2(30.0, 0.0);
    assert_ne!(
        settled.get_pixel(upper_right.x as u32, upper_right.y as u32),
        exiting.get_pixel(upper_right.x as u32, upper_right.y as u32)
    );

    harness.get_by_label("Open guarded modal").click();
    harness.run_steps(2);
    let approve = harness.get_by_label("Apply change").rect();
    assert!(approve.width() < 80.0, "confirm must still be zooming in");
    let target = approve.center();
    harness.input_mut().events.extend([
        Event::PointerMoved(target),
        Event::PointerButton {
            pos: target,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
        Event::PointerButton {
            pos: target,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        },
    ]);
    harness.run_steps(4);
    harness.get_by_label("Change applied");
    assert!(harness.query_by_label("Apply change").is_none());

    harness.run_steps(15);
    harness.get_by_label("Open modal").click();
    harness.run_steps(2);
    harness.get_by_label("Review changes");
    let backdrop = egui::pos2(720.0, 560.0);
    harness.hover_at(backdrop);
    harness.drag_at(backdrop);
    harness.drop_at(backdrop);
    harness.run_steps(2);
    assert!(harness.query_by_label("Review changes").is_none());
}

/// Check notification dismissal and message expiry using egui's simulated frame clock.
#[test]
fn feedback_lifetime() {
    for (slug, trigger, text) in [
        ("message", "Show message", "Changes saved"),
        ("notification", "Show notification", "Review requested"),
    ] {
        let mut harness = gallery(slug);
        click(&mut harness, trigger);
        harness.get_by_label(text);
        screenshot(&mut harness, slug, "visible");
        if slug == "message" {
            harness.run_steps(205);
        } else {
            click(&mut harness, "Dismiss");
        }
        assert!(
            harness.query_by_label(text).is_none(),
            "{slug} overlay stayed visible"
        );
    }
}

/// Drag the divider, change its focused value with an arrow key, and scroll the virtual list.
#[test]
fn split_and_scroll() {
    let mut split = gallery("splitter");
    let handle = split
        .query_all_by_role_and_label(Role::Splitter, "Resize panels")
        .find(|node| {
            node.rect()
                .y_range()
                .contains(split.get_by_label("Left panel").rect().center().y)
        })
        .expect("overview splitter next to the left panel")
        .rect()
        .center();
    let target = handle + vec2(130.0, 0.0);
    split.hover_at(handle);
    split.step();
    split.drag_at(handle);
    split.step();
    split.hover_at(target);
    split.step();
    screenshot(&mut split, "splitter", "dragging");
    split.drop_at(target);
    split.run_steps(2);
    assert!(split.query_by_label("Left width: 45%").is_none());
    let previous = split
        .query_all_by_role_and_label(Role::Splitter, "Resize panels")
        .find(|node| {
            node.rect()
                .y_range()
                .contains(split.get_by_label("Left panel").rect().center().y)
        })
        .expect("overview splitter next to the left panel")
        .rect()
        .center();
    split
        .query_all_by_role_and_label(Role::Splitter, "Resize panels")
        .find(|node| {
            node.rect()
                .y_range()
                .contains(split.get_by_label("Left panel").rect().center().y)
        })
        .expect("overview splitter next to the left panel")
        .click();
    split.step();
    split.key_press(Key::ArrowRight);
    split.run_steps(2);
    let current = split
        .query_all_by_role_and_label(Role::Splitter, "Resize panels")
        .find(|node| {
            node.rect()
                .y_range()
                .contains(split.get_by_label("Left panel").rect().center().y)
        })
        .expect("overview splitter next to the left panel")
        .rect()
        .center();
    assert!(
        current.x > previous.x,
        "arrow key kept divider at {previous:?}"
    );
    screenshot(&mut split, "splitter", "resized");

    let mut list = gallery("listy");
    let first = list.get_by_label("Activity 00001").rect();
    list.hover_at(first.center());
    list.step();
    list.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, -480.0),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    list.run_steps(35);
    assert!(list.query_by_label("Activity 00001").is_none());
    assert!(
        list.query_all_by_label_contains("Activity 0001")
            .next()
            .is_some()
    );
    screenshot(&mut list, "listy", "scrolled");
}

/// Start a renderer-backed harness at one component's normal gallery route.
fn gallery(slug: &'static str) -> Harness<'static, Gallery> {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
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

/// Click a unique accessible target and settle the resulting egui passes.
fn click(harness: &mut Harness<'_, Gallery>, label: &str) {
    harness.get_by_label(label).click();
    harness.run_steps(5);
}

/// Render the current state and optionally publish its PNG in the component directory.
fn screenshot(harness: &mut Harness<'_, Gallery>, slug: &str, state: &str) -> image::RgbaImage {
    let image = harness.render().expect("render component interaction");
    assert_eq!(image.dimensions(), (740, 610));
    if let Some(directory) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = PathBuf::from(directory).join(slug);
        fs::create_dir_all(&directory).expect("create component capture directory");
        image
            .save(directory.join(format!("{state}.png")))
            .expect("save component capture");
    }
    image
}
