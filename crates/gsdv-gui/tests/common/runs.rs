//! Painted text runs with their colors, for GUI E2E checks that one word of a line is drawn in
//! its own color. Shared by the app kittests (through `common`) and component kittests (with
//! `#[path = "common/runs.rs"] mod runs;`).

use egui::Shape;

/// Text runs of every painted galley in `shapes`, one list per galley, each run with the color
/// it was laid out in (a plain run keeps the widget's color or PLACEHOLDER).
///
/// Example: a reply row "Alpha  (1)\n阻塞  c7 …" -> `[[("Alpha  (1)\n", text), ("阻塞", rose),
/// ("  c7 …", text)]]`.
pub fn colored_runs(shapes: &[egui::epaint::ClippedShape]) -> Vec<Vec<(String, egui::Color32)>> {
    /// Walk nested shapes and keep each galley's runs.
    fn walk(shape: &Shape, out: &mut Vec<Vec<(String, egui::Color32)>>) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, out)),
            Shape::Text(text) => {
                let job = &text.galley.job;
                out.push(
                    job.sections
                        .iter()
                        .map(|section| {
                            let range = section.byte_range.start.0..section.byte_range.end.0;
                            (job.text[range].to_string(), section.format.color)
                        })
                        .collect(),
                );
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in shapes {
        walk(&clipped.shape, &mut out);
    }
    out
}

/// The whole text of the painted galley that holds `line` and draws `word` as a run of its own
/// in `color`, while none of its other runs takes `color`; None when there is no such galley.
///
/// Example: `word_in_color(&runs, "阻塞", rose, "阻塞  c7")` -> `Some("Hotel  (1)\n阻塞  c7 …")`.
pub fn word_in_color(
    runs: &[Vec<(String, egui::Color32)>],
    word: &str,
    color: egui::Color32,
    line: &str,
) -> Option<String> {
    runs.iter().find_map(|galley| {
        let text: String = galley.iter().map(|(run, _)| run.as_str()).collect();
        let hit = galley
            .iter()
            .filter(|(run, ink)| run == word && *ink == color)
            .count()
            == 1;
        let rest_plain = galley.iter().filter(|(_, ink)| *ink == color).count() == 1;
        (text.contains(line) && hit && rest_plain).then_some(text)
    })
}
