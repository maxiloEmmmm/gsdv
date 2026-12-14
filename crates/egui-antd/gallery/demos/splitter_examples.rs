use egui::{Align, Align2, Color32, Frame, Id, Shadow, Ui, UiBuilder, vec2};
use egui_antd::{
    Button, FlexItem, FlexItemsOptions, FlexOptions, GridJustify, HeadingLevel,
    MultiSplitterOptions, RadioButtonItem, RadioGroupOptions, SplitterCollapseVisibility,
    SplitterEventKind, SplitterOptions, SplitterOrientation, SplitterPanel, SplitterPanelCollapse,
    SplitterPresentation, SwitchOptions, TextKind, Theme, flex_items, radio_group,
    splitter_panels_with, splitter_with, switch_with, typography,
};

/// Sizes owned by the controlled and double-click reset demos.
#[derive(Clone)]
struct SplitterExamples {
    /// Width fraction assigned to the left controlled panel.
    control: f32,
    /// Whether the controlled separator responds to input.
    resizable: bool,
    /// Independently resized panels with a shared reset value.
    panels: [SplitterPanel; 3],
    /// Currently selected collapsible icon visibility.
    visibility: usize,
    /// Panel widths in the collapsible icon example.
    collapsible: [SplitterPanel; 3],
    /// Ratio owned by the horizontal nested group.
    outer: f32,
    /// Ratio owned by the vertical nested group.
    inner: f32,
    /// Independent positions for the styled splitters.
    styled: [f32; 2],
}

impl Default for SplitterExamples {
    /// Start with equal controlled panels and a 30/40/30 reset example.
    fn default() -> Self {
        Self {
            control: 0.5,
            resizable: true,
            panels: reset_panels(),
            visibility: 1,
            collapsible: [SplitterPanel {
                fraction: 1.0 / 3.0,
                ..Default::default()
            }; 3],
            outer: 0.5,
            inner: 0.5,
            styled: [0.5; 2],
        }
    }
}

/// Render the controlled and double-click reset examples. Example: Reset returns to equal halves.
pub fn show(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<SplitterExamples>(id))
        .unwrap_or_default();
    state.controlled(ui);
    ui.add_space(24.0);
    state.reset(ui);
    ui.add_space(24.0);
    state.collapse_icons(ui, id.with("visibility"));
    ui.add_space(24.0);
    state.nested(ui);
    ui.add_space(24.0);
    state.styled(ui);
    ui.data_mut(|data| data.insert_temp(id, state));
}

