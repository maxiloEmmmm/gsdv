use egui::{Color32, FontId, Ui, vec2};
use egui_antd::{
    ColorPickerOptions, ColorPickerPanel, ColorPreset, Theme, color_picker_with, paint_text,
};

/// Exact default theme palette shades used by the official examples.
const COLORS: [[u32; 10]; 4] = [
    [
        0xe6f4ff, 0xbae0ff, 0x91caff, 0x69b1ff, 0x4096ff, 0x1677ff, 0x0958d9, 0x003eb3, 0x002c8c,
        0x001d66,
    ],
    [
        0xfff1f0, 0xffccc7, 0xffa39e, 0xff7875, 0xff4d4f, 0xf5222d, 0xcf1322, 0xa8071a, 0x820014,
        0x5c0011,
    ],
    [
        0xf6ffed, 0xd9f7be, 0xb7eb8f, 0x95de64, 0x73d13d, 0x52c41a, 0x389e0d, 0x237804, 0x135200,
        0x092b00,
    ],
    [
        0xe6fffb, 0xb5f5ec, 0x87e8de, 0x5cdbd3, 0x36cfc9, 0x13c2c2, 0x08979c, 0x006d75, 0x00474f,
        0x002329,
    ],
];

/// Draw the standalone palette example or both examples with customized panel layout.
pub fn show(ui: &mut Ui, selected: &mut [Color32; 3], render_panels: bool) {
    let colors = COLORS.map(|colors| {
        colors.map(|color| Color32::from_rgb((color >> 16) as u8, (color >> 8) as u8, color as u8))
    });
    let presets = ["primary", "red", "green", "cyan"].map(|label| ColorPreset {
        label,
        colors: &[],
        default_open: true,
    });
    let [primary, red, green, cyan] = presets;
    let presets = [
        ColorPreset {
            colors: &colors[0],
            ..primary
        },
        ColorPreset {
            colors: &colors[1],
            ..red
        },
        ColorPreset {
            colors: &colors[2],
            ..green
        },
        ColorPreset {
            colors: &colors[3],
            ..cyan
        },
    ];
    if render_panels {
        ui.horizontal(|ui| {
            caption(ui, "Add title:");
            color_picker_with(
                ui,
                "Titled panel",
                &mut selected[1],
                ColorPickerOptions {
                    panel_header: Some(&|ui| {
                        paint_text(
                            ui,
                            "Color Picker",
                            FontId::proportional(12.0),
                            Theme::current(ui).text,
                        );
                    }),
                    ..Default::default()
                },
            );
        });
        ui.horizontal(|ui| {
            caption(ui, "Horizontal layout:");
            color_picker_with(
                ui,
                "Horizontal panel",
                &mut selected[2],
                ColorPickerOptions {
                    presets: &presets,
                    panel_width: Some(480.0),
                    panel_render: Some(&split),
                    ..Default::default()
                },
            );
        });
    } else {
        color_picker_with(
            ui,
            "Documented palettes",
            &mut selected[0],
            ColorPickerOptions {
                presets: &presets[..3],
                ..Default::default()
            },
        );
    }
}

/// Draw the document's trigger label next to its picker. Example: `Add title:`.
fn caption(ui: &mut Ui, caption: &str) {
    paint_text(
        ui,
        caption,
        FontId::proportional(14.0),
        Theme::current(ui).text,
    );
}

/// Place the full-height divider between the preset groups and the color editor.
fn split(ui: &mut Ui, panel: &mut ColorPickerPanel<'_>) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let palettes = ui
            .vertical(|ui| {
                ui.set_width(240.0);
                panel.presets(ui);
            })
            .response
            .rect;
        let (separator, _) = ui.allocate_exact_size(vec2(1.0, 0.0), egui::Sense::hover());
        let editor = ui.vertical(|ui| panel.picker(ui)).response.rect;
        let rule = egui::Rect::from_min_max(
            separator.min,
            egui::pos2(separator.right(), palettes.bottom().max(editor.bottom())),
        );
        ui.painter()
            .rect_filled(rule, 0, Color32::from_black_alpha(15));
    });
}
