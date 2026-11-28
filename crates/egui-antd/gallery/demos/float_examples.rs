use egui::{Color32, Id, Pos2, Stroke, Ui, Vec2, vec2};
use egui_antd::{
    BackTopOptions, BadgeContent, BadgeOptions, FloatButtonOptions, FloatButtonShape,
    FloatGroupItem, FloatGroupOptions, FloatGroupPlacement, FloatGroupTrigger, IconStyle,
    OfficialIcon, PresetColor, Theme, back_top, back_top_scroll_offset, float_button_draggable,
    float_button_group, float_button_stack, float_button_with, paint_text, switch,
};

/// State for the individually selectable official FloatButton examples.
#[derive(Clone)]
pub struct FloatExamples {
    /// Selected example in the gallery.
    pub example: &'static str,
    /// Shared visibility for the controlled menu examples.
    pub open: bool,
    /// Visibility of independent click, hover and placement menus.
    pub menus: [bool; 4],
    /// Last drag displacement from the original anchor.
    pub offset: Vec2,
    /// Number of button actions.
    pub activations: usize,
    /// Most recent scroll offset.
    pub scroll: f32,
}

impl Default for FloatExamples {
    /// Start at the basic example, with the controlled groups initially open.
    fn default() -> Self {
        Self {
            example: "basic",
            open: true,
            menus: [false; 4],
            offset: Vec2::ZERO,
            activations: 0,
            scroll: 0.0,
        }
    }
}

impl FloatExamples {
    /// Render the chosen example. Example: `show(ui, "placement")` displays four independent triggers.
    pub fn show(&mut self, ui: &mut Ui, example: &str) {
        let ctx = ui.ctx().clone();
        let anchor = ctx.content_rect().right_bottom() - vec2(24.0, 48.0);
        match example {
            "basic" => {
                if float_button_with(&ctx, Id::new("basic"), "Quick action", Default::default())
                    .clicked()
                {
                    self.activations += 1;
                }
            }
            "type" | "shape" | "content" | "tooltip" => self.buttons(ui, example, anchor),
            "group" | "badge" | "style-class" => self.stacks(ui, example, anchor),
            "group-menu" | "controlled" => self.menus(ui, example == "controlled", anchor),
            "placement" => self.placements(ui),
            "draggable" => {
                if float_button_draggable(
                    &ctx,
                    Id::new("drag"),
                    "Draggable action",
                    Default::default(),
                    &mut self.offset,
                )
                .clicked()
                {
                    self.activations += 1;
                }
            }
            "back-top" | "progress-ring" => self.back_top(ui, example == "progress-ring", anchor),
            _ => {}
        }
    }

    /// Draw the single-instance examples with their documented insets and decorations.
    fn buttons(&mut self, ui: &Ui, example: &str, anchor: Pos2) {
        let square = FloatButtonShape::Square;
        let opts = match example {
            "type" => vec![
                (
                    "Primary action",
                    FloatButtonOptions {
                        primary: true,
                        icon: icon("question-circle"),
                        ..Default::default()
                    },
                ),
                (
                    "Default action",
                    FloatButtonOptions {
                        anchor: Some(anchor - vec2(70.0, 0.0)),
                        icon: icon("question-circle"),
                        ..Default::default()
                    },
                ),
            ],
            "shape" => vec![
                (
                    "Square action",
                    FloatButtonOptions {
                        primary: true,
                        shape: square,
                        icon: icon("customer-service"),
                        ..Default::default()
                    },
                ),
                (
                    "Round action",
                    FloatButtonOptions {
                        anchor: Some(anchor - vec2(70.0, 0.0)),
                        primary: true,
                        icon: icon("customer-service"),
                        ..Default::default()
                    },
                ),
            ],
            "content" => vec![
                (
                    "Help icon and description",
                    FloatButtonOptions {
                        shape: square,
                        content: Some("HELP INFO"),
                        icon: icon("file-text"),
                        ..Default::default()
                    },
                ),
                (
                    "Help description",
                    FloatButtonOptions {
                        anchor: Some(anchor - vec2(70.0, 0.0)),
                        shape: square,
                        content: Some("HELP INFO"),
                        ..Default::default()
                    },
                ),
                (
                    "Help icon and short description",
                    FloatButtonOptions {
                        anchor: Some(anchor - vec2(140.0, 0.0)),
                        shape: square,
                        content: Some("HELP"),
                        icon: icon("file-text"),
                        ..Default::default()
                    },
                ),
            ],
            _ => vec![
                (
                    "Documents help",
                    FloatButtonOptions {
                        tooltip: Some("Documents"),
                        ..Default::default()
                    },
                ),
                (
                    "Version help",
                    FloatButtonOptions {
                        anchor: Some(anchor - vec2(0.0, 60.0)),
                        tooltip: Some("Since 5.25.0+"),
                        tooltip_color: Some(Color32::from_rgb(22, 119, 255)),
                        ..Default::default()
                    },
                ),
            ],
        };
        for (name, options) in opts {
            if float_button_with(ui.ctx(), Id::new(name), name, options).clicked() {
                self.activations += 1;
            }
        }
    }

