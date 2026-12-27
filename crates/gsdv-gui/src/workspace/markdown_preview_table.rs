//! Tables on the desktop, one drawing for Markdown tables and the panel's `table` block: columns as
//! wide as their content in the real font, cells that do not fit wrapped, and with too many columns
//! one row after the other as `header: value` lines. How the width is shared is
//! [`termframe::table`]'s rule, the terminal's too, so a table never is wider than its place.
//!
//! Widths and row heights are measured once per table and width; a frame lays out only the cells in
//! sight.
use super::{
    InlineSpan, InlineStyle, MarkdownTable, TableAlignment, has_typeset_math, inline_layout_job,
    is_cjk, plain_spans, render_inline, span_font_family,
};
use crate::workspace::math_paint::MathPaint;
use crate::workspace::theme;
use eframe::egui::{
    Align, FontId, Id, Layout, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
};
use egui_antd as ant;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;
use termframe::table::{Need, share_readable};

/// Text size of a cell, in points.
const TEXT_SIZE: f32 = 14.0;
/// Space around the text of a cell.
const PADDING: Vec2 = Vec2::new(10.0, 6.0);
/// Points a terminal column stands for in the shared width rule: about one Latin letter.
const POINTS_PER_COLUMN: f32 = 7.5;
/// A table of a panel that grows taller than this scrolls by itself and follows its last row.
const LIVE_HEIGHT: f32 = 960.0;

/// A table as measured for one width.
#[derive(Debug)]
struct Measured {
    /// Column widths with their padding; one column when the rows are listed.
    widths: Vec<f32>,
    /// Height of the header row; 0 without one.
    header: f32,
    /// Where each body row starts below the header, and at last where the body ends.
    tops: Vec<f32>,
    /// With too many columns: each row as one cell of `header: value` lines.
    listed: Option<Vec<Vec<InlineSpan>>>,
}

/// Measured tables by what they depend on, each with the pass it was last drawn in.
#[derive(Clone, Default)]
struct Cache(HashMap<u64, (Arc<Measured>, u64)>);

impl MarkdownTable {
    /// A table of parsed cells. Example: headers [功能, 状态], one row -> that, ready to draw.
    pub(crate) fn new(
        alignments: Vec<TableAlignment>,
        headers: Vec<Vec<InlineSpan>>,
        rows: Vec<Vec<Vec<InlineSpan>>>,
    ) -> Self {
        let mut hasher = DefaultHasher::new();
        (&headers, &rows).hash(&mut hasher);
        Self {
            alignments,
            headers,
            rows,
            fingerprint: hasher.finish(),
        }
    }

    /// The panel's `table` block: plain text cells, references and addresses in them are links.
    /// Example: columns ["name"], rows [["docs/a.md"]] -> one cell that opens docs/a.md.
    pub(crate) fn plain<'a>(
        columns: &[String],
        rows: impl Iterator<Item = &'a Vec<String>>,
    ) -> Self {
        let spans = |row: &Vec<String>| row.iter().map(|cell| plain_spans(cell)).collect();
        let headers = columns.iter().map(|name| plain_spans(name)).collect();
        Self::new(Vec::new(), headers, rows.map(spans).collect())
    }

    /// Its column count: a row can have more cells than the header.
    fn columns(&self) -> usize {
        let rows = self.rows.iter().map(Vec::len);
        rows.chain([self.headers.len()]).max().unwrap_or(0)
    }

    /// The side the text of column `index` stands at. Example: `--:` -> right.
    fn alignment(&self, index: usize) -> Align {
        match self.alignments.get(index).copied().unwrap_or_default() {
            TableAlignment::None | TableAlignment::Left => Align::LEFT,
            TableAlignment::Center => Align::Center,
            TableAlignment::Right => Align::RIGHT,
        }
    }
}

