use egui::{Color32, FontId, Frame, Id, Margin, Rect, Stroke, Ui};
use egui_antd::{
    IconColors, IconStyle, ListyOptions, OfficialIcon, Size, SkeletonAppearance, SkeletonAvatar,
    SkeletonOptions, SkeletonTokens, SpinOptions, SpinTokens, Theme, avatar, listy_with,
    paint_text, skeleton_loading, skeleton_with, spin_with, switch, typography_link,
};

/// Draw the animated Spin examples. Example: custom indicators include a 48-point icon.
pub fn spin(ui: &mut Ui, name: &str) -> Vec<Rect> {
    let mut rects = Vec::new();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        let spins = match name {
            "custom-indicator" => vec![
                (Size::Small, None, None, 0.0),
                (Size::Middle, None, None, 0.0),
                (Size::Large, None, None, 0.0),
                (Size::Middle, Some(48.0), None, 0.0),
            ],
            "style-class" => vec![
                (
                    Size::Middle,
                    None,
                    Some(Color32::from_rgb(0, 212, 255)),
                    8.0,
                ),
                (
                    Size::Small,
                    None,
                    Some(Color32::from_rgb(114, 46, 209)),
                    8.0,
                ),
            ],
            _ => vec![(Size::Middle, None, None, 0.0)],
        };
        for (index, &(size, side, color, padding)) in spins.iter().enumerate() {
            let custom = name == "custom-indicator";
            if let Some(response) = spin_with(
                ui,
                Id::new(("official spin", index)),
                SpinOptions {
                    size,
                    color,
                    padding,
                    indicator: if custom { icon("loading") } else { None },
                    indicator_spin: custom,
                    tokens: SpinTokens {
                        dot_size: side,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            ) {
                rects.push(response.rect);
            }
        }
    });
    rects
}

/// Draw composite placeholders, styled elements, and the switchable Listy exercise.
pub fn skeleton(ui: &mut Ui, name: &str, loaded: &mut bool) {
    match name {
        "complex" | "basic" => {
            skeleton_with(
                ui,
                SkeletonOptions {
                    avatar: (name == "complex").then(SkeletonAvatar::default),
                    rows: (name == "complex").then_some(4),
                    ..Default::default()
                },
            );
        }
        "list" => skeleton_list(ui, loaded),
        "style-class" => {
            let width = (ui.available_width() - 16.0) * 0.5;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let theme = Theme::current(ui);
                let frame = Frame::new().inner_margin(12).corner_radius(10);
                let border = Stroke::new(1.0, Color32::from_gray(170));
                frame.show(ui, |ui| {
                    ui.set_width(width - 24.0);
                    skeleton_with(
                        ui,
                        SkeletonOptions {
                            avatar: Some(SkeletonAvatar::default()),
                            paragraph: false,
                            appearance: SkeletonAppearance {
                                avatar_border: border,
                                title_border: border,
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                    );
                });
                let tint = Color32::from_rgba_unmultiplied(229, 243, 254, 128);
                frame
                    .stroke(Stroke::new(
                        1.0,
                        theme
                            .surface
                            .blend(Color32::from_rgba_unmultiplied(229, 243, 254, 77)),
                    ))
                    .show(ui, |ui| {
                        ui.set_width(width - 26.0);
                        skeleton_with(
                            ui,
                            SkeletonOptions {
                                active: true,
                                tokens: SkeletonTokens {
                                    title_height: Some(20.0),
                                    ..Default::default()
                                },
                                appearance: SkeletonAppearance {
                                    title_radius: Some(20),
                                    title_fill: Some(tint),
                                    paragraph_fill: Some(tint),
                                    ..Default::default()
                                },
                                ..Default::default()
                            },
                        );
                    });
            });
        }
        _ => {}
    }
}

/// Keep all three item slots available before and after loading the Listy data.
fn skeleton_list(ui: &mut Ui, loaded: &mut bool) {
    switch(ui, "Load articles", loaded);
    ui.add_space(8.0);
    let theme = Theme::current(ui);
    let height = if *loaded { 150.0 } else { 140.0 };
    listy_with(
        ui,
        Id::new("loading articles"),
        3,
        ListyOptions {
            viewport_height: 460.0,
            row_height: height,
            ..Default::default()
        },
        |ui, index| {
            Frame::new().inner_margin(Margin::symmetric(24, 16)).show(ui, |ui| {
            skeleton_loading(ui, !*loaded, SkeletonOptions {
                avatar: Some(SkeletonAvatar::default()), active: true, ..Default::default()
            }, |ui| {
                ui.horizontal_top(|ui| {
                    avatar(ui, ["A","B","C"][index], 32.0);
                    ui.vertical(|ui| {
                        typography_link(ui, &format!("ant design part {}", index + 1), "https://ant.design", true);
                        paint_text(ui, "Ant Design, a design language for background applications, is refined by Ant UED Team.", FontId::proportional(14.0), Color32::from_gray(110));
                    });
                });
                paint_text(ui, "We supply a series of design principles, practical patterns and high quality design resources (Sketch and Axure), to help people create their product prototypes beautifully and efficiently.", FontId::proportional(14.0), theme.text);
                ui.horizontal(|ui| {
                    for (name, count) in [("star", "156"), ("like", "156"), ("message", "2")] {
                        if let Some(icon) = icon(name) {
                            icon.show_colored(ui, 14.0, IconColors { primary: theme.text, secondary: theme.surface });
                        }
                        paint_text(ui, count, FontId::proportional(14.0), theme.text);
                    }
                });
            });
        });
        },
    );
}

/// Find the outlined Ant Design artwork. Example: `icon("loading")`.
fn icon(name: &str) -> Option<OfficialIcon> {
    OfficialIcon::find(name, IconStyle::Outlined)
}
