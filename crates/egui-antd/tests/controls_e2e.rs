use std::{cell::RefCell, env, fs, path::PathBuf, rc::Rc, time::Duration};

use egui::{Color32, Event, Key, Modifiers, PointerButton, Pos2, Role, pos2};
use egui_antd::{
    Button, ButtonColor, ButtonVariant, CheckboxOption, CheckboxStyle, ComponentDefaults,
    ComponentTokens, ConfigProvider, IconPlacement, IconStyle, Input, InputNumberStep,
    InputNumberStepSource, OfficialIcon, PresetColor, RadioButtonItem, RadioButtonOptions,
    RadioGroupOptions, SegmentedPresentation, SliderMark, SliderOptions, SliderPointsOptions,
    Theme, ThemeMetrics, checkbox_group, radio_buttons, radio_group, slider_points, slider_range,
    slider_with,
};
use egui_antd::{
    CollapseOptions, CollapsePanel, CollapseStyle, InputNumberFieldOptions, InputNumberMode,
    InputNumberOptions, InputStatus, InputVariant, RateOptions, SegmentedItem, SegmentedOptions,
    Size, SwitchOptions, TextKind, checkbox_with, collapse, collapse_group, input_number_field,
    input_number_optional, radio, rate_with, segmented_with, switch_with, typography,
};
use egui_antd::{Decimal, DecimalFieldOptions, DecimalInputOptions, input_decimal_with};
use egui_antd::{
    PasswordOptions, SearchAction, SearchOptions, input_password_with, input_search_with,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use image::RgbaImage;

/// Compare Danger Filled and neutral Solid pixels against the Ant Design light and dark reference.
#[test]
fn button_semantic_fills_follow_the_theme_and_composite_over_the_parent() {
    let tinted = Color32::from_rgb(88, 108, 134);
    for (mode, theme, name, danger, danger_text, solid, solid_text, tint) in [
        (
            egui::Theme::Light,
            Theme::LIGHT,
            "light",
            [0xfff2f0, 0xffdfdc, 0xffccc7],
            0xff4d4f,
            [0x000000, 0x404040, 0x0d0d0d],
            0xffffff,
            [0x000000, 0x161b22, 0x040507],
        ),
        (
            egui::Theme::Dark,
            Theme::DARK,
            "dark",
            [0x2c1618, 0x441e1f, 0x5b2526],
            0xdc4446,
            [0xf3f3f3, 0xffffff, 0xe8e8e8],
            0x000000,
            [0xf6f7f9, 0xffffff, 0xeef0f3],
        ),
    ] {
        let mut harness = Harness::builder()
            .with_size([500.0, 112.0])
            .with_theme(mode)
            .with_pixels_per_point(1.0)
            .with_render_cursor(false)
            .with_context_setup(platform_font)
            .build_ui_state(
                |ui, rects: &mut [egui::Rect; 3]| {
                    ui.painter()
                        .rect_filled(ui.ctx().content_rect(), 0, theme.surface);
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                    ui.horizontal(|ui| {
                        rects[0] = ui
                            .add(
                                Button::new("Danger filled")
                                    .theme(&theme)
                                    .color(ButtonColor::Danger)
                                    .variant(ButtonVariant::Filled),
                            )
                            .rect;
                        rects[1] = ui
                            .add(
                                Button::new("Default solid")
                                    .theme(&theme)
                                    .variant(ButtonVariant::Solid),
                            )
                            .rect;
                    });
                    egui::Frame::new()
                        .fill(tinted)
                        .inner_margin(8)
                        .show(ui, |ui| {
                            ui.set_min_width(468.0);
                            rects[2] = ui
                                .add(
                                    Button::new("Default solid over color")
                                        .theme(&theme)
                                        .variant(ButtonVariant::Solid),
                                )
                                .rect;
                        });
                },
                [egui::Rect::NOTHING; 3],
            );
        harness.run_steps(3);
        let rects = *harness.state();
        let rest = capture(
            &mut harness,
            "button",
            &format!("native-semantic-fill-{name}"),
        );
        for (index, (label, fills, ink)) in [
            ("filled", danger, danger_text),
            ("solid", solid, solid_text),
            ("tinted", tint, solid_text),
        ]
        .into_iter()
        .enumerate()
        {
            let bounds = rects[index];
            let click = bounds.center();
            harness.hover_at(click);
            harness.run_steps(2);
            let mut frames = Vec::new();
            for state in ["hover", "pressed"] {
                if state == "pressed" {
                    harness.event(Event::PointerButton {
                        pos: click,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    });
                    harness.step();
                }
                frames.push(capture(
                    &mut harness,
                    "button",
                    &format!("native-{label}-{name}-{state}"),
                ));
            }
            harness.event(Event::PointerButton {
                pos: pos2(475.0, 110.0),
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            });
            harness.hover_at(pos2(475.0, 110.0));
            harness.run_steps(2);
            for (state, (frame, fill)) in
                std::iter::once(&rest).chain(&frames).zip(fills).enumerate()
            {
                let actual = button_fill(frame, bounds);
                let expected = button_rgb(fill);
                // CSS alpha has finer precision than an 8-bit GPU color on a tinted background.
                let tolerance = u8::from(index == 2);
                assert!(
                    actual
                        .into_iter()
                        .zip(expected)
                        .all(|(actual, expected)| actual.abs_diff(expected) <= tolerance),
                    "{name} {label} state {state}: {actual:?} compared with {expected:?}"
                );
                assert_button_text(frame, bounds, button_rgb(ink));
            }
        }
    }
}

/// Compare six preset variants to the official Chrome colors. Example: cyan solid uses shades 6, 5 and 7.
#[test]
fn button_preset_variants_match_light_and_dark_pointer_states() {
    let variants = [
        ("Solid", ButtonVariant::Solid),
        ("Outlined", ButtonVariant::Outlined),
        ("Dashed", ButtonVariant::Dashed),
        ("Filled", ButtonVariant::Filled),
        ("Text", ButtonVariant::Text),
        ("Link", ButtonVariant::Link),
    ];
    for (mode, theme, accent, subtle, purple, purple_fill, captures) in [
        (
            egui::Theme::Light,
            Theme::LIGHT,
            [0x13c2c2, 0x36cfc9, 0x08979c],
            [0xe6fffb, 0xb5f5ec, 0x87e8de],
            0x722ed1,
            0xf9f0ff,
            [
                "41-native-preset-light",
                "45-native-preset-light-hover",
                "46-native-preset-light-pressed",
            ],
        ),
        (
            egui::Theme::Dark,
            Theme::DARK,
            [0x13a8a8, 0x138585, 0x33bcb7],
            [0x112123, 0x113536, 0x144848],
            0x642ab5,
            0x1a1325,
            [
                "47-native-preset-dark",
                "48-native-preset-dark-hover",
                "49-native-preset-dark-pressed",
            ],
        ),
    ] {
        let mut harness = Harness::builder()
            .with_size([520.0, 210.0])
            .with_theme(mode)
            .with_render_cursor(false)
            .with_context_setup(platform_font)
            .build_ui_state(
                |ui, (rects, clicks): &mut ([[egui::Rect; 6]; 5], usize)| {
                    ui.painter()
                        .rect_filled(ui.ctx().content_rect(), 0, theme.surface);
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                    for (row, (preset, ghost, enabled)) in [
                        (PresetColor::Cyan, false, true),
                        (PresetColor::Purple, false, true),
                        (PresetColor::Cyan, false, false),
                        (PresetColor::Cyan, true, true),
                        (PresetColor::Cyan, true, false),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        ui.horizontal(|ui| {
                            for (column, (label, variant)) in variants.into_iter().enumerate() {
                                let response = ui.add(
                                    Button::new(label)
                                        .theme(&theme)
                                        .color(ButtonColor::Preset(preset))
                                        .variant(variant)
                                        .ghost(ghost)
                                        .enabled(enabled),
                                );
                                rects[row][column] = response.rect;
                                *clicks += usize::from(response.clicked());
                            }
                        });
                    }
                },
                ([[egui::Rect::NOTHING; 6]; 5], 0),
            );
        let rects = harness.state().0;
        let rest = capture(&mut harness, "button", captures[0]);
        let surface = theme.surface.to_array();
        // Chrome composites the 8% dark disabled fill as RGB 38 over RGB 20.
        let disabled_fill = button_rgb(if theme.is_dark() { 0x262626 } else { 0xf5f5f5 });
        let disabled_border = theme.border.to_array();
        for (row, (color, fill)) in [(accent[0], subtle[0]), (purple, purple_fill)]
            .into_iter()
            .enumerate()
        {
            let color = button_rgb(color);
            assert_eq!(button_fill(&rest, rects[row][0]), color);
            assert_eq!(button_fill(&rest, rects[row][3]), button_rgb(fill));
            let shadow = pixel(&rest, rects[row][0].center_bottom() + egui::vec2(0.0, 1.0));
            assert!(
                shadow[..3]
                    .iter()
                    .zip(button_rgb(fill))
                    .all(|(&actual, expected)| actual.abs_diff(expected) <= 1)
            );
            for column in [1, 2] {
                assert_eq!(button_fill(&rest, rects[row][column]), surface);
                assert_button_border(&rest, rects[row][column], color);
            }
            for column in [1, 2, 3, 4, 5] {
                assert_button_text(&rest, rects[row][column], color);
            }
        }
        for row in [2, 4] {
            for column in 0..6 {
                let rect = rects[row][column];
                let expected = if column < 4 { disabled_fill } else { surface };
                assert_eq!(button_fill(&rest, rect), expected);
                if column < 4 {
                    assert_button_border(&rest, rect, disabled_border);
                }
                click_at(&mut harness, rect.center());
                assert_eq!(harness.state().1, 0);
            }
        }
        for row in [0, 3] {
            for column in 0..6 {
                let rect = rects[row][column];
                let target = rect.center();
                harness.hover_at(target);
                harness.run_steps(2);
                let hover = if row == 0 && column == 0 {
                    capture(&mut harness, "button", captures[1])
                } else {
                    harness.render().expect("render hovered button")
                };
                harness.event(Event::PointerButton {
                    pos: target,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                });
                harness.step();
                let active = if row == 0 && column == 0 {
                    capture(&mut harness, "button", captures[2])
                } else {
                    harness.render().expect("render pressed button")
                };
                let outside = pos2(510.0, 205.0);
                harness.hover_at(outside);
                harness.step();
                harness.event(Event::PointerButton {
                    pos: outside,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                });
                harness.step();
                assert_eq!(harness.state().1, 0);
                for (state, image) in [&hover, &active].into_iter().enumerate() {
                    let color = button_rgb(accent[state + 1]);
                    let fill = match (row, column) {
                        (0, 0) => color,
                        (0, 3) => button_rgb(subtle[state + 1]),
                        (_, 4) => button_rgb(subtle[state * 2]),
                        _ => surface,
                    };
                    assert_eq!(
                        button_fill(image, rect),
                        fill,
                        "row {row} column {column} state {state}"
                    );
                    if (1..=2).contains(&column) || (row == 3 && column == 0) {
                        assert_button_border(image, rect, color);
                    }
                    let text = match (row, column) {
                        (0, 0) => Color32::WHITE.to_array(),
                        (_, 3) => button_rgb(accent[0]),
                        _ => color,
                    };
                    assert_button_text(image, rect, text);
                }
            }
        }
        click_at(&mut harness, rects[0][0].center());
        assert_eq!(harness.state().1, 1);
    }
}

/// Read a CSS hex color as a GPU pixel. Example: `0xe6fffb` becomes `[230, 255, 251, 255]`.
fn button_rgb(color: u32) -> [u8; 4] {
    let [_, red, green, blue] = color.to_be_bytes();
    [red, green, blue, 255]
}

/// Sample the padded area beside the label. Example: a solid cyan button returns the cyan fill.
fn button_fill(image: &RgbaImage, bounds: egui::Rect) -> [u8; 4] {
    pixel(image, bounds.left_center() + egui::vec2(8.0, 0.0))
}

/// Find a full-color pixel along the straight top edge. Example: dashed edges have separated blue pixels.
fn assert_button_border(image: &RgbaImage, bounds: egui::Rect, color: [u8; 4]) {
    let has_border = ((bounds.left() as u32 + 10)..(bounds.right() as u32 - 10))
        .any(|x| pixel(image, pos2(x as f32, bounds.top())) == color);
    assert!(has_border, "missing border {color:?} at {bounds:?}");
}

/// Find a full-color pixel in the text region. Example: a cyan Filled label stays cyan on hover.
fn assert_button_text(image: &RgbaImage, bounds: egui::Rect, color: [u8; 4]) {
    let interior = bounds.shrink2(egui::vec2(12.0, 6.0));
    let has_text = (interior.top() as u32..interior.bottom() as u32).any(|y| {
        (interior.left() as u32..interior.right() as u32)
            .any(|x| pixel(image, pos2(x as f32, y as f32)) == color)
    });
    assert!(has_text, "missing text {color:?} at {bounds:?}");
}

/// Verify provider size and variant precedence. Example: an explicit middle number stays outlined inside a small filled scope.
#[test]
fn provider_defaults_apply_to_number_radio_segmented_and_switch() {
    let mut harness = Harness::builder()
        .with_size([480.0, 275.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .build_ui_state(
            |ui, state: &mut ([f64; 2], [usize; 5], [bool; 3], f64)| {
                white_canvas(ui);
                let (numbers, selected, toggles, slider) = state;
                ConfigProvider::new(Theme::LIGHT).show_with(
                    ui,
                    ThemeMetrics::NORMAL,
                    ComponentTokens::default(),
                    ComponentDefaults {
                        size: Some(Size::Small),
                        input_variant: Some(InputVariant::Filled),
                        ..Default::default()
                    },
                    |ui| {
                        ui.horizontal(|ui| {
                            for (index, number) in numbers.iter_mut().enumerate() {
                                let explicit = index == 1;
                                input_number_field(
                                    ui,
                                    if explicit {
                                        "Explicit number"
                                    } else {
                                        "Inherited number"
                                    },
                                    number,
                                    0.0..=100.0,
                                    InputNumberFieldOptions {
                                        size: explicit.then_some(Size::Middle),
                                        variant: explicit.then_some(InputVariant::Outlined),
                                        ..Default::default()
                                    },
                                );
                            }
                        });
                        ui.horizontal(|ui| {
                            for (index, selected) in selected[..2].iter_mut().enumerate() {
                                let explicit = index == 1;
                                let label = if explicit {
                                    "Explicit radio"
                                } else {
                                    "Inherited radio"
                                };
                                radio_buttons(
                                    ui,
                                    ui.scope_id().with(label),
                                    label,
                                    &[RadioButtonItem::new(label), RadioButtonItem::new("Second")],
                                    selected,
                                    RadioButtonOptions {
                                        size: explicit.then_some(Size::Middle),
                                        ..Default::default()
                                    },
                                );
                            }
                        });
                        ui.horizontal(|ui| {
                            for (index, selected) in selected[2..4].iter_mut().enumerate() {
                                let explicit = index == 1;
                                let label = if explicit {
                                    "Explicit segment"
                                } else {
                                    "Inherited segment"
                                };
                                segmented_with(
                                    ui,
                                    &[SegmentedItem::new(label), SegmentedItem::new("Second")],
                                    selected,
                                    SegmentedOptions {
                                        size: explicit.then_some(Size::Middle),
                                        ..Default::default()
                                    },
                                    SegmentedPresentation::default(),
                                );
                            }
                        });
                        ui.horizontal(|ui| {
                            for (index, toggle) in toggles[..2].iter_mut().enumerate() {
                                let explicit = index == 1;
                                switch_with(
                                    ui,
                                    if explicit {
                                        "Explicit switch"
                                    } else {
                                        "Inherited switch"
                                    },
                                    toggle,
                                    SwitchOptions {
                                        size: explicit.then_some(Size::Middle),
                                        ..Default::default()
                                    },
                                );
                            }
                        });
                        radio_group(
                            ui,
                            ui.scope_id().with("circular"),
                            "Circular",
                            &[RadioButtonItem::new("Circular radio")],
                            &mut selected[4],
                            RadioGroupOptions::default(),
                        );
                        slider_with(
                            ui,
                            "Volume",
                            slider,
                            0.0..=100.0,
                            SliderOptions {
                                length: Some(160.0),
                                tooltip: false,
                                ..Default::default()
                            },
                        );
                    },
                );
                switch_with(
                    ui,
                    "Switch outside",
                    &mut toggles[2],
                    SwitchOptions::default(),
                );
            },
            ([12.0, 34.0], [0; 5], [false; 3], 50.0),
        );
    for (role, label, height) in [
        (Role::SpinButton, "Inherited number", 24.0),
        (Role::SpinButton, "Explicit number", 32.0),
        (Role::RadioButton, "Inherited radio", 24.0),
        (Role::RadioButton, "Explicit radio", 32.0),
        (Role::RadioButton, "Inherited segment", 20.0),
        (Role::RadioButton, "Explicit segment", 28.0),
        (Role::Switch, "Explicit switch", 22.0),
        (Role::Switch, "Switch outside", 22.0),
        (Role::RadioButton, "Circular radio", 22.0),
        (Role::Slider, "Volume", 24.0),
    ] {
        assert_eq!(
            harness.get_by_role_and_label(role, label).rect().height(),
            height,
            "{label}"
        );
    }
    let frame = capture(
        &mut harness,
        "config-provider",
        "21-inherited-control-options",
    );
    let inherited_switch = harness
        .get_by_role_and_label(Role::Switch, "Inherited switch")
        .rect();
    let track_x = inherited_switch.left() + 17.0;
    let track_pixels = (inherited_switch.top() as u32..inherited_switch.bottom().ceil() as u32)
        .filter(|y| pixel(&frame, pos2(track_x, *y as f32))[0] < 245)
        .count();
    assert_eq!(track_pixels, 16);
    for (label, color) in [
        ("Inherited number", Theme::LIGHT.disabled_fill),
        ("Explicit number", Color32::WHITE),
    ] {
        let field = harness
            .get_by_role_and_label(Role::SpinButton, label)
            .rect();
        assert_eq!(
            pixel(&frame, pos2(field.right() - 8.0, field.center().y)),
            color.to_array(),
            "{label}"
        );
    }
    let toggle = harness
        .get_by_label("Inherited switch")
        .rect()
        .left_center()
        + egui::vec2(12.0, 0.0);
    click_at(&mut harness, toggle);
    assert!(harness.state().2[0]);
}

/// Compare Chinese spacing and verify delayed progress. Example: double-click while pending, then block clicks.
#[test]
fn button_spaces_two_chinese_characters_and_delays_the_custom_loading_icon() {
    let mut harness = Harness::builder()
        .with_size([350.0, 120.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(|ctx| {
            platform_font(ctx);
            ctx.add_font_provider(std::sync::Arc::new(
                egui_system_font_provider::SystemFontProvider::new(),
            ));
        })
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, model: &mut (bool, usize)| {
                white_canvas(ui);
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                ui.horizontal(|ui| {
                    ui.add(Button::new("部署"));
                    ui.push_id("explicit", |ui| {
                        ui.add(Button::new("部署").auto_insert_space(false));
                    });
                    ui.add(Button::new("部署").variant(ButtonVariant::Text));
                });
                ui.horizontal(|ui| {
                    let sync = OfficialIcon::find("sync", IconStyle::Outlined).unwrap();
                    let power = OfficialIcon::find("poweroff", IconStyle::Outlined).unwrap();
                    if ui
                        .add(
                            Button::primary("Load")
                                .icon(power, IconPlacement::End)
                                .loading(model.0)
                                .loading_delay(Duration::from_millis(240))
                                .loading_icon(sync, true),
                        )
                        .clicked()
                    {
                        model.0 = true;
                        model.1 += 1;
                    }
                    ui.add(Button::primary("Default").loading(true));
                });
            },
            (false, 0),
        );
    let load = harness.get_by_role_and_label(Role::Button, "Load").rect();
    let chinese = harness.get_all_by_label("部署").collect::<Vec<_>>();
    assert_eq!(chinese.len(), 3);
    assert!(chinese[0].rect().width() > chinese[1].rect().width());
    assert_eq!(chinese[1].rect().width(), chinese[2].rect().width());
    drop(chinese);
    let before = capture(&mut harness, "button", "21-chinese-and-loading-ready");
    click_at(&mut harness, load.center());
    click_at(&mut harness, load.center());
    assert_eq!(*harness.state(), (true, 2));

    harness.run_steps(22);
    click_at(&mut harness, load.center());
    assert_eq!(*harness.state(), (true, 2));
    let active = capture(&mut harness, "button", "22-custom-loading-icon-end");
    harness.run_steps(9);
    let rotated = capture(&mut harness, "button", "23-custom-loading-icon-rotated");
    let min_x = (load.right() - 30.0) as u32;
    let max_x = (load.right() - 16.0) as u32;
    let y = load.center().y as u32;
    assert!((min_x..max_x).any(|x| before.get_pixel(x, y) != active.get_pixel(x, y)));
    assert!((min_x..max_x).any(|x| active.get_pixel(x, y) != rotated.get_pixel(x, y)));
    harness.hover_at(pos2(300.0, 100.0));
    harness.run_steps(2);
    let resting = capture(&mut harness, "button", "27-custom-loading-icon-resting");
    assert_ne!(
        active.get_pixel(min_x, y - 8),
        resting.get_pixel(min_x, y - 8)
    );

    harness.state_mut().0 = false;
    harness.run_steps(2);
    click_at(&mut harness, load.center());
    assert_eq!(*harness.state(), (true, 3));
}

/// Verify the click halo expands and fades. Example: click Primary, then advance two seconds.
#[test]
fn button_click_wave_expands_and_fades() {
    let mut harness = Harness::builder()
        .with_size([350.0, 100.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, count: &mut usize| {
                white_canvas(ui);
                if ui.add(Button::primary("Wave")).clicked() {
                    *count += 1;
                }
            },
            0,
        );
    let button = harness.get_by_label("Wave").rect();
    let outside = pos2(button.center().x, button.top() - 4.0);
    click_at(&mut harness, button.center());
    assert_eq!(*harness.state(), 1);
    harness.run_steps(8);
    let expanding = capture(&mut harness, "button", "28-click-wave-expanding");
    assert_ne!(pixel(&expanding, outside), Color32::WHITE.to_array());
    harness.run_steps(125);
    let faded = capture(&mut harness, "button", "29-click-wave-faded");
    assert_eq!(pixel(&faded, outside), Color32::WHITE.to_array());
}

/// Exercise an official half-star rating. Example: pointer 3.5 → keyboard 4 → pointer clears.
#[test]
fn rate_selects_and_paints_half_stars() {
    let mut harness = Harness::builder()
        .with_size([350.0, 125.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, rating| {
                white_canvas(ui);
                rate_with(
                    ui,
                    5,
                    rating,
                    RateOptions {
                        allow_half: true,
                        ..Default::default()
                    },
                );
            },
            2.5,
        );
    let third = harness.get_by_label("Rate 3").rect();
    let initial = capture(&mut harness, "rate", "21-half-stars");
    let yellow = [250, 219, 20, 255];
    let y = third.center().y as u32;
    let middle = third.center().x as u32;
    assert_eq!(initial.get_pixel(middle - 2, y).0, yellow);
    assert_ne!(initial.get_pixel(middle + 2, y).0, yellow);
    let fourth = harness.get_by_label("Rate 4").rect();
    let half = pos2(fourth.left() + 3.0, fourth.center().y);
    harness.hover_at(half);
    harness.run_steps(20);
    assert_eq!(*harness.state(), 2.5);
    let preview = capture(&mut harness, "rate", "22-half-star-hover");
    assert_eq!(preview.get_pixel(fourth.center().x as u32 - 2, y).0, yellow);
    click_at(&mut harness, half);
    assert_eq!(*harness.state(), 3.5);
    harness.key_press(Key::ArrowRight);
    harness.run_steps(2);
    assert_eq!(*harness.state(), 4.0);
    harness.key_press(Key::ArrowLeft);
    harness.run_steps(2);
    assert_eq!(*harness.state(), 3.5);
    click_at(&mut harness, half);
    assert_eq!(*harness.state(), 0.0);
    let cleared = capture(&mut harness, "rate", "23-cleared");
    assert!(!cleared.pixels().any(|pixel| pixel.0 == yellow));
}

/// Verify vertical layout and keyboard navigation. Example: Day ↓ skips disabled Week and selects Month.
#[test]
fn segmented_skips_disabled_items_and_animates_the_thumb() {
    let mut harness = Harness::builder()
        .with_size([350.0, 155.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, active| {
                white_canvas(ui);
                ui.set_max_width(160.0);
                let choices = [
                    SegmentedItem::new("Day"),
                    SegmentedItem {
                        disabled: true,
                        ..SegmentedItem::new("Week")
                    },
                    SegmentedItem::new("Month"),
                ];
                segmented_with(
                    ui,
                    &choices,
                    active,
                    SegmentedOptions {
                        size: Some(Size::Small),
                        vertical: true,
                        block: true,
                        round: true,
                        disabled: false,
                    },
                    SegmentedPresentation::default(),
                );
            },
            0,
        );

    let day = harness
        .get_by_role_and_label(Role::RadioButton, "Day")
        .rect();
    let week = harness
        .get_by_role_and_label(Role::RadioButton, "Week")
        .rect();
    let month = harness
        .get_by_role_and_label(Role::RadioButton, "Month")
        .rect();
    assert_eq!(day.height(), 20.0);
    assert_eq!(day.width(), 156.0);
    assert_eq!(day.bottom(), week.top());
    assert_eq!(week.bottom(), month.top());
    click_at(&mut harness, week.center());
    assert_eq!(*harness.state(), 0);
    harness.key_press(Key::Tab);
    harness.run_steps(2);
    assert!(harness.get_by_label("Day").is_focused());
    let from = capture(&mut harness, "segmented", "21-vertical-disabled");
    harness.key_press(Key::ArrowDown);
    harness.run_steps(9);
    assert_eq!(*harness.state(), 2);
    assert!(harness.get_by_label("Month").is_focused());
    let moving = capture(&mut harness, "segmented", "22-moving-thumb");
    let white = Color32::WHITE.to_array();
    let at_week = pos2(week.right() - 20.0, week.center().y);
    assert_ne!(pixel(&from, at_week), white);
    assert_eq!(pixel(&moving, at_week), white);
    harness.run_steps(24);
    let after = capture(&mut harness, "segmented", "23-keyboard-focus");
    assert_ne!(pixel(&after, at_week), white);
    assert_eq!(pixel(&after, pos2(at_week.x, month.center().y)), white);
    harness.key_press(Key::ArrowDown);
    harness.run_steps(2);
    assert_eq!(*harness.state(), 0);
}

/// Verify Switch arrows, sizing and loading. Example: Right checks the small switch.
#[test]
fn switch_animates_keyboard_changes_and_blocks_loading_clicks() {
    let mut harness = Harness::builder()
        .with_size([350.0, 125.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, model| {
                white_canvas(ui);
                let (active, loading) = model;
                switch_with(
                    ui,
                    "Compact",
                    active,
                    SwitchOptions {
                        small: true,
                        checked_label: "1",
                        unchecked_label: "0",
                        ..Default::default()
                    },
                );
                switch_with(
                    ui,
                    "Loading",
                    loading,
                    SwitchOptions {
                        loading: true,
                        ..Default::default()
                    },
                );
            },
            (false, true),
        );
    let compact = harness
        .get_by_role_and_label(Role::Switch, "Compact")
        .rect();
    let loading = harness
        .get_by_role_and_label(Role::Switch, "Loading")
        .rect();
    assert!(compact.height() >= 16.0);
    assert_eq!(loading.height(), 22.0);
    click_at(
        &mut harness,
        pos2(loading.left() + 12.0, loading.center().y),
    );
    assert!(!harness.get_by_label("Loading").is_focused());
    harness.key_press(Key::Tab);
    harness.run_steps(2);
    assert!(harness.get_by_label("Compact").is_focused());
    harness.key_press(Key::ArrowRight);
    harness.run_steps(16);
    assert_eq!(*harness.state(), (true, true));
    let checked = capture(&mut harness, "switch", "21-compact-keyboard-loading");
    assert_eq!(
        pixel(&checked, pos2(compact.left() + 24.0, compact.center().y)),
        Color32::WHITE.to_array()
    );
    harness.key_press(Key::ArrowLeft);
    harness.run_steps(16);
    assert_eq!(*harness.state(), (false, true));
    let unchecked = capture(&mut harness, "switch", "22-unchecked");
    assert_eq!(
        pixel(&unchecked, pos2(compact.left() + 8.0, compact.center().y)),
        Color32::WHITE.to_array()
    );
}

/// Exercise custom art and track animation. Example: the first toggle frame blends gray with blue.
#[test]
fn switch_animates_the_track_and_draws_checked_and_unchecked_icons() {
    let mut harness = Harness::builder()
        .with_size([350.0, 100.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, checked| {
                white_canvas(ui);
                switch_with(
                    ui,
                    "Access",
                    checked,
                    SwitchOptions {
                        checked_icon: OfficialIcon::find("check", IconStyle::Outlined),
                        unchecked_icon: OfficialIcon::find("close", IconStyle::Outlined),
                        ..Default::default()
                    },
                );
            },
            false,
        );
    let rect = harness.get_by_label("Access").rect();
    let sample = pos2(rect.left() + 23.0, rect.top() + 2.0);
    let initial = capture(&mut harness, "switch", "26-icon-track-unchecked");
    harness.key_press(Key::Tab);
    harness.run_steps(2);
    harness.key_press(Key::ArrowRight);
    harness.run_steps(5);
    assert!(*harness.state());
    let moving = capture(&mut harness, "switch", "27-icon-track-transition");
    harness.run_steps(20);
    let checked = capture(&mut harness, "switch", "28-icon-track-checked");
    assert_ne!(pixel(&moving, sample), pixel(&initial, sample));
    assert_ne!(pixel(&moving, sample), pixel(&checked, sample));
    assert_eq!(
        pixel(&checked, sample),
        Theme::LIGHT.primary.normal.to_array()
    );
}

/// Preview half values while rendering per-position characters. Example: hovering the second glyph reports 1.5.
#[test]
fn rate_draws_custom_characters_and_reports_pointer_rating() {
    let mut harness = Harness::builder()
        .with_size([350.0, 100.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .build_ui_state(
            |ui, state: &mut (f64, RefCell<Vec<Option<f64>>>)| {
                white_canvas(ui);
                rate_with(
                    ui,
                    4,
                    &mut state.0,
                    RateOptions {
                        allow_half: true,
                        character: Some(&|index| (index < 2).then(|| (index + 1).to_string())),
                        character_icon: Some(&|index| {
                            OfficialIcon::find(
                                if index == 2 { "meh" } else { "smile" },
                                IconStyle::Outlined,
                            )
                        }),
                        on_hover_change: Some(&|value| state.1.borrow_mut().push(value)),
                        ..Default::default()
                    },
                );
            },
            (2.0, RefCell::new(Vec::new())),
        );
    let two = harness.get_by_label("Rate 2").rect();
    let left_half = pos2(two.left() + 3.0, two.center().y);
    capture(&mut harness, "rate", "27-custom-rate-characters");
    harness.hover_at(left_half);
    harness.run_steps(14);
    assert_eq!(harness.state().0, 2.0);
    assert_eq!(*harness.state().1.borrow(), [Some(1.5)]);
    capture(&mut harness, "rate", "28-custom-rate-half-preview");
    harness.hover_at(pos2(300.0, 75.0));
    harness.run_steps(4);
    assert_eq!(*harness.state().1.borrow(), [Some(1.5), None]);
}

/// Verify accessibility and interaction in basic controls. Example: Enter opens a focused panel.
#[test]
fn choices_report_disabled_and_mixed_states_and_disclosure_expands() {
    let mut harness = Harness::builder()
        .with_size([350.0, 190.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .build_ui_state(
            |ui, model| {
                white_canvas(ui);
                let (disabled, partial, selected) = model;
                ui.add_enabled_ui(false, |ui| {
                    checkbox_with(ui, "Disabled", disabled, false, CheckboxStyle::default());
                });
                checkbox_with(ui, "Mixed", partial, !*partial, CheckboxStyle::default());
                radio(ui, &["Low", "Medium", "High"], selected);
                collapse(ui, egui::Id::unique("details"), "Details", |ui| {
                    typography(ui, TextKind::Body, "Additional details");
                });
            },
            (true, false, 0),
        );
    let disabled = harness.get_by_label("Disabled").rect();
    let mixed = harness.get_by_label("Mixed").rect();
    let before = capture(&mut harness, "checkbox", "21-disabled-and-mixed");
    assert_eq!(
        pixel(&before, pos2(mixed.left() + 8.0, mixed.center().y)),
        [22, 119, 255, 255]
    );
    assert_ne!(
        pixel(&before, pos2(disabled.left() + 8.0, disabled.center().y)),
        [22, 119, 255, 255]
    );
    click_at(&mut harness, disabled.center());
    assert!(harness.state().0);
    click_at(&mut harness, mixed.center());
    assert!(harness.state().1);
    harness.key_press(Key::Tab);
    harness.run_steps(2);
    assert!(harness.get_by_label("Low").is_focused());
    harness.key_press(Key::ArrowLeft);
    harness.run_steps(2);
    assert_eq!(harness.state().2, 2);
    assert!(harness.get_by_label("High").is_focused());
    capture(&mut harness, "radio", "21-wrapped-keyboard-focus");
    harness.key_press(Key::Tab);
    harness.run_steps(2);
    assert!(harness.get_by_label("Details").is_focused());
    harness.key_press(Key::Enter);
    harness.run_steps(2);
    assert!(harness.query_by_value("Additional details").is_some());
    capture(&mut harness, "collapse", "21-keyboard-expanded");
    harness.key_press(Key::Enter);
    harness.run_steps(2);
    assert!(harness.query_by_value("Additional details").is_none());
}

/// Drive a controlled Checkbox group with mouse and keyboard. Example: selecting Pear sorts it between Apple and Orange.
#[test]
fn checkbox_group_toggles_all_and_orders_values() {
    let mut harness = Harness::builder()
        .with_size([350.0, 190.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(platform_font)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, selected| {
                white_canvas(ui);
                let choices = [
                    CheckboxOption::new("apple", "Apple"),
                    CheckboxOption {
                        title: Some("Seasonal fruit"),
                        ..CheckboxOption::new("pear", "Pear")
                    },
                    CheckboxOption::new("orange", "Orange"),
                ];
                let mut all = selected[0].len() == choices.len();
                let mixed = !all && !selected[0].is_empty();
                if checkbox_with(ui, "Check all", &mut all, mixed, CheckboxStyle::default())
                    .changed()
                {
                    selected[0] = if all {
                        choices.iter().map(|option| option.value).collect()
                    } else {
                        Vec::new()
                    };
                }
                ui.add_space(12.0);
                egui_antd::divider(ui, None);
                ui.add_space(12.0);
                checkbox_group(
                    ui,
                    egui::Id::unique("fruits-enabled"),
                    "Fruits",
                    &choices,
                    &mut selected[0],
                    false,
                );
                ui.add_space(20.0);
                let disabled_choices = [
                    CheckboxOption::new("apple", "Locked Apple"),
                    CheckboxOption {
                        disabled: Some(false),
                        ..CheckboxOption::new("pear", "Editable Pear")
                    },
                    CheckboxOption::new("orange", "Locked Orange"),
                ];
                checkbox_group(
                    ui,
                    egui::Id::unique("fruits-disabled"),
                    "Restricted fruits",
                    &disabled_choices,
                    &mut selected[1],
                    true,
                );
            },
            [vec!["apple", "orange"], vec!["apple"]],
        );
    let group = harness.get_by_role_and_label(Role::Group, "Fruits");
    assert!(group.get_by_label("Apple").rect().height() >= 22.0);
    assert_eq!(
        harness
            .get_by_label("Check all")
            .accesskit_node()
            .data()
            .toggled(),
        Some(egui::accesskit::Toggled::Mixed)
    );
    capture(&mut harness, "checkbox", "22-group-mixed");

    let master = harness.get_by_label("Check all").rect().center();
    click_at(&mut harness, master);
    assert_eq!(harness.state()[0], ["apple", "pear", "orange"]);
    click_at(&mut harness, master);
    assert!(harness.state()[0].is_empty());

    let orange = harness.get_by_label("Orange").rect().center();
    click_at(&mut harness, orange);
    assert_eq!(harness.state()[0], ["orange"]);
    let pear = harness.get_by_label("Pear").rect().center();
    harness.hover_at(pear);
    harness.run_steps(20);
    let tooltip = harness
        .get_by_label("Pear")
        .accesskit_node()
        .data()
        .description();
    assert_eq!(tooltip, Some("Seasonal fruit"));
    capture(&mut harness, "checkbox", "26-choice-title");
    click_at(&mut harness, pear);
    assert_eq!(harness.state()[0], ["pear", "orange"]);

    let locked = harness.get_by_label("Locked Apple");
    assert!(locked.accesskit_node().is_disabled());
    let locked_center = locked.rect().center();
    click_at(&mut harness, locked_center);
    assert_eq!(harness.state()[1], ["apple"]);
    click_at(&mut harness, orange);
    harness.key_press(Key::Tab);
    harness.run_steps(2);
    assert!(harness.get_by_label("Editable Pear").is_focused());
    harness.key_press(Key::Space);
    harness.run_steps(2);
    assert_eq!(harness.state()[1], ["apple", "pear"]);
    capture(&mut harness, "checkbox", "23-group-keyboard");
}

/// Exercise joined radio buttons. Example: Right skips the disabled middle option.
#[test]
fn radio_buttons_skip_disabled_and_paint_the_solid_selection() {
    let mut harness = Harness::builder()
        .with_size([350.0, 190.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(platform_font)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, selected| {
                white_canvas(ui);
                let items = [
                    RadioButtonItem::new("Apple"),
                    RadioButtonItem {
                        label: "Pear",
                        disabled: true,
                    },
                    RadioButtonItem::new("Orange"),
                ];
                radio_buttons(
                    ui,
                    egui::Id::unique("fruits radio"),
                    "Fruits",
                    &items,
                    &mut selected[0],
                    RadioButtonOptions {
                        solid: true,
                        block: true,
                        ..Default::default()
                    },
                );
                ui.add_space(12.0);
                let items = [
                    RadioButtonItem::new("Daily"),
                    RadioButtonItem::new("Weekly"),
                ];
                radio_buttons(
                    ui,
                    egui::Id::unique("cadence radio"),
                    "Schedule",
                    &items,
                    &mut selected[1],
                    RadioButtonOptions {
                        vertical: true,
                        size: Some(Size::Small),
                        ..Default::default()
                    },
                );
            },
            [0, 0],
        );
    let apple = harness.get_by_label("Apple").rect();
    let pear = harness.get_by_label("Pear").rect();
    let orange = harness.get_by_label("Orange").rect();
    assert!((apple.right() - pear.left() - 1.0).abs() < 0.1);
    assert_eq!(apple.height(), 32.0);
    click_at(&mut harness, pear.center());
    assert_eq!(harness.state()[0], 0);
    harness.key_press(Key::Tab);
    harness.run_steps(2);
    assert!(harness.get_by_label("Apple").is_focused());
    harness.key_press(Key::ArrowRight);
    harness.run_steps(2);
    assert!(harness.get_by_label("Orange").is_focused());
    assert_eq!(harness.state()[0], 2);
    assert_eq!(
        pixel(
            &capture(&mut harness, "radio", "22-button-solid-keyboard"),
            pos2(orange.left() + 8.0, orange.center().y)
        ),
        [22, 119, 255, 255]
    );
    harness.key_press(Key::Tab);
    harness.run_steps(2);
    assert!(harness.get_by_label("Daily").is_focused());
    harness.key_press(Key::ArrowDown);
    harness.run_steps(2);
    assert_eq!(harness.state()[1], 1);
    let weekly = harness.get_by_label("Weekly").rect();
    assert_eq!(weekly.height(), 24.0);
    capture(&mut harness, "radio", "23-vertical-outline");
}

/// Drive the ordinary block radio group. Example: Down skips Pear and selects Orange.
#[test]
fn radio_group_uses_full_width_and_skips_disabled_vertical_options() {
    let mut harness = Harness::builder()
        .with_size([350.0, 155.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .build_ui_state(
            |ui, selected| {
                white_canvas(ui);
                let choices = [
                    RadioButtonItem::new("Apple"),
                    RadioButtonItem {
                        disabled: true,
                        ..RadioButtonItem::new("Pear")
                    },
                    RadioButtonItem::new("Orange"),
                ];
                radio_group(
                    ui,
                    egui::Id::unique("fruit radios"),
                    "Fruit",
                    &choices,
                    selected,
                    RadioGroupOptions {
                        vertical: true,
                        block: true,
                        size: Size::Large,
                        ..Default::default()
                    },
                );
                ui.add(Button::new("Continue"));
            },
            0,
        );
    let apple = harness.get_by_label("Apple").rect();
    let pear = harness.get_by_label("Pear").rect();
    let orange = harness.get_by_label("Orange").rect();
    assert_eq!(apple.width(), 334.0);
    assert_eq!(apple.height(), 22.0);
    assert_eq!(pear.top() - apple.bottom(), 8.0);
    assert_eq!(orange.top() - pear.bottom(), 8.0);
    assert!(harness.get_by_label("Pear").accesskit_node().is_disabled());
    click_at(&mut harness, pear.center());
    assert_eq!(*harness.state(), 0);
    harness.key_press(Key::Tab);
    harness.run_steps(2);
    assert!(harness.get_by_label("Apple").is_focused());
    harness.key_press(Key::ArrowDown);
    harness.run_steps(2);
    assert_eq!(*harness.state(), 2);
    assert!(harness.get_by_label("Orange").is_focused());
    capture(&mut harness, "radio", "26-circular-block-keyboard");
    harness.key_press(Key::Tab);
    harness.run_steps(2);
    assert!(harness.get_by_label("Continue").is_focused());
    click_at(&mut harness, pos2(apple.right() - 3.0, apple.center().y));
    assert_eq!(*harness.state(), 0);
}

/// Paint the selected interval from a supplied origin. Example: Left moves 60 to 40 across the origin.
#[test]
fn slider_dots_and_start_point_follow_the_selected_interval() {
    let mut harness = Harness::builder()
        .with_size([350.0, 100.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, value| {
                white_canvas(ui);
                slider_with(
                    ui,
                    "Offset",
                    value,
                    0.0..=100.0,
                    SliderOptions {
                        step: Some(20.0),
                        start_point: Some(40.0),
                        dots: true,
                        length: Some(212.0),
                        tooltip: false,
                        ..Default::default()
                    },
                );
            },
            60.0,
        );
    let bounds = harness.get_by_label("Offset").rect();
    let center = bounds.center();
    let image = capture(&mut harness, "slider", "60-dots-start-point");
    assert_eq!(pixel(&image, center), [145, 202, 255, 255]);
    assert_eq!(
        pixel(&image, pos2(center.x - 41.0, center.y)),
        [245, 245, 245, 255]
    );
    assert_eq!(pixel(&image, pos2(center.x - 60.0, center.y)), [255; 4]);
    harness.key_press(Key::Tab);
    harness.run_steps(2);
    harness.key_press(Key::ArrowLeft);
    harness.run_steps(2);
    assert_eq!(*harness.state(), 40.0);
    harness.key_press(Key::ArrowLeft);
    harness.run_steps(2);
    assert_eq!(*harness.state(), 20.0);
    capture(&mut harness, "slider", "61-origin-after-keyboard");
}

/// Activate the label itself across slider variants. Example: the edge of a long mark still selects 37.
#[test]
fn slider_mark_text_selects_its_value_across_slider_variants() {
    let mut harness = Harness::builder()
        .with_size([350.0, 180.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .build_ui_state(
            |ui, values: &mut (f64, [f64; 2], Vec<f64>)| {
                white_canvas(ui);
                let marks = [SliderMark {
                    value: 37.0,
                    label: "37°C normal temperature",
                }];
                let options = || SliderOptions {
                    marks: &marks,
                    length: Some(212.0),
                    tooltip: false,
                    ..Default::default()
                };
                slider_with(
                    ui,
                    "Temperature",
                    &mut values.0,
                    0.0..=100.0,
                    SliderOptions {
                        mark_format: Some(&|_| {
                            Some(egui::text::TextFormat::simple(
                                egui::FontId::proportional(18.0),
                                Color32::from_rgb(255, 85, 0),
                            ))
                        }),
                        ..options()
                    },
                );
                slider_range(ui, ["Low", "High"], &mut values.1, 0.0..=100.0, options());
                slider_points(
                    ui,
                    "Point",
                    &mut values.2,
                    0.0..=100.0,
                    SliderPointsOptions {
                        slider: options(),
                        editable: true,
                        ..Default::default()
                    },
                );
            },
            (10.0, [0.0, 100.0], vec![0.0, 100.0]),
        );
    let bounds = harness.get_by_label("Temperature").rect();
    let label_edge = bounds.left() + 6.0 + 200.0 * 0.37 + 56.0;
    for row in 0..3 {
        click_at(
            &mut harness,
            pos2(label_edge, bounds.top() + 28.0 + row as f32 * 45.0),
        );
    }
    assert_eq!(harness.state().0, 37.0);
    assert_eq!(harness.state().1, [37.0, 100.0]);
    assert_eq!(harness.state().2, vec![0.0, 37.0, 100.0]);
    let styled = capture(&mut harness, "slider", "73-styled-mark");
    assert!(
        (bounds.bottom() as u32 - 20..bounds.bottom() as u32).any(|y| {
            (bounds.left() as u32..bounds.right() as u32).any(|x| {
                let [red, green, blue, _] = styled.get_pixel(x, y).0;
                red > 200 && green < 150 && blue < 85
            })
        })
    );
}

/// Separate live edits and commits while verifying controlled tooltip pixels. Example: drag to 70, then release once.
#[test]
fn slider_commits_on_release_and_honors_controlled_tooltips() {
    let mut harness = Harness::builder()
        .with_size([350.0, 180.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, model: &mut (f64, [f64; 2], Vec<f64>, bool, RefCell<Vec<Vec<f64>>>)| {
                white_canvas(ui);
                ui.add_space(45.0);
                let (single, range, points, open, commits) = model;
                let record = |values: &[f64]| commits.borrow_mut().push(values.to_vec());
                let options = || SliderOptions {
                    tooltip_open: Some(*open),
                    length: Some(212.0),
                    on_change_complete: Some(&record),
                    ..Default::default()
                };
                slider_with(ui, "Volume", single, 0.0..=100.0, options());
                ui.add_space(21.0);
                slider_range(ui, ["Start", "End"], range, 0.0..=100.0, options());
                ui.add_space(21.0);
                slider_points(
                    ui,
                    "Point",
                    points,
                    0.0..=100.0,
                    SliderPointsOptions {
                        slider: options(),
                        ..Default::default()
                    },
                );
            },
            (
                20.0,
                [25.0, 75.0],
                vec![20.0, 50.0, 80.0],
                true,
                RefCell::new(Vec::new()),
            ),
        );
    harness.run_steps(8);
    let open = capture(&mut harness, "slider", "66-controlled-tooltips-open");
    let bounds = harness.get_by_label("Volume").rect();
    let start = pos2(bounds.left() + 6.0 + 40.0, bounds.center().y);
    assert_eq!(
        pixel(&open, start + egui::vec2(10.0, -28.0)),
        [46, 46, 46, 255]
    );
    click_at(&mut harness, pos2(320.0, 20.0));
    harness.key_press(Key::Escape);
    harness.run_steps(2);
    let still_open = capture(
        &mut harness,
        "slider",
        "72-controlled-tooltip-ignores-dismissal",
    );
    assert_eq!(
        pixel(&still_open, start + egui::vec2(10.0, -28.0)),
        [46, 46, 46, 255]
    );
    harness.state_mut().3 = false;
    harness.hover_at(start);
    harness.run_steps(12);
    let closed = capture(&mut harness, "slider", "67-controlled-tooltips-closed");
    assert_eq!(pixel(&closed, start + egui::vec2(10.0, -28.0)), [255; 4]);

    harness.event(Event::PointerButton {
        pos: start,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    harness.run_steps(2);
    let destination = start + egui::vec2(100.0, 0.0);
    harness.hover_at(destination);
    harness.run_steps(3);
    assert_eq!(harness.state().0, 70.0);
    assert!(harness.state().4.borrow().is_empty());
    harness.event(Event::PointerButton {
        pos: destination,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    harness.run_steps(2);
    assert_eq!(*harness.state().4.borrow(), vec![vec![70.0]]);
    harness.event(Event::Key {
        key: Key::ArrowRight,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    harness.run_steps(2);
    assert_eq!(harness.state().0, 71.0);
    assert_eq!(harness.state().4.borrow().len(), 1);
    harness.event(Event::Key {
        key: Key::ArrowRight,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    harness.run_steps(2);
    assert_eq!(*harness.state().4.borrow(), vec![vec![70.0], vec![71.0]]);

    let low = harness.get_by_label("Start").rect().center();
    click_at(&mut harness, low + egui::vec2(18.0, 0.0));
    let point = harness.get_by_label("Point 2").rect().center();
    click_at(&mut harness, point + egui::vec2(18.0, 0.0));
    assert_eq!(
        *harness.state().4.borrow(),
        vec![
            vec![70.0],
            vec![71.0],
            vec![34.0, 75.0],
            vec![20.0, 59.0, 80.0]
        ],
    );
    capture(&mut harness, "slider", "68-pointer-and-keyboard-commits");
}

/// Verify counted text fields keep their visible limits and expose normal edit behavior.
#[test]
fn input_counts_and_clamps_typing_with_affixes() {
    let mut harness = Harness::builder()
        .with_size([350.0, 140.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(platform_font)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, texts| {
                white_canvas(ui);
                ui.add(
                    Input::new(&mut texts[0])
                        .width(210.0)
                        .prefix("#")
                        .suffix("px")
                        .show_count(true)
                        .max_length(5),
                )
                .accessible_name("Short note");
                ui.add(
                    Input::new(&mut texts[1])
                        .width(210.0)
                        .multiline(2)
                        .show_count(true)
                        .max_length(20),
                )
                .accessible_name("Long note");
            },
            [String::new(), String::from("Project")],
        );
    capture(&mut harness, "input", "31-count-initial");
    let rect = harness.get_by_label("Short note").rect();
    click_at(&mut harness, rect.center());
    harness.event(Event::Text("abcdef".into()));
    harness.run_steps(2);
    assert_eq!(harness.state()[0], "abcde");
    let image = capture(&mut harness, "input", "32-count-at-limit");
    let suffix_has_text = (rect.center().y as u32 - 6..rect.center().y as u32 + 7).any(|y| {
        (rect.right() as u32 - 33..rect.right() as u32 - 10)
            .any(|x| image.get_pixel(x, y).0[0] < 175)
    });
    assert!(
        suffix_has_text,
        "count and suffix should paint at the trailing edge"
    );
}

/// Clear with Tab and Space, then confirm the pointer-only and disabled variants. Example: Tab skips the second clear action.
#[test]
fn input_clear_uses_configured_tab_order_and_restores_editor_focus() {
    let mut harness = Harness::builder()
        .with_size([350.0, 185.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .build_ui_state(
            |ui, values: &mut [String; 3]| {
                white_canvas(ui);
                let [name, notes, locked] = values;
                ui.add(Input::new(name).width(220.0).allow_clear("Clear name"))
                    .accessible_name("Name");
                ui.add(
                    Input::new(notes)
                        .width(220.0)
                        .multiline(2)
                        .allow_clear("Clear notes")
                        .clear_tab_stop(false),
                )
                .accessible_name("Notes");
                ui.add(
                    Input::new(locked)
                        .width(220.0)
                        .allow_clear("Clear locked")
                        .enabled(false),
                )
                .accessible_name("Locked");
                ui.add(Button::new("Continue"));
            },
            [
                "Chloe".into(),
                "Project notes".into(),
                "Locked value".into(),
            ],
        );
    assert!(harness.query_by_label("Clear locked").is_none());
    harness.key_press(Key::Tab);
    harness.run_steps(2);
    assert!(harness.get_by_label("Name").is_focused());
    harness.key_press(Key::Tab);
    harness.run_steps(2);
    let clear = harness.get_by_label("Clear name");
    assert!(clear.is_focused());
    let center = clear.rect().center();
    let focused = capture(&mut harness, "input", "55-clear-keyboard-focus");
    let above = pos2(center.x, center.y - 8.0);
    assert_eq!(
        pixel(&focused, above),
        Theme::LIGHT.primary.background_active.to_array()
    );
    harness.key_press(Key::Space);
    harness.run_steps(2);
    assert!(harness.state()[0].is_empty());
    assert!(harness.get_by_label("Name").is_focused());
    assert!(harness.query_by_label("Clear name").is_none());

    harness.key_press(Key::Tab);
    harness.run_steps(2);
    assert!(harness.get_by_label("Notes").is_focused());
    harness.key_press(Key::Tab);
    harness.run_steps(2);
    assert!(harness.get_by_label("Continue").is_focused());
    assert_eq!(harness.state()[1], "Project notes");
    let clear_notes = harness.get_by_label("Clear notes").rect().center();
    click_at(&mut harness, clear_notes);
    assert!(harness.state()[1].is_empty());
    assert!(harness.get_by_label("Notes").is_focused());
    assert_eq!(harness.state()[2], "Locked value");
    capture(&mut harness, "input", "56-clear-pointer-only-and-disabled");
}

/// Verify that clearing a numeric input preserves its empty state. Example: clear 5, then submit 7.
#[test]
fn input_number_optional_clears_and_reports_enter() {
    let mut harness = Harness::builder()
        .with_size([350.0, 110.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .build_ui_state(
            |ui, state: &mut (Option<f64>, RefCell<Vec<Option<f64>>>)| {
                white_canvas(ui);
                input_number_optional(
                    ui,
                    "Seats",
                    &mut state.0,
                    0.0..=10.0,
                    InputNumberFieldOptions {
                        width: 156.0,
                        hide_label: true,
                        placeholder: "Enter seats",
                        clear_label: Some("Clear seats"),
                        on_press_enter: Some(&|value| state.1.borrow_mut().push(value)),
                        ..Default::default()
                    },
                );
            },
            (Some(5.0), RefCell::new(Vec::new())),
        );
    let clear = harness.get_by_label("Clear seats").rect();
    click_at(&mut harness, clear.center());
    assert_eq!(harness.state().0, None);
    assert!(harness.get_by_label("Seats").is_focused());
    capture(&mut harness, "input-number", "49-optional-cleared");
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert_eq!(*harness.state().1.borrow(), [None]);
    harness.event(Event::Text("7".into()));
    harness.run_steps(3);
    assert_eq!(harness.state().0, Some(7.0));
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert_eq!(*harness.state().1.borrow(), [None, Some(7.0)]);
    capture(&mut harness, "input-number", "50-optional-enter");
}

/// Exercise exact stepping and clearing in the same field. Example: a wheel step adds 0.00000000000001.
#[test]
fn decimal_spinner_preserves_digits_and_separates_clear_from_steppers() {
    let mut harness =
        Harness::builder()
            .with_size([430.0, 120.0])
            .with_theme(egui::Theme::Light)
            .with_render_cursor(false)
            .with_context_setup(platform_font)
            .build_ui_state(
                |ui, state: &mut (Option<Decimal>, RefCell<Vec<String>>)| {
                    white_canvas(ui);
                    let step = "0.00000000000001".parse::<Decimal>().unwrap();
                    input_decimal_with(
                        ui,
                        egui::Id::unique("precise spinner"),
                        "Precise",
                        &mut state.0,
                        DecimalInputOptions {
                            step: &step,
                            min: Some(&Decimal::from(0)),
                            max: Some(&Decimal::from(10)),
                            precision: None,
                            enabled: true,
                            controls: true,
                            clear_label: Some("Clear precise"),
                        },
                        DecimalFieldOptions {
                            width: 300.0,
                            hide_label: true,
                            size: Some(Size::Large),
                            variant: Some(InputVariant::Filled),
                            status: InputStatus::Warning,
                            placeholder: "Enter an exact value",
                            suffix: "kg",
                            mode: InputNumberMode::Spinner,
                            change_on_wheel: true,
                            decimal_separator: Some(','),
                            on_clear: Some(&|| state.1.borrow_mut().push("clear".into())),
                            on_press_enter: Some(&|value| {
                                state.1.borrow_mut().push(value.map_or_else(
                                    || "empty".into(),
                                    |value| value.to_plain_string(),
                                ));
                            }),
                            on_step: Some(&|step| {
                                state.1.borrow_mut().push(format!(
                                    "{:?} {} {}",
                                    step.source,
                                    step.value.to_plain_string(),
                                    step.offset.to_plain_string()
                                ));
                            }),
                            ..Default::default()
                        },
                    );
                },
                (Some(Decimal::from(1)), RefCell::new(Vec::new())),
            );
    let field = harness
        .get_by_role_and_label(Role::SpinButton, "Precise")
        .rect();
    let increase = harness.get_by_label("Increase Precise").rect();
    let clear = harness.get_by_label("Clear precise").rect();
    assert_eq!(field.height(), 40.0);
    assert!(clear.right() <= increase.left());
    capture(&mut harness, "input-number", "53-string-mode-spinner");
    click_at(&mut harness, increase.center());
    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    harness.run_steps(3);
    harness.hover_at(field.center());
    harness.run_steps(2);
    wheel_number(&mut harness, 120.0);
    assert_eq!(
        harness.state().0.as_ref().unwrap().to_plain_string(),
        "1.00000000000012"
    );
    assert_eq!(
        *harness.state().1.borrow(),
        [
            "Handler 1.00000000000001 0.00000000000001",
            "Keyboard 1.00000000000011 0.00000000000010",
            "Wheel 1.00000000000012 0.00000000000001",
        ]
    );
    capture(&mut harness, "input-number", "54-string-mode-exact-step");

    click_at(&mut harness, clear.center());
    assert_eq!(harness.state().0, None);
    assert!(harness.get_by_label("Precise").is_focused());
    assert_eq!(harness.state().1.borrow().last().unwrap(), "clear");
    capture(&mut harness, "input-number", "55-string-mode-cleared");
    harness.event(Event::Text("2,00000000000003".into()));
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    harness.run_steps(2);
    assert_eq!(
        harness.state().0.as_ref().unwrap().to_plain_string(),
        "2.00000000000003"
    );
    assert_eq!(
        harness.state().1.borrow().last().unwrap(),
        "2.00000000000003"
    );
    capture(
        &mut harness,
        "input-number",
        "56-string-mode-localized-enter",
    );
}

/// Color an advisory overflow and truncate another input after composition. Example: three words become two.
#[test]
fn input_uses_custom_count_and_formats_committed_overflow() {
    let mut harness = Harness::builder()
        .with_size([350.0, 120.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .build_ui_state(
            |ui, values: &mut [String; 2]| {
                white_canvas(ui);
                let words = |text: &str| text.split_whitespace().count();
                let display = |_: &str, count, max: Option<usize>| {
                    format!("{count} of {} words", max.unwrap())
                };
                let truncate = |text: &str, max| {
                    text.split_whitespace()
                        .take(max)
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                ui.add(
                    Input::new(&mut values[0])
                        .width(235.0)
                        .count_max(2)
                        .count_strategy(&words)
                        .count_formatter(&display),
                )
                .accessible_name("Advisory");
                ui.add(
                    Input::new(&mut values[1])
                        .width(235.0)
                        .count_max(2)
                        .count_strategy(&words)
                        .count_formatter(&display)
                        .count_exceed_formatter(&truncate),
                )
                .accessible_name("Trimmed");
            },
            [String::from("one two three"), String::new()],
        );
    let frame = capture(&mut harness, "input", "43-custom-count-overflow");
    let field = harness.get_by_label("Advisory").rect();
    for region in [
        field.left() as u32 + 10..field.left() as u32 + 115,
        field.left() as u32 + 135..field.left() as u32 + 230,
    ] {
        assert!(region.into_iter().any(|x| {
            (field.top() as u32 + 5..field.bottom() as u32 - 5).any(|y| {
                let [red, green, blue, _] = frame.get_pixel(x, y).0;
                red > 170 && red.saturating_sub(green) > 40 && red.saturating_sub(blue) > 40
            })
        }));
    }
    assert_eq!(harness.state()[0], "one two three");
    let trimmed = harness.get_by_label("Trimmed").rect();
    click_at(&mut harness, trimmed.center());
    harness.event(Event::Ime(egui::ImeEvent::Preedit {
        text: "one two three".into(),
        active_range_chars: None,
    }));
    harness.run_steps(2);
    assert_eq!(harness.state()[1], "one two three");
    harness.event(Event::Ime(egui::ImeEvent::Commit("one two three".into())));
    harness.run_steps(3);
    assert_eq!(harness.state()[1], "one two");
    capture(&mut harness, "input", "44-custom-count-trimmed");
}

/// Observe Search and Password callbacks through input events. Example: Enter precedes Search, then clear reports empty.
#[test]
fn input_specialized_callbacks_match_search_and_password_actions() {
    let mut harness = Harness::builder()
        .with_size([430.0, 165.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .build_ui_state(
            |ui, state: &mut (String, String, bool, bool, RefCell<Vec<String>>)| {
                white_canvas(ui);
                let (query, password, visible, loading, events) = state;
                input_search_with(
                    ui,
                    "Query",
                    query,
                    SearchOptions {
                        loading: *loading,
                        clear_label: Some("Clear query"),
                        on_search: Some(&|value, action| {
                            events.borrow_mut().push(match action {
                                SearchAction::Submit => format!("search {value}"),
                                SearchAction::Clear => format!("clear {value}"),
                            });
                        }),
                        on_press_enter: Some(&|value| {
                            events.borrow_mut().push(format!("enter {value}"))
                        }),
                        ..Default::default()
                    },
                );
                input_password_with(
                    ui,
                    "Key",
                    password,
                    visible,
                    PasswordOptions {
                        on_visible_change: Some(&|next| {
                            events.borrow_mut().push(format!("visible {next}"))
                        }),
                        ..Default::default()
                    },
                );
            },
            (
                "query".into(),
                "secret".into(),
                false,
                false,
                RefCell::new(Vec::new()),
            ),
        );
    let query = harness.get_by_label("Query").rect();
    click_at(&mut harness, query.center());
    harness.event(Event::Ime(egui::ImeEvent::Preedit {
        text: "ni".into(),
        active_range_chars: None,
    }));
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    harness.run_steps(2);
    assert!(harness.state().4.borrow().is_empty());
    harness.event(Event::Ime(egui::ImeEvent::Preedit {
        text: String::new(),
        active_range_chars: None,
    }));
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert_eq!(*harness.state().4.borrow(), ["enter query", "search query"]);
    assert!(harness.get_by_label("Query").is_focused());

    let button = harness.get_by_role_and_label(Role::Button, "Search").rect();
    click_at(&mut harness, button.center());
    assert_eq!(harness.state().4.borrow().last().unwrap(), "search query");
    let clear = harness.get_by_label("Clear query").rect();
    click_at(&mut harness, clear.center());
    assert_eq!(harness.state().4.borrow().last().unwrap(), "clear ");
    assert!(harness.state().0.is_empty());
    harness.state_mut().3 = true;
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    harness.run_steps(2);
    assert_eq!(harness.state().4.borrow().len(), 4);

    let field = harness.get_by_label("Key").rect();
    click_at(&mut harness, field.center());
    let eye = harness.get_by_label("Show password").rect();
    click_at(&mut harness, eye.center());
    assert!(harness.state().2);
    assert_eq!(harness.state().4.borrow().last().unwrap(), "visible true");
    capture(
        &mut harness,
        "input",
        "45-search-loading-and-password-revealed",
    );
    harness.key_press(Key::Tab);
    harness.run_steps(2);
    assert!(harness.get_by_label("Hide password").is_focused());
    harness.key_press(Key::Space);
    harness.run_steps(2);
    assert!(!harness.state().2);
    assert_eq!(harness.state().4.borrow().last().unwrap(), "visible false");
    capture(&mut harness, "input", "46-password-keyboard-hidden");
}

/// Exercise joined search options and an independently styled password. Example: clicking More never submits Search.
#[test]
fn input_specialized_presentation_joins_addon_and_styles_password() {
    let mut harness = Harness::builder()
        .with_size([430.0, 150.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .build_ui_state(
            |ui, state: &mut (String, String, bool, usize, RefCell<usize>)| {
                white_canvas(ui);
                let (query, password, visible, addon_clicks, searches) = state;
                input_search_with(
                    ui,
                    "Catalog",
                    query,
                    SearchOptions {
                        size: Some(Size::Small),
                        submit: Some("Search"),
                        addon_after: Some(&mut |ui| {
                            if ui.add(Button::new("More")).clicked() {
                                *addon_clicks += 1;
                            }
                        }),
                        on_search: Some(&|_, _| *searches.borrow_mut() += 1),
                        ..Default::default()
                    },
                );
                ui.add_space(8.0);
                input_password_with(
                    ui,
                    "Secret",
                    password,
                    visible,
                    PasswordOptions {
                        size: Some(Size::Large),
                        variant: Some(InputVariant::Filled),
                        status: InputStatus::Warning,
                        placeholder: "Enter password",
                        prefix: "@",
                        suffix: "Work",
                        ..Default::default()
                    },
                );
            },
            (
                String::from("widgets"),
                String::new(),
                false,
                0,
                RefCell::new(0),
            ),
        );
    let search = harness.get_by_label("Search").rect();
    harness.run_steps(2);
    let catalog = harness.get_by_label("Catalog").rect();
    let more = harness.get_by_label("More").rect();
    let password = harness.get_by_label("Secret").rect();
    let show = harness.get_by_label("Show password").rect();
    assert_eq!(search.height(), 24.0);
    assert_eq!(more.height(), 32.0);
    assert_eq!(catalog.height(), more.height());
    assert_eq!(catalog.top(), more.top());
    assert_eq!(search.right() - more.left(), 1.0);
    assert_eq!(password.height(), 40.0);
    // Accessibility reports the editor area, so derive the surface edge from the configured width.
    assert!(show.center().x < password.left() + 220.0 - 35.0);
    let initial = capture(&mut harness, "input", "51-search-addon-and-password-style");
    assert_eq!(
        pixel(&initial, pos2(password.left() + 48.0, password.top() + 5.0)),
        Theme::LIGHT.warning.background.to_array()
    );
    click_at(&mut harness, more.center());
    assert_eq!(harness.state().3, 1);
    assert_eq!(*harness.state().4.borrow(), 0);
    click_at(&mut harness, search.center());
    assert_eq!(*harness.state().4.borrow(), 1);
    click_at(&mut harness, show.center());
    assert!(harness.state().2);
    capture(
        &mut harness,
        "input",
        "52-search-addon-and-password-revealed",
    );
}

/// Drive wrapped text past its row cap and clear it. Example: two rows grow to four, then return to two.
#[test]
fn textarea_auto_size_caps_wrapping_and_custom_clear_restores_focus() {
    let mut harness = Harness::builder()
        .with_size([350.0, 170.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, value: &mut String| {
                white_canvas(ui);
                let close = OfficialIcon::find("close-square", IconStyle::Outlined).unwrap();
                ui.add(
                    Input::new(value)
                        .width(180.0)
                        .auto_size(2, Some(4))
                        .placeholder("Enter notes")
                        .allow_clear_icon("Clear notes", close),
                );
                ui.add(Button::new("Continue"));
            },
            String::new(),
        );
    let editor = harness.get_by_role(Role::MultilineTextInput);
    let center = editor.rect().center();
    let initial_bottom = harness.get_by_label("Continue").rect().top();
    capture(&mut harness, "input", "35-textarea-auto-size-minimum");

    click_at(&mut harness, center);
    let wrapped = "A long unbrokenrunofcharacterswillwrapoverseveralrows and keep growing.";
    harness.event(Event::Text(wrapped.to_owned()));
    harness.run_steps(4);
    assert_eq!(harness.state(), wrapped);
    let capped_bottom = harness.get_by_label("Continue").rect().top();
    assert_eq!(capped_bottom - initial_bottom, 44.0);
    capture(&mut harness, "input", "36-textarea-auto-size-wraps");

    harness.event(Event::Text("\nOne\nTwo\nThree\nFour\nFive".to_owned()));
    harness.run_steps(4);
    assert_eq!(harness.get_by_label("Continue").rect().top(), capped_bottom);
    assert!(harness.state().ends_with("Five"));
    capture(&mut harness, "input", "37-textarea-auto-size-capped");

    let clear = harness.get_by_label("Clear notes").rect();
    click_at(&mut harness, clear.center());
    assert!(harness.state().is_empty());
    assert_eq!(
        harness.get_by_label("Continue").rect().top(),
        initial_bottom
    );
    assert!(harness.get_by_role(Role::MultilineTextInput).is_focused());
    capture(&mut harness, "input", "38-textarea-auto-size-cleared");
}

/// Match the official multi-panel variants. Example: accordion keyboard activation switches bodies in one frame.
#[test]
fn collapse_groups_control_exclusive_and_independent_panels() {
    let mut harness = Harness::builder()
        .with_size([350.0, 690.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .build_ui_state(
            |ui, active| {
                white_canvas(ui);
                ui.spacing_mut().item_spacing.y = 16.0;
                for (index, prefix, style) in [
                    (0, "Accordion", CollapseStyle::Bordered),
                    (1, "Borderless", CollapseStyle::Borderless),
                    (2, "Ghost", CollapseStyle::Ghost),
                ] {
                    let labels = [
                        format!("{prefix} summary"),
                        format!("{prefix} activity"),
                        format!("{prefix} archived"),
                    ];
                    let panels = [
                        CollapsePanel::new("a", &labels[0]),
                        CollapsePanel::new("b", &labels[1]),
                        CollapsePanel {
                            disabled: true,
                            ..CollapsePanel::new("c", &labels[2])
                        },
                    ];
                    collapse_group(
                        ui,
                        egui::Id::unique(prefix),
                        &panels,
                        &mut active[index],
                        CollapseOptions {
                            accordion: index == 0,
                            style,
                            ..Default::default()
                        },
                        |ui, key| {
                            let content = match key {
                                "a" => "Project details",
                                "b" => "Recent updates",
                                _ => "Archived records",
                            };
                            typography(ui, TextKind::Body, format!("{prefix} {content}"));
                        },
                    );
                }
            },
            [vec!["a"], vec!["a"], vec!["a"]],
        );

    let summary = harness.get_by_label("Accordion summary").rect();
    assert_eq!(summary.height(), 46.0);
    let borderless = harness.get_by_label("Borderless summary").rect();
    let ghost = harness.get_by_label("Ghost summary").rect();
    let initial = capture(&mut harness, "collapse", "31-multi-panel-variants");
    assert_eq!(
        pixel(&initial, pos2(ghost.right() - 10.0, ghost.center().y)),
        [255; 4]
    );
    assert_eq!(
        pixel(
            &initial,
            pos2(borderless.right() - 10.0, borderless.center().y)
        ),
        [250, 250, 250, 255]
    );
    assert_eq!(
        pixel(&initial, pos2(summary.left() - 1.0, summary.center().y)),
        [217, 217, 217, 255]
    );
    assert_eq!(
        pixel(
            &initial,
            pos2(
                borderless.right() - 10.0,
                harness.get_by_label("Borderless activity").rect().top() - 1.0
            )
        ),
        [217, 217, 217, 255]
    );

    for name in [
        "Accordion archived",
        "Borderless archived",
        "Ghost archived",
    ] {
        let disabled = harness.get_by_label(name).rect().center();
        click_at(&mut harness, disabled);
    }
    assert!(
        harness
            .query_by_value("Accordion Archived records")
            .is_none()
    );
    assert!(
        harness
            .query_by_value("Borderless Archived records")
            .is_none()
    );
    assert!(harness.query_by_value("Ghost Archived records").is_none());
    for (index, name) in [
        "Accordion activity",
        "Borderless activity",
        "Ghost activity",
    ]
    .into_iter()
    .enumerate()
    {
        let point = harness.get_by_label(name).rect().center();
        click_at(&mut harness, point);
        assert_eq!(
            harness.state()[index],
            if index == 0 {
                vec!["b"]
            } else {
                vec!["a", "b"]
            }
        );
    }
    assert!(
        harness
            .query_by_value("Accordion Project details")
            .is_none()
    );
    assert!(harness.query_by_value("Accordion Recent updates").is_some());
    assert!(
        harness
            .query_by_value("Borderless Project details")
            .is_some()
    );
    assert!(harness.query_by_value("Ghost Recent updates").is_some());
    capture(&mut harness, "collapse", "32-accordion-and-independent");

    let point = harness.get_by_label("Accordion summary").rect().center();
    click_at(&mut harness, point);
    assert_eq!(harness.state()[0], ["a"]);
    harness.key_press(Key::Enter);
    harness.run_steps(2);
    assert!(harness.state()[0].is_empty());
    assert!(
        harness
            .query_by_value("Accordion Project details")
            .is_none()
    );
}

/// Compare independent extra actions, narrow hit targets, custom title icons, and hidden arrows.
#[test]
fn collapse_header_actions_and_trigger_regions() {
    use egui::vec2;
    use egui_antd::{
        CollapseArrowPlacement, CollapseHeader, CollapsePresentation, CollapseTrigger,
        collapse_group_presented,
    };

    let mut harness = Harness::builder()
        .with_size([540.0, 450.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .build_ui_state(
            |ui, (active, extra_clicks, end): &mut (Vec<&str>, usize, bool)| {
                white_canvas(ui);
                let panels = [
                    CollapsePanel::new("extra", "Panel with extra action"),
                    CollapsePanel::new("header", "Title or arrow"),
                    CollapsePanel::new("icon", "Arrow only"),
                    CollapsePanel {
                        show_arrow: false,
                        ..CollapsePanel::new("plain", "No arrow")
                    },
                    CollapsePanel::new("disabled", "Disabled panel"),
                ];
                let extra_clicked = std::cell::Cell::new(false);
                let extra = |ui: &mut egui::Ui, _| {
                    extra_clicked.set(
                        ui.add(egui_antd::Button::new("Settings").size(Size::Small))
                            .clicked(),
                    );
                };
                let title_icon = |ui: &egui::Ui, state: egui_antd::CollapseIconState| {
                    ui.painter().circle_filled(
                        state.rect.center(),
                        4.0,
                        Color32::from_rgb(114, 46, 209),
                    );
                };
                let headers = [
                    CollapseHeader {
                        extra_width: 86.0,
                        extra: Some(&extra),
                        ..Default::default()
                    },
                    CollapseHeader {
                        trigger: Some(CollapseTrigger::Header),
                        title_icon: Some(&title_icon),
                        ..Default::default()
                    },
                    CollapseHeader {
                        trigger: Some(CollapseTrigger::Icon),
                        ..Default::default()
                    },
                    CollapseHeader::default(),
                    CollapseHeader {
                        trigger: Some(CollapseTrigger::Disabled),
                        ..Default::default()
                    },
                ];
                collapse_group_presented(
                    ui,
                    egui::Id::unique("header interaction"),
                    &panels,
                    active,
                    CollapseOptions::default(),
                    CollapsePresentation {
                        arrow_placement: if *end {
                            CollapseArrowPlacement::End
                        } else {
                            CollapseArrowPlacement::Start
                        },
                        headers: &headers,
                        ..Default::default()
                    },
                    |ui, key| {
                        typography(ui, TextKind::Body, format!("Content for {key}"));
                    },
                );
                *extra_clicks += usize::from(extra_clicked.get());
            },
            (vec!["extra"], 0, false),
        );
    let get =
        |harness: &Harness<'_, (Vec<&str>, usize, bool)>, label| harness.get_by_label(label).rect();
    let header = get(&harness, "Title or arrow");
    let root = get(&harness, "No arrow");
    let icon = get(&harness, "Arrow only");
    let image = capture(&mut harness, "collapse", "41-header-options-start");
    assert_eq!(
        pixel(&image, header.left_center() + vec2(7.0, 0.0)),
        [114, 46, 209, 255]
    );
    assert_eq!(icon.width(), 12.0);
    assert!(header.width() < root.width() / 2.0);
    let extra = get(&harness, "Settings").center();
    click_at(&mut harness, extra);
    assert_eq!(harness.state().1, 1);
    assert_eq!(harness.state().0, ["extra"]);
    click_at(&mut harness, pos2(root.right() - 8.0, header.center().y));
    assert_eq!(harness.state().0, ["extra"]);
    click_at(&mut harness, header.center());
    harness.run_steps(20);
    assert_eq!(harness.state().0, ["extra", "header"]);
    let icon = get(&harness, "Arrow only");
    click_at(&mut harness, icon.center() + vec2(100.0, 0.0));
    assert_eq!(harness.state().0, ["extra", "header"]);
    click_at(&mut harness, icon.center());
    harness.run_steps(20);
    assert_eq!(harness.state().0, ["extra", "header", "icon"]);
    let disabled = get(&harness, "Disabled panel").center();
    click_at(&mut harness, disabled);
    assert_eq!(harness.state().0, ["extra", "header", "icon"]);
    let plain = get(&harness, "No arrow").center();
    click_at(&mut harness, plain);
    assert_eq!(harness.state().0, ["extra", "header", "icon", "plain"]);
    harness.state_mut().2 = true;
    harness.run_steps(20);
    assert!(get(&harness, "Arrow only").center().x > 450.0);
    assert!(get(&harness, "Settings").center().x < extra.x);
    capture(&mut harness, "collapse", "42-header-options-end");
}

/// Verify the three header sizes and nested panels with independent state.
#[test]
fn collapse_sizes_and_nested_content() {
    let mut harness = Harness::builder()
        .with_size([540.0, 405.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .build_ui_state(
            |ui, (sizes, outer, inner): &mut ([Vec<&str>; 3], Vec<&str>, Vec<&str>)| {
                white_canvas(ui);
                ui.spacing_mut().item_spacing.y = 8.0;
                for (index, size, title) in [
                    (0, Size::Small, "small size"),
                    (1, Size::Middle, "middle size"),
                    (2, Size::Large, "large size"),
                ] {
                    collapse_group(
                        ui,
                        egui::Id::unique(title),
                        &[CollapsePanel::new(title, title)],
                        &mut sizes[index],
                        CollapseOptions {
                            size,
                            ..Default::default()
                        },
                        |ui, _| {
                            typography(ui, TextKind::Body, "Details");
                        },
                    );
                }
                collapse_group(
                    ui,
                    egui::Id::unique("outer group"),
                    &[CollapsePanel::new("outer", "Outer panel")],
                    outer,
                    CollapseOptions::default(),
                    |ui, _| {
                        collapse_group(
                            ui,
                            egui::Id::unique("inner group"),
                            &[CollapsePanel::new("inner", "Inner panel")],
                            inner,
                            CollapseOptions::default(),
                            |ui, _| {
                                typography(ui, TextKind::Body, "Nested details");
                            },
                        );
                    },
                );
            },
            ([vec![], vec![], vec![]], vec![], vec!["inner"]),
        );
    let heights = ["small size", "middle size", "large size"]
        .map(|title| harness.get_by_label(title).rect().height());
    for (height, official) in heights.into_iter().zip([38.0, 46.0, 57.14]) {
        assert!((height - official).abs() <= 0.5, "header height {height}");
    }
    capture(&mut harness, "collapse", "43-sizes");
    let outer = harness.get_by_label("Outer panel").rect().center();
    click_at(&mut harness, outer);
    harness.run_steps(20);
    assert_eq!(harness.state().1, ["outer"]);
    assert_eq!(harness.state().2, ["inner"]);
    assert!(harness.query_by_value("Nested details").is_some());
    capture(&mut harness, "collapse", "44-nested");
    let inner = harness.get_by_label("Inner panel").rect().center();
    click_at(&mut harness, inner);
    assert_eq!(harness.state().1, ["outer"]);
    assert!(harness.state().2.is_empty());
}

/// Match separate panel frames and the semantic root and header finishes.
#[test]
fn collapse_matches_custom_panel_and_semantic_surfaces() {
    use egui_antd::{
        CollapseAppearance, CollapseHeader, CollapseIconState, CollapsePresentation,
        collapse_group_presented,
    };

    let mut harness = Harness::builder()
        .with_size([540.0, 405.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(platform_font)
        .build_ui_state(
            |ui, state: &mut [Vec<&str>; 3]| {
                white_canvas(ui);
                let paint = |ui: &egui::Ui, state: CollapseIconState| {
                    let center = state.rect.center();
                    let points = if state.open {
                        [
                            egui::vec2(-4.0, -2.0),
                            egui::vec2(4.0, -2.0),
                            egui::vec2(0.0, 3.0),
                        ]
                    } else {
                        [
                            egui::vec2(-2.0, -4.0),
                            egui::vec2(-2.0, 4.0),
                            egui::vec2(3.0, 0.0),
                        ]
                    };
                    ui.painter().add(egui::Shape::convex_polygon(
                        points.into_iter().map(|point| center + point).collect(),
                        state.color,
                        egui::Stroke::NONE,
                    ));
                };
                let custom_headers = [CollapseHeader {
                    expand_icon: Some(&paint),
                    panel_frame: Some(
                        egui::Frame::new()
                            .fill(Color32::from_gray(250))
                            .corner_radius(8)
                            .outer_margin(egui::Margin {
                                bottom: 24,
                                ..egui::Margin::ZERO
                            }),
                    ),
                    ..Default::default()
                }; 2];
                collapse_group_presented(
                    ui,
                    egui::Id::unique("custom"),
                    &[
                        CollapsePanel::new("a", "Custom A"),
                        CollapsePanel::new("b", "Custom B"),
                    ],
                    &mut state[0],
                    CollapseOptions {
                        style: CollapseStyle::Ghost,
                        ..Default::default()
                    },
                    CollapsePresentation {
                        headers: &custom_headers,
                        ..Default::default()
                    },
                    |ui, _| {
                        typography(ui, TextKind::Body, "Card details");
                    },
                );
                collapse_group_presented(
                    ui,
                    egui::Id::unique("semantic middle"),
                    &[CollapsePanel::new("m", "Styled middle header")],
                    &mut state[2],
                    CollapseOptions::default(),
                    CollapsePresentation {
                        appearance: CollapseAppearance {
                            root_fill: Some(Color32::from_gray(250)),
                            root_stroke: Some(egui::Stroke::new(1.0, Color32::from_gray(224))),
                            root_radius: Some(8.into()),
                            header_fill: Some(Color32::from_gray(240)),
                            header_text: Some(Color32::from_gray(20)),
                            header_padding: Some(egui::Margin::symmetric(16, 12)),
                        },
                        ..Default::default()
                    },
                    |ui, _| {
                        typography(ui, TextKind::Body, "Styled details");
                    },
                );
                ui.add_space(8.0);
                collapse_group_presented(
                    ui,
                    egui::Id::unique("semantic large"),
                    &[CollapsePanel::new("s", "Styled header")],
                    &mut state[1],
                    CollapseOptions {
                        size: Size::Large,
                        ..Default::default()
                    },
                    CollapsePresentation {
                        appearance: CollapseAppearance {
                            root_fill: Some(Color32::WHITE),
                            root_stroke: Some(egui::Stroke::new(
                                1.0,
                                Color32::from_rgb(105, 111, 199),
                            )),
                            root_radius: Some(8.into()),
                            header_fill: Some(Color32::from_rgb(245, 239, 255)),
                            header_text: Some(Color32::from_gray(20)),
                            header_padding: Some(egui::Margin::symmetric(16, 12)),
                        },
                        ..Default::default()
                    },
                    |ui, _| {
                        typography(ui, TextKind::Body, "Styled details");
                    },
                );
            },
            [vec!["a"], vec![], vec!["m"]],
        );
    let custom = harness.get_by_label("Custom B").rect();
    let style = harness.get_by_label("Styled header").rect();
    let image = capture(&mut harness, "collapse", "45-custom-surfaces");
    let middle = harness.get_by_label("Styled middle header").rect();
    assert_eq!(
        pixel(&image, middle.right_center() - egui::vec2(10.0, 0.0)),
        [240, 240, 240, 255]
    );
    assert_eq!(
        pixel(&image, middle.left_center() - egui::vec2(1.0, 0.0)),
        [224, 224, 224, 255]
    );
    assert_eq!(
        pixel(&image, custom.right_center() - egui::vec2(10.0, 0.0)),
        [250, 250, 250, 255]
    );
    assert_eq!(
        pixel(&image, custom.right_top() - egui::vec2(10.0, 5.0)),
        [255; 4]
    );
    assert_eq!(
        pixel(&image, style.right_center() - egui::vec2(10.0, 0.0)),
        [245, 239, 255, 255]
    );
    assert_eq!(
        pixel(&image, style.left_center() - egui::vec2(1.0, 0.0)),
        [105, 111, 199, 255]
    );
    click_at(&mut harness, custom.center());
    harness.run_steps(20);
    let style = harness.get_by_label("Styled header").rect().center();
    click_at(&mut harness, style);
    harness.run_steps(20);
    assert_eq!(harness.state()[0], ["a", "b"]);
    assert_eq!(harness.state()[1], ["s"]);
    assert_eq!(harness.state()[2], ["m"]);
    capture(&mut harness, "collapse", "46-custom-surfaces-expanded");
}

/// Follow the moving header through both reversals. Example: after closing begins, reopening continues from its current height.
#[test]
fn collapse_height_reverses_and_hides_exiting_controls() {
    let mut harness = Harness::builder()
        .with_size([350.0, 270.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(platform_font)
        .with_render_cursor(false)
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, open| {
                white_canvas(ui);
                let panels = [
                    CollapsePanel::new("details", "Details"),
                    CollapsePanel {
                        disabled: true,
                        ..CollapsePanel::new("billing", "Billing")
                    },
                ];
                collapse_group(
                    ui,
                    egui::Id::unique("motion-collapse"),
                    &panels,
                    open,
                    CollapseOptions::default(),
                    |ui, _| {
                        typography(ui, TextKind::Body, "Project settings");
                        ui.add(egui_antd::Button::new("Review project"));
                    },
                );
            },
            Vec::new(),
        );
    let closed_y = collapse_follower_y(&harness);
    let trigger = harness.get_by_label("Details").rect().center();
    click_at(&mut harness, trigger);
    assert_eq!(harness.state(), &["details"]);
    assert_eq!(
        harness
            .get_by_label("Details")
            .accesskit_node()
            .data()
            .is_expanded(),
        Some(true)
    );
    assert!(
        harness
            .query_by_label("Review project")
            .is_none_or(|node| node.accesskit_node().is_disabled())
    );
    harness.run_steps(4);
    let entry_y = collapse_follower_y(&harness);
    assert!(entry_y > closed_y + 12.0);
    capture(&mut harness, "collapse", "35-expanding-midpoint");
    harness.run_steps(12);
    let open_y = collapse_follower_y(&harness);
    assert!(open_y > entry_y + 12.0);
    assert!(harness.query_by_label("Review project").is_some());

    harness.key_press(Key::Enter);
    harness.run_steps(6);
    let exit_y = collapse_follower_y(&harness);
    assert!(exit_y > closed_y + 12.0 && exit_y < open_y - 12.0);
    assert!(harness.state().is_empty());
    assert!(harness.get_by_label("Details").is_focused());
    assert!(harness.query_by_label("Review project").is_none());
    capture(&mut harness, "collapse", "36-collapsing-midpoint");

    harness.key_press(Key::Enter);
    harness.run_steps(2);
    let reversed_y = collapse_follower_y(&harness);
    assert!(reversed_y > closed_y + 12.0 && reversed_y < open_y);
    harness.run_steps(3);
    assert!(collapse_follower_y(&harness) > reversed_y);
    capture(&mut harness, "collapse", "37-reversing-open");
    harness.run_steps(15);
    assert_eq!(collapse_follower_y(&harness), open_y);
    assert!(harness.query_by_label("Review project").is_some());

    harness.key_press(Key::Enter);
    harness.run_steps(16);
    assert_eq!(collapse_follower_y(&harness), closed_y);
    assert!(harness.query_by_label("Review project").is_none());
}

/// Locate the header below the animated panel. Example: opening Details moves Billing down.
fn collapse_follower_y<State>(harness: &Harness<'_, State>) -> f32 {
    harness.get_by_label("Billing").rect().top()
}

/// Exercise styled InputNumber fields. Example: Shift + Up adds ten steps and stops at max.
#[test]
fn input_number_matches_field_sizes_affixes_and_step_bounds() {
    let mut harness = Harness::builder()
        .with_size([350.0, 204.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(platform_font)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, values| {
                white_canvas(ui);
                ui.spacing_mut().item_spacing.y = 8.0;
                let base = InputNumberFieldOptions {
                    hide_label: true,
                    width: 132.0,
                    ..Default::default()
                };
                input_number_field(
                    ui,
                    "Amount",
                    &mut values[0],
                    0.0..=3.0,
                    InputNumberFieldOptions {
                        number: InputNumberOptions {
                            step: 0.25,
                            precision: Some(2),
                            ..Default::default()
                        },
                        size: Some(Size::Small),
                        prefix: "$",
                        suffix: "USD",
                        decimal_separator: Some(','),
                        ..base
                    },
                );
                input_number_field(
                    ui,
                    "Read-only total",
                    &mut values[1],
                    0.0..=100.0,
                    InputNumberFieldOptions {
                        size: Some(Size::Large),
                        variant: Some(InputVariant::Filled),
                        read_only: true,
                        prefix: "€",
                        ..base
                    },
                );
                input_number_field(
                    ui,
                    "Disabled limit",
                    &mut values[2],
                    0.0..=100.0,
                    InputNumberFieldOptions {
                        number: InputNumberOptions {
                            enabled: false,
                            ..Default::default()
                        },
                        ..base
                    },
                );
                input_number_field(
                    ui,
                    "No arrow amount",
                    &mut values[3],
                    0.0..=100.0,
                    InputNumberFieldOptions {
                        number: InputNumberOptions {
                            controls: false,
                            ..Default::default()
                        },
                        variant: Some(InputVariant::Underlined),
                        status: InputStatus::Warning,
                        keyboard: false,
                        ..base
                    },
                );
            },
            [1.25, 12.0, 20.0, 44.0],
        );
    let field = harness.get_by_role_and_label(Role::SpinButton, "Amount");
    let field_rect = field.rect();
    assert_eq!(field_rect.height(), 24.0);
    let read = harness.get_by_role_and_label(Role::SpinButton, "Read-only total");
    assert_eq!(read.rect().size(), egui::vec2(132.0, 40.0));
    let disabled = harness.get_by_role_and_label(Role::SpinButton, "Disabled limit");
    assert!(disabled.accesskit_node().is_disabled());
    assert_eq!(disabled.rect().height(), 32.0);
    assert!(harness.query_by_label("Increase Read-only total").is_none());
    assert!(harness.query_by_label("Increase Disabled limit").is_none());
    let underlined = harness.get_by_role_and_label(Role::SpinButton, "No arrow amount");
    let underlined_rect = underlined.rect();
    let normal = capture(&mut harness, "input-number", "41-size-and-variants");
    assert_eq!(
        pixel(
            &normal,
            pos2(
                underlined_rect.right() - 8.0,
                underlined_rect.bottom() - 1.0
            )
        ),
        [250, 173, 20, 255]
    );
    click_at(&mut harness, field_rect.center());
    assert!(harness.get_by_label("Amount").is_focused());
    enter_number(&mut harness, "2,50");
    assert_eq!(harness.state()[0], 2.5);
    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    harness.run_steps(2);
    assert_eq!(harness.state()[0], 3.0);
    assert!(
        harness
            .get_by_label("Increase Amount")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut harness, "input-number", "42-max-with-steppers");
    enter_number(&mut harness, "99,00");
    assert_eq!(harness.state()[0], 3.0);
    harness.key_press(Key::Enter);
    harness.run_steps(2);
    assert_eq!(
        harness.get_by_label("Amount").value().as_deref(),
        Some("3,00")
    );
    harness.key_press(Key::ArrowDown);
    harness.run_steps(2);
    assert_eq!(harness.state()[0], 2.75);
    let read_center = harness.get_by_label("Read-only total").rect().center();
    click_at(&mut harness, read_center);
    enter_number(&mut harness, "99");
    harness.key_press(Key::ArrowUp);
    harness.run_steps(2);
    assert_eq!(harness.state()[1], 12.0);
    click_at(&mut harness, underlined_rect.center());
    harness.key_press(Key::ArrowDown);
    harness.run_steps(2);
    assert_eq!(harness.state()[3], 44.0);
}

/// Replace the focused numeric draft. Example: select all and type "2,50".
fn enter_number<State>(harness: &mut Harness<'_, State>, value: &str) {
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.event(Event::Text(value.into()));
    harness.run_steps(2);
}

/// Report the input source for each spinner action. Example: two short wheel packets step the focused number.
#[test]
fn input_number_spinner_reports_handler_keyboard_and_wheel_steps() {
    let steps = Rc::new(RefCell::new(Vec::new()));
    let reported = steps.clone();
    let mut harness = Harness::builder()
        .with_size([350.0, 135.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(platform_font)
        .with_render_cursor(false)
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            move |ui, values| {
                white_canvas(ui);
                let capture_step = |step| reported.borrow_mut().push(step);
                let options = InputNumberFieldOptions {
                    width: 150.0,
                    hide_label: true,
                    mode: InputNumberMode::Spinner,
                    change_on_wheel: true,
                    on_step: Some(&capture_step),
                    ..Default::default()
                };
                input_number_field(ui, "Quantity", &mut values[0], 1.0..=10.0, options);
                input_number_field(
                    ui,
                    "Filled",
                    &mut values[1],
                    1.0..=10.0,
                    InputNumberFieldOptions {
                        variant: Some(InputVariant::Filled),
                        ..options
                    },
                );
            },
            [3.0, 3.0],
        );
    let input = harness
        .get_by_role_and_label(Role::SpinButton, "Quantity")
        .rect();
    let minus = harness.get_by_label("Decrease Quantity").rect();
    let plus = harness.get_by_label("Increase Quantity").rect();
    assert_eq!(input.height(), 32.0);
    assert!(minus.right() <= input.left() + 1.0 && plus.left() >= input.right() - 1.0);
    capture(&mut harness, "input-number", "45-spinner-variants");
    harness.hover_at(input.center());
    wheel_number(&mut harness, 120.0);
    assert_eq!(harness.state(), &[3.0, 3.0]);
    click_at(&mut harness, plus.center());
    assert_eq!(harness.state(), &[4.0, 3.0]);
    assert!(harness.get_by_label("Quantity").is_focused());
    harness.key_press(Key::ArrowUp);
    harness.run_steps(2);
    assert_eq!(harness.state(), &[5.0, 3.0]);
    harness.hover_at(input.center());
    wheel_number(&mut harness, -50.0);
    assert_eq!(harness.state(), &[5.0, 3.0]);
    wheel_number(&mut harness, -50.0);
    assert_eq!(harness.state(), &[4.0, 3.0]);
    capture(&mut harness, "input-number", "46-spinner-wheel");
    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    harness.run_steps(2);
    assert_eq!(harness.state(), &[10.0, 3.0]);
    assert!(
        harness
            .get_by_label("Increase Quantity")
            .accesskit_node()
            .is_disabled()
    );
    wheel_number(&mut harness, 200.0);
    assert_eq!(harness.state(), &[10.0, 3.0]);
    assert_eq!(
        *steps.borrow(),
        [
            InputNumberStep {
                value: 4.0,
                offset: 1.0,
                increase: true,
                source: InputNumberStepSource::Handler
            },
            InputNumberStep {
                value: 5.0,
                offset: 1.0,
                increase: true,
                source: InputNumberStepSource::Keyboard
            },
            InputNumberStep {
                value: 4.0,
                offset: 1.0,
                increase: false,
                source: InputNumberStepSource::Wheel
            },
            InputNumberStep {
                value: 10.0,
                offset: 10.0,
                increase: true,
                source: InputNumberStepSource::Keyboard
            },
        ]
    );
}

/// Send a real wheel input packet. Example: a positive delta rolls toward the upper bound.
fn wheel_number<State>(harness: &mut Harness<'_, State>, y: f32) {
    harness.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, y),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    harness.run_steps(2);
}

/// Send a real pointer press and release. Example: click the left half of a star.
fn click_at<State>(harness: &mut Harness<'_, State>, pos: Pos2) {
    harness.hover_at(pos);
    harness.step();
    for pressed in [true, false] {
        harness.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        harness.step();
    }
    harness.run_steps(2);
}

/// Save a rendered frame under its component directory. Example: `rate/21-half-stars.png`.
fn capture<State>(harness: &mut Harness<'_, State>, component: &str, name: &str) -> RgbaImage {
    let image = harness.render().expect("render native controls");
    if let Some(directory) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = PathBuf::from(directory).join(component);
        fs::create_dir_all(&directory).expect("create component capture directory");
        let output = directory.join(format!("{name}.png"));
        let temporary = output.with_extension("png.part");
        image
            .save_with_format(&temporary, image::ImageFormat::Png)
            .expect("save component capture");
        fs::rename(temporary, output).expect("publish component capture");
    }
    image
}

/// Sample a 1x frame. Example: the center of the selected thumb is white.
fn pixel(image: &RgbaImage, at: Pos2) -> [u8; 4] {
    image.get_pixel(at.x as u32, at.y as u32).0
}

/// Use the official examples' white canvas. Example: untouched corners stay white in a capture.
fn white_canvas(ui: &egui::Ui) {
    let viewport = ui.ctx().content_rect();
    ui.ctx()
        .layer_painter(ui.layer_id())
        .rect_filled(viewport, 0, Color32::WHITE);
}

/// Use the same macOS proportional font as the Chrome references. Example: SF Pro on macOS.
fn platform_font(ctx: &egui::Context) {
    #[cfg(target_os = "macos")]
    if let Ok(bytes) = fs::read("/System/Library/Fonts/SFNS.ttf") {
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
    #[cfg(not(target_os = "macos"))]
    let _ = ctx;
}
