use egui::{Color32, FontId, Stroke, Ui};
use egui_antd::{
    Button, ColorFormat, ColorPickerOptions, ColorPickerPreview, ColorPickerState,
    ColorPickerTriggerState, IconColors, IconStyle, OfficialIcon, Size, Theme,
    color_picker_controlled, color_picker_optional, color_picker_with, paint_text,
};

#[path = "color_examples_panels.rs"]
mod panels;

pub const BLUE: Color32 = Color32::from_rgb(22, 119, 255);
const PURPLE: Color32 = Color32::from_rgb(114, 46, 209);

/// Additional ColorPicker examples arranged as in the Ant Design documentation.
#[derive(Clone)]
pub struct ColorExamples {
    /// Shared committed color for both controlled pickers.
    pub shared: Color32,
    /// Color visible while dragging the commit-on-release panel.
    pub draft: Color32,
    /// Independent popup and format state for the two controlled pickers.
    pub controlled: [ColorPickerState; 2],
    /// Model for the clearable text picker.
    pub clearable: Option<Color32>,
    /// State for the custom text and icon pickers.
    pub labels: [Color32; 2],
    /// Whether the trigger chevron currently points up.
    pub chevron: ColorPickerState,
    /// Value used to fill the replacement button.
    pub custom: Color32,
    /// Three independent editable colors for HEX, HSB and RGB.
    pub formats: [Color32; 3],
    /// Independent controlled notation and visibility values.
    pub notations: [ColorPickerState; 3],
    /// Colors in the plain and labeled size examples.
    size_colors: [[Color32; 3]; 2],
    /// The disabled picker value.
    disabled: Color32,
    /// The color with disabled opacity editing.
    pub opaque: Color32,
    /// Values in the two semantic appearance examples.
    styled: [Color32; 2],
    /// Values from the standard palette, titled panel and split panel.
    pub panels: [Color32; 3],
}

impl Default for ColorExamples {
    /// Start every example with the colors and formats shown in the documentation.
    fn default() -> Self {
        Self {
            shared: BLUE,
            draft: BLUE,
            controlled: [ColorPickerState::default(); 2],
            clearable: Some(BLUE),
            labels: [BLUE; 2],
            chevron: ColorPickerState::default(),
            custom: BLUE,
            formats: [BLUE; 3],
            notations: [ColorFormat::Hex, ColorFormat::Hsb, ColorFormat::Rgb].map(|format| {
                ColorPickerState {
                    open: false,
                    format,
                }
            }),
            size_colors: [[BLUE; 3]; 2],
            disabled: BLUE,
            opaque: BLUE,
            styled: [BLUE, PURPLE],
            panels: [BLUE; 3],
        }
    }
}

impl ColorExamples {
    /// Draw the named examples. Example: the size row contains plain and labeled controls.
    pub fn show(&mut self, ui: &mut Ui, example: &str) {
        match example {
            "size" => self.sizes(ui),
            "controlled" => self.controlled(ui),
            "text-render" => self.labels(ui),
            "disabled" => {
                color_picker_with(
                    ui,
                    "Disabled color",
                    &mut self.disabled,
                    ColorPickerOptions {
                        disabled: true,
                        show_text: true,
                        ..Default::default()
                    },
                );
            }
            "disabled-alpha" => {
                color_picker_with(
                    ui,
                    "Color without opacity",
                    &mut self.opaque,
                    ColorPickerOptions {
                        disable_alpha: true,
                        ..Default::default()
                    },
                );
            }
            "trigger" => {
                color_picker_with(
                    ui,
                    "Custom color trigger",
                    &mut self.custom,
                    ColorPickerOptions {
                        trigger_render: Some(&|ui, state| {
                            let mut theme = Theme::current(ui);
                            if let ColorPickerPreview::Solid(color) = state.preview {
                                theme.primary.normal = color;
                                theme.primary.hover = color;
                                theme.primary.active = color;
                            }
                            ui.add(Button::primary("open").theme(&theme))
                        }),
                        ..Default::default()
                    },
                );
            }
            "format" => self.formats(ui),
            "style-class" => self.styled(ui),
            "presets" => panels::show(ui, &mut self.panels, false),
            "panel-render" => panels::show(ui, &mut self.panels, true),
            _ => {}
        }
    }