/// Draw `table` in at most `width` points. Example: 编号 | 说明 (long) in 400 -> 编号 as wide as its
/// numbers, 说明 in several lines.
pub(super) fn render_table(
    ui: &mut Ui,
    table: &MarkdownTable,
    width: f32,
    mode: theme::ThemeMode,
    math: Option<&MathPaint<'_>>,
) {
    if table.columns() == 0 {
        return;
    }
    let measured = measured(ui, table, width, mode, math);
    let body = measured.tops.last().copied().unwrap_or(0.0);
    let size = Vec2::new(measured.widths.iter().sum(), measured.header + body);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let grid = Grid::new(table, &measured, mode, math);
    grid.header(ui, rect.min);
    grid.rows(ui, rect.min + Vec2::new(0.0, measured.header));
    grid.frame(ui, rect);
}

/// Draw a panel's `table` block, which can grow while it is shown: a long one scrolls under its
/// header and stays at its last row until the user scrolls up.
pub(crate) fn render_live_table(
    ui: &mut Ui,
    table: &MarkdownTable,
    width: f32,
    mode: theme::ThemeMode,
) {
    if table.columns() == 0 {
        ant::typography(ui, ant::TextKind::Secondary, "(empty table)");
        return;
    }
    let measured = measured(ui, table, width, mode, None);
    let body = measured.tops.last().copied().unwrap_or(0.0);
    if measured.header + body <= LIVE_HEIGHT {
        return render_table(ui, table, width, mode, None);
    }
    let width = measured.widths.iter().sum::<f32>();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, LIVE_HEIGHT), Sense::hover());
    let grid = Grid::new(table, &measured, mode, None);
    grid.header(ui, rect.min);
    let window = rect.with_min_y(rect.top() + measured.header);
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt("live-table-rows")
            .max_rect(window)
            .layout(Layout::top_down(Align::Min)),
    );
    ant::AntScrollArea::vertical()
        .max_height(window.height())
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(&mut child, |ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, body), Sense::hover());
            grid.rows(ui, rect.min);
        });
    grid.frame(ui, rect);
}

/// One table on its way to the screen.
struct Grid<'a> {
    /// Its cells.
    table: &'a MarkdownTable,
    /// Its widths and heights.
    measured: &'a Measured,
    /// Light or dark.
    mode: theme::ThemeMode,
    /// The formulas of its document.
    math: Option<&'a MathPaint<'a>>,
    /// Lines between cells.
    line: Stroke,
}

impl<'a> Grid<'a> {
    /// The table with the lines of its theme, e.g. a thin grey grid in light.
    fn new(
        table: &'a MarkdownTable,
        measured: &'a Measured,
        mode: theme::ThemeMode,
        math: Option<&'a MathPaint<'a>>,
    ) -> Self {
        Self {
            table,
            measured,
            mode,
            math,
            line: Stroke::new(1.0, theme::muted_for(mode).gamma_multiply(0.45)),
        }
    }

    /// Paint the header row with its top left corner at `at`; nothing when there is none.
    fn header(&self, ui: &mut Ui, at: Pos2) {
        let height = self.measured.header;
        if height == 0.0 {
            return;
        }
        let width = self.measured.widths.iter().sum();
        let rect = Rect::from_min_size(at, Vec2::new(width, height));
        let fill = theme::muted_for(self.mode).gamma_multiply(0.10);
        ui.painter().rect_filled(rect, 0.0, fill);
        self.row(ui, rect, "header", &strong(&self.table.headers));
        let bottom = rect.bottom();
        ui.painter().hline(rect.x_range(), bottom, self.line);
    }

    /// Paint the body rows in sight, the first one at `at`.
    fn rows(&self, ui: &mut Ui, at: Pos2) {
        let width = self.measured.widths.iter().sum();
        let clip = ui.clip_rect();
        for index in in_sight(&self.measured.tops, clip.top() - at.y..clip.bottom() - at.y) {
            let (top, bottom) = (self.measured.tops[index], self.measured.tops[index + 1]);
            let rect =
                Rect::from_min_size(at + Vec2::new(0.0, top), Vec2::new(width, bottom - top));
            match &self.measured.listed {
                Some(listed) => self.row(ui, rect, index, &listed[index..=index]),
                None => self.row(ui, rect, index, &self.table.rows[index]),
            }
            if index > 0 {
                ui.painter().hline(rect.x_range(), rect.top(), self.line);
            }
        }
    }

