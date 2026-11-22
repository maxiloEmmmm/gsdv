//! 字符格画布：图表渲染的最终输出。每格一个字形、前景色、背景色、属性，外加命中的图元。

use crate::color::{ColorDepth, Rgb, TermColor};
use unicode_width::UnicodeWidthChar;

/// 宽字符的续格占位。
pub const CONTINUATION: char = '\0';
/// 没有图元。
pub const NO_ELEMENT: u32 = u32::MAX;

/// 文字属性位。
pub mod attr {
    /// 粗体。
    pub const BOLD: u8 = 1 << 0;
    /// 弱化。
    pub const DIM: u8 = 1 << 1;
    /// 斜体。
    pub const ITALIC: u8 = 1 << 2;
    /// 下划线。
    pub const UNDERLINE: u8 = 1 << 3;
    /// 反显（前景背景互换）。
    pub const REVERSE: u8 = 1 << 4;
}

/// 样式：颜色为 `None` 表示终端默认色。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Style {
    /// 前景色。
    pub fg: Option<Rgb>,
    /// 背景色。
    pub bg: Option<Rgb>,
    /// 属性位，见 [`attr`]。
    pub attrs: u8,
}

impl Style {
    /// 只有前景色。
    pub fn fg(color: Rgb) -> Style {
        Style {
            fg: Some(color),
            ..Style::default()
        }
    }

    /// 加属性。
    pub fn with(mut self, attrs: u8) -> Style {
        self.attrs |= attrs;
        self
    }
}

/// 一格。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    /// 字形；宽字符的第二格为 [`CONTINUATION`]。
    pub ch: char,
    /// 前景色。
    pub fg: Option<Rgb>,
    /// 背景色。
    pub bg: Option<Rgb>,
    /// 属性。
    pub attrs: u8,
}

impl Default for Cell {
    fn default() -> Self {
        Cell {
            ch: ' ',
            fg: None,
            bg: None,
            attrs: 0,
        }
    }
}

impl Cell {
    /// 样式部分。
    pub fn style(&self) -> Style {
        Style {
            fg: self.fg,
            bg: self.bg,
            attrs: self.attrs,
        }
    }
}

/// 字符格画布。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Raster {
    width: u16,
    height: u16,
    cells: Vec<Cell>,
    hits: Vec<u32>,
    images: Vec<crate::image::ImagePlacement>,
}

impl Raster {
    /// 新建（空白）。
    pub fn new(width: u16, height: u16) -> Raster {
        let mut raster = Raster::default();
        raster.reset(width, height, None);
        raster
    }

    /// 改尺寸并清空，复用内存。
    pub fn reset(&mut self, width: u16, height: u16, background: Option<Rgb>) {
        self.width = width;
        self.height = height;
        let n = usize::from(width) * usize::from(height);
        self.cells.clear();
        self.cells.resize(
            n,
            Cell {
                bg: background,
                ..Cell::default()
            },
        );
        self.hits.clear();
        self.hits.resize(n, NO_ELEMENT);
        self.images.clear();
    }

    /// 图片放置（G2 image mark）。字符格里已经按半块画了图片（或占位）；终端支持图片协议时，
    /// 适配器在这些位置画出原图。
    pub fn images(&self) -> &[crate::image::ImagePlacement] {
        &self.images
    }

    /// 记录一处图片放置（裁剪到画布内，完全在画布外的忽略）。
    pub fn push_image(&mut self, mut placement: crate::image::ImagePlacement) {
        let (w, h) = (i32::from(self.width), i32::from(self.height));
        let (x0, y0) = (placement.x.max(0), placement.y.max(0));
        let x1 = (placement.x + i32::from(placement.cols)).min(w);
        let y1 = (placement.y + i32::from(placement.rows)).min(h);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        // 被裁掉一部分的图片不能用协议原样画出来（会画出界）：只保留完整在画布里的。
        if (x0, y0, x1, y1)
            != (
                placement.x,
                placement.y,
                placement.x + i32::from(placement.cols),
                placement.y + i32::from(placement.rows),
            )
        {
            return;
        }
        placement.x = x0;
        placement.y = y0;
        self.images.push(placement);
    }

    /// 宽（格）。
    pub fn width(&self) -> u16 {
        self.width
    }

    /// 高（行）。
    pub fn height(&self) -> u16 {
        self.height
    }

    fn index(&self, x: i32, y: i32) -> Option<usize> {
        (x >= 0 && y >= 0 && x < i32::from(self.width) && y < i32::from(self.height))
            .then(|| y as usize * usize::from(self.width) + x as usize)
    }

    /// 读取一格。
    pub fn cell(&self, x: u16, y: u16) -> Cell {
        self.index(i32::from(x), i32::from(y))
            .map_or_else(Cell::default, |i| self.cells[i])
    }

    /// 可变访问一格（越界为 `None`）。
    pub fn cell_mut(&mut self, x: i32, y: i32) -> Option<&mut Cell> {
        let i = self.index(x, y)?;
        Some(&mut self.cells[i])
    }

    /// 某格命中的图元。
    pub fn hit(&self, x: u16, y: u16) -> Option<u32> {
        self.index(i32::from(x), i32::from(y))
            .map(|i| self.hits[i])
            .filter(|&e| e != NO_ELEMENT)
    }

    /// 记录命中。
    pub fn set_hit(&mut self, x: i32, y: i32, element: u32) {
        if let Some(i) = self.index(x, y) {
            self.hits[i] = element;
        }
    }