    /// Show all three control sizes with and without the default color description.
    fn sizes(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            for (column, colors) in self.size_colors.iter_mut().enumerate() {
                ui.vertical(|ui| {
                    for ((size, name), color) in [Size::Small, Size::Middle, Size::Large]
                        .into_iter()
                        .zip(["Small", "Middle", "Large"])
                        .zip(colors)
                    {
                        let label = if column == 0 {
                            name.to_owned()
                        } else {
                            format!("{name} with text")
                        };
                        color_picker_with(
                            ui,
                            &label,
                            color,
                            ColorPickerOptions {
                                size,
                                show_text: column == 1,
                                ..Default::default()
                            },
                        );
                    }
                });
            }
        });
    }

    /// Synchronize the pair immediately or only on release. Example: dragging the second swatch keeps both trigger values committed.
    fn controlled(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let first = color_picker_controlled(
                ui,
                "Live color",
                &mut self.shared,
                ColorPickerOptions::default(),
                &mut self.controlled[0],
            );
            if first.response.changed() || !self.controlled[1].open {
                self.draft = self.shared;
            }
            let second = color_picker_controlled(
                ui,
                "Committed color",
                &mut self.draft,
                ColorPickerOptions {
                    preview_color: Some(self.shared),
                    ..Default::default()
                },
                &mut self.controlled[1],
            );
            if second.change_complete {
                self.shared = self.draft;
            }
        });
    }

    /// Show default color text, custom text, and an icon whose orientation follows the popup.
    fn labels(&mut self, ui: &mut Ui) {
        color_picker_optional(
            ui,
            "Clearable color text",
            &mut self.clearable,
            ColorPickerOptions {
                show_text: true,
                allow_clear: true,
                ..Default::default()
            },
        );
        color_picker_with(
            ui,
            "Custom color text",
            &mut self.labels[0],
            ColorPickerOptions {
                text_render: Some(&|ui, state| {
                    if let ColorPickerPreview::Solid(color) = state.preview {
                        let [r, g, b, _] = color.to_srgba_unmultiplied();
                        let alpha = color.a();
                        let value = if alpha == 255 {
                            format!("#{r:02x}{g:02x}{b:02x}")
                        } else {
                            format!("#{r:02x}{g:02x}{b:02x}{alpha:02x}")
                        };
                        paint_text(
                            ui,
                            format!("Custom Text ({value})"),
                            FontId::proportional(14.0),
                            Theme::current(ui).text,
                        );
                    }
                }),
                ..Default::default()
            },
        );
        color_picker_controlled(
            ui,
            "Color with chevron",
            &mut self.labels[1],
            ColorPickerOptions {
                text_render: Some(&chevron),
                ..Default::default()
            },
            &mut self.chevron,
        );
    }

    /// Show independent models in three starting notations. Example: changing the first format preserves the HEX output beside it.
    fn formats(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 16.0;
        let formats = [
            ("HEX", ColorFormat::Hex),
            ("HSB", ColorFormat::Hsb),
            ("RGB", ColorFormat::Rgb),
        ];
        for (((label, original), color), state) in formats
            .into_iter()
            .zip(&mut self.formats)
            .zip(&mut self.notations)
        {
            ui.horizontal(|ui| {
                color_picker_controlled(
                    ui,
                    &format!("{label} picker"),
                    color,
                    ColorPickerOptions::default(),
                    state,
                );
                let description = original.describe(*color);
                let description = match original {
                    ColorFormat::Hex => description.to_lowercase(),
                    ColorFormat::Rgb => description.replace(',', ", "),
                    ColorFormat::Hsb => description,
                };
                paint_text(
                    ui,
                    format!("{label}: {description}"),
                    FontId::proportional(14.0),
                    Theme::current(ui).text,
                );
            });
        }
    }

    /// Apply the documented styles. Example: the large panel gets a purple border and the default radius.
    fn styled(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            for (color, (size, label, border)) in self.styled.iter_mut().zip([
                (Size::Middle, "White panel border", Color32::WHITE),
                (Size::Large, "Purple panel border", PURPLE),
            ]) {
                color_picker_with(
                    ui,
                    label,
                    color,
                    ColorPickerOptions {
                        size,
                        arrow: false,
                        trigger_radius: Some(6),
                        panel_border: Stroke::new(1.0, border),
                        ..Default::default()
                    },
                );
            }
        });
    }
}

/// Paint the official down icon in either direction. Example: an open panel rotates it 180 degrees.
fn chevron(ui: &mut Ui, state: ColorPickerTriggerState<'_>) {
    let (_, rect) = ui.allocate_space(egui::vec2(14.0, 14.0));
    let name = if state.open { "up" } else { "down" };
    if let Some(icon) = OfficialIcon::find(name, IconStyle::Outlined) {
        icon.paint(
            ui,
            rect,
            IconColors {
                primary: Theme::current(ui).muted,
                secondary: Color32::TRANSPARENT,
            },
        );
    }
}
