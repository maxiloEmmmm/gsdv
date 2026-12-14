use std::{env, fs, path::PathBuf};

use egui::{Color32, Key, Pos2, vec2};
use egui_antd::{StepItem, StepsOptions, StepsType, steps_with};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

/// State switched by using the visible subset of steps.
struct State {
    /// Weight attributed to leading space in horizontal Inline mode.
    offset: f32,
    /// Select the indexed step in the visible subset.
    selected: usize,
    /// Set the Steps presentation independently of its flex weight.
    kind: StepsType,
    /// Allow small viewports to use the vertical layout.
    responsive: bool,
}

/// Render the source five-step strip and an interactive three-step subset.
fn harness(width: f32, height: f32) -> Harness<'static, State> {
    Harness::builder()
        .with_size([width, height])
        .with_step_dt(0.025)
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(configure_fonts)
        .build_ui_state(
            |ui, state: &mut State| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(17.0);
                let full =
                    ["Step 1", "Step 2", "Step 3", "Step 4", "Step 5"].map(|title| StepItem {
                        subtitle: Some("Sub Title"),
                        ..StepItem::new(title)
                    });
                steps_with(
                    ui,
                    &full,
                    1,
                    StepsOptions {
                        kind: state.kind,
                        responsive: state.responsive,
                        ..Default::default()
                    },
                    None,
                );
                ui.add_space(25.0);
                // The prefix describes the test row while keeping the label's measured width identical.
                let subset = ["Step 3", "Step 4", "Step 5"].map(|title| StepItem {
                    subtitle: Some("Sub Title"),
                    content: Some("Subset"),
                    ..StepItem::new(title)
                });
                if let Some(next) = steps_with(
                    ui,
                    &subset,
                    state.selected,
                    StepsOptions {
                        kind: state.kind,
                        offset: state.offset,
                        clickable: true,
                        responsive: state.responsive,
                        ..Default::default()
                    },
                    None,
                ) {
                    state.selected = next;
                }
            },
            State {
                offset: 2.0,
                selected: 1,
                kind: StepsType::Inline,
                responsive: true,
            },
        )
}

/// Resize a wide Inline sequence and keep selection independent of the spacer.
#[test]
fn steps_inline_offset_is_flex_space_and_selects_local_index() {
    let mut ui = harness(580.0, 225.0);
    ui.run_steps(4);
    let first = ui
        .get_by_role_and_label(egui::Role::Button, "1. Step 3")
        .rect();
    let second = ui
        .get_by_role_and_label(egui::Role::Button, "2. Step 4")
        .rect();
    let third = ui
        .get_by_role_and_label(egui::Role::Button, "3. Step 5")
        .rect();
    let width = first.width();
    assert!((first.left() - 8.0 - 2.0 * width).abs() < 0.1);
    assert!((second.left() - first.right()).abs() < 0.01);
    assert!((third.left() - second.right()).abs() < 0.01);
    let left_space = Pos2::new(10.0, first.center().y);
    for pressed in [true, false] {
        ui.event(egui::Event::PointerButton {
            pos: left_space,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        });
        ui.step();
    }
    assert_eq!(ui.state().selected, 1);
    ui.get_by_label("3. Step 5").click();
    ui.hover_at(Pos2::new(530.0, 210.0));
    ui.run_steps(4);
    assert_eq!(ui.state().selected, 2);
    assert_eq!(
        ui.get_by_label("3. Step 5").accesskit_node().is_selected(),
        Some(true)
    );
    capture(&mut ui, "70-inline-offset");

    ui.state_mut().offset = 0.5;
    ui.run_steps(4);
    let first = ui
        .get_by_role_and_label(egui::Role::Button, "1. Step 3")
        .rect();
    assert!((first.left() - 8.0 - first.width() * 0.5).abs() < 0.1);
    ui.state_mut().offset = 1e10;
    ui.run_steps(3);
    assert_eq!(
        ui.get_by_role_and_label(egui::Role::Button, "1. Step 3")
            .rect()
            .width(),
        32.0
    );
}

