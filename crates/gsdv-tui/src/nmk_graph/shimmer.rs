//! The color wave over the title of a node whose N is in a turn (tree rows, the workspace row).

use super::*;

/// Paint a moving color wave across visible title cells and return the cells used, e.g. a
/// busy N's step title. `tick` is the shimmer clock (one cell per tick, 24 ticks a cycle),
/// e.g. tick 1 -> the wave moves one cell.
pub(super) fn active_title(
    frame: &mut [RenderLine],
    area: TuiRect,
    title: &str,
    bg: (u8, u8, u8),
    bold: bool,
    tick: usize,
) -> u16 {
    let title = clip_text_to(title, usize::from(area.width));
    let mut start = 0;
    let mut offset = 0;
    // Keep zero-width marks attached to the preceding character when applying color.
    for end in title
        .char_indices()
        .skip(1)
        .filter_map(|(i, ch)| {
            (unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0) > 0).then_some(i)
        })
        .chain(std::iter::once(title.len()))
    {
        let phase = (usize::from(offset) + 24 - tick % 24) % 24;
        let palette = [CYAN, (160, 148, 255), (255, 155, 192), GOLD];
        let a = palette[phase / 6];
        let b = palette[(phase / 6 + 1) % palette.len()];
        let blend =
            |x, y| ((usize::from(x) * (6 - phase % 6) + usize::from(y) * (phase % 6)) / 6) as u8;
        offset += print(
            frame,
            after(area, offset),
            &title[start..end],
            (blend(a.0, b.0), blend(a.1, b.1), blend(a.2, b.2)),
            bg,
            bold,
        );
        start = end;
    }
    offset
}
