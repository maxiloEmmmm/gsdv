use egui::{Align, Color32, Ui};
use egui_antd::{DividerOptions, DividerVariant, Size, TextKind, divider_with, typography};

/// Draw the official horizontal, variant and semantic style examples.
/// Example: Solid, Dotted and Dashed share the same green rail color.
pub fn show(ui: &mut Ui) {
    let copy = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed nonne merninisti licere mihi ista probare, quae sunt a te dicta? Refert tamen, quo modo.";
    typography(ui, TextKind::Body, copy);
    for variant in [DividerVariant::Solid, DividerVariant::Dashed] {
        divider_with(
            ui,
            DividerOptions {
                variant,
                ..Default::default()
            },
        );
        typography(ui, TextKind::Body, copy);
    }
    ui.add_space(20.0);
    typography(ui, TextKind::Body, copy);
    for (title, variant) in [
        ("Solid", DividerVariant::Solid),
        ("Dotted", DividerVariant::Dotted),
        ("Dashed", DividerVariant::Dashed),
    ] {
        divider_with(
            ui,
            DividerOptions {
                title: Some(title),
                variant,
                rail_color: Some(Color32::from_rgb(124, 179, 5)),
                ..Default::default()
            },
        );
        typography(ui, TextKind::Body, copy);
    }
    ui.add_space(20.0);
    divider_with(
        ui,
        DividerOptions {
            title: Some("classNames Object"),
            ..Default::default()
        },
    );
    divider_with(
        ui,
        DividerOptions {
            title: Some("classNames Function"),
            placement: Align::Min,
            ..Default::default()
        },
    );
    divider_with(
        ui,
        DividerOptions {
            title: Some("styles Object"),
            variant: DividerVariant::Dashed,
            rail_width: 2.0,
            rail_opacity: 0.85,
            title_italic: true,
            ..Default::default()
        },
    );
    ui.scope(|ui| {
        ui.multiply_opacity(0.6);
        divider_with(
            ui,
            DividerOptions {
                title: Some("styles Function"),
                size: Size::Small,
                ..Default::default()
            },
        );
    });
}
