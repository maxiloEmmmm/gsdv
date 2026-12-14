use std::{env, fs, path::Path};

use egui::{Color32, Key, Role, Ui};
use egui_kittest::{Harness, kittest::Queryable};

// The gallery module also holds helpers only the gallery calls (`select_example`).
#[allow(dead_code)]
#[path = "../gallery/demos/anchored_examples.rs"]
mod examples;

/// Build the actual example on a white renderer. Example: the browser reference uses the same viewport width.
fn harness(draw: impl Fn(&mut Ui) + 'static) -> Harness<'static> {
    sized_harness([680.0, 540.0], draw)
}

/// Render an example in a viewport sized for its open overlay. Example: 1040 points fits both side placements.
fn sized_harness(size: [f32; 2], draw: impl Fn(&mut Ui) + 'static) -> Harness<'static> {
    let mut test = Harness::builder()
        .with_size(size)
        .with_theme(egui::Theme::Light)
        .with_step_dt(1.0 / 60.0)
        .with_render_cursor(false)
        .build_ui(move |ui| {
            ui.painter()
                .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
            ui.add_space(44.0);
            draw(ui);
        });
    test.run_steps(5);
    test
}

/// Publish the rendered component state. Example: native-disabled-enabled appears in Tooltip's tree.
fn capture(harness: &mut Harness<'_>, component: &str, state: &str) -> image::RgbaImage {
    let pixels = harness.render().expect("render anchored example");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let dir = Path::new(&root).join(component);
        fs::create_dir_all(&dir).expect("capture directory");
        let target = dir.join(format!("native-official-{state}.png"));
        let pending = target.with_extension("png.part");
        pixels
            .save_with_format(&pending, image::ImageFormat::Png)
            .expect("capture overlay");
        fs::rename(pending, target).expect("publish capture");
    }
    pixels
}

/// Hover then wait past the Ant entry delay. Example: the disabled Tooltip remains absent.
fn hover(harness: &mut Harness<'_>, label: &str) {
    harness.get_by_label(label).hover();
    harness.run_steps(15);
}

/// Hover the presets and a custom color. Example: #f50 paints an orange surface.
#[test]
fn tooltip_presets_custom_color_and_disabled_state() {
    let mut colors = harness(examples::tooltip_colors);
    for (label, expected, capture_name) in [
        ("yellow", [250, 219, 20, 255], "preset-yellow"),
        ("#f50", [255, 85, 0, 255], "custom-orange"),
    ] {
        hover(&mut colors, label);
        colors.get_by_value("prompt text");
        let pixels = capture(&mut colors, "tooltip", capture_name);
        assert!(pixels.pixels().any(|pixel| pixel.0 == expected));
    }
    let mut disabled = harness(examples::tooltip_disabled);
    hover(&mut disabled, "Enable");
    assert!(disabled.query_by_value("prompt text").is_none());
    capture(&mut disabled, "tooltip", "disabled-before");
    disabled.get_by_label("Enable").click();
    disabled.run_steps(15);
    disabled.get_by_value("prompt text");
    capture(&mut disabled, "tooltip", "disabled-enabled");
    disabled.get_by_label("Disable").click();
    disabled.run_steps(15);
    assert!(disabled.query_by_value("prompt text").is_none());
}

/// Move over a native text anchor and across the shared Tooltip targets.
#[test]
fn tooltip_custom_anchor_and_smooth_reposition() {
    let mut custom = harness(examples::tooltip_custom_anchor);
    custom
        .get_by_value("This text is inside a component with the necessary events exposed.")
        .hover();
    custom.run_steps(15);
    custom.get_by_value("prompt text");
    capture(&mut custom, "tooltip", "custom-anchor");
    let mut smooth = harness(examples::tooltip_smooth);
    let buttons = smooth
        .get_all_by_label("Button")
        .map(|button| button.rect())
        .collect::<Vec<_>>();
    assert_eq!(buttons.len(), 4);
    smooth.hover_at(buttons[0].center());
    smooth.run_steps(15);
    let start = smooth.get_by_value("Hello, Ant Design!").rect();
    capture(&mut smooth, "tooltip", "smooth-start");
    smooth.hover_at(buttons[3].center());
    smooth.run_steps(3);
    let moving = smooth.get_by_value("Hello, Ant Design!").rect();
    assert_eq!(smooth.get_all_by_value("Hello, Ant Design!").count(), 1);
    capture(&mut smooth, "tooltip", "smooth-moving");
    smooth.run_steps(20);
    let end = smooth.get_by_value("Hello, Ant Design!").rect();
    assert!(end.top() > start.top(), "{start:?} {moving:?} {end:?}");
    assert!(moving.top() < end.top());
    capture(&mut smooth, "tooltip", "smooth-end");
}

/// Activate and dismiss each trigger. Example: focus updates the panel without a pointer click.
#[test]
fn popover_hover_focus_click_and_exclusive_content() {
    let mut types = harness(examples::popover_triggers);
    hover(&mut types, "Hover me");
    types.get_by_value("Title");
    capture(&mut types, "popover", "trigger-hover");
    types.remove_cursor();
    types.run_steps(15);
    types.get_by_label("Focus me").focus();
    types.run_steps(12);
    types.get_by_value("Title");
    capture(&mut types, "popover", "trigger-focus");
    types.get_by_label("Click me").click();
    types.run_steps(12);
    types.get_by_value("Title");
    capture(&mut types, "popover", "trigger-click");
    let mut combined = harness(examples::popover_hover_click);
    hover(&mut combined, "Hover and click");
    combined.get_by_value("Hover title");
    capture(&mut combined, "popover", "combined-hover");
    combined.get_by_label("Hover and click").click();
    combined.run_steps(12);
    assert!(combined.query_by_value("Hover title").is_none());
    combined.get_by_value("Click title");
    capture(&mut combined, "popover", "combined-click");
    combined.get_by_label("Close").click();
    combined.run_steps(12);
    assert!(combined.query_by_value("Click title").is_none());
}

/// Check the twelve-position grid and the Show, Hide, Center arrow controls.
#[test]
fn popover_placement_and_arrow_modes() {
    let mut arrows = harness(|ui| examples::placements(ui, true));
    for (mode, state) in [
        ("Show", "arrow-show"),
        ("Hide", "arrow-hide"),
        ("Center", "arrow-center"),
    ] {
        arrows.get_by_label(mode).click();
        arrows.run_steps(5);
        hover(&mut arrows, "TL");
        arrows.get_by_value("Title");
        capture(&mut arrows, "popover", state);
    }
}

/// Trigger all twelve positions and compare the visible text with the target's side.
#[test]
fn placement_directions_match_their_trigger() {
    let placements = [
        ("TL", "top-left"),
        ("Top", "top"),
        ("TR", "top-right"),
        ("LT", "left-top"),
        ("Left", "left"),
        ("LB", "left-bottom"),
        ("RT", "right-top"),
        ("Right", "right"),
        ("RB", "right-bottom"),
        ("BL", "bottom-left"),
        ("Bottom", "bottom"),
        ("BR", "bottom-right"),
    ];
    for (component, content) in [
        ("tooltip", "prompt text"),
        ("popover", "Title"),
        ("popconfirm", "Are you sure to delete this task?"),
    ] {
        let mut test = sized_harness([1040.0, 600.0], move |ui| {
            ui.add_space(42.0);
            examples::family_placements(ui, component, false);
        });
        assert_eq!(test.get_all_by_role(Role::Button).count(), 12);
        for (label, placement) in placements {
            let anchor = test.get_by_label(label).rect();
            if component == "popconfirm" {
                test.get_by_label(label).click();
                test.run_steps(16);
            } else {
                hover(&mut test, label);
            }
            let panel_text = test.get_by_value(content).rect();
            let side = placement.split('-').next().unwrap_or(placement);
            let correct_side = match side {
                "top" => panel_text.bottom() < anchor.top(),
                "left" => panel_text.right() < anchor.left(),
                "right" => panel_text.left() > anchor.right(),
                "bottom" => panel_text.top() > anchor.bottom(),
                _ => unreachable!("placement side"),
            };
            assert!(
                correct_side,
                "{component} {placement}: {panel_text:?} / {anchor:?}"
            );
            capture(&mut test, component, &format!("placement-{placement}"));
            if component == "popconfirm" {
                test.get_by_label("No").click();
            } else {
                test.hover_at(egui::pos2(1035.0, 595.0));
            }
            test.run_steps(18);
            assert!(
                test.query_by_value(content).is_none(),
                "{component} {placement}"
            );
        }
    }
}

/// Check immediate success, cancellation and explicit confirmation through the conditional trigger.
#[test]
fn popconfirm_condition_bypasses_or_opens_confirmation() {
    let mut test = harness(examples::popconfirm_dynamic);
    test.get_by_label("Delete a task").click();
    test.run_steps(16);
    assert_eq!(test.query_all_by_value("Next step.").count(), 1);
    assert!(test.query_by_label("Yes").is_none());
    capture(&mut test, "popconfirm", "dynamic-direct");
    test.get_by_label("Whether directly execute").click();
    test.run_steps(6);
    test.get_by_label("Delete a task").click();
    test.run_steps(16);
    test.get_by_value("Are you sure to delete this task?");
    capture(&mut test, "popconfirm", "dynamic-before-confirm");
    test.get_by_label("No").click();
    test.run_steps(16);
    assert!(test.query_by_label("Yes").is_none());
    test.get_by_value("Click on cancel.");
    capture(&mut test, "popconfirm", "dynamic-cancel");
    test.get_by_label("Delete a task").click();
    test.run_steps(16);
    test.get_by_label("Yes").click();
    test.run_steps(16);
    assert!(test.query_by_label("Yes").is_none());
    assert_eq!(test.query_all_by_value("Next step.").count(), 2);
    capture(&mut test, "popconfirm", "dynamic-confirm");
}

/// Follow the official Tour's center, right and top steps through to Finish.
#[test]
fn tour_step_placement_tracks_the_current_target() {
    let mut test = sized_harness([1040.0, 600.0], |ui| {
        ui.add_space(110.0);
        examples::tour_placement(ui);
    });
    let anchor = test.get_by_label("Begin Tour").rect();
    test.get_by_label("Begin Tour").click();
    for (label, state) in [("Center", "center"), ("Right", "right"), ("Top", "top")] {
        test.run_steps(23);
        let title = test.get_by_value(label).rect();
        match label {
            "Center" => assert!(title.left() > 280.0 && title.top() > 180.0),
            "Right" => assert!(title.left() > anchor.right()),
            "Top" => assert!(title.bottom() < anchor.top()),
            _ => unreachable!("tour placement"),
        }
        capture(&mut test, "tour", &format!("step-placement-{state}"));
        test.get_by_label(if label == "Top" { "Finish" } else { "Next" })
            .click();
    }
    test.run_steps(20);
    assert!(test.query_by_label("Finish").is_none());
}

/// Move the canvas with real wheel input. Example: the popup flips below a target near the upper edge.
#[test]
fn scrolling_canvas_keeps_open_overlays_aligned() {
    let text = "Thanks for using antd. Have a nice day !";
    for component in ["tooltip", "popover", "popconfirm"] {
        let mut test = Harness::builder()
            .with_size([680.0, 540.0])
            .with_theme(egui::Theme::Light)
            .with_step_dt(1.0 / 60.0)
            .with_render_cursor(false)
            .build_ui(move |ui| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                examples::family_shift(ui, component);
            });
        test.run_steps(5);
        let original = test.get_by_label("Scroll The Window").rect();
        assert!(test.get_by_value(text).rect().bottom() < original.top());
        capture(&mut test, component, "shift-middle");
        test.hover_at(egui::pos2(480.0, 350.0));
        test.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, 8.0 - original.top()),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        });
        test.run_steps(25);
        let moved = test.get_by_label("Scroll The Window").rect();
        assert!(moved.top() < original.top() - 100.0);
        let popup = test.get_by_value(text).rect();
        assert!(
            popup.top() > moved.bottom(),
            "{component}: {popup:?} / {moved:?}"
        );
        capture(&mut test, component, "shift-top");
    }
}