    /// 写一格；`ch` 为宽字符时同时占用下一格。宽字符放不下时写空格。
    pub fn put(&mut self, x: i32, y: i32, ch: char, style: Style) {
        let width = ch.width().unwrap_or(0).max(1);
        if width == 2 && x + 1 >= i32::from(self.width) {
            self.put(x, y, ' ', style);
            return;
        }
        let Some(i) = self.index(x, y) else { return };
        self.clear_wide_neighbor(x, y);
        let bg = style.bg.or(self.cells[i].bg);
        self.cells[i] = Cell {
            ch,
            fg: style.fg,
            bg,
            attrs: style.attrs,
        };
        if width == 2
            && let Some(j) = self.index(x + 1, y)
        {
            self.clear_wide_neighbor(x + 1, y);
            self.cells[j] = Cell {
                ch: CONTINUATION,
                fg: style.fg,
                bg,
                attrs: style.attrs,
            };
        }
    }

    /// 覆盖一格前，处理被切断的宽字符。
    fn clear_wide_neighbor(&mut self, x: i32, y: i32) {
        let Some(i) = self.index(x, y) else { return };
        if self.cells[i].ch == CONTINUATION
            && let Some(left) = self.index(x - 1, y)
        {
            self.cells[left].ch = ' ';
        }
        if self.cells[i].ch != CONTINUATION
            && self.cells[i].ch.width() == Some(2)
            && let Some(right) = self.index(x + 1, y)
        {
            self.cells[right].ch = ' ';
        }
    }

    /// 写一段文字，返回占用的列数；超出 `max_x`（不含）的部分截断。
    pub fn text(&mut self, x: i32, y: i32, text: &str, style: Style, max_x: i32) -> i32 {
        let mut cx = x;
        for ch in text.chars() {
            let w = ch.width().unwrap_or(0) as i32;
            if w == 0 {
                continue;
            }
            if cx + w > max_x.min(i32::from(self.width)) {
                break;
            }
            self.put(cx, y, ch, style);
            cx += w;
        }
        cx - x
    }

    /// 填充背景色。
    pub fn fill_bg(&mut self, x: i32, y: i32, w: i32, h: i32, color: Option<Rgb>) {
        for yy in y.max(0)..(y + h).min(i32::from(self.height)) {
            for xx in x.max(0)..(x + w).min(i32::from(self.width)) {
                if let Some(i) = self.index(xx, yy) {
                    self.cells[i].bg = color;
                }
            }
        }
    }

    /// 某一行的纯文本（宽字符续格跳过，行尾空白保留）。
    pub fn row_text(&self, y: u16) -> String {
        (0..self.width)
            .map(|x| self.cell(x, y).ch)
            .filter(|&c| c != CONTINUATION)
            .collect()
    }

    /// 全部纯文本，行尾空白去掉，便于快照测试。
    pub fn to_plain(&self) -> String {
        let mut out = String::new();
        for y in 0..self.height {
            out.push_str(self.row_text(y).trim_end());
            out.push('\n');
        }
        out
    }

    /// 某一行编码成 ANSI（按 `depth` 量化颜色），末尾重置样式。
    pub fn row_ansi(&self, y: u16, depth: ColorDepth, out: &mut String) {
        let mut current: Option<Style> = None;
        for x in 0..self.width {
            let cell = self.cell(x, y);
            if cell.ch == CONTINUATION {
                continue;
            }
            let style = cell.style();
            if current != Some(style) {
                out.push_str("\x1b[0");
                push_sgr(style, depth, out);
                out.push('m');
                current = Some(style);
            }
            out.push(cell.ch);
        }
        out.push_str("\x1b[0m");
    }

    /// 全部编码成 ANSI 行。
    pub fn to_ansi(&self, depth: ColorDepth) -> String {
        let mut out = String::new();
        for y in 0..self.height {
            self.row_ansi(y, depth, &mut out);
            out.push('\n');
        }
        out
    }
}

/// 写 SGR 参数（以 `;` 开头，不含 `\x1b[` 与 `m`）。
pub fn push_sgr(style: Style, depth: ColorDepth, out: &mut String) {
    use std::fmt::Write as _;
    let a = style.attrs;
    for (bit, code) in [
        (attr::BOLD, 1),
        (attr::DIM, 2),
        (attr::ITALIC, 3),
        (attr::UNDERLINE, 4),
        (attr::REVERSE, 7),
    ] {
        if a & bit != 0 {
            let _ = write!(out, ";{code}");
        }
    }
    let mut color = |c: Option<Rgb>, base: u8| match c.and_then(|c| depth.quantize(c)) {
        Some(TermColor::Rgb(Rgb(r, g, b))) => {
            let _ = write!(out, ";{};2;{r};{g};{b}", base + 8);
        }
        Some(TermColor::Indexed(i)) if i < 8 => {
            let _ = write!(out, ";{}", base + i);
        }
        Some(TermColor::Indexed(i)) if i < 16 => {
            let _ = write!(out, ";{}", base + 60 + i - 8);
        }
        Some(TermColor::Indexed(i)) => {
            let _ = write!(out, ";{};5;{i}", base + 8);
        }
        None => {}
    };
    color(style.fg, 30);
    color(style.bg, 40);
}

#[cfg(test)]
#[path = "raster_test.rs"]
mod tests;
