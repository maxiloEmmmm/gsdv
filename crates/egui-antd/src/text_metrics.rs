//! Match the size-dependent advance of fonts with Apple tracking tables.

use std::sync::Arc;

use egui::{Color32, FontId, Galley, TextFormat, Ui, text::LayoutJob};
use read_fonts::{FontRef, TableProvider};

/// Shaped label and the space it occupies. Example: Projects is about 52.8 points in SFNS.
pub(crate) struct LabelText {
    /// The positioned glyphs used for painting.
    pub(crate) galley: Arc<Galley>,
    /// The advance used to size rows and align adjoining panels.
    pub(crate) width: f32,
}

/// Layout a label with its configured font. Example: a 14-point SFNS label gets its 14-point tracking.
pub(crate) fn layout_label(ui: &Ui, label: &str, font: FontId) -> LabelText {
    ui.fonts_mut(|fonts| {
        let tracking = tracking_adjustment(fonts.definitions(), &font, label).unwrap_or(0.0);
        let mut format = TextFormat::simple(font, Color32::PLACEHOLDER);
        format.extra_letter_spacing = tracking;
        let galley = fonts.layout_job(LayoutJob::simple_format(label.to_owned(), format));
        // Layout adds spacing between glyph clusters. AAT tracking also moves the final advance.
        let width = (galley.size().x + tracking).max(0.0);
        LabelText { galley, width }
    })
}

/// Find the active font's correction in points. Example: SFNS at 14 points uses −0.1504 points.
fn tracking_adjustment(
    definitions: &egui::FontDefinitions,
    font: &FontId,
    label: &str,
) -> Option<f32> {
    let primary = definitions.families.get(&font.family)?.first()?;
    let data = definitions.font_data.get(primary)?;
    let face = FontRef::from_index(data.bytes(), data.index).ok()?;
    // HarfRust applies tracking to fonts with both tables, using 12 points when egui
    // leaves the shaping point size unset. Apply the difference for the requested size.
    face.stat().ok()?;
    let tracking = face.trak().ok()?;
    let horizontal = tracking.horiz()?.ok()?;
    let offsets = tracking.offset_data();
    let regular = horizontal
        .track_table()
        .iter()
        .find(|track| track.track().to_f32() == 0.0)?;
    // Keep mixed-font labels on egui's regular path because a single spacing value
    // would also affect glyphs drawn from fallback fonts with different metrics.
    let (_, _, cmap) = face.cmap().ok()?.best_subtable()?;
    if label.is_empty()
        || !label
            .chars()
            .all(|character| cmap.map_codepoint(character).is_some())
    {
        return None;
    }
    let sizes = horizontal.size_table(offsets).ok()?;
    let values = regular
        .per_size_values(offsets, horizontal.n_sizes())
        .ok()?;
    let samples = sizes
        .iter()
        .zip(values)
        .map(|(size, value)| (size.get().to_f32(), f32::from(value.get())));
    let units = f32::from(face.head().ok()?.units_per_em());
    if units <= 0.0 {
        return None;
    }
    let delta =
        interpolate_tracking(samples.clone(), font.size)? - interpolate_tracking(samples, 12.0)?;
    Some(delta * font.size / units)
}

/// Interpolate font units between table samples. Example: [(12, 0), (14, −22)] at 13 gives −11.
fn interpolate_tracking(mut samples: impl Iterator<Item = (f32, f32)>, size: f32) -> Option<f32> {
    let mut previous = samples.next()?;
    if size <= previous.0 {
        return Some(previous.1);
    }
    for next in samples {
        if size <= next.0 && next.0 > previous.0 {
            let position = (size - previous.0) / (next.0 - previous.0);
            return Some(egui::lerp(previous.1..=next.1, position));
        }
        previous = next;
    }
    Some(previous.1)
}