/// Drive the basic Tooltip and Popover hover examples and the controlled close link.
#[test]
fn basic_tooltip_and_popover_open_and_close() {
    let mut tooltip = harness(examples::tooltip_basic);
    let trigger = tooltip
        .get_by_value("Tooltip will show on mouse enter.")
        .rect();
    tooltip.hover_at(trigger.center());
    tooltip.run_steps(16);
    tooltip.get_by_value("prompt text");
    capture(&mut tooltip, "tooltip", "basic-hover");
    tooltip.hover_at(egui::pos2(620.0, 480.0));
    tooltip.run_steps(18);
    assert!(tooltip.query_by_value("prompt text").is_none());

    let mut popover = harness(|ui| examples::popover_basic(ui, false));
    hover(&mut popover, "Hover me");
    popover.get_by_value("Title");
    assert_eq!(popover.query_all_by_value("Content").count(), 2);
    capture(&mut popover, "popover", "basic-hover");
    popover.hover_at(egui::pos2(620.0, 480.0));
    popover.run_steps(18);
    assert!(popover.query_by_value("Title").is_none());

    let mut controlled = harness(|ui| examples::popover_basic(ui, true));
    controlled.get_by_label("Click me").click();
    controlled.run_steps(16);
    controlled.get_by_value("Title");
    capture(&mut controlled, "popover", "controlled-open");
    controlled.get_by_label("Close").click();
    controlled.run_steps(16);
    assert!(controlled.query_by_value("Title").is_none());
    capture(&mut controlled, "popover", "controlled-closed");
}

