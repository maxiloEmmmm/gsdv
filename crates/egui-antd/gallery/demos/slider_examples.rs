use egui::{Color32, Rect, Ui, vec2};
use egui_antd::{
    IconColors, IconStyle, InputNumberFieldOptions, InputNumberOptions, OfficialIcon,
    SliderOptions, SliderStyle, Theme, input_number_optional, slider_with,
};

/// Values shared between the controls in Slider's official demo scenarios.
#[derive(Clone)]
pub struct SliderExamples {
    /// Optional value for each numeric pair.
    pub numbers: [Option<f64>; 2],
    /// Feedback score controlling the endpoint glyph accents.
    pub mood: f64,
    /// Values for the formatted and suppressed tips.
    pub tips: [f64; 2],
    /// Values for the two styled positions.
    pub styled: [f64; 2],
}

impl Default for SliderExamples {
    /// Start at the official minimum for the numeric pairs and 30% for styled sliders.
    fn default() -> Self {
        Self {
            numbers: [Some(1.0), Some(0.0)],
            mood: 0.0,
            tips: [0.0; 2],
            styled: [30.0; 2],
        }
    }
}

impl SliderExamples {
    /// Render a named example. Example: input-number shares both edits with each slider.
    pub fn show(&mut self, ui: &mut Ui, name: &str) -> Vec<Rect> {
        let mut rects = Vec::new();
        match name {
            "input-number" => {
                for (index, (label, min, max, step)) in
                    [("Integer", 1.0, 20.0, 1.0), ("Decimal", 0.0, 1.0, 0.01)]
                        .into_iter()
                        .enumerate()
                {
                    let width = ui.available_width() / 2.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        let mut value = self.numbers[index].unwrap_or(0.0).clamp(min, max);
                        let slider = slider_with(
                            ui,
                            &format!("{label} slider"),
                            &mut value,
                            min..=max,
                            SliderOptions {
                                length: Some(width),
                                step: Some(step),
                                ..Default::default()
                            },
                        );
                        if slider.changed() {
                            self.numbers[index] = Some(value);
                        }
                        let field = input_number_optional(
                            ui,
                            &format!("{label} number"),
                            &mut self.numbers[index],
                            min..=max,
                            InputNumberFieldOptions {
                                hide_label: true,
                                number: InputNumberOptions {
                                    step,
                                    ..Default::default()
                                },
                                ..Default::default()
                            },
                        );
                        rects.extend([slider.rect, field.rect]);
                    });
                }
            }
            "icon-slider" => {
                ui.horizontal(|ui| {
                    let width = ui.available_width() - 48.0;
                    let (frown_rect, _) =
                        ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                    let control = slider_with(
                        ui,
                        "Mood slider",
                        &mut self.mood,
                        0.0..=20.0,
                        SliderOptions {
                            length: Some(width),
                            ..Default::default()
                        },
                    );
                    let (smile_rect, _) =
                        ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                    mood_icon(ui, "frown", frown_rect, self.mood < 10.0);
                    mood_icon(ui, "smile", smile_rect, self.mood >= 10.0);
                    rects.extend([frown_rect, control.rect, smile_rect]);
                });
            }
            "tip-formatter" => {
                let format = |value: f64| Some(format!("{value}%"));
                let no_tip = |_: f64| None;
                for (index, (name, formatter)) in [
                    (
                        "Percentage slider",
                        &format as &dyn Fn(f64) -> Option<String>,
                    ),
                    ("Silent slider", &no_tip as &dyn Fn(f64) -> Option<String>),
                ]
                .into_iter()
                .enumerate()
                {
                    rects.push(
                        slider_with(
                            ui,
                            name,
                            &mut self.tips[index],
                            0.0..=100.0,
                            SliderOptions {
                                tooltip_formatter: Some(formatter),
                                length: Some(ui.available_width()),
                                ..Default::default()
                            },
                        )
                        .rect,
                    );
                }
            }
            "style-class" => {
                for (index, (name, colors, vertical)) in [
                    (
                        "Styled horizontal",
                        [
                            Color32::from_rgb(145, 202, 255),
                            Color32::from_rgb(22, 119, 255),
                        ],
                        false,
                    ),
                    (
                        "Styled vertical",
                        [
                            Color32::from_rgb(114, 44, 192),
                            Color32::from_rgb(114, 46, 209),
                        ],
                        true,
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    let stroke = colors[1];
                    rects.push(
                        slider_with(
                            ui,
                            name,
                            &mut self.styled[index],
                            0.0..=100.0,
                            SliderOptions {
                                vertical,
                                reverse: vertical,
                                length: Some(300.0),
                                style: SliderStyle {
                                    track_gradient: Some(colors),
                                    handle_color: Some(stroke),
                                    handle_shadow: Some(egui::epaint::Shadow {
                                        offset: [0, 2],
                                        blur: 8,
                                        spread: 0,
                                        color: stroke,
                                    }),
                                },
                                ..Default::default()
                            },
                        )
                        .rect,
                    );
                }
            }
            _ => {}
        }
        rects
    }
}

/// Paint the blue endpoint when its half of the scale is selected.
fn mood_icon(ui: &Ui, name: &str, rect: Rect, active: bool) {
    let theme = Theme::current(ui);
    if let Some(icon) = OfficialIcon::find(name, IconStyle::Outlined) {
        icon.paint(
            ui,
            rect,
            IconColors {
                primary: if active {
                    theme.primary.normal
                } else {
                    theme.muted
                },
                secondary: theme.surface,
            },
        );
    }
}
