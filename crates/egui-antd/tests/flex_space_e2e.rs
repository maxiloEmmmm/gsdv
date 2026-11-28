use std::{env, fs, path::PathBuf};

use egui::{Color32, Event, FontId, Key, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
use egui_antd::{
    Button, ButtonVariant, FlexItem, FlexItemsOptions, FlexOptions, Input, Size, SpaceAddonOptions,
    SpaceCompactOptions, TextKind, Theme, flex_items_with_baselines, space_addon_with,
    space_compact, space_with_baselines, text_baseline, typography,
};
use egui_kittest::{Harness, kittest::Queryable};
use image::RgbaImage;

/// Verify browser-measured row positions and confirm that paint lands in every measured child.
#[test]
fn flex_and_space_align_first_baselines_on_each_wrapped_row() {
    let samples = [
        (58.0, 14.0, 24.0, 17.0, "Short"),
        (86.0, 28.0, 38.0, 29.0, "Large"),
        (38.0, 14.0, 30.0, 30.0, ""),
        (55.0, 22.0, 34.0, 25.0, "Tall"),
        (58.0, 14.0, 24.0, 17.0, "Next"),
    ];
    let items = samples.map(|(width, _, height, _, _)| FlexItem::fixed(vec2(width, height)));
    let baselines = samples.map(|(_, _, _, baseline, text)| (!text.is_empty()).then_some(baseline));
    let expected = [
        pos2(8.0, 21.0),
        pos2(74.0, 9.0),
        pos2(168.0, 8.0),
        pos2(8.0, 55.0),
        pos2(71.0, 63.0),
    ];
    let fill = Color32::from_rgb(230, 244, 255);
    for component in ["flex", "space"] {
        let mut harness = Harness::builder()
            .with_theme(egui::Theme::Light)
            .with_size([320.0, 112.0])
            .with_pixels_per_point(1.0)
            .with_render_cursor(false)
            .build_ui_state(
                |ui, origins: &mut [Pos2; 5]| {
                    ui.painter()
                        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                    ui.allocate_ui(vec2(200.0, 0.0), |ui| {
                        ui.set_width(200.0);
                        let options = FlexOptions {
                            wrap: true,
                            gap: vec2(8.0, 8.0),
                            ..Default::default()
                        };
                        let draw = |ui: &mut egui::Ui, index| {
                            let (width, size, height, baseline, text) = samples[index];
                            let origin = ui.min_rect().min;
                            origins[index] = origin;
                            ui.painter().rect_filled(
                                Rect::from_min_size(origin, vec2(width, height)),
                                0,
                                fill,
                            );
                            let galley = ui.painter().layout_no_wrap(
                                String::from(text),
                                FontId::proportional(size),
                                Theme::LIGHT.text,
                            );
                            if let Some(offset) = text_baseline(&galley) {
                                ui.painter().galley(
                                    origin + vec2(0.0, baseline - offset),
                                    galley,
                                    Theme::LIGHT.text,
                                );
                            }
                        };
                        if component == "flex" {
                            flex_items_with_baselines(
                                ui,
                                FlexItemsOptions {
                                    flex: options,
                                    ..Default::default()
                                },
                                &items,
                                &baselines,
                                draw,
                            );
                        } else {
                            space_with_baselines(ui, options, &items, &baselines, draw);
                        }
                    });
                },
                [Pos2::ZERO; 5],
            );
        assert_eq!(*harness.state(), expected);
        let frame = capture(&mut harness, component, "native-baseline-wrap");
        for (index, origin) in expected.into_iter().enumerate() {
            let bottom = origin.y + samples[index].2;
            assert_eq!(
                frame
                    .get_pixel((origin.x + 2.0) as u32, bottom as u32 - 2)
                    .0,
                fill.to_array()
            );
        }
    }
}

/// Compare the shared edge and activate an Addon child by pointer and keyboard.
#[test]
fn space_addon_keeps_compact_geometry_and_child_events() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([320.0, 112.0])
        .with_pixels_per_point(1.0)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, (query, clicks, rects): &mut (String, usize, [Rect; 2])| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                space_compact(ui, 2, SpaceCompactOptions::default(), |index, ui| {
                    if index == 0 {
                        rects[0] = ui
                            .add(Input::new(query).placeholder("Report").width(138.0))
                            .rect;
                    } else {
                        let addon = space_addon_with(ui, SpaceAddonOptions::default(), |ui| {
                            ui.add(
                                Button::new("Add note")
                                    .size(Size::Small)
                                    .variant(ButtonVariant::Text),
                            )
                        });
                        rects[1] = addon.response.rect;
                        *clicks += usize::from(addon.inner.clicked());
                    }
                });
                typography(ui, TextKind::Body, format!("Notes: {clicks}"));
            },
            (String::from("Report"), 0, [Rect::NOTHING; 2]),
        );
    harness.run_steps(3);
    let [input, addon] = harness.state().2;
    let button = harness.get_by_label("Add note").rect();
    assert_eq!(input.size(), vec2(138.0, 32.0));
    assert_eq!(input.right() - addon.left(), 1.0);
    assert_eq!(addon.height(), 32.0);
    assert_eq!(button.height(), 24.0);
    assert_eq!(addon.center().y, button.center().y);
    assert!((button.left() - addon.left() - 12.0).abs() <= 1.0);
    let before = capture(&mut harness, "space", "native-interactive-addon");
    assert_eq!(
        before
            .get_pixel((addon.left() + 4.0) as u32, addon.center().y as u32)
            .0,
        Theme::LIGHT.disabled_fill.to_array()
    );
    let point = button.center();
    harness.hover_at(point);
    harness.step();
    for pressed in [true, false] {
        harness.event(Event::PointerButton {
            pos: point,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        harness.step();
    }
    assert_eq!(harness.state().1, 1);
    harness.get_by_label("Add note").focus();
    harness.step();
    harness.key_press(Key::Space);
    harness.run_steps(2);
    assert_eq!(harness.state().1, 2);
    harness.get_by_label("Notes: 2");
    capture(&mut harness, "space", "native-interactive-addon-activated");
}

/// Save a rendered image under the matching component.
fn capture<State>(harness: &mut Harness<'_, State>, component: &str, name: &str) -> RgbaImage {
    let frame = harness.render().expect("render Flex or Space fixture");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = PathBuf::from(root).join(component);
        fs::create_dir_all(&folder).expect("create layout capture folder");
        let path = folder.join(format!("{name}.png"));
        let partial = path.with_extension("png.part");
        frame
            .save_with_format(&partial, image::ImageFormat::Png)
            .expect("save layout capture");
        fs::rename(partial, path).expect("publish layout capture");
    }
    frame
}
