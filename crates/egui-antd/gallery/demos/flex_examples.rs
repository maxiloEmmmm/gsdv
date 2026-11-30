use egui::{
    Align, Color32, Frame, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui, WidgetInfo, pos2,
    vec2,
};
use egui_antd::{
    Button, ButtonVariant, FlexItem, FlexItemsOptions, FlexOptions, GridJustify, RadioButtonItem,
    RadioGroupOptions, TextKind, Theme, flex_items, flex_with, radio_group, segmented, slider,
    typography,
};

/// Options selected in each independently interactive Flex example.
#[derive(Clone, Default)]
struct FlexExamples {
    /// Direction of the four colored blocks.
    direction: usize,
    /// Space placement on the main axis.
    justify: usize,
    /// Alignment across the main axis.
    align: usize,
    /// Selected preset or custom gap.
    gap: usize,
    /// Gap edited by the slider.
    custom_gap: f64,
}

/// Render the official direction, alignment and gap examples.
/// Example: choosing vertical stacks four 54-point blocks.
pub fn show(ui: &mut Ui, id: egui::Id) {
    let mut state = ui
        .data(|data| data.get_temp::<FlexExamples>(id))
        .unwrap_or_default();
    state.direction(ui, id.with("direction"));
    ui.add_space(24.0);
    state.alignment(ui);
    ui.add_space(24.0);
    state.gap(ui, id.with("gap"));
    ui.add_space(24.0);
    combination(ui, id.with("cover"));
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Combine a cover with a right-aligned column inside one interactive card.
/// Example: clicking Get Started asks the app to open Ant Design in a new tab.
fn combination(ui: &mut Ui, id: egui::Id) {
    let texture = ui
        .data(|data| data.get_temp::<TextureHandle>(id))
        .unwrap_or_else(|| {
            let texture = ui.ctx().load_texture(
                "Flex example landscape",
                super::landscape(),
                egui::TextureOptions::LINEAR,
            );
            ui.data_mut(|data| data.insert_temp(id, texture.clone()));
            texture
        });
    let theme = Theme::current(ui);
    let height = 268.0;
    let width = ui.available_width().min(620.0);
    let cover_width = 273.0_f32.min(width * 0.44);
    let body = width - cover_width - 2.0;
    let frame = Frame::new()
        .fill(theme.surface)
        .stroke(Stroke::new(1.0, Color32::from_gray(240)))
        .corner_radius(8);
    frame.show(ui, |ui| {
        ui.set_width(width - 2.0);
        flex_items(
            ui,
            FlexItemsOptions::default(),
            &[
                FlexItem::fixed(vec2(cover_width, height)),
                FlexItem::fixed(vec2(body, height)),
            ],
            |ui, index| {
                if index == 0 {
                    let (rect, image) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
                    ui.painter().image(
                        texture.id(), rect, Rect::from_min_max(pos2(0.2, 0.0), pos2(0.8, 1.0)),
                        Color32::WHITE,
                    );
                    image.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, "Workspace landscape"));
                } else {
                    Frame::new().inner_margin(32).show(ui, |ui| {
                        let height = height - 64.0;
                        flex_items(
                            ui,
                            FlexItemsOptions {
                                height: Some(height),
                                justify: GridJustify::SpaceBetween,
                                flex: FlexOptions { vertical: true, align: Align::Max, ..Default::default() },
                                ..Default::default()
                            },
                            &[
                                FlexItem::fixed(vec2(ui.available_width(), 124.0)),
                                FlexItem::fixed(vec2(112.0, 32.0)),
                            ],
                            |ui, index| {
                                if index == 0 {
                                    typography(ui, TextKind::Title,
                                        "“antd is an enterprise-class UI design language and React UI library.”");
                                } else if ui.add(Button::primary("Get Started").block(true)).clicked() {
                                    ui.ctx().open_url(egui::OpenUrl::new_tab("https://ant.design"));
                                }
                            },
                        );
                    });
                }
            },
        );
    });
}