    /// Lay out and paint the cells of one row; `salt` tells rows apart, e.g. its index.
    fn row(
        &self,
        ui: &mut Ui,
        rect: Rect,
        salt: impl Hash + Copy + std::fmt::Debug,
        cells: &[Vec<InlineSpan>],
    ) {
        let mut left = rect.left();
        for (index, width) in self.measured.widths.iter().enumerate() {
            let cell = Rect::from_x_y_ranges(left..=left + width, rect.y_range());
            left += width;
            if index > 0 {
                ui.painter().vline(cell.left(), cell.y_range(), self.line);
            }
            let spans = cells.get(index).map(Vec::as_slice).unwrap_or_default();
            if spans.is_empty() || !ui.is_rect_visible(cell) {
                continue;
            }
            let align = self.table.alignment(index);
            let text = cell.shrink2(PADDING);
            let mut child = ui.new_child(
                UiBuilder::new()
                    .id_salt(("table-cell", salt, index))
                    .max_rect(text)
                    .layout(Layout::top_down(align)),
            );
            let width = text.width();
            render_inline(
                &mut child, spans, width, TEXT_SIZE, false, align, self.mode, self.math,
            );
        }
    }

    /// The outline, over everything.
    fn frame(&self, ui: &Ui, rect: Rect) {
        ui.painter()
            .rect_stroke(rect, theme::RADIUS_SM, self.line, StrokeKind::Inside);
    }
}

/// The header's cells in bold. Example: [功能] -> [**功能**].
fn strong(cells: &[Vec<InlineSpan>]) -> Vec<Vec<InlineSpan>> {
    let mut cells = cells.to_vec();
    for span in cells.iter_mut().flatten() {
        span.style.strong = true;
    }
    cells
}

/// The rows that reach into `view`. Example: tops [0, 30, 60, 90], view 35..70 -> 1..3.
fn in_sight(tops: &[f32], view: Range<f32>) -> Range<usize> {
    let rows = tops.len().saturating_sub(1);
    let first = tops.partition_point(|top| *top <= view.start);
    let end = tops.partition_point(|top| *top < view.end);
    let end = end.min(rows);
    first.saturating_sub(1).min(end)..end
}

/// The table measured for `width`, from the cache when nothing it depends on changed. A table with
/// typeset formulas is measured each frame, as their sizes arrive later.
fn measured(
    ui: &Ui,
    table: &MarkdownTable,
    width: f32,
    mode: theme::ThemeMode,
    math: Option<&MathPaint<'_>>,
) -> Arc<Measured> {
    let cells = || table.headers.iter().chain(table.rows.iter().flatten());
    if math.is_some() && cells().any(|spans| has_typeset_math(spans, math)) {
        return Arc::new(measure(ui, table, width, mode, math));
    }
    let mut hasher = DefaultHasher::new();
    table.fingerprint.hash(&mut hasher);
    width.to_bits().hash(&mut hasher);
    ui.pixels_per_point().to_bits().hash(&mut hasher);
    // Another font chosen in the settings: other widths.
    for strong in [false, true] {
        let font = FontId::new(TEXT_SIZE, span_font_family(ui, false, strong));
        ui.fonts_mut(|fonts| {
            for text in ['W', 'i', '中'] {
                fonts.glyph_width(&font, text).to_bits().hash(&mut hasher);
            }
            fonts.row_height(&font).to_bits().hash(&mut hasher);
        });
    }
    let key = hasher.finish();
    let pass = ui.ctx().cumulative_pass_nr();
    let id = Id::unique("measured-tables");
    let found = ui.data_mut(|data| {
        let one = data.get_temp_mut_or_default::<Cache>(id).0.get_mut(&key)?;
        one.1 = pass;
        Some(one.0.clone())
    });
    if let Some(found) = found {
        return found;
    }
    let fresh = Arc::new(measure(ui, table, width, mode, math));
    ui.data_mut(|data| {
        let Cache(tables) = data.get_temp_mut_or_default::<Cache>(id);
        // Drop what is no longer drawn: closed panels, widths of a drag.
        tables.retain(|_, (_, drawn)| *drawn + 4 > pass);
        tables.insert(key, (fresh.clone(), pass));
    });
    fresh
}

