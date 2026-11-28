use egui::{Color32, Rect};
use egui_antd::{AlertOptions, ConfigProvider, Status, Theme, alert_with};
use egui_kittest::Harness;
use std::{env, fs, path::PathBuf};

/// Render eight alerts with independent feedback seeds. Example: dark error uses a purple icon on #1a1325.
#[test]
fn feedback_seeds_match_ant_light_and_dark_tokens_and_alert_pixels() {
    let statuses = [
        (Status::Success, "Success"),
        (Status::Error, "Error"),
        (Status::Warning, "Warning"),
        (Status::Info, "Info"),
    ];
    let mut harness = Harness::builder()
        .with_size([420.0, 370.0])
        .with_pixels_per_point(1.0)
        .build_ui_state(
            |ui, bounds: &mut Vec<Rect>| {
                bounds.clear();
                for theme in [Theme::LIGHT, Theme::DARK] {
                    let themed = statuses.iter().fold(theme, |theme, (status, _)| {
                        theme.with_status_color(*status, rgb(0x722ed1))
                    });
                    assert_eq!(themed.primary.normal, theme.primary.normal);
                    let dark = themed.is_dark();
                    ConfigProvider::new(themed).show(ui, |ui| {
                        for (status, label) in statuses {
                            let accent = match status {
                                Status::Success => themed.success,
                                Status::Error => themed.error,
                                Status::Warning => themed.warning,
                                Status::Info => themed.info,
                            };
                            let hover = match (dark, status) {
                                (true, Status::Error) => 0x854eca,
                                (false, Status::Error) => 0x9254de,
                                (true, _) => 0x3e2069,
                                (false, _) => 0xb37feb,
                            };
                            assert_eq!(accent.hover, rgb(hover));
                            assert_eq!(accent.active, rgb(if dark { 0x51258f } else { 0x531dab }));
                            assert_eq!(
                                accent.background_hover,
                                rgb(if dark { 0x24163a } else { 0xefdbff })
                            );
                            assert_eq!(
                                accent.border_hover,
                                rgb(if dark { 0x3e2069 } else { 0xb37feb })
                            );
                            let response = ui
                                .scope(|ui| {
                                    alert_with(
                                        ui,
                                        label,
                                        None,
                                        AlertOptions {
                                            status,
                                            show_icon: true,
                                            ..Default::default()
                                        },
                                        |_| (),
                                    );
                                })
                                .response;
                            bounds.push(response.rect);
                        }
                    });
                }
            },
            Vec::new(),
        );
    harness.run_steps(3);
    let image = harness.render().expect("render feedback alerts");
    assert_eq!(harness.state().len(), 8);
    for (index, rect) in harness.state().iter().enumerate() {
        let (foreground, background, border) = if index < 4 {
            (0x722ed1, 0xf9f0ff, 0xd3adf7)
        } else {
            (0x642ab5, 0x1a1325, 0x301c4d)
        };
        for color in [foreground, background, border] {
            assert!(
                (rect.top().ceil() as u32..rect.bottom().floor() as u32).any(|y| {
                    (rect.left().ceil() as u32..rect.right().floor() as u32)
                        .any(|x| image.get_pixel(x, y).0 == rgb(color).to_array())
                }),
                "alert {index} lacks {color:06x} in {rect:?}"
            );
        }
    }
    if let Some(dir) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let dir = PathBuf::from(dir).join("config-provider");
        fs::create_dir_all(&dir).unwrap();
        image.save(dir.join("25-feedback-seeds.png")).unwrap();
    }
}

/// Decode an opaque web token. Example: 0x722ed1 yields the purple seed.
fn rgb(value: u32) -> Color32 {
    let [_, r, g, b] = value.to_be_bytes();
    Color32::from_rgb(r, g, b)
}
