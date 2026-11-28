use std::{env, fs, path::PathBuf};

use egui::{
    Color32, Event, Modifiers, MouseWheelSource, MouseWheelUnit, TouchPhase, Ui, pos2, vec2,
};
use egui_antd::{
    ListyGroup, ListyOptions, ListyScrollAlign, ListyScrollTo, ListyViewport, TextKind,
    listy_viewport, typography,
};
use egui_kittest::{Harness, kittest::Queryable};

/// Exercise both axes and key lookups. Example: row 501 appears under its sticky group.
#[test]
fn listy_pans_wide_rows_and_aligns_item_and_group_keys() {
    let groups = [
        ListyGroup {
            first_row: 0,
            title: "Group A",
        },
        ListyGroup {
            first_row: 500,
            title: "Group B",
        },
    ];
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_size([520.0, 380.0])
        .build_ui_state(
            |ui, state: &mut (Option<ListyScrollTo>, egui::Vec2, usize)| {
                let canvas = ui.ctx().content_rect();
                ui.painter()
                    .with_clip_rect(canvas)
                    .rect_filled(canvas, 0.0, Color32::WHITE);
                state.2 = 0;
                state.1 = listy_viewport(
                    ui,
                    ui.make_persistent_id("wide virtual rows"),
                    100_000,
                    ListyOptions {
                        viewport_height: 300.0,
                        row_height: 47.0,
                        row_hoverable: true,
                        ..Default::default()
                    },
                    ListyViewport {
                        scroll_width: Some(1_000.0),
                        groups: &groups,
                        sticky: true,
                        scroll_to: state.0.take(),
                        ..Default::default()
                    },
                    |ui, row| {
                        state.2 += 1;
                        wide_row(ui, row);
                    },
                );
            },
            (None, egui::Vec2::ZERO, 0),
        );
    let head = harness.get_by_label("Group A").rect();
    let first = harness.get_by_label("User 0").rect();
    assert!((1..9).contains(&harness.state().2));
    assert!(harness.query_by_label("User 501").is_none());
    let pointer = pos2(240.0, 155.0);
    harness.hover_at(pointer);
    harness.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(-200.0, 0.0),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    harness.run_steps(25);
    assert_eq!(harness.state().1, vec2(200.0, 0.0));
    assert_eq!(
        harness.get_by_label("Group A").rect().left(),
        head.left() - 200.0
    );
    assert_eq!(
        harness.get_by_label("Email 0").rect().left(),
        first.left() + 220.0 - 200.0
    );
    let image = capture(&mut harness, "26-horizontal-wheel");
    assert!(image.get_pixel(240, 304).0[0] < 250);

    let thumb = pos2(230.0, 304.0);
    let end = thumb + vec2(75.0, 0.0);
    harness.hover_at(thumb);
    harness.drag_at(thumb);
    harness.step();
    harness.hover_at(end);
    harness.run_steps(3);
    harness.drop_at(end);
    harness.run_steps(3);
    assert!(harness.state().1.x > 300.0);
    assert_eq!(harness.state().1.y, 0.0);

    harness.state_mut().0 = Some(ListyScrollTo::Position {
        left: Some(0.0),
        top: None,
    });
    harness.run_steps(3);
    assert_eq!(harness.state().1, egui::Vec2::ZERO);
    harness.state_mut().0 = ListyScrollTo::item(
        "report",
        |key| (key == "report").then_some(501),
        ListyScrollAlign::Top,
        4.0,
    );
    harness.run_steps(3);
    assert_eq!(harness.get_by_label("Group B").rect().top(), head.top());
    assert_eq!(
        harness.get_by_label("User 501").rect().top(),
        first.top() + 4.0
    );
    assert!(harness.query_by_label("User 0").is_none());
    assert!((1..9).contains(&harness.state().2));
    capture(&mut harness, "27-key-top-sticky");

    let current = harness.state().1.y;
    harness.state_mut().0 = ListyScrollTo::item(502, Some, ListyScrollAlign::Auto, 0.0);
    harness.run_steps(3);
    assert_eq!(harness.state().1.y, current);
    harness.state_mut().0 = ListyScrollTo::group(
        "B",
        |key| (key == "B").then_some(1),
        ListyScrollAlign::Bottom,
        8.0,
    );
    harness.run_steps(3);
    assert_eq!(harness.state().1.y, 500.0 * 47.0 + 76.0 - 300.0 + 8.0);
    assert_eq!(
        harness.get_by_label("Group B").rect().top(),
        head.top() + 254.0
    );
    capture(&mut harness, "28-group-bottom");
    let current = harness.state().1;
    harness.state_mut().0 = ListyScrollTo::group("missing", |_| None, ListyScrollAlign::Top, 0.0);
    harness.run_steps(2);
    assert_eq!(harness.state().1, current);

    let bottom = pos2(460.0, 304.0);
    harness.hover_at(bottom);
    harness.step();
    harness.drag_at(bottom);
    harness.drop_at(bottom);
    harness.run_steps(4);
    assert!(harness.state().1.x > 400.0);
    assert_eq!(harness.state().1.y, current.y);
    let side = pos2(508.0, 155.0);
    harness.hover_at(side);
    harness.step();
    harness.drag_at(side);
    harness.drop_at(side);
    harness.run_steps(4);
    assert!(harness.state().1.y > 2_000_000.0);
    assert!((1..9).contains(&harness.state().2));
    capture(&mut harness, "29-100000-track-jump");

    let thumb = pos2(508.0, 155.0);
    let end = pos2(508.0, 307.0);
    harness.hover_at(thumb);
    harness.drag_at(thumb);
    harness.step();
    harness.hover_at(end);
    harness.run_steps(3);
    harness.drop_at(end);
    harness.run_steps(4);
    assert_eq!(harness.state().1.y, 100_000.0 * 47.0 + 76.0 - 300.0);
    assert!(harness.query_by_label("Address 99999").is_some());
    assert!((1..9).contains(&harness.state().2));
    capture(&mut harness, "30-100000-drag-end");
}

/// Render fixed columns. Example: the email starts 220 points after the name.
fn wide_row(ui: &mut Ui, index: usize) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (width, label) in [
            (220.0, format!("User {index}")),
            (380.0, format!("Email {index}")),
            (300.0, format!("Address {index}")),
        ] {
            ui.allocate_ui(vec2(width, 22.0), |ui| {
                ui.set_min_width(width);
                typography(ui, TextKind::Body, label);
            });
        }
    });
}

/// Save a GPU frame to the component directory. Example: "26-horizontal-wheel" creates a PNG.
fn capture<State>(harness: &mut Harness<'_, State>, name: &str) -> image::RgbaImage {
    let image = harness.render().expect("render Listy");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let path = PathBuf::from(root).join("listy");
        fs::create_dir_all(&path).expect("create Listy directory");
        image
            .save(path.join(format!("{name}.png")))
            .expect("write Listy screenshot");
    }
    image
}