/// Measure every cell of `table` for `width` points. Example: 3 short columns -> their text widths;
/// 12 columns of sentences in 400 -> listed.
fn measure(
    ui: &Ui,
    table: &MarkdownTable,
    width: f32,
    mode: theme::ThemeMode,
    math: Option<&MathPaint<'_>>,
) -> Measured {
    let columns = table.columns();
    let mut ruler = Ruler::new(ui, mode, math);
    let mut needs = vec![
        Need {
            natural: 1,
            minimum: 1,
        };
        columns
    ];
    let mut headers = strong(&table.headers);
    headers.resize(columns, Vec::new());
    let sized: Vec<Vec<f32>> = std::iter::once(&headers)
        .chain(&table.rows)
        .map(|row| {
            let cells = needs.iter_mut().zip(row);
            let widths = cells.map(|(need, spans)| {
                let cell = ruler.need(spans);
                need.natural = need.natural.max(cell.natural);
                need.minimum = need.minimum.max(cell.minimum);
                cell.natural as f32
            });
            widths.collect()
        })
        .collect();
    let chrome = PADDING.x * 2.0;
    let budget = (width - chrome * columns as f32).max(0.0) as usize;
    let Some(widths) = share_readable(needs, budget, POINTS_PER_COLUMN) else {
        return listed(&mut ruler, table, &headers, width);
    };
    let widths: Vec<f32> = widths.into_iter().map(|width| width as f32).collect();
    let mut heights = std::iter::once(&headers)
        .chain(&table.rows)
        .zip(&sized)
        .map(|(row, sized)| {
            let cells = row.iter().zip(sized).zip(&widths);
            let cells =
                cells.map(|((spans, natural), width)| ruler.height(spans, *natural, *width));
            cells.fold(ruler.line, f32::max) + PADDING.y * 2.0
        })
        .collect::<Vec<_>>()
        .into_iter();
    let header = heights.next().filter(|_| !table.headers.is_empty());
    Measured {
        widths: widths.into_iter().map(|width| width + chrome).collect(),
        header: header.unwrap_or(0.0),
        tops: tops(heights),
        listed: None,
    }
}

/// Too many columns: each row becomes one cell of `header: value` lines, empty cells left out; a
/// table without rows lists its headers. Example: a | b over 1 | 2 -> "**a:** 1\n**b:** 2".
fn listed(
    ruler: &mut Ruler<'_>,
    table: &MarkdownTable,
    headers: &[Vec<InlineSpan>],
    width: f32,
) -> Measured {
    let text = |text: &str, strong| InlineSpan {
        text: text.to_owned(),
        style: InlineStyle {
            strong,
            ..InlineStyle::default()
        },
        math: None,
    };
    let none = [Vec::new()];
    let rows = if table.rows.is_empty() {
        &none[..]
    } else {
        &table.rows[..]
    };
    let cells: Vec<Vec<InlineSpan>> = rows
        .iter()
        .map(|row| {
            let mut out: Vec<InlineSpan> = Vec::new();
            for (index, name) in headers.iter().enumerate() {
                let value = row.get(index).filter(|value| !value.is_empty());
                if value.is_none() && !table.rows.is_empty() {
                    continue;
                }
                if !out.is_empty() {
                    out.push(text("\n", false));
                }
                out.extend(name.iter().cloned());
                if let Some(value) = value {
                    if !name.is_empty() {
                        out.push(text(":", true));
                        out.push(text(" ", false));
                    }
                    out.extend(value.iter().cloned());
                }
            }
            out
        })
        .collect();
    let inner = (width - PADDING.x * 2.0).max(1.0);
    let heights: Vec<f32> = cells
        .iter()
        .map(|cell| ruler.height(cell, f32::INFINITY, inner) + PADDING.y * 2.0)
        .collect();
    Measured {
        widths: vec![width],
        header: 0.0,
        tops: tops(heights.into_iter()),
        listed: Some(cells),
    }
}

/// Where rows of these heights start, and the end of the last. Example: [30, 40] -> [0, 30, 70].
fn tops(heights: impl Iterator<Item = f32>) -> Vec<f32> {
    let mut at = 0.0;
    let ends = heights.map(|height| {
        at += height;
        at
    });
    std::iter::once(0.0).chain(ends).collect()
}

