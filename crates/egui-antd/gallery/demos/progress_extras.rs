use egui::{Color32, Rect, Ui};
use egui_antd::{
    ProgressOptions, ProgressPresentation, ProgressStatus, ProgressStop, ProgressStyle,
    ProgressTokens, progress_with_presentation,
};

/// Draw mini lines, rings, steps, preset sizes or custom colors. Example: `show(ui, "steps")`.
pub fn show(ui: &mut Ui, name: &str) -> Vec<Rect> {
    let mut rects = Vec::new();
    match name {
        "line-mini" | "line" => {
            let small = name == "line-mini";
            for (fraction, status, show_info) in [
                (0.3, ProgressStatus::Normal, true),
                (0.5, ProgressStatus::Active, true),
                (0.7, ProgressStatus::Exception, true),
                (1.0, ProgressStatus::Normal, true),
                (0.5, ProgressStatus::Normal, false),
            ]
            .into_iter()
            .take(if small { 4 } else { 5 })
            {
                rects.push(draw(
                    ui,
                    fraction,
                    ProgressOptions {
                        width: if small { 180.0 } else { ui.available_width() },
                        stroke_width: if small { 6.0 } else { 8.0 },
                        status,
                        show_info,
                        ..Default::default()
                    },
                    Default::default(),
                ));
            }
        }
        "circle-mini" | "circle" => {
            let small = name == "circle-mini";
            ui.horizontal(|ui| {
                for (value, status) in [
                    (if small { 0.3 } else { 0.75 }, ProgressStatus::Normal),
                    (0.7, ProgressStatus::Exception),
                    (1.0, ProgressStatus::Normal),
                ] {
                    rects.push(draw(
                        ui,
                        value,
                        ProgressOptions {
                            style: ProgressStyle::Circle,
                            width: if small { 80.0 } else { 120.0 },
                            stroke_width: if small { 4.8 } else { 7.2 },
                            status,
                            ..Default::default()
                        },
                        Default::default(),
                    ));
                }
            });
        }
        "steps" => {
            let green = Color32::from_rgb(56, 158, 13);
            let red = Color32::from_rgb(245, 34, 45);
            for (fraction, count, width, color, colors) in [
                (0.5, 3, 14.0, None, &[][..]),
                (0.3, 5, 14.0, None, &[][..]),
                (1.0, 5, 2.0, Some(green), &[][..]),
                (0.6, 5, 14.0, None, &[green, green, red][..]),
            ] {
                rects.push(steps(ui, fraction, count, width, 8.0, color, colors));
            }
        }
        "size" => {
            for height in [8.0, 6.0, 20.0] {
                rects.push(draw(
                    ui,
                    0.5,
                    ProgressOptions {
                        width: 300.0,
                        stroke_width: height,
                        ..Default::default()
                    },
                    Default::default(),
                ));
            }
            for style in [ProgressStyle::Circle, ProgressStyle::Dashboard] {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 30.0;
                    for width in [120.0, 60.0, 20.0] {
                        rects.push(draw(
                            ui,
                            0.5,
                            ProgressOptions {
                                width,
                                stroke_width: width * 0.06,
                                style,
                                ..Default::default()
                            },
                            Default::default(),
                        ));
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 30.0;
                for (width, height) in [(14.0, 8.0), (2.0, 8.0), (20.0, 20.0), (20.0, 30.0)] {
                    rects.push(steps(ui, 0.5, 3, width, height, None, &[]));
                }
            });
        }
        "style-class" => {
            ui.spacing_mut().item_spacing.y = 24.0;
            for value in [0.1, 0.2, 0.4, 0.6, 0.8, 0.99] {
                let hue = 200.0 - 200.0 * value;
                let stops = [
                    ProgressStop {
                        offset: 0.0,
                        color: hsl(hue, 0.85, 0.65, 255),
                    },
                    ProgressStop {
                        offset: 1.0,
                        color: hsl(hue + 30.0, 0.9, 0.55, 242),
                    },
                ];
                rects.push(draw(
                    ui,
                    value,
                    ProgressOptions {
                        width: ui.available_width(),
                        trail_color: Some(Color32::from_black_alpha(26)),
                        ..Default::default()
                    },
                    ProgressPresentation {
                        gradient: &stops,
                        tokens: ProgressTokens {
                            line_border_radius: Some(8.0),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                ));
            }
        }
        _ => {}
    }
    rects
}

/// Allocate a progress row with separately configured track presentation.
fn draw(
    ui: &mut Ui,
    fraction: f32,
    options: ProgressOptions,
    presentation: ProgressPresentation<'_>,
) -> Rect {
    progress_with_presentation(ui, fraction, options, presentation).rect
}

/// Set the total size of a row from its documented per-step width, gaps, and label.
fn steps(
    ui: &mut Ui,
    fraction: f32,
    count: usize,
    width: f32,
    height: f32,
    color: Option<Color32>,
    colors: &[Color32],
) -> Rect {
    let check = fraction == 1.0;
    let font = egui_antd::ThemeMetrics::current(ui).font(egui_antd::Size::Middle);
    let label = format!("{}%", (fraction * 100.0).round() as usize);
    let label_width = if check {
        14.0
    } else {
        ui.painter()
            .layout_no_wrap(label, font, Color32::PLACEHOLDER)
            .size()
            .x
    };
    draw(
        ui,
        fraction,
        ProgressOptions {
            width: (width + 2.0) * count as f32 + label_width + 8.0,
            stroke_width: height,
            stroke_color: color,
            steps: Some(count),
            ..Default::default()
        },
        ProgressPresentation {
            step_colors: colors,
            ..Default::default()
        },
    )
}

/// Convert CSS HSL to a native sRGB color. Example: HSL(0, 100%, 50%) gives red.
fn hsl(hue: f32, saturation: f32, lightness: f32, alpha: u8) -> Color32 {
    let a = saturation * lightness.min(1.0 - lightness);
    let color = |offset: f32| {
        let k = (offset + hue / 30.0_f32) % 12.0_f32;
        ((lightness - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
    };
    Color32::from_rgba_unmultiplied(color(0.0), color(8.0), color(4.0), alpha)
}