/// Apply the response breakpoint at 576 points and omit the spacer in vertical mode.
#[test]
fn steps_inline_offset_is_ignored_when_responsive_and_other_modes() {
    let mut ui = harness(252.0, 450.0);
    ui.run_steps(4);
    let first = ui.get_by_label("1. Step 3").rect();
    let second = ui.get_by_label("2. Step 4").rect();
    assert_eq!(first.left(), second.left());
    assert_eq!(first.top() + 48.0, second.top());
    ui.get_by_label("3. Step 5").click();
    ui.hover_at(Pos2::new(230.0, 430.0));
    ui.run_steps(4);
    assert_eq!(ui.state().selected, 2);
    capture(&mut ui, "72-inline-offset-narrow");

    ui.get_by_label("2. Step 4").focus();
    ui.run_steps(3);
    ui.key_press(Key::ArrowUp);
    ui.run_steps(3);
    assert!(ui.get_by_label("1. Step 3").is_focused());
    ui.key_press(Key::Enter);
    ui.run_steps(3);
    assert_eq!(ui.state().selected, 0);

    for (width, horizontal) in [(575.0, false), (576.0, true)] {
        ui.set_size(vec2(width, 450.0));
        ui.run_steps(4);
        let first = ui.get_by_label("1. Step 3").rect();
        let second = ui.get_by_label("2. Step 4").rect();
        assert_eq!(second.top() == first.top(), horizontal);
    }

    ui.state_mut().kind = StepsType::Default;
    ui.state_mut().responsive = false;
    ui.run_steps(4);
    let position = ui.get_by_label("1. Step 3").rect();
    ui.state_mut().offset = 0.0;
    ui.run_steps(4);
    assert_eq!(ui.get_by_label("1. Step 3").rect(), position);
}

/// Preserve click handling when a renderer wraps or replaces a marker in each Steps layout.
#[test]
fn steps_custom_markers_wrap_replace_and_activate() {
    use egui_antd::{StepStatus, steps_with};
    let magenta = Color32::from_rgb(235, 47, 150);
    let mut harness = Harness::builder()
        .with_size([580.0, 360.0])
        .with_pixels_per_point(1.0)
        .with_render_cursor(false)
        .with_context_setup(configure_fonts)
        .build_ui_state(
            |ui, state: &mut ([usize; 5], [egui::Rect; 5])| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                for (row, kind) in [
                    StepsType::Default,
                    StepsType::Dot,
                    StepsType::Inline,
                    StepsType::Navigation,
                    StepsType::Panel,
                ]
                .into_iter()
                .enumerate()
                {
                    ui.push_id(row, |ui| {
                        let items = [
                            StepItem::new("Published"),
                            StepItem {
                                status: Some(StepStatus::Error),
                                ..StepItem::new("Review")
                            },
                            StepItem {
                                disabled: true,
                                ..StepItem::new("Deploy")
                            },
                        ];
                        let current = state.0[row];
                        if let Some(next) = steps_with(
                            ui,
                            &items,
                            current,
                            StepsOptions {
                                initial: 4,
                                kind,
                                clickable: true,
                                responsive: false,
                                ..Default::default()
                            },
                            Some(&mut |ui, default, info| {
                                assert_eq!(info.kind, kind);
                                assert_eq!(info.active, info.index == current);
                                assert_eq!(info.item.status, Some(info.status));
                                if info.index == 5 {
                                    assert_eq!(info.item.title, "Review");
                                    assert_eq!(info.status, StepStatus::Error);
                                    state.1[row] = info.marker.rect;
                                    ui.painter().rect_filled(info.marker.rect, 1, magenta);
                                } else {
                                    default();
                                    let center = info.marker.rect.right_center() - vec2(2.0, 0.0);
                                    ui.painter().circle_filled(
                                        center,
                                        2.0,
                                        Color32::from_rgb(82, 196, 26),
                                    );
                                }
                            }),
                        ) {
                            state.0[row] = next;
                        }
                    });
                }
            },
            ([4; 5], [egui::Rect::NOTHING; 5]),
        );
    harness.run_steps(4);
    let image = capture(&mut harness, "74-custom-marker");
    for marker in harness.state().1 {
        let center = marker.center();
        assert_eq!(
            image.get_pixel(center.x as u32, center.y as u32).0,
            magenta.to_array()
        );
        harness.hover_at(center);
        harness.step();
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos: center,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
        }
    }
    assert_eq!(harness.state().0, [5; 5]);
    capture(&mut harness, "75-custom-marker-selected");
}

/// Match the platform font used by the browser when available.
fn configure_fonts(ctx: &egui::Context) {
    if cfg!(target_os = "macos")
        && let Ok(bytes) = fs::read("/System/Library/Fonts/SFNS.ttf")
    {
        let mut fonts = egui::FontDefinitions::default();
        let name = "Ant Design platform UI".to_owned();
        fonts.font_data.insert(
            name.clone(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, name);
        ctx.set_fonts(fonts);
    }
}

/// Publish the current frame under the shared Steps directory.
fn capture(ui: &mut Harness<'_, impl Sized>, name: &str) -> image::RgbaImage {
    let frame = ui.render().expect("draw inline steps");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = PathBuf::from(root).join("steps");
        fs::create_dir_all(&folder).expect("screenshot directory");
        let destination = folder.join(format!("{name}.png"));
        let pending = destination.with_extension("png.part");
        frame
            .save_with_format(&pending, image::ImageFormat::Png)
            .expect("write screenshot");
        fs::rename(pending, destination).expect("publish screenshot");
    }
    frame
}
