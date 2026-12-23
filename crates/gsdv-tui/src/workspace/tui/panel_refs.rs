//! Clickable `panel:<uuid>` references in a drawn Markdown preview: found in the rows on screen, so
//! wrapping and scrolling need no extra bookkeeping.
use super::*;
use gsdv_core::panel::refs;

/// One reference on screen; wrapped over two rows it has two parts.
struct Found {
    /// The panel's UUID.
    uuid: String,
    /// Its parts as (column, row, text).
    parts: Vec<(u16, u16, String)>,
}

/// Paint the references of the preview in `area` as links and make them clickable; `document` is
/// the file shown. Example: a row "[1] panel:0b8e… — 架构图" -> its UUID opens the panel.
pub(super) fn link(
    frame: &mut [RenderLine],
    area: TuiRect,
    document: &Path,
    hit_regions: &mut Vec<HitRegion>,
) {
    let palette = tui_markdown_palette();
    for found in on_screen(frame, area) {
        for (x, y, text) in &found.parts {
            let (fg, bg) = (palette.heading, palette.background);
            styled_overlay_text(frame, *y, *x, text, fg, bg, true);
            hit_regions.push(HitRegion {
                rect: TuiRect::new(*x, *y, text.len() as u16, 1),
                left: Some(HitAction::OpenPanelRef {
                    document: document.to_owned(),
                    uuid: found.uuid.clone(),
                }),
                right: None,
            });
        }
    }
}

/// The references in the drawn rows of `area`. Example: "panel:0b8e6f0e-3c55-" at the end of one
/// row and the rest at the start of the next -> one with two parts.
fn on_screen(frame: &[RenderLine], area: TuiRect) -> Vec<Found> {
    let rows: Vec<Vec<char>> = (area.y..area.y + area.height)
        .map(|y| row_cells(frame, y, area))
        .collect();
    let mut found = Vec::new();
    for (at, row) in rows.iter().enumerate() {
        let first: String = row.iter().collect::<String>().trim_end().to_owned();
        let next = rows.get(at + 1).map(|row| row.iter().collect::<String>());
        let next = next.as_deref().unwrap_or_default();
        let joined = format!("{first}{}", next.trim_start());
        for (byte, uuid) in refs::find(&joined) {
            if byte >= first.len() {
                continue;
            }
            let end = byte + refs::MARK.len() + uuid.len();
            let y = area.y + at as u16;
            // One `char` stands for one column here, see `row_cells`.
            let x = area.x + first[..byte].chars().count() as u16;
            let mut parts = vec![(x, y, joined[byte..end.min(first.len())].to_owned())];
            if end > first.len() {
                let indent = next.chars().take_while(|ch| ch.is_whitespace()).count() as u16;
                let rest = joined[first.len()..end].to_owned();
                parts.push((area.x + indent, y + 1, rest));
            }
            found.push(Found {
                uuid: uuid.to_owned(),
                parts,
            });
        }
    }
    found
}

/// Row `y` of the frame inside `area`, one character per column (the second column of a wide one
/// is a placeholder). Example: "架构 a" -> ['架', '\u{1}', '构', '\u{1}', ' ', 'a', …].
fn row_cells(frame: &[RenderLine], y: u16, area: TuiRect) -> Vec<char> {
    let mut cells = vec![' '; usize::from(area.width)];
    let Some(line) = frame.get(usize::from(y)) else {
        return cells;
    };
    let mut buffer = [0; 4];
    for overlay in &line.overlays {
        let mut column = usize::from(overlay.x);
        let mut chars = overlay.text.chars();
        while let Some(ch) = chars.next() {
            if ch == '\u{1b}' {
                // An SGR sequence takes no column.
                chars.by_ref().find(|ch| ch.is_ascii_alphabetic());
                continue;
            }
            let width = display_width(ch.encode_utf8(&mut buffer));
            for part in 0..width {
                let at = (column + part).checked_sub(usize::from(area.x));
                if let Some(cell) = at.and_then(|at| cells.get_mut(at)) {
                    *cell = if part == 0 { ch } else { '\u{1}' };
                }
            }
            column += width;
        }
    }
    cells
}
