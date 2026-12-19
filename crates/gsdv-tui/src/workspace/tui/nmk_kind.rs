//! The NMK kind word in the terminal: the one place that gives the user's question word
//! (「问题」) its ink and draws a line whose word alone takes it. The NMK view is dark, so the
//! ink is the dark palette's primary token.

use super::*;
use gsdv_core::nmk_replies::KindText;
use gsdv_core::workspace::palette::DARK;

/// Ink of the question word, e.g. (96, 165, 250).
pub(super) fn ink() -> (u8, u8, u8) {
    (DARK.primary.r(), DARK.primary.g(), DARK.primary.b())
}

/// Draw `line` on the first row of `area`, clipped to its width: the kind word in its ink, the
/// text around it (the marker too) in `rest`. Example: ("问题", " 导出要不要 Excel？") in MUTED -> "问题" blue,
/// the question muted.
pub(super) fn draw_line(
    frame: &mut [RenderLine],
    area: TuiRect,
    line: &KindText,
    rest: (u8, u8, u8),
    bg: (u8, u8, u8),
    bold: bool,
) {
    let mut x = area.x;
    for (text, fg) in [
        (&line.before, rest),
        (&line.word, ink()),
        (&line.marker, rest),
        (&line.after, rest),
    ] {
        let room = usize::from(area.right().saturating_sub(x));
        if area.is_empty() || room == 0 {
            return;
        }
        let shown = termframe::text::clip_text_to(text, room);
        styled_overlay_text(frame, area.y, x, shown, fg, bg, bold);
        // A cut segment ends the line, so nothing follows a dropped wide character.
        if shown.len() < text.len() {
            return;
        }
        x += termframe::text::display_width(shown) as u16;
    }
}
