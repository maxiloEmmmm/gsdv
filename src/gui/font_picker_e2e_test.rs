//! Pointer, text and popup interaction for the settings font picker.
use super::*;

/// Paint real frames and locate the text hit targets. Example: "Face 500" -> the corresponding painted row.
fn font_frame(
    ctx: &egui::Context,
    settings: &mut data::FontSurfaceSettings,
    filter: &mut FontPickerFilter,
    fonts: &[SystemFontEntry],
    events: Vec<egui::Event>,
) -> Vec<(String, egui::Pos2)> {
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(640.0, 500.0),
            )),
            events,
            ..Default::default()
        },
        |ui| {
            primary_font_picker(
                ui,
                "Terminal",
                settings,
                fonts,
                filter,
                true,
                320.0,
                AppLanguage::English,
            );
        },
    );
    output.textures_delta.clear();
    output
        .shapes
        .into_iter()
        .filter_map(|shape| {
            let egui::Shape::Text(text) = shape.shape else {
                return None;
            };
            Some((
                text.galley.text().to_owned(),
                text.pos + text.galley.rect.center().to_vec2(),
            ))
        })
        .collect()
}

/// Click a painted label and type a fuzzy path query. Example: "n42t" -> last installed fixture font.
#[test]
fn settings_font_popup_filters_paths_selects_visible_row_and_closes() {
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    let mut settings = data::FontSurfaceSettings {
        family: data::FontFamilySetting::Monospace,
        ..Default::default()
    };
    let mut filter = FontPickerFilter::default();
    let fonts = (0..500)
        .map(|i| {
            let path = if i == 499 {
                "/bundle/unique42.ttf".to_owned()
            } else {
                format!("/bundle/common-{i}.ttf")
            };
            let name = format!("Face {i}");
            SystemFontEntry {
                search_key: format!("{name} {path}").to_lowercase(),
                name,
                path: path.into(),
                size_bytes: 1,
            }
        })
        .collect::<Vec<_>>();
    let mut frame = |events| font_frame(&ctx, &mut settings, &mut filter, &fonts, events);
    let label = |texts: &[(String, egui::Pos2)], name| {
        texts
            .iter()
            .find(|(text, _)| text == name)
            .unwrap_or_else(|| panic!("missing {name} in {texts:?}"))
            .1
    };
    let click = |position| {
        [true, false].map(|pressed| {
            vec![
                egui::Event::PointerMoved(position),
                egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        })
    };
    let trigger = label(&frame(vec![]), "Monospace");
    for events in click(trigger) {
        frame(events);
    }
    let opened = frame(vec![]);
    assert!(opened.iter().any(|(text, _)| text == "System fonts"));
    assert!(
        opened
            .iter()
            .filter(|(text, _)| text.starts_with("Face "))
            .count()
            < 20
    );
    let filtered = frame(vec![egui::Event::Text("uni42t".into())]);
    let row = label(&filtered, "Face 499");
    assert_eq!(
        filtered
            .iter()
            .filter(|(text, _)| text.starts_with("Face "))
            .count(),
        1
    );
    for events in click(row) {
        frame(events);
    }
    let closed = frame(vec![]);
    assert!(closed.iter().any(|(text, _)| text == "Face 499"));
    assert!(!closed.iter().any(|(text, _)| text == "System fonts"));
    assert_eq!(
        settings.system_path.as_deref(),
        Some("/bundle/unique42.ttf")
    );
    assert!(filter.text.is_empty());
}
