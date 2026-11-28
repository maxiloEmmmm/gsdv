use egui::{Color32, Frame, Ui};
use egui_antd::{Button, ButtonColor, ButtonVariant};

/// Render the official basic/danger/ghost/disabled examples and collect activations.
pub fn button_usage(ui: &mut Ui, example: usize, activations: &mut usize) {
    if example == 3 {
        ghost_surface(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (label, variant, color) in [
                    ("Primary", ButtonVariant::Solid, ButtonColor::Primary),
                    ("Default", ButtonVariant::Outlined, ButtonColor::Default),
                    ("Dashed", ButtonVariant::Dashed, ButtonColor::Default),
                    ("Danger", ButtonVariant::Solid, ButtonColor::Danger),
                ] {
                    *activations += usize::from(
                        ui.add(Button::new(label).variant(variant).color(color).ghost(true))
                            .clicked(),
                    );
                }
            });
        });
        return;
    }
    if example == 4 {
        for (label, variant, color, href) in [
            ("Primary", ButtonVariant::Solid, ButtonColor::Primary, false),
            (
                "Default",
                ButtonVariant::Outlined,
                ButtonColor::Default,
                false,
            ),
            ("Dashed", ButtonVariant::Dashed, ButtonColor::Default, false),
            ("Text", ButtonVariant::Text, ButtonColor::Default, false),
            ("Link", ButtonVariant::Link, ButtonColor::Primary, false),
            (
                "Href Primary",
                ButtonVariant::Solid,
                ButtonColor::Primary,
                true,
            ),
            (
                "Danger Default",
                ButtonVariant::Outlined,
                ButtonColor::Danger,
                false,
            ),
            (
                "Danger Text",
                ButtonVariant::Text,
                ButtonColor::Danger,
                false,
            ),
            (
                "Danger Link",
                ButtonVariant::Link,
                ButtonColor::Danger,
                false,
            ),
        ] {
            disabled_pair(ui, label, variant, color, false, href, activations);
        }
        ghost_surface(ui, |ui| {
            disabled_pair(
                ui,
                "Ghost",
                ButtonVariant::Outlined,
                ButtonColor::Default,
                true,
                false,
                activations,
            );
        });
        return;
    }
    ui.horizontal_wrapped(|ui| {
        for (label, variant, color) in [
            ("Primary", ButtonVariant::Solid, ButtonColor::Primary),
            ("Default", ButtonVariant::Outlined, ButtonColor::Default),
            ("Dashed", ButtonVariant::Dashed, ButtonColor::Default),
            ("Text", ButtonVariant::Text, ButtonColor::Default),
            ("Link", ButtonVariant::Link, ButtonColor::Primary),
        ] {
            let color = if example == 2 {
                ButtonColor::Danger
            } else {
                color
            };
            let label = if example == 1 {
                format!("{label} Button")
            } else {
                label.to_owned()
            };
            *activations += usize::from(
                ui.add(Button::new(label).variant(variant).color(color))
                    .clicked(),
            );
        }
    });
}

/// Place a ghost group on the upstream contrasting background. Example: a white outline over gray.
fn ghost_surface(ui: &mut Ui, draw: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(Color32::from_rgb(190, 200, 200))
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            draw(ui);
        });
}

/// Compare an enabled action with its disabled counterpart. Example: disabled Href cannot open the site.
fn disabled_pair(
    ui: &mut Ui,
    label: &str,
    variant: ButtonVariant,
    color: ButtonColor,
    ghost: bool,
    href: bool,
    activations: &mut usize,
) {
    ui.horizontal(|ui| {
        for enabled in [true, false] {
            let caption = if enabled {
                label.to_owned()
            } else {
                format!("{label}(disabled)")
            };
            if ui
                .add(
                    Button::new(caption)
                        .variant(variant)
                        .color(color)
                        .ghost(ghost)
                        .enabled(enabled),
                )
                .clicked()
            {
                *activations += 1;
                if href {
                    ui.ctx()
                        .open_url(egui::OpenUrl::same_tab("https://ant.design/index-cn"));
                }
            }
        }
    });
}