/// Keep a controlled tooltip aligned through a delayed change in its target's layout.
#[test]
fn tooltip_realigns_after_async_content_loads() {
    let mut test = harness(examples::tooltip_force_align);
    let tooltip = "Tooltip stays aligned";
    let before = test.get_by_value(tooltip).rect();
    let before_anchor = test.get_by_label("Trigger").rect();
    assert!(before.bottom() < before_anchor.top());
    assert!(test.query_by_value("Async content loaded.").is_none());
    capture(&mut test, "tooltip", "force-align-before");
    test.run_steps(125);
    test.get_by_value("Async content loaded.");
    let after = test.get_by_value(tooltip).rect();
    let after_anchor = test.get_by_label("Trigger").rect();
    assert!((after.top() - before.top() - 96.0).abs() < 1.0);
    assert!((after_anchor.top() - before_anchor.top() - 96.0).abs() < 1.0);
    capture(&mut test, "tooltip", "force-align-after");
}

/// Check Yes and No in the upstream basic confirmation and verify their separate feedback messages.
#[test]
fn basic_popconfirm_reports_each_action() {
    let mut test = harness(examples::popconfirm_basic);
    for (button, text, state) in [
        ("Yes", "Click on Yes", "basic-yes"),
        ("No", "Click on No", "basic-no"),
    ] {
        test.get_by_label("Delete").click();
        test.run_steps(16);
        test.get_by_value("Delete the task");
        if button == "Yes" {
            capture(&mut test, "popconfirm", "basic-open");
        }
        test.get_by_label(button).click();
        test.run_steps(16);
        assert!(test.query_by_value("Delete the task").is_none());
        test.get_by_value(text);
        capture(&mut test, "popconfirm", state);
    }
}

