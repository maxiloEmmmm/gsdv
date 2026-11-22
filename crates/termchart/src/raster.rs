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
    /// 这一格看起来是什么颜色（之后画在上面的字形、文字的背景）：整格块取前景色（弱化的按半亮度），
    /// 半格、八分块、四分块、六分块按覆盖面积取多数的那一种（前景盖住一半以上取前景色），其余（文字、
    /// 盲文点、线条字形）取背景色。`None` 是终端背景。
    pub fn visible(&self) -> Option<Rgb> {
        let Some(fg) = self.fg else { return self.bg };
        if self.attrs & attr::REVERSE != 0 {
            return self.bg;
        }
        let fg = if self.attrs & attr::DIM != 0 {
            dim_bg(fg)
        } else {
            fg
        };
        match block_coverage(self.ch) {
            Some(f) if f >= 0.5 => Some(fg),
            _ => self.bg,
        }
    }

    /// 样式部分。
    pub fn style(&self) -> Style {
        Style {
            fg: self.fg,
            bg: self.bg,
            attrs: self.attrs,
        }
    }
}

/// 块字形盖住格子的比例（不是块字形为 `None`）。盲文点少于 6 个算 0（线、稀疏的点）。
pub fn block_coverage(ch: char) -> Option<f64> {
    Some(match ch {
        '█' => 1.0,
        '▀' | '▄' | '▌' | '▐' | '▒' => 0.5,
        '░' => 0.25,
        '▓' => 0.75,
        '▔' | '▕' => 0.125,
        '\u{2581}'..='\u{2587}' => f64::from(ch as u32 - 0x2580) / 8.0,
        '\u{2589}'..='\u{258f}' => f64::from(0x2590 - ch as u32) / 8.0,
        '\u{2596}'..='\u{259f}' => {
            const QUAD: [u32; 10] = [1, 1, 1, 3, 2, 3, 3, 1, 2, 3];
            f64::from(QUAD[(ch as u32 - 0x2596) as usize]) / 4.0
        }
        // 盲文：点比格子小，但 6 个点以上（大散点、实心的盲文区域）看起来就是一块前景色。
        '\u{2800}'..='\u{28ff}' => {
            let dots = (ch as u32 - 0x2800).count_ones();
            if dots >= 6 {
                f64::from(dots) / 8.0
            } else {
                0.0
            }
        }
        '\u{1fb00}'..='\u{1fb3b}' => {
            // 六分块：Unicode 跳过了等于半格（左、右列）的两个组合，按 bit 掩码数点。
            let mut n = ch as u32 - 0x1fb00 + 1;
            if n >= 21 {
                n += 1;
            }
            if n >= 42 {
                n += 1;
            }
            f64::from(n.count_ones()) / 6.0
        }
        _ => return None,
    })
}

/// 背景色没有弱化属性：弱化的前景色作背景时按"弱化"的常见效果（与终端背景各半）近似，终端背景
/// 未知时按常见的深色底（与 [`ASSUMED_DARK`] 一致）。
pub fn dim_bg(color: Rgb) -> Rgb {
    color.lerp(ASSUMED_DARK, 0.5)
}

/// 终端背景未知时假定的深色底（坐标轴、标记的对比度回退也按它算）。
pub const ASSUMED_DARK: Rgb = Rgb(30, 30, 30);

/// 字符格画布。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Raster {
    width: u16,
    height: u16,
    cells: Vec<Cell>,
    hits: Vec<u32>,
    images: Vec<crate::image::ImagePlacement>,
    scaled: Vec<ScaledText>,
}

/// 放大的一段文字（标题、仪表盘 / 水波图中心数字、统计卡片：`fontSize` 足够大时）。
///
/// 占 `scale × 显示宽度` 列、`scale` 行。字符格里已经画了可移植的替代（ASCII 用块字体，见
/// [`crate::bigtext`]；其他字符照常写在第一行）；终端支持 kitty 文字尺寸协议（OSC 66）或 DEC 双宽双高行时，
/// 适配器在同一位置画真正放大的字（`adapter::TextLayer`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScaledText {
    /// 左上角列。
    pub x: i32,
    /// 左上角行。
    pub y: i32,
    /// 放大倍数（目前为 2）。
    pub scale: u8,
    /// 文字。
    pub text: String,
    /// 样式。
    pub style: Style,
}

impl ScaledText {
    /// 占用的列数。
    pub fn cols(&self) -> i32 {
        i32::from(self.scale) * unicode_width::UnicodeWidthStr::width(self.text.as_str()) as i32
    }

    /// 占用的行数。
    pub fn rows(&self) -> i32 {
        i32::from(self.scale)
    }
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
        self.scaled.clear();
    }

    /// 放大的文字（见 [`ScaledText`]）。
    pub fn scaled_text(&self) -> &[ScaledText] {
        &self.scaled
    }

    /// 写放大 `scale` 倍（2）的文字，左上角在 `(x, y)`；返回占用的列数。放不下（超出画布或 `max_x`）时
    /// 返回 `None`，什么都不写，调用方照常写一行文字。
    ///
    /// 字符格里画可移植的替代：有块字形的字符（数字、拉丁字母、常见符号）画成 2×2 格的块字，
    /// 其他字符（中文等）写在第一行、在自己的放大宽度里居中。同时记录这一段，适配器在支持的终端上画真正的大字。
    pub fn put_scaled(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        style: Style,
        max_x: i32,
    ) -> Option<i32> {
        let run = ScaledText {
            x,
            y,
            scale: 2,
            text: text.to_string(),
            style,
        };
        let (cols, rows) = (run.cols(), run.rows());
        if text.is_empty()
            || x < 0
            || y < 0
            || x + cols > max_x.min(i32::from(self.width))
            || y + rows > i32::from(self.height)
        {
            return None;
        }
        let mut cx = x;
        for ch in text.chars() {
            let w = ch.width().unwrap_or(0) as i32;
            if w == 0 {
                continue;
            }
            match crate::bigtext::block_cells(ch) {
                Some(cells) if w == 1 => {
                    for (dy, row) in cells.iter().enumerate() {
                        for (dx, &c) in row.iter().enumerate() {
                            self.put(cx + dx as i32, y + dy as i32, c, style);
                        }
                    }
                }
                _ => {
                    for dy in 0..rows {
                        for dx in 0..2 * w {
                            self.put(cx + dx, y + dy, ' ', style);
                        }
                    }
                    self.put(cx + w / 2, y, ch, style.with(attr::BOLD));
                }
            }
            cx += 2 * w;
        }
        self.scaled.push(run);
        Some(cols)
    }

    /// 竖排文字（G2 的 `transform: rotate(±90)`、竖直坐标轴标题）：一行一个字，从 `(x, y)` 往下写，
    /// 超出 `max_y`（不含）的截断；返回写下的行数。从下往上读的文字（逆时针 90°）由调用方先把字倒过来。
    pub fn vertical_text(&mut self, x: i32, y: i32, text: &str, style: Style, max_y: i32) -> i32 {
        let mut cy = y;
        for ch in text.chars() {
            if ch.width().unwrap_or(0) == 0 || ch == ' ' && cy == y {
                continue;
            }
            if cy >= max_y.min(i32::from(self.height)) {
                break;
            }
            self.put(x, cy, ch, style);
            cy += 1;
        }
        cy - y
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
        // 没有指定背景时继承这一格看起来的颜色：字形压在实心块（`█` 的前景色）、半格上时，
        // 不能露出终端背景（在色块上挖个黑洞）。
        let bg = style.bg.or_else(|| self.cells[i].visible());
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