impl FlexExamples {
    /// Choose the direction of four equal blocks. Example: horizontal fills one row.
    fn direction(&mut self, ui: &mut Ui, id: egui::Id) {
        radio_group(
            ui,
            id,
            "Flex direction",
            &["horizontal", "vertical"].map(RadioButtonItem::new),
            &mut self.direction,
            RadioGroupOptions::default(),
        );
        ui.add_space(8.0);
        let items = [FlexItem::fixed(vec2(ui.available_width() / 4.0, 54.0)); 4];
        flex_items(
            ui,
            FlexItemsOptions {
                flex: FlexOptions {
                    vertical: self.direction == 1,
                    ..Default::default()
                },
                ..Default::default()
            },
            &items,
            |ui, index| {
                let (rect, tile) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
                let color = if index % 2 == 0 {
                    Color32::from_rgba_unmultiplied(22, 119, 255, 191)
                } else {
                    Color32::from_rgb(22, 119, 255)
                };
                ui.painter().rect_filled(rect, 0, color);
                tile.widget_info(|| {
                    WidgetInfo::labeled(egui::Role::Label, true, format!("Flex tile {}", index + 1))
                });
            },
        );
    }

    /// Choose six main-axis placements and three cross-axis alignments.
    /// Example: space-between and flex-end place buttons along the bottom corners.
    fn alignment(&mut self, ui: &mut Ui) {
        typography(ui, TextKind::Body, "Select justify :");
        ui.scope_builder(
            egui::UiBuilder::new()
                .accessibility_role(egui::Role::Group)
                .accessibility_label("Flex justification"),
            |ui| {
                segmented(
                    ui,
                    &[
                        "flex-start",
                        "center",
                        "flex-end",
                        "space-between",
                        "space-around",
                        "space-evenly",
                    ],
                    &mut self.justify,
                );
            },
        );
        typography(ui, TextKind::Body, "Select align :");
        ui.scope_builder(
            egui::UiBuilder::new()
                .accessibility_role(egui::Role::Group)
                .accessibility_label("Flex alignment"),
            |ui| {
                segmented(ui, &["flex-start", "center", "flex-end"], &mut self.align);
            },
        );
        let items = [FlexItem::fixed(vec2(81.0, 32.0)); 4];
        let outline = ui.painter().add(egui::Shape::Noop);
        let surface = flex_items(
            ui,
            FlexItemsOptions {
                flex: FlexOptions {
                    align: [Align::Min, Align::Center, Align::Max][self.align],
                    ..Default::default()
                },
                height: Some(120.0),
                justify: [
                    GridJustify::Start,
                    GridJustify::Center,
                    GridJustify::End,
                    GridJustify::SpaceBetween,
                    GridJustify::SpaceAround,
                    GridJustify::SpaceEvenly,
                ][self.justify],
                ..Default::default()
            },
            &items,
            |ui, index| {
                ui.add(Button::primary("Primary").block(true))
                    .accessible_name(format!("Aligned primary {}", index + 1));
            },
        );
        ui.painter().set(
            outline,
            egui::Shape::rect_stroke(
                Rect::from_min_max(surface.rect.min, surface.rect.max),
                6,
                Stroke::new(1.0, Color32::from_rgb(64, 169, 255)),
                StrokeKind::Inside,
            ),
        );
    }

    /// Choose a fixed gap or drag the custom gap slider. Example: large applies 24 points.
    fn gap(&mut self, ui: &mut Ui, id: egui::Id) {
        radio_group(
            ui,
            id,
            "Flex gap",
            &["small", "medium", "large", "customize"].map(RadioButtonItem::new),
            &mut self.gap,
            RadioGroupOptions::default(),
        );
        let gap = if self.gap == 3 {
            slider(ui, "Custom Flex gap", &mut self.custom_gap, 0.0..=100.0);
            self.custom_gap as f32
        } else {
            [8.0, 16.0, 24.0][self.gap]
        };
        flex_with(
            ui,
            FlexOptions {
                gap: vec2(gap, 0.0),
                ..Default::default()
            },
            |ui| {
                ui.add(Button::primary("Primary"))
                    .accessible_name("Gap primary");
                ui.add(Button::new("Default"))
                    .accessible_name("Gap default");
                ui.add(Button::new("Dashed").variant(ButtonVariant::Dashed));
                ui.add(Button::new("Link").variant(ButtonVariant::Link));
            },
        );
    }
}