/// Visit all three official tour targets and inspect the two mask tints and transparent last step.
#[test]
fn tour_basic_and_optional_masks() {
    for custom_mask in [false, true] {
        let mut test = sized_harness([900.0, 620.0], move |ui| {
            examples::tour_basic(ui, custom_mask)
        });
        test.get_by_label("Begin Tour").click();
        for (index, title) in ["Upload File", "Save", "Other Actions"]
            .into_iter()
            .enumerate()
        {
            test.run_steps(23);
            assert!(test.query_by_value(title).is_some(), "{title}");
            let state = if custom_mask { "mask" } else { "basic" };
            let shot = capture(&mut test, "tour", &format!("{state}-{}", index + 1));
            let [red, green, blue, _] = shot.get_pixel(10, 10).0;
            if custom_mask {
                match index {
                    0 => assert!(green > red && blue > red),
                    1 => assert!(blue > green && red < 200),
                    _ => assert_eq!([red, green, blue], [255, 255, 255]),
                }
            } else {
                assert!(red < 170 && red == green && green == blue);
            }
            test.get_by_label(if index == 2 { "Finish" } else { "Next" })
                .click();
        }
        test.run_steps(15);
        assert!(test.query_by_label("Finish").is_none());
    }
}

/// Show custom confirmation icon and keep the async popup mounted until completion.
#[test]
fn popconfirm_icon_and_retry_safe_async_completion() {
    let mut icon = harness(examples::popconfirm_icon);
    icon.get_by_label("Delete").click();
    icon.run_steps(12);
    icon.get_by_value("Delete the task");
    let image = capture(&mut icon, "popconfirm", "custom-question");
    assert!(image.pixels().any(|pixel| pixel.0 == [255, 0, 0, 255]));
    for (promise, label, state) in [
        (false, "Open Popconfirm with async logic", "async-pending"),
        (true, "Open Popconfirm with Promise", "promise-pending"),
    ] {
        let mut pending = harness(move |ui| examples::popconfirm_async(ui, promise));
        pending.get_by_label(label).click();
        pending.run_steps(12);
        pending.get_by_label("OK").click();
        pending.run_steps(20);
        pending.get_by_value("Title");
        capture(&mut pending, "popconfirm", state);
        pending.run_steps(if promise { 190 } else { 135 });
        assert!(pending.query_by_value("Title").is_none());
    }
}