impl SplitterExamples {
    /// Style the root and divider independently in the two semantic style examples.
    fn styled(&mut self, ui: &mut Ui) {
        ui.scope_builder(
            UiBuilder::new()
                .accessibility_role(egui::Role::Group)
                .accessibility_label("Styled splitters"),
            |ui| {
                let background = Color32::from_rgb(255, 251, 230);
                let colored = Frame::new()
                    .fill(background)
                    .shadow(splitter_shadow())
                    .show(ui, |ui| {
                        egui_antd::splitter_with(
                            ui,
                            &mut self.styled[0],
                            200.0,
                            SplitterOptions::default(),
                            SplitterPresentation {
                                dragger: Some(&|painter, grip| {
                                    painter.rect_filled(
                                        egui::Rect::from_center_size(grip.center, vec2(2.0, 24.0)),
                                        0,
                                        Color32::from_rgba_unmultiplied(194, 223, 252, 102),
                                    );
                                }),
                                ..Default::default()
                            },
                            |ui| panel_text(ui, "First"),
                            |ui| panel_text(ui, "Second"),
                        );
                    });
                ui.add_space(24.0);
                let outlined = Frame::new()
                    .fill(Theme::current(ui).surface)
                    .shadow(splitter_shadow())
                    .show(ui, |ui| {
                        splitter_with(
                            ui,
                            &mut self.styled[1],
                            200.0,
                            SplitterOptions::default(),
                            SplitterPresentation::default(),
                            |ui| panel_text(ui, "First"),
                            |ui| panel_text(ui, "Second"),
                        );
                    });
                let rect = outlined.response.rect.shrink(1.0);
                let outline = [
                    rect.left_top(),
                    rect.right_top(),
                    rect.right_bottom(),
                    rect.left_bottom(),
                    rect.left_top(),
                ];
                ui.painter().extend(egui::Shape::dashed_line(
                    &outline,
                    egui::Stroke::new(2.0, Theme::current(ui).text),
                    5.0,
                    4.0,
                ));
                colored.response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Group, true, "Colored splitter")
                });
                outlined.response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Group, true, "Outlined splitter")
                });
            },
        );
    }

    /// Switch between hover, always-visible, and hidden collapse arrows.
    fn collapse_icons(&mut self, ui: &mut Ui, id: Id) {
        ui.scope_builder(
            UiBuilder::new()
                .accessibility_role(egui::Role::Group)
                .accessibility_label("Collapsible icon splitter"),
            |ui| {
                ui.horizontal(|ui| {
                    typography(ui, TextKind::Body, "ShowCollapsibleIcon: ");
                    radio_group(
                        ui,
                        id,
                        "Collapse icon visibility",
                        &["Auto", "True", "False"].map(RadioButtonItem::new),
                        &mut self.visibility,
                        RadioGroupOptions::default(),
                    );
                });
                let collapse = [SplitterPanelCollapse {
                    start: true,
                    end: true,
                    visibility: [
                        SplitterCollapseVisibility::Auto,
                        SplitterCollapseVisibility::Always,
                        SplitterCollapseVisibility::Hidden,
                    ][self.visibility],
                }; 3];
                self.collapsible[0].minimum = 0.2;
                splitter_surface(ui, |ui| {
                    splitter_panels_with(
                        ui,
                        &mut self.collapsible,
                        200.0,
                        MultiSplitterOptions::default(),
                        &collapse,
                        SplitterPresentation::default(),
                        |index, ui| panel_text(ui, ["First", "Second", "Third"][index]),
                    );
                });
            },
        );
    }

    /// Split the right pane vertically while the left pane remains collapsible.
    fn nested(&mut self, ui: &mut Ui) {
        ui.scope_builder(
            UiBuilder::new()
                .accessibility_role(egui::Role::Group)
                .accessibility_label("Nested splitter"),
            |ui| {
                splitter_surface(ui, |ui| {
                    splitter_with(
                        ui,
                        &mut self.outer,
                        300.0,
                        SplitterOptions {
                            collapsible: [true, false],
                            ..Default::default()
                        },
                        SplitterPresentation::default(),
                        |ui| panel_text(ui, "Left"),
                        |ui| {
                            splitter_with(
                                ui,
                                &mut self.inner,
                                300.0,
                                SplitterOptions {
                                    orientation: SplitterOrientation::Vertical,
                                    ..Default::default()
                                },
                                SplitterPresentation::default(),
                                |ui| panel_text(ui, "Top"),
                                |ui| panel_text(ui, "Bottom"),
                            );
                        },
                    );
                })
            },
        );
    }

    /// Resize two panels and externally reset or lock their current sizes.
    fn controlled(&mut self, ui: &mut Ui) {
        ui.scope_builder(
            UiBuilder::new()
                .accessibility_role(egui::Role::Group)
                .accessibility_label("Controlled splitter"),
            |ui| {
                splitter_surface(ui, |ui| {
                    splitter_with(
                        ui,
                        &mut self.control,
                        200.0,
                        SplitterOptions {
                            minimum: [0.0; 2],
                            resizable: self.resizable,
                            ..Default::default()
                        },
                        SplitterPresentation::default(),
                        |ui| panel_text(ui, "First"),
                        |ui| panel_text(ui, "Second"),
                    );
                });
                ui.add_space(8.0);
                flex_items(
                    ui,
                    FlexItemsOptions {
                        flex: FlexOptions {
                            align: Align::Center,
                            ..Default::default()
                        },
                        justify: GridJustify::SpaceBetween,
                        ..Default::default()
                    },
                    &[
                        FlexItem::fixed(vec2(96.0, 32.0)),
                        FlexItem::fixed(vec2(68.0, 32.0)),
                    ],
                    |ui, index| {
                        if index == 0 {
                            switch_with(
                                ui,
                                "Resize enabled",
                                &mut self.resizable,
                                SwitchOptions {
                                    checked_label: "Enabled",
                                    unchecked_label: "Disabled",
                                    ..Default::default()
                                },
                            );
                        } else if ui.add(Button::new("Reset").block(true)).clicked() {
                            self.control = 0.5;
                            ui.ctx().request_repaint();
                        }
                    },
                );
            },
        );
    }

    /// Reset three panels when any separator receives a double click.
    fn reset(&mut self, ui: &mut Ui) {
        ui.scope_builder(
            UiBuilder::new()
                .accessibility_role(egui::Role::Group)
                .accessibility_label("Reset splitter"),
            |ui| {
                let mut reset = false;
                let mut observe = |event: egui_antd::SplitterEvent| {
                    reset |= event.kind == SplitterEventKind::DraggerDoubleClick;
                };
                splitter_surface(ui, |ui| {
                    splitter_panels_with(
                        ui,
                        &mut self.panels,
                        200.0,
                        MultiSplitterOptions::default(),
                        &[],
                        SplitterPresentation {
                            on_event: Some(&mut observe),
                            ..Default::default()
                        },
                        |index, ui| panel_text(ui, ["Panel 1", "Panel 2", "Panel 3"][index]),
                    );
                });
                if reset {
                    self.panels = reset_panels();
                    ui.ctx().request_repaint();
                }
            },
        );
    }
}

/// Return the official controlled default sizes. Example: the middle panel receives 40%.
fn reset_panels() -> [SplitterPanel; 3] {
    [0.3, 0.4, 0.3].map(|fraction| SplitterPanel {
        fraction,
        ..Default::default()
    })
}

/// Paint the canvas of the splitter with the demo's diffuse shadow.
fn splitter_surface(ui: &mut Ui, draw: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(Theme::current(ui).surface)
        .shadow(splitter_shadow())
        .show(ui, draw);
}

/// Match the even shadow around the splitter examples.
fn splitter_shadow() -> Shadow {
    Shadow {
        offset: [0, 0],
        blur: 10,
        spread: 0,
        color: Color32::from_black_alpha(26),
    }
}

/// Center a panel's heading. Example: resizing Panel 1 moves its heading with the pane.
fn panel_text(ui: &mut Ui, text: &str) {
    let rect = ui.max_rect();
    let size = vec2(ui.available_width(), 24.0);
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(Align2::CENTER_CENTER.align_size_within_rect(size, rect))
            .layout(egui::Layout::top_down(Align::Center)),
    );
    typography(&mut child, TextKind::Heading(HeadingLevel::Five), text);
}