    /// Demonstrate equal-shape stacks, count and dot badges, and styled root and ink.
    fn stacks(&mut self, ui: &Ui, example: &str, anchor: Pos2) {
        let ctx = ui.ctx();
        let item = |name, icon_name| FloatGroupItem {
            name,
            button: FloatButtonOptions {
                icon: icon_name,
                ..Default::default()
            },
        };
        let leading = anchor - vec2(70.0, 0.0);
        let square = FloatButtonShape::Square;
        let circle = FloatButtonShape::Circle;
        if example == "group" {
            let round = [
                item("Round question", icon("question-circle")),
                item("Round document", None),
                item("Round top", icon("vertical-align-top")),
            ];
            let square_items = [
                item("Square question", icon("question-circle")),
                item("Square document", None),
                item("Square sync", icon("sync")),
                item("Square top", icon("vertical-align-top")),
            ];
            self.activations += usize::from(
                float_button_stack(ctx, Id::new("round stack"), &round, circle, Some(anchor))
                    .is_some(),
            );
            self.activations += usize::from(
                float_button_stack(
                    ctx,
                    Id::new("square stack"),
                    &square_items,
                    square,
                    Some(leading),
                )
                .is_some(),
            );
        } else if example == "badge" {
            let with_badge = |name, count, badge_options, icon, tooltip| FloatGroupItem {
                name,
                button: FloatButtonOptions {
                    icon,
                    badge: Some(BadgeContent::Count(count)),
                    badge_options,
                    tooltip,
                    ..Default::default()
                },
            };
            float_button_with(
                ctx,
                Id::new("dot"),
                "Dot badge",
                FloatButtonOptions {
                    anchor: Some(anchor - vec2(140.0, 0.0)),
                    badge: Some(BadgeContent::Dot),
                    ..Default::default()
                },
            );
            let five = [
                with_badge(
                    "Blue five",
                    5,
                    BadgeOptions {
                        preset: Some(PresetColor::Blue),
                        ..Default::default()
                    },
                    None,
                    Some("custom badge color"),
                ),
                with_badge("Red five", 5, BadgeOptions::default(), None, None),
            ];
            let counts = [
                with_badge(
                    "Twelve",
                    12,
                    BadgeOptions::default(),
                    icon("question-circle"),
                    None,
                ),
                with_badge(
                    "One hundred twenty-three",
                    123,
                    BadgeOptions {
                        overflow_count: 999,
                        ..Default::default()
                    },
                    None,
                    None,
                ),
                item("Badge top", icon("vertical-align-top")),
            ];
            self.activations += usize::from(
                float_button_stack(ctx, Id::new("five stack"), &five, circle, Some(leading))
                    .is_some(),
            );
            self.activations += usize::from(
                float_button_stack(ctx, Id::new("counts stack"), &counts, circle, Some(anchor))
                    .is_some(),
            );
        } else {
            let theme = Theme::current(ui);
            let style = FloatButtonOptions {
                radius: Some(egui::CornerRadius::same(6)),
                border: Stroke::new(1.0, theme.border),
                ..Default::default()
            };
            let items = [
                FloatGroupItem {
                    name: "Function styled float",
                    button: FloatButtonOptions {
                        fill: Some(Color32::from_gray(23)),
                        ink: Some(Color32::WHITE),
                        tooltip: Some("custom style class"),
                        ..style
                    },
                },
                FloatGroupItem {
                    name: "Object styled float",
                    button: FloatButtonOptions {
                        icon: icon("question-circle"),
                        shadow: Some(egui::epaint::Shadow {
                            offset: [0, 1],
                            blur: 2,
                            spread: 0,
                            color: Color32::from_black_alpha(13),
                        }),
                        ..style
                    },
                },
            ];
            self.activations += usize::from(
                float_button_stack(ctx, Id::new("styled stack"), &items, circle, Some(leading))
                    .is_some(),
            );
        }
    }

