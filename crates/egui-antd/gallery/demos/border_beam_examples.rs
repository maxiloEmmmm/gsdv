use std::time::Duration;

use egui::{Color32, Frame, Id, Stroke, Ui};
use egui_antd::{
    BorderBeamColor, BorderBeamItem, BorderBeamOptions, BorderBeamStop, CardOptions, TextKind,
    Theme, border_beam_on, card_with, segmented, typography,
};

/// Add the beam to cards, a custom frame, and the six gradient choices.
/// Example: Aurora applies purple, cyan and light blue stops to the same card.
pub fn show(ui: &mut Ui, id: Id) {
    let color_id = id.with("beam gradient");
    let mut selected = ui
        .data(|data| data.get_temp::<usize>(color_id))
        .unwrap_or(0);
    card(
        ui,
        id.with("basic card"),
        "Workspace overview",
        "Review task status, deployment health, and recent automation activity in one panel.",
        360.0,
        BorderBeamOptions::default(),
    );
    ui.add_space(16.0);
    let custom = Frame::new()
        .corner_radius(8)
        .stroke(Stroke::new(1.0, Color32::from_gray(240)))
        .fill(Theme::current(ui).surface)
        .inner_margin(24)
        .show(ui, |ui| {
            ui.set_width(370.0);
            ui.set_min_height(110.0);
            typography(ui, TextKind::Body,
                "Review task status, deployment health, and recent automation activity in one custom container.");
        });
    border_beam_on(
        ui,
        id.with("custom container"),
        &custom.response,
        BorderBeamOptions::default(),
    );
    ui.add_space(16.0);
    segmented(
        ui,
        &["Ocean", "Sunset", "Aurora", "Forest", "Ember", "Nebula"],
        &mut selected,
    );
    ui.data_mut(|data| data.insert_temp(color_id, selected));
    let (title, detail, colors, middle) = [
        (
            "Ocean",
            "A calm blue-green accent that works well for data views and cloud tooling.",
            [(22, 119, 255), (54, 207, 201), (149, 222, 100)],
            52.0,
        ),
        (
            "Sunset",
            "A warm highlight for upgrade prompts, featured cards, and marketing blocks.",
            [(255, 122, 69), (255, 77, 79), (255, 133, 192)],
            49.0,
        ),
        (
            "Aurora",
            "A vivid cool-toned beam suited for AI assistants, copilots, and automation panels.",
            [(124, 58, 237), (6, 182, 212), (103, 232, 249)],
            57.0,
        ),
        (
            "Forest",
            "A bright natural palette that feels good on recommendation and growth-oriented cards.",
            [(34, 197, 94), (163, 230, 53), (250, 204, 21)],
            54.0,
        ),
        (
            "Ember",
            "A high-energy warm gradient for important alerts, launch cards, and hot paths.",
            [(250, 84, 28), (255, 120, 117), (255, 214, 102)],
            46.0,
        ),
        (
            "Nebula",
            "A cool purple-pink mix that fits experimental modules and product lab surfaces.",
            [(47, 84, 235), (114, 46, 209), (255, 133, 192)],
            44.0,
        ),
    ][selected];
    let stops = std::array::from_fn::<_, 3, _>(|index| {
        let (r, g, b) = colors[index];
        BorderBeamStop {
            percent: [0.0, middle, 100.0][index],
            color: Color32::from_rgb(r, g, b),
        }
    });
    card(
        ui,
        id.with("gradient card"),
        title,
        detail,
        480.0,
        BorderBeamOptions {
            beam: BorderBeamItem {
                color: Some(BorderBeamColor::Gradient(&stops)),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    ui.add_space(16.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        for (name, seconds, detail) in [
            (
                "Fast",
                3,
                "A quick loop for temporary highlights and active modules.",
            ),
            (
                "Default",
                6,
                "The original pacing for most emphasized containers.",
            ),
            (
                "Slow",
                12,
                "A calmer loop for persistent panels and ambient surfaces.",
            ),
        ] {
            card(
                ui,
                id.with(name),
                name,
                detail,
                220.0,
                BorderBeamOptions {
                    duration: Duration::from_secs(seconds),
                    ..Default::default()
                },
            );
        }
    });
    ui.add_space(16.0);
    for (name, length, detail) in [
        (
            "Default 100px",
            100.0,
            "Uses the default 100px visible beam segment.",
        ),
        (
            "Compact",
            56.0,
            "Keeps the highlight shorter for dense card groups.",
        ),
        (
            "Extended",
            160.0,
            "Creates a longer highlight for wider feature panels.",
        ),
    ] {
        card(
            ui,
            id.with(name),
            name,
            detail,
            360.0,
            BorderBeamOptions {
                beam: BorderBeamItem {
                    size: Some(length),
                    ..Default::default()
                },
                ..Default::default()
            },
        );
    }
    card(
        ui,
        id.with("line width"),
        "Custom line width",
        "Set lineWidth to match the border width of this container.",
        360.0,
        BorderBeamOptions {
            beam: BorderBeamItem {
                line_width: Some(2.0),
                ..Default::default()
            },
            ..Default::default()
        },
    );
}

/// Draw a card and use its actual response as the beam's bounds.
fn card(
    ui: &mut Ui,
    id: Id,
    title: &str,
    detail: &str,
    width: f32,
    options: BorderBeamOptions<'_>,
) {
    let card = card_with(
        ui,
        title,
        CardOptions {
            width: Some(width),
            ..Default::default()
        },
        |ui| {
            typography(ui, TextKind::Body, detail);
        },
    );
    border_beam_on(ui, id, &card.response, options);
}