/// Measures cells: widths by adding up glyphs, heights by laying out only what does not fit one
/// line.
struct Ruler<'a> {
    /// Where the fonts are.
    ui: &'a Ui,
    /// Light or dark; a layout job carries its colors.
    mode: theme::ThemeMode,
    /// The formulas of the document.
    math: Option<&'a MathPaint<'a>>,
    /// Height of one line of text.
    line: f32,
    /// Glyph widths by (code, strong, glyph).
    glyphs: HashMap<(bool, bool, char), f32>,
}

impl<'a> Ruler<'a> {
    /// A ruler for the fonts of `ui`.
    fn new(ui: &'a Ui, mode: theme::ThemeMode, math: Option<&'a MathPaint<'a>>) -> Self {
        let line = [(false, false), (false, true), (true, false)]
            .into_iter()
            .map(|(code, strong)| {
                let font = cell_font(ui, code, strong);
                ui.fonts_mut(|fonts| fonts.row_height(&font))
            })
            .fold(0.0, f32::max);
        Self {
            ui,
            mode,
            math,
            line,
            glyphs: HashMap::new(),
        }
    }

    /// How wide the text wants to be and its longest piece that cannot be broken. Example: "p95 延迟"
    /// -> about 60 and 28 points.
    fn need(&mut self, spans: &[InlineSpan]) -> Need {
        if has_typeset_math(spans, self.math) {
            let natural = self.galley(spans, f32::INFINITY).x.ceil() as usize;
            return Need {
                natural,
                minimum: natural,
            };
        }
        let (mut natural, mut line, mut minimum, mut piece) = (0_f32, 0_f32, 0_f32, 0_f32);
        for span in spans {
            let code = span.style.code || span.math.is_some();
            for glyph in span.text.chars() {
                if glyph == '\n' {
                    (line, piece) = (0.0, 0.0);
                    continue;
                }
                let width = self.glyph(code, span.style.strong, glyph);
                line += width;
                natural = natural.max(line);
                piece = match glyph {
                    glyph if glyph.is_whitespace() => 0.0,
                    glyph if is_cjk(glyph) => width,
                    _ => piece + width,
                };
                minimum = minimum.max(piece);
            }
        }
        // A point of slack: kerning is not counted.
        Need {
            natural: natural.ceil() as usize + 1,
            minimum: minimum.ceil() as usize + 1,
        }
    }

    /// The width of one glyph. Example: '中' at 14 points -> 14.
    fn glyph(&mut self, code: bool, strong: bool, glyph: char) -> f32 {
        let ui = self.ui;
        let width = self.glyphs.entry((code, strong, glyph)).or_insert_with(|| {
            let font = cell_font(ui, code, strong);
            ui.fonts_mut(|fonts| fonts.glyph_width(&font, glyph))
        });
        *width
    }

    /// The height of the text in `width` points; `natural` is what it needs for one line.
    fn height(&self, spans: &[InlineSpan], natural: f32, width: f32) -> f32 {
        let one_line = natural <= width && !spans.iter().any(|span| span.text.contains('\n'));
        if spans.is_empty() || (one_line && !has_typeset_math(spans, self.math)) {
            return self.line;
        }
        self.galley(spans, width).y
    }

    /// The size of the text laid out in `width` points.
    fn galley(&self, spans: &[InlineSpan], width: f32) -> Vec2 {
        let (job, _) = inline_layout_job(
            spans,
            width,
            TEXT_SIZE,
            false,
            Align::LEFT,
            self.mode,
            self.ui,
            self.math,
        );
        self.ui.fonts_mut(|fonts| fonts.layout_job(job)).size()
    }
}

/// The font a cell's text is drawn in, as [`inline_layout_job`] picks it. Example: code -> the
/// monospace font, a point smaller.
fn cell_font(ui: &Ui, code: bool, strong: bool) -> FontId {
    let size = if code { TEXT_SIZE - 1.0 } else { TEXT_SIZE };
    FontId::new(size, span_font_family(ui, code, strong))
}

#[cfg(test)]
#[path = "markdown_preview_table_test.rs"]
mod tests;
