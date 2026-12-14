use egui::{Color32, Rect};
use egui_antd::{
    AntDirection, Button, ButtonColor, ButtonShape, ButtonTokens, ButtonVariant, ComponentDefaults,
    ComponentTokens, ConfigProvider, IconPlacement, IconStyle, OfficialIcon, RegionalSettings,
    Size, Theme, ThemeMetrics,
};
use egui_kittest::{Harness, kittest::Queryable};
use std::{env, fs, path::PathBuf};

/// Capture a theme at 1x and inspect its fills. Example: 40% black over white renders #999.
#[test]
fn official_button_examples_geometry_colors_and_activation() {
    let mut harness = Harness::builder()
        .with_size([660., 448.])
        .with_pixels_per_point(1.)
        .build_ui_state(
            |ui, (bounds, clicks): &mut (Vec<Rect>, usize)| {
                bounds.clear();
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ConfigProvider::new(Theme::LIGHT).show(ui, |ui| {
                    let variants = [
                        ButtonVariant::Solid,
                        ButtonVariant::Outlined,
                        ButtonVariant::Dashed,
                        ButtonVariant::Text,
                        ButtonVariant::Link,
                    ];
                    let labels = ["Primary", "Default", "Dashed", "Text", "Link"];
                    for danger in [false, true] {
                        ui.horizontal(|ui| {
                            for (&variant, label) in variants.iter().zip(labels) {
                                let color = if danger {
                                    ButtonColor::Danger
                                } else if variant == ButtonVariant::Solid {
                                    ButtonColor::Primary
                                } else {
                                    ButtonColor::Default
                                };
                                let response =
                                    ui.add(Button::new(label).color(color).variant(variant));
                                *clicks += usize::from(response.clicked());
                            }
                        });
                    }
                    let search = OfficialIcon::find("search", IconStyle::Outlined).unwrap();
                    for size in [Size::Small, Size::Middle, Size::Large] {
                        ui.horizontal(|ui| {
                            for button in [
                                Button::primary("A").shape(ButtonShape::Circle),
                                Button::icon_only("Search", search).shape(ButtonShape::Circle),
                                Button::primary("Search").icon(search, IconPlacement::End),
                            ] {
                                bounds.push(ui.add(button.size(size)).rect);
                            }
                        });
                    }
                    for rtl in [false, true] {
                        ConfigProvider::new(Theme::LIGHT).show_regional(
                            ui,
                            RegionalSettings {
                                direction: Some(if rtl {
                                    AntDirection::Rtl
                                } else {
                                    AntDirection::Ltr
                                }),
                                ..Default::default()
                            },
                            |ui| {
                                bounds.push(
                                    ui.add(
                                        Button::primary("Search")
                                            .icon(search, IconPlacement::Start),
                                    )
                                    .rect,
                                );
                            },
                        );
                    }
                    let provider = ConfigProvider::new(Theme::LIGHT);
                    let tokens = |button| ComponentTokens {
                        button: Some(button),
                        ..Default::default()
                    };
                    provider.show_with(
                        ui,
                        ThemeMetrics::NORMAL,
                        tokens(ButtonTokens {
                            default_bg_disabled: Some(Color32::from_black_alpha(26)),
                            ..Default::default()
                        }),
                        ComponentDefaults::default(),
                        |ui| {
                            provider.show_with(
                                ui,
                                ThemeMetrics::NORMAL,
                                tokens(ButtonTokens {
                                    dashed_bg_disabled: Some(Color32::from_black_alpha(102)),
                                    ..Default::default()
                                }),
                                ComponentDefaults::default(),
                                |ui| {
                                    ui.horizontal(|ui| {
                                        for button in [
                                            Button::primary("Primary Button"),
                                            Button::new("Default Button"),
                                            Button::new("Dashed Button")
                                                .variant(ButtonVariant::Dashed),
                                        ] {
                                            let response = ui.add(button.enabled(false));
                                            bounds.push(response.rect);
                                            *clicks += usize::from(response.clicked());
                                        }
                                    });
                                },
                            );
                        },
                    );
                    ui.scope(|ui| {
                        ui.set_width(240.);
                        for (index, variant) in variants.iter().enumerate() {
                            let response = ui.add(
                                Button::new(labels[index])
                                    .variant(*variant)
                                    .color(if index == 0 {
                                        ButtonColor::Primary
                                    } else {
                                        ButtonColor::Default
                                    })
                                    .block(true),
                            );
                            bounds.push(response.rect);
                            *clicks += usize::from(response.clicked());
                        }
                    });
                });
            },
            (Vec::new(), 0usize),
        );
    harness.run_steps(3);
    let (bounds, _) = harness.state();
    for (row, height) in bounds[..9].chunks(3).zip([24., 32., 40.]) {
        assert_eq!(row[0].size(), egui::Vec2::splat(height));
        assert_eq!(row[1].size(), egui::Vec2::splat(height));
        assert_eq!(row[2].height(), height);
    }
    let image = harness.render().unwrap();
    let (bounds, _) = harness.state();
    for (rect, expected) in bounds[11..14].iter().zip([245u8, 229, 153]) {
        let color = image
            .get_pixel((rect.left() + 6.) as u32, rect.center().y as u32)
            .0;
        assert!(
            color[..3].iter().all(|v| v.abs_diff(expected) <= 1),
            "{color:?} vs {expected}"
        );
    }
    assert!(
        bounds[14..].iter().all(|rect| rect.width() == 240.),
        "{:?}",
        &bounds[14..]
    );
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = PathBuf::from(root).join("button");
        fs::create_dir_all(&folder).unwrap();
        image
            .save(folder.join("50-native-official-variants.png"))
            .unwrap();
    }
    harness.get_by_label("Default Button").click();
    harness.run_steps(2);
    assert_eq!(harness.state().1, 0);
    harness.query_all_by_label("Dashed").next().unwrap().click();
    harness.run_steps(2);
    assert_eq!(harness.state().1, 1);
}
