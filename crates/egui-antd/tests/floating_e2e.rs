use std::{env, fs, path::PathBuf};

use egui::vec2;
use egui_antd::{
    BackTopOptions, FloatButtonOptions, FloatButtonShape, FloatGroupItem, FloatGroupOptions,
    FloatGroupTrigger, IconStyle, OfficialIcon, Theme, back_top, back_top_scroll_offset,
    float_button_group,
};
use egui_kittest::{Harness, kittest::Queryable};

/// Verify click and hover groups using their viewport-level hit areas.
#[test]
fn floating_group_click_and_hover_follow_the_official_positions() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, state: &mut (bool, bool, usize)| {
                ui.set_min_size(ui.ctx().content_rect().size());
                let items = [
                    FloatGroupItem {
                        name: "Support",
                        button: FloatButtonOptions {
                            icon: OfficialIcon::find("question-circle", IconStyle::Outlined),
                            ..Default::default()
                        },
                    },
                    FloatGroupItem {
                        name: "Profile",
                        button: FloatButtonOptions {
                            icon: OfficialIcon::find("user", IconStyle::Outlined),
                            ..Default::default()
                        },
                    },
                ];
                if float_button_group(
                    ui.ctx(),
                    egui::Id::unique("group"),
                    "Menu",
                    &mut state.0,
                    &items,
                    FloatGroupOptions {
                        trigger: FloatButtonOptions {
                            shape: FloatButtonShape::Square,
                            primary: true,
                            ..Default::default()
                        },
                        open_on: if state.1 {
                            FloatGroupTrigger::Hover
                        } else {
                            FloatGroupTrigger::Click
                        },
                        ..Default::default()
                    },
                )
                .is_some()
                {
                    state.2 += 1;
                }
            },
            (false, false, 0),
        );
    let menu = harness.get_by_label("Menu").rect();
    assert_eq!(menu.size(), vec2(40.0, 40.0));
    assert_eq!(menu.right_bottom(), egui::pos2(716.0, 562.0));
    harness.get_by_label("Menu").click();
    harness.run_steps(3);
    assert!(harness.state().0);
    let support = harness.get_by_label("Support").rect();
    let profile = harness.get_by_label("Profile").rect();
    assert_eq!(support.center().x, menu.center().x);
    assert_eq!(menu.top() - profile.bottom(), 16.0);
    assert!((profile.top() - support.bottom()).abs() <= 1.0);
    capture(&mut harness, "20-square-click-group");
    harness.get_by_label("Support").click();
    harness.run_steps(2);
    assert!(harness.state().0);
    assert_eq!(harness.state().2, 1);
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!harness.state().0);
    assert!(harness.query_by_label("Support").is_none());
    harness.state_mut().1 = true;
    harness.hover_at(menu.center());
    harness.run_steps(3);
    assert!(harness.state().0);
    harness.hover_at(profile.center());
    harness.run_steps(2);
    assert!(harness.state().0);
    harness.hover_at(egui::pos2(100.0, 100.0));
    harness.run_steps(2);
    assert!(!harness.state().0);
}

/// Verify threshold visibility, progress pixels and the 450 ms scroll animation.
#[test]
fn back_top_shows_progress_and_returns_to_top() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_step_dt(0.025)
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, state: &mut (f32, f32)| {
                let back_id = egui::Id::unique("return to top");
                let mut scroll = egui::ScrollArea::vertical()
                    .max_height(260.0)
                    .min_scrolled_height(260.0)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
                let offset = back_top_scroll_offset(ui, back_id)
                    .or_else(|| (state.0 >= 0.0).then_some(state.0));
                if let Some(offset) = offset {
                    scroll = scroll.vertical_scroll_offset(offset);
                }
                ui.spacing_mut().scroll.fade.strength = 0.0;
                let scroll = scroll.show(ui, |ui| {
                    ui.set_min_width(450.0);
                    ui.add_space(1460.0);
                });
                state.1 = scroll.state.clamped_offset().y;
                back_top(
                    ui,
                    back_id,
                    "Back to top",
                    state.1,
                    scroll.content_size.y - scroll.inner_rect.height(),
                    BackTopOptions {
                        show_progress: true,
                        ..Default::default()
                    },
                );
            },
            (399.0, 0.0),
        );
    assert!(harness.query_by_label("Back to top").is_none());
    harness.state_mut().0 = 600.0;
    harness.run_steps(3);
    let control = harness.get_by_label("Back to top").rect();
    assert_eq!(control.size(), vec2(40.0, 40.0));
    let image = capture(&mut harness, "21-back-top-progress");
    let right = control.right_center() - vec2(2.0, 0.0);
    assert!((right.y as u32 - 2..=right.y as u32 + 2).any(|y| image.get_pixel(right.x as u32, y).0 == Theme::LIGHT.primary.normal.to_array()));
    harness.state_mut().0 = -1.0;
    harness.get_by_label("Back to top").click();
    harness.step();
    assert_eq!(harness.state().1, 600.0);
    harness.run_steps(9);
    assert!((harness.state().1 - 300.0).abs() < 1.0);
    harness.run_steps(10);
    assert_eq!(harness.state().1, 0.0);
    assert!(harness.query_by_label("Back to top").is_none());
}

/// Save a rendered viewport. Example: the group screenshot is stored under float-button.
fn capture<State>(harness: &mut Harness<'_, State>, name: &str) -> image::RgbaImage {
    let image = harness.render().expect("render floating actions");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = PathBuf::from(root).join("float-button");
        fs::create_dir_all(&directory).expect("create floating preview directory");
        image
            .save(directory.join(format!("{name}.png")))
            .expect("save floating screenshot");
    }
    image
}
