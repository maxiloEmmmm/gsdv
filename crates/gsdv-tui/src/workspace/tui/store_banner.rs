//! The session-long warning that the store file could not be read and nothing is saved:
//! gold rows at the top over the page, under menus and dialogs.
//!
//! Example: an unreadable store at 120 columns -> rows 0-1 read "Store unreadable (file kept,
//! nothing will be saved): ~/.gsdv/store: … at line 3 column 20", wrapped to the width.

use super::*;

/// Most rows the banner takes; a longer reason is cut at the end of the last row.
const MAX_ROWS: usize = 3;

/// Paint the banner from row 0 across `width` columns, wrapped on up to [`MAX_ROWS`] rows so
/// the parser's line and column stay visible; nothing when the store was read.
///
/// Example: (Some("…/store: EOF while parsing … at line 1 column 28"), English, 80) -> row 0
/// starts with "Store unreadable (file kept, nothing will be saved): ", row 1 holds the rest.
pub(super) fn draw(
    frame: &mut [RenderLine],
    reason: Option<&str>,
    language: AppLanguage,
    width: u16,
) {
    let Some(reason) = reason else {
        return;
    };
    let text = i18n::text_with_arg(
        language,
        "Store unreadable (file kept, nothing will be saved): {reason}",
        "{reason}",
        reason,
    );
    let rows = termframe::markdown::wrap_display_text(&text, width);
    for (row, line) in rows.iter().take(MAX_ROWS.min(frame.len())).enumerate() {
        // Pad to the full width so the rows read as one banner.
        let line = format!("{line:<width$}", width = usize::from(width));
        let line = termframe::text::clip_text_to(&line, usize::from(width));
        styled_overlay_text(
            frame,
            row as u16,
            0,
            line,
            (15, 23, 42),
            (232, 179, 57),
            true,
        );
    }
}