/// Verify both style selectors still open and render their configured content.
#[test]
fn anchored_semantic_styles_render_on_each_component() {
    for component in ["tooltip", "popover", "popconfirm"] {
        let mut styled = harness(move |ui| examples::semantic_styles(ui, component));
        for (label, message, state) in [
            ("Object Style", "Object text", "styles-object"),
            ("Function Style", "Function text", "styles-function"),
        ] {
            if component == "popconfirm" {
                styled.get_by_label(label).click();
                styled.run_steps(12);
            } else {
                hover(&mut styled, label);
            }
            styled.get_by_value(message);
            capture(&mut styled, component, state);
            let inset_mesh = styled.output().shapes.iter().any(|clipped| {
                matches!(&clipped.shape, egui::Shape::Mesh(mesh) if mesh.vertices.len() >= 252 && mesh.vertices.iter().any(|vertex| vertex.color.a() == 0))
            });
            assert_eq!(inset_mesh, state == "styles-object", "{component}");
            styled.key_press(Key::Escape);
            styled.run_steps(12);
        }
    }
}

/// Keep a modeless target clickable and edit the highlight radius and offsets.
#[test]
fn tour_non_modal_gap_and_semantic_styles() {
    let mut modeless = harness(|ui| examples::tour_examples(ui, false));
    modeless.get_by_label("Begin non-modal Tour").click();
    modeless.run_steps(16);
    modeless.get_by_value("Upload File");
    capture(&mut modeless, "tour", "non-modal-first");
    modeless.get_by_label("Save").click();
    modeless.run_steps(12);
    modeless.get_by_value("Saved 1");
    modeless.get_by_label("Next").click();
    modeless.run_steps(16);
    modeless.get_by_value("Save your changes.");
    capture(&mut modeless, "tour", "non-modal-next");
    modeless.get_by_label("Next").click();
    modeless.run_steps(16);
    modeless.get_by_value("Click to see other actions.");
    capture(&mut modeless, "tour", "non-modal-last");
    modeless.get_by_label("Finish").click();
    modeless.run_steps(16);
    assert!(modeless.query_by_label("Finish").is_none());
    let mut gap = harness(examples::tour_gap);
    gap.get_by_label("Begin Tour").click();
    gap.run_steps(16);
    let before = capture(&mut gap, "tour", "gap-default");
    adjust_tour_gap(&mut gap, "Vertical offset");
    let changed = capture(&mut gap, "tour", "gap-adjusted");
    assert_ne!(before.get_pixel(280, 40), changed.get_pixel(280, 40));
    adjust_tour_gap(&mut gap, "Horizontal offset");
    let independent = capture(&mut gap, "tour", "gap-independent");
    assert_ne!(changed, independent);
    adjust_tour_gap(&mut gap, "Offset");
    let shared = capture(&mut gap, "tour", "gap-shared");
    assert_ne!(shared, independent);
    adjust_tour_gap(&mut gap, "Radius");
    let rounded = capture(&mut gap, "tour", "gap-radius");
    assert_ne!(rounded, shared);
    let mut styled = harness(|ui| examples::tour_examples(ui, true));
    for (trigger, state) in [
        ("Begin Tour Object", "styles-object"),
        ("Begin Tour Function", "styles-function"),
    ] {
        styled.get_by_label(trigger).click();
        styled.run_steps(16);
        styled.get_by_value("Upload File");
        capture(&mut styled, "tour", state);
        assert!(styled.output().shapes.iter().any(|clipped| {
            matches!(&clipped.shape, egui::Shape::Rect(rect)
                if rect.corner_radius.nw == 12 && rect.corner_radius.ne == 12 && rect.corner_radius.sw == 0)
        }));
        styled.get_by_label("Close tour").click();
        styled.run_steps(15);
    }
}

/// Adjust the named slider through its own hit region rather than mutating Tour state.
fn adjust_tour_gap(test: &mut Harness<'_>, label: &str) {
    let position = test
        .get_by_role_and_label(Role::Slider, label)
        .rect()
        .center();
    test.hover_at(position);
    test.run_steps(2);
    for pressed in [true, false] {
        test.event(egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        test.run_steps(2);
    }
    test.run_steps(20);
}
