//! One line of the overview page as cells ([`Strip`]): bars with edges at eighths of a cell, and
//! text over them that keeps their color; painted as runs of equal style.
use super::*;

/// An RGB color, e.g. (59, 130, 246).
pub(super) type Ink = (u8, u8, u8);

/// A cell filled from its left edge in eighths, e.g. 4 -> "▌".
const EIGHTHS: [char; 8] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'];

/// One cell, e.g. '▌' in the bar's blue on the background.
#[derive(Clone, Copy, PartialEq)]
struct Cell {
    /// Its character; None behind a wide one.
    glyph: Option<char>,
    /// Color of the character.
    fg: Ink,
    /// Background.
    bg: Ink,
    /// Bold.
    bold: bool,
}

/// A line of cells, e.g. 109 wide for the plot of a row.
pub(super) struct Strip {
    /// The cells from left to right.
    cells: Vec<Cell>,
}

impl Strip {
    /// `width` empty cells on `bg`.
    pub(super) fn new(width: usize, bg: Ink) -> Self {
        let cell = Cell {
            glyph: Some(' '),
            fg: bg,
            bg,
            bold: false,
        };
        Self {
            cells: vec![cell; width],
        }
    }

    /// Empty cells `from..to` on `bg`, e.g. a selected tab.
    pub(super) fn fill(&mut self, from: usize, to: usize, bg: Ink) {
        let to = to.min(self.cells.len());
        for cell in self.cells.iter_mut().take(to).skip(from) {
            *cell = Cell {
                glyph: Some(' '),
                fg: bg,
                bg,
                bold: false,
            };
        }
    }

    /// Bars from `from` to `to` (cells, any fraction) in their order, edges at the nearest eighth.
    /// Example: [(2.5, 4.25, blue)] -> "▐█▎".
    pub(super) fn bars(&mut self, bars: impl IntoIterator<Item = (f64, f64, Ink)>) {
        let end = self.cells.len() * 8;
        let mut parts: Vec<Option<Ink>> = vec![None; end];
        let eighth = |x: f64| ((x * 8.0).round().max(0.0) as usize).min(end);
        for (from, to, ink) in bars {
            parts[eighth(from)..eighth(to)].fill(Some(ink));
        }
        for (cell, parts) in self.cells.iter_mut().zip(parts.chunks(8)) {
            if parts.iter().any(Option::is_some) {
                let (left, ink, rest) = nearest(parts, cell.bg);
                *cell = Cell {
                    glyph: Some(EIGHTHS[left]),
                    fg: ink,
                    bg: rest,
                    bold: false,
                };
            }
        }
    }

    /// Write `text` at cell `x` over what is there, on `bg` or on each cell's own; returns the
    /// cell after it. Example: (1, "开发", white, None, false) -> 5.
    pub(super) fn text(
        &mut self,
        x: usize,
        text: &str,
        fg: Ink,
        bg: Option<Ink>,
        bold: bool,
    ) -> usize {
        let mut at = x;
        for glyph in text.chars() {
            let mut encoded = [0; 4];
            let wide = termframe::text::display_width(glyph.encode_utf8(&mut encoded));
            if at + wide > self.cells.len() {
                break;
            }
            for (offset, cell) in self.cells[at..at + wide].iter_mut().enumerate() {
                *cell = Cell {
                    glyph: (offset == 0).then_some(glyph),
                    fg,
                    bg: bg.unwrap_or(cell.bg),
                    bold,
                };
            }
            at += wide;
        }
        at
    }

    /// One narrow character over cell `x`, e.g. the now line's '│'.
    pub(super) fn glyph(&mut self, x: usize, glyph: char, fg: Ink) {
        if let Some(cell) = self.cells.get_mut(x) {
            cell.glyph = Some(glyph);
            cell.fg = fg;
        }
    }

    /// Paint the line at (x, y), one piece per run of equal style.
    pub(super) fn paint(&self, frame: &mut [RenderLine], x: u16, y: u16) {
        let mut from = 0;
        while from < self.cells.len() {
            let style = |cell: &Cell| (cell.fg, cell.bg, cell.bold);
            let first = self.cells[from];
            let run = self.cells[from..]
                .iter()
                .take_while(|cell| style(cell) == style(&first))
                .count();
            let text: String = self.cells[from..from + run]
                .iter()
                .filter_map(|cell| cell.glyph)
                .collect();
            styled_overlay_text(
                frame,
                y,
                x + from as u16,
                &text,
                first.fg,
                first.bg,
                first.bold,
            );
            from += run;
        }
    }
}

/// How a cell whose eighths hold these bars (None: `empty`) looks best with one edge: the filled
/// eighths from the left, their color and the color of the rest. A bar missing altogether counts
/// more than a wrong width. Example: [blue ×3, empty ×5] -> (3, blue, empty); all green -> (0,
/// green, green).
fn nearest(parts: &[Option<Ink>], empty: Ink) -> (usize, Ink, Ink) {
    let mut inks: Vec<Ink> = Vec::new();
    for part in parts {
        let ink = part.unwrap_or(empty);
        if !inks.contains(&ink) {
            inks.push(ink);
        }
    }
    if let [only] = inks[..] {
        return (0, only, only);
    }
    let mut best = (usize::MAX, (0, empty, empty));
    for left in 1..8 {
        for &ink in &inks {
            for &rest in &inks {
                let wrong: usize = parts
                    .iter()
                    .enumerate()
                    .map(
                        |(at, part)| match (part, if at < left { ink } else { rest }) {
                            (Some(want), got) if *want == got => 0,
                            (None, got) if got == empty => 0,
                            (Some(_), got) if got == empty => 2,
                            _ => 1,
                        },
                    )
                    .sum();
                if wrong < best.0 {
                    best = (wrong, (left, ink, rest));
                }
            }
        }
    }
    best.1
}
