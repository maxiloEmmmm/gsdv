use egui::{Id, Key, Modifiers, Rect, pos2};
use egui_antd::{
    AntDirection, AntLocale, ConfigProvider, Input, PaginationOptions, PaginationState,
    RegionalSettings, Theme, pagination, pagination_with, rate, switch,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use std::{env, fs, path::PathBuf};

/// Mirror controls and restore sibling defaults. Example: the leftmost RTL star selects five.
#[test]
fn nested_direction_controls_pointer_keyboard_and_scope() {
    let mut harness = Harness::builder()
        .with_size([300.0, 188.0])
        .with_pixels_per_point(1.0)
        .build_ui_state(
            |ui, (enabled, stars, bounds): &mut (bool, usize, Rect)| {
                let provider = ConfigProvider::new(Theme::LIGHT);
                provider.show_regional(
                    ui,
                    RegionalSettings {
                        locale: Some(AntLocale::ZhCn),
                        direction: Some(AntDirection::Rtl),
                    },
                    |ui| {
                        switch(ui, "RTL switch", enabled);
                        *bounds = rate(ui, 5, stars).rect;
                        provider.show_regional(
                            ui,
                            RegionalSettings {
                                locale: None,
                                direction: Some(AntDirection::Ltr),
                            },
                            |ui| {
                                assert_eq!(AntLocale::current(ui), AntLocale::ZhCn);
                                switch(ui, "LTR switch", enabled);
                            },
                        );
                        assert_eq!(AntDirection::current(ui), AntDirection::Rtl);
                    },
                );
                assert_eq!(AntDirection::current(ui), AntDirection::Ltr);
                assert_eq!(AntLocale::current(ui), AntLocale::EnUs);
            },
            (false, 0, Rect::NOTHING),
        );
    harness.run_steps(3);
    harness.get_by_label("RTL switch").click();
    harness.run_steps(18);
    assert!(harness.state().0);
    let rtl = harness.get_by_label("RTL switch").rect();
    let ltr = harness.get_by_label("LTR switch").rect();
    let image = harness.render().unwrap();
    for (rect, on_left) in [(rtl, true), (ltr, false)] {
        let light = |x| image.get_pixel(x as u32, rect.center().y as u32).0[0] > 220;
        assert_eq!(light(rect.left() + 10.0), on_left);
        assert_eq!(light(rect.left() + 34.0), !on_left);
    }
    let rate = harness.state().2;
    let at = pos2(rate.left() + 9.0, rate.center().y);
    harness.hover_at(at);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        harness.step();
    }
    harness.run_steps(2);
    assert_eq!(harness.state().1, 5);
    harness.key_press_modifiers(Modifiers::NONE, Key::ArrowRight);
    harness.run_steps(3);
    assert_eq!(harness.state().1, 4);
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let dir = PathBuf::from(root).join("config-provider");
        fs::create_dir_all(&dir).unwrap();
        harness
            .render()
            .unwrap()
            .save(dir.join("27-regional-direction.png"))
            .unwrap();
    }
}

/// Exercise regional page targets and clear actions with the actual mouse in both directions.
#[test]
fn rtl_pagination_and_clear_move_live_pointer_targets() {
    let mut harness = Harness::builder()
        .with_size([540.0, 250.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            |ui,
             (rtl, input, notes, page, basic): &mut (
                bool,
                String,
                String,
                PaginationState,
                usize,
            )| {
                let provider = ConfigProvider::new(Theme::LIGHT);
                switch(ui, "Right to left", rtl);
                provider.show_regional(
                    ui,
                    RegionalSettings {
                        direction: Some(if *rtl {
                            AntDirection::Rtl
                        } else {
                            AntDirection::Ltr
                        }),
                        ..Default::default()
                    },
                    |ui| {
                        ui.add(Input::new(input).width(220.0).allow_clear("Clear name"))
                            .accessible_name("Name");
                        ui.add(
                            Input::new(notes)
                                .width(220.0)
                                .multiline(2)
                                .allow_clear("Clear notes"),
                        )
                        .accessible_name("Notes");
                        pagination_with(
                            ui,
                            Id::unique("regional pages"),
                            80,
                            page,
                            PaginationOptions::default(),
                        );
                        ui.scope_builder(
                            egui::UiBuilder::new()
                                .accessibility_role(egui::Role::Group)
                                .accessibility_label("Basic pager"),
                            |ui| pagination(ui, 7, basic),
                        );
                    },
                );
            },
            (
                false,
                "Jing".into(),
                "Notes".into(),
                PaginationState {
                    current: 3,
                    ..Default::default()
                },
                3,
            ),
        );
    let mapped_page = |harness: &Harness<'_, (bool, String, String, PaginationState, usize)>,
                       name| {
        let basic = harness.get_by_label("Basic pager").get_by_label(name);
        harness
            .get_all_by_label(name)
            .find(|node| node.rect() != basic.rect())
            .expect("main pager")
            .rect()
    };
    harness.run_steps(3);
    let left_arrow = mapped_page(&harness, "Previous page");
    let right_arrow = mapped_page(&harness, "Next page");
    assert!(left_arrow.right() < right_arrow.left());
    assert!(
        harness.get_by_label("Clear name").rect().left()
            > harness.get_by_label("Name").rect().right() - 1.0
    );
    let ltr = harness.render().expect("left-to-right controls render");
    harness.get_by_label("Right to left").click();
    harness.run_steps(3);
    let rtl_previous = mapped_page(&harness, "Previous page");
    let rtl_next = mapped_page(&harness, "Next page");
    assert!(rtl_previous.left() > rtl_next.right());
    let page_two = mapped_page(&harness, "2");
    let page_four = mapped_page(&harness, "4");
    assert!(page_two.left() > page_four.right());
    let rtl = harness.render().expect("right-to-left controls render");
    for (before, after) in [(right_arrow, rtl_previous), (left_arrow, rtl_next)] {
        let region = |image: &image::RgbaImage, rect: Rect| {
            let center = rect.center();
            image::imageops::crop_imm(image, center.x as u32 - 6, center.y as u32 - 6, 12, 12)
                .to_image()
        };
        assert_eq!(region(&ltr, before), region(&rtl, after));
    }
    for (target, page) in [(rtl_previous, 2), (rtl_next, 3), (page_four, 4)] {
        press_at(&mut harness, target.center());
        assert_eq!(harness.state().3.current, page);
    }
    harness
        .get_by_label("Basic pager")
        .get_by_label("Next page")
        .click();
    harness.run_steps(3);
    assert_eq!(harness.state().4, 4);
    let clear = harness.get_by_label("Clear name").rect();
    let name = harness.get_by_label("Name").rect();
    assert!(clear.right() <= name.left() + 1.0);
    assert!(
        harness.get_by_label("Clear notes").rect().center().x
            < harness.get_by_label("Notes").rect().center().x
    );
    for (label, index) in [("Clear name", 0), ("Clear notes", 1)] {
        let center = harness.get_by_label(label).rect().center();
        press_at(&mut harness, center);
        assert!([&harness.state().1, &harness.state().2][index].is_empty());
    }
    assert!(harness.get_by_label("Notes").accesskit_node().is_focused());
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let dir = PathBuf::from(root).join("config-provider");
        fs::create_dir_all(&dir).unwrap();
        rtl.save(dir.join("45-rtl-pagination-clear.png")).unwrap();
    }
}

/// Send an actual mouse press and release at viewport coordinates.
fn press_at<State>(harness: &mut Harness<'_, State>, position: egui::Pos2) {
    harness.hover_at(position);
    harness.step();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        harness.step();
    }
    harness.run_steps(3);
}