    /// Draw the two menu examples with independent activation or a common outside switch.
    fn menus(&mut self, ui: &mut Ui, controlled: bool, anchor: Pos2) {
        if controlled {
            switch(ui, "Both floating menus", &mut self.open);
        }
        for index in 0..2 {
            let names = if index == 0 {
                ["Right document", "Right second document", "Right comment"]
            } else {
                ["Left document", "Left second document", "Left comment"]
            };
            let items = menu_items(names);
            let mut external = self.open;
            let open = if controlled {
                &mut external
            } else {
                &mut self.menus[index]
            };
            let items = if controlled {
                &items[..]
            } else {
                &[items[0], items[2]][..]
            };
            let name = if index == 0 {
                "Click floating menu"
            } else {
                "Second floating menu"
            };
            let placement = if controlled { 64.0 } else { 70.0 };
            self.activations += usize::from(
                float_button_group(
                    ui.ctx(),
                    Id::new(name),
                    name,
                    open,
                    items,
                    FloatGroupOptions {
                        trigger: FloatButtonOptions {
                            shape: if controlled && index == 1 {
                                FloatButtonShape::Square
                            } else {
                                FloatButtonShape::Circle
                            },
                            primary: !controlled,
                            icon: icon("customer-service"),
                            ..Default::default()
                        },
                        anchor: Some(anchor - vec2(index as f32 * placement, 0.0)),
                        open_on: if !controlled && index == 1 {
                            FloatGroupTrigger::Hover
                        } else {
                            FloatGroupTrigger::Click
                        },
                        external_open: controlled,
                        ..Default::default()
                    },
                )
                .is_some(),
            );
        }
    }

    /// Place the four direction examples on the edges of a centered 100-point square.
    fn placements(&mut self, ui: &Ui) {
        let middle = ui.ctx().content_rect().center();
        for (index, (name, direction, offset)) in [
            ("top", FloatGroupPlacement::Top, vec2(0.0, -50.0)),
            ("right", FloatGroupPlacement::Right, vec2(50.0, 0.0)),
            ("bottom", FloatGroupPlacement::Bottom, vec2(0.0, 50.0)),
            ("left", FloatGroupPlacement::Left, vec2(-50.0, 0.0)),
        ]
        .into_iter()
        .enumerate()
        {
            let name_action = format!("{name} document");
            let name_comment = format!("{name} comment");
            let items = menu_items([&name_action, "", &name_comment]);
            let name_menu = format!("{name} placement");
            self.activations += usize::from(
                float_button_group(
                    ui.ctx(),
                    Id::new(name),
                    &name_menu,
                    &mut self.menus[index],
                    &[items[0], items[2]],
                    FloatGroupOptions {
                        trigger: FloatButtonOptions {
                            icon: icon(match name {
                                "top" => "up",
                                "bottom" => "down",
                                _ => name,
                            }),
                            ..Default::default()
                        },
                        anchor: Some(middle + offset + Vec2::splat(20.0)),
                        placement: direction,
                        ..Default::default()
                    },
                )
                .is_some(),
            );
        }
    }

    /// Scroll the long example and apply each BackTop action's pending scroll offset.
    fn back_top(&mut self, ui: &mut Ui, progress: bool, anchor: Pos2) {
        let first = Id::new("page back top");
        let second = Id::new("square page back top");
        let mut scroll = egui::ScrollArea::vertical()
            .max_height(ui.available_height())
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        if let Some(offset) =
            back_top_scroll_offset(ui, first).or_else(|| back_top_scroll_offset(ui, second))
        {
            scroll = scroll.vertical_scroll_offset(offset);
        }
        ui.spacing_mut().scroll.fade.strength = 0.0;
        let viewport_height = ui.ctx().content_rect().height();
        let scroll = scroll.show(ui, |ui| {
            ui.set_min_size(vec2(ui.available_width(), viewport_height * 3.0));
            for _ in 0..7 {
                paint_text(
                    ui,
                    "Scroll to bottom",
                    egui::FontId::proportional(14.0),
                    Theme::current(ui).text,
                );
            }
        });
        self.scroll = scroll.state.clamped_offset().y;
        for (id, name, button) in [
            (first, "Round back to top", FloatButtonOptions::default()),
            (
                second,
                "Square back to top",
                FloatButtonOptions {
                    shape: FloatButtonShape::Square,
                    anchor: Some(anchor - vec2(64.0, 0.0)),
                    ..Default::default()
                },
            ),
        ]
        .into_iter()
        {
            back_top(
                ui,
                id,
                name,
                self.scroll,
                scroll.content_size.y - scroll.inner_rect.height(),
                BackTopOptions {
                    visibility_height: if progress { 0.0 } else { 400.0 },
                    show_progress: progress,
                    button,
                    ..Default::default()
                },
            );
        }
    }
}

/// Resolve the referenced official outline icon. Example: `question-circle`.
fn icon(name: &str) -> Option<OfficialIcon> {
    OfficialIcon::find(name, IconStyle::Outlined)
}

/// Build the two document and one comment menu actions used by the official examples.
fn menu_items(names: [&str; 3]) -> [FloatGroupItem<'_>; 3] {
    let [first, second, comment] = names;
    [
        FloatGroupItem {
            name: first,
            button: FloatButtonOptions::default(),
        },
        FloatGroupItem {
            name: second,
            button: FloatButtonOptions::default(),
        },
        FloatGroupItem {
            name: comment,
            button: FloatButtonOptions {
                icon: icon("comment"),
                ..Default::default()
            },
        },
    ]
}
