//! Transient notices (core toasts) painted as a small stack in the bottom-right corner, just
//! above the status bar, over pages and dialogs. They take no input and no hit region; the core
//! owns their state and expiry, this module only paints the live ones.
//!
//! Example: a Resume without a session at 140x40 -> rows 37-38, right-aligned, read
//! "▌! No session to resume — started a new session" with a gold bar, gone after 8 s.

use super::*;
use shared::Toast;

/// Most toasts painted at once; the newest stay, as in the GUI.
const MAX_VISIBLE: usize = 4;
/// Most rows one toast wraps to; a longer message is cut at the end of the last row.
const MAX_ROWS: usize = 2;
/// Widest card in cells, so a toast never spans a whole wide terminal.
const MAX_CARD_WIDTH: u16 = 64;
/// Cells before the message: the level bar and its glyph, then a space.
const PREFIX_WIDTH: u16 = 3;

/// Paint the live toasts, newest on top, anchored right above the status bar; when that box
/// would hide the active input cursor the stack moves to the top-right instead.
///
/// Example: ([Success "Agent restarted with a new session"], 140x40, cursor (2, 38)) -> one row
/// at y 38, x 140 - 38 - 1; with the cursor at (120, 38) -> the same row at y 1.
pub(super) fn draw<'a>(
    frame: &mut [RenderLine],
    toasts: impl DoubleEndedIterator<Item = &'a Toast>,
    size: (u16, u16),
    cursor: Option<(u16, u16)>,
) {
    let (width, height) = size;
    let now = Instant::now();
    let visible: Vec<&Toast> = toasts
        .rev()
        .filter(|toast| !toast.expired(now))
        .take(MAX_VISIBLE)
        .collect();
    // Below 3 rows there is no room between the top row and the status bar.
    if visible.is_empty() || height < 3 || width < PREFIX_WIDTH + 8 {
        return;
    }
    let card_width = (width / 2).clamp(32.min(width - 2), MAX_CARD_WIDTH.min(width - 2));
    let text_width = card_width - PREFIX_WIDTH - 1;
    let cards: Vec<(&Toast, Vec<String>)> = visible
        .into_iter()
        .map(|toast| (toast, message_rows(&toast.message, text_width)))
        .collect();
    // Shrink to the widest message so a short notice stays a small card.
    let used = cards
        .iter()
        .flat_map(|(_, rows)| rows.iter().map(|row| display_width(row) as u16))
        .max()
        .unwrap_or(0);
    let card_width = (used + PREFIX_WIDTH + 1).min(card_width);
    let rows: u16 = cards.iter().map(|(_, rows)| rows.len() as u16).sum();
    let rows = rows.min(height - 2);
    let x = width - card_width - 1;
    // The status bar holds the last row; the stack ends right above it.
    let bottom_top = height - 1 - rows;
    let covers_cursor = cursor.is_some_and(|(cx, cy)| {
        (x..x + card_width).contains(&cx) && (bottom_top..bottom_top + rows).contains(&cy)
    });
    let top = if covers_cursor { 1 } else { bottom_top };
    let palette = theme::palette_for(theme::ThemeMode::Dark);
    let surface = rgb(palette.surface_elevated);
    let text = rgb(palette.text);
    let mut y = top;
    for (toast, lines) in cards {
        let (glyph, accent) = tone(toast.level, &palette);
        for (index, line) in lines.iter().enumerate() {
            if y >= top + rows {
                return;
            }
            // The bar runs down every row of the card; the glyph marks only the first.
            let mark = if index == 0 { glyph } else { " " };
            styled_overlay_text(frame, y, x, &format!("▌{mark}"), accent, surface, true);
            let body = termframe::text::pad_to_width(&format!(" {line}"), card_width - 2);
            styled_overlay_text(frame, y, x + 2, &body, text, surface, false);
            y += 1;
        }
    }
}

/// Wrap a message to the card's text width on at most [`MAX_ROWS`] rows, ending a cut message
/// with "…".
///
/// Example: ("Copied, but agent terminal is unavailable", 20) -> ["Copied, but agent", "terminal is
/// unavailable"]; a 3-row message -> its first row, then the second cut to end with "…".
fn message_rows(message: &str, width: u16) -> Vec<String> {
    let mut rows = termframe::markdown::wrap_display_text(message, width);
    if rows.len() > MAX_ROWS {
        rows.truncate(MAX_ROWS);
        let last = &mut rows[MAX_ROWS - 1];
        let kept = termframe::text::clip_text_to(last, usize::from(width.saturating_sub(1)));
        *last = format!("{kept}…");
    }
    rows
}

/// Level glyph and accent color on the TUI's dark surface.
///
/// Example: Warning -> ("!", warning gold `#F5B84B`); Error -> ("✗", danger `#FB7185`).
fn tone(level: ToastLevel, palette: &theme::Palette) -> (&'static str, (u8, u8, u8)) {
    match level {
        ToastLevel::Info => ("i", rgb(palette.primary)),
        ToastLevel::Success => ("✓", rgb(palette.success)),
        ToastLevel::Warning => ("!", rgb(palette.warning)),
        ToastLevel::Error => ("✗", rgb(palette.danger)),
    }
}

/// Palette token as a terminal RGB triple. Example: `Rgba(1, 2, 3, 255)` -> `(1, 2, 3)`.
fn rgb(color: theme::Rgba) -> (u8, u8, u8) {
    (color.r(), color.g(), color.b())
}
