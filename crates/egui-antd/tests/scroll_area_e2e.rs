use std::ops::Range;

use egui::{Color32, Role, Sense, Ui, pos2, vec2};
use egui_antd::AntScrollArea;
use egui_kittest::{Harness, kittest::Queryable};

/// Rows seen by the real egui viewport, for example 0..7 in a short list.
#[derive(Default)]
struct View {
    /// Mounted row indices.
    visible: Range<usize>,
    /// Whether the viewport follows newly appended rows.
    follow: bool,
    /// Number of virtual rows.
    count: usize,
    /// Number of row clicks, including attempted hits through the overlay.
    clicks: usize,
}

/// Fill the full width with clickable rows so the scrollbar competes for hits.
fn rows(ui: &mut Ui, view: &mut View) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
    ui.spacing_mut().item_spacing.y = 0.0;
    AntScrollArea::vertical()
        .id_salt("rows")
        .max_height(100.0)
        .auto_shrink([false, false])
        .stick_to_bottom(view.follow)
        .show_rows(ui, 20.0, view.count, |ui, range| {
            view.visible = range.clone();
            for row in range {
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::click());
                ui.painter().text(
                    rect.left_center(),
                    egui::Align2::LEFT_CENTER,
                    format!("Entry {row}"),
                    egui::FontId::proportional(13.0),
                    Color32::BLACK,
                );
                view.clicks += usize::from(response.clicked());
            }
        });
}

/// Wheel and pointer drag move a large virtual list while preserving the painted thumb.
#[test]
fn wheel_and_drag_move_virtual_rows() {
    let mut harness = Harness::builder()
        .with_size([240.0, 150.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            rows,
            View {
                count: 10_000,
                ..View::default()
            },
        );
    harness.run_steps(4);
    assert!(harness.state().visible.end < 10);
    let track = harness
        .get_by_role_and_label(Role::ScrollBar, "Scroll vertically")
        .rect();
    let image = harness.render().unwrap();
    if let Some(root) = std::env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let dir = std::path::Path::new(&root).join("scroll-area");
        std::fs::create_dir_all(&dir).unwrap();
        image.save(dir.join("virtual-list.png")).unwrap();
    }
    let pixel = |y| image.get_pixel(track.center().x as u32, y).0[0];
    assert!(pixel((track.top() + 10.0) as u32) < pixel(track.center().y as u32));
    harness.hover_at(pos2(track.left() - 50.0, track.center().y));
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -480.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(12);
    assert!(harness.state().visible.start > 0);
    let grab = pos2(track.center().x, track.top() + 10.0);
    let end = pos2(track.center().x, track.bottom() - 1.0);
    harness.drag_at(grab);
    harness.step();
    harness.hover_at(end);
    harness.run_steps(4);
    harness.drop_at(end);
    harness.run_steps(4);
    assert_eq!(harness.state().visible.end, 10_000);
    assert_eq!(harness.state().clicks, 0);
}

/// A followed log tracks append until the user drags to an earlier entry.
#[test]
fn dragging_detaches_bottom_follow() {
    let mut harness = Harness::builder().with_size([240.0, 150.0]).build_ui_state(
        rows,
        View {
            count: 100,
            follow: true,
            ..View::default()
        },
    );
    harness.run_steps(4);
    assert_eq!(harness.state().visible.end, 100);
    harness.state_mut().count += 20;
    harness.run_steps(4);
    assert_eq!(harness.state().visible.end, 120);
    let track = harness
        .get_by_role_and_label(Role::ScrollBar, "Scroll vertically")
        .rect();
    let grab = pos2(track.center().x, track.bottom() - 5.0);
    let top = pos2(track.center().x, track.top() + 1.0);
    harness.drag_at(grab);
    harness.step();
    harness.hover_at(top);
    harness.run_steps(4);
    harness.drop_at(top);
    harness.run_steps(4);
    harness.state_mut().count += 20;
    harness.run_steps(4);
    assert_eq!(harness.state().visible.start, 0);
}

/// Drag the horizontal thumb in a bidirectional viewport without disturbing the other axis.
#[test]
fn horizontal_thumb_in_two_axis_view() {
    let mut harness = Harness::builder().with_size([250.0, 150.0]).build_ui_state(
        |ui, offset: &mut egui::Vec2| {
            let output = AntScrollArea::both().max_height(100.0).show(ui, |ui| {
                ui.allocate_exact_size(vec2(1200.0, 400.0), Sense::click());
            });
            *offset = output.state.clamped_offset();
        },
        egui::Vec2::ZERO,
    );
    harness.run_steps(3);
    let track = harness
        .get_by_role_and_label(Role::ScrollBar, "Scroll horizontally")
        .rect();
    let grab = pos2(track.left() + 8.0, track.center().y);
    let end = pos2(track.right() - 12.0, track.center().y);
    harness.drag_at(grab);
    harness.step();
    harness.hover_at(end);
    harness.run_steps(3);
    harness.drop_at(end);
    harness.run_steps(3);
    assert!(harness.state().x > 900.0);
    assert_eq!(harness.state().y, 0.0);
}
