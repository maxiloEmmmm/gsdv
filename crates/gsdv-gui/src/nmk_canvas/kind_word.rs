//! The NMK kind word on the desktop: the one place that gives the user's question word
//! (「问题」) its color in the light or dark palette, and lays out a line whose kind word alone
//! takes that color while the rest keeps the widget's own text color.

use egui::{Color32, FontSelection, RichText, TextStyle, Ui, text::LayoutJob};
use gsdv_core::nmk_replies::KindText;
use gsdv_core::workspace::palette::{DARK, LIGHT};

/// Color of the question word, the palette's primary; `dark` picks the dark palette.
/// Example: false -> #2563EB.
pub fn color(dark: bool) -> Color32 {
    let token = if dark { DARK.primary } else { LIGHT.primary };
    Color32::from_rgb(token.r(), token.g(), token.b())
}

/// Lay out `before` + `line` + `after` in `style`'s font: the kind word in its color, the rest
/// in the color a plain string gets in `ui`. Example: ("Alpha  (2)\n", "问题"+" d1  …", "") ->
/// a two-line job whose only colored run is "问题".
pub fn job(ui: &Ui, style: TextStyle, before: &str, line: &KindText, after: &str) -> LayoutJob {
    let word = color(ui.visuals().dark_mode);
    let mut job = LayoutJob::default();
    let font = FontSelection::Style(style);
    let plain_before = format!("{before}{}", line.before);
    let plain_after = format!("{}{}{after}", line.marker, line.after);
    for (text, ink) in [
        (plain_before.as_str(), None),
        (line.word.as_str(), Some(word)),
        (plain_after.as_str(), None),
    ] {
        if text.is_empty() {
            continue;
        }
        // An unset color is the override text color, as for a plain string label.
        let rich = match ink {
            Some(ink) => RichText::new(text).color(ink),
            None => RichText::new(text),
        };
        rich.append_to(&mut job, ui.style(), font.clone(), ui.text_valign());
    }
    job
}
