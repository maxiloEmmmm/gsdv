//! 字符格画布与框线合并。
//!
//! 画线时按"方向位"合并：往一格画线前先把格子里已有的框线字形还原成上 / 右 / 下 / 左四个方向位，
//! 与新线的方向位合并后再选字形，所以边与节点边框相接处自动变成 `┬`、两条线交叉变成 `┼`，
//! 与绘制顺序无关。

use unicode_width::UnicodeWidthChar;
use vizshape::style::Rgb;

/// 宽字符的续格占位。
pub const CONTINUATION: char = '\0';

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
}

/// 一格。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    /// 字形；宽字符的第二格为 [`CONTINUATION`]。
    pub ch: char,
    /// 前景色（`None` 为终端默认）。
    pub fg: Option<Rgb>,
    /// 背景色（`None` 为终端默认）。
    pub bg: Option<Rgb>,
    /// 属性位，见 [`attr`]。
    pub attrs: u8,
}

impl Default for Cell {
    fn default() -> Cell {
        Cell {
            ch: ' ',
            fg: None,
            bg: None,
            attrs: 0,
        }
    }
}

/// 写入样式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pen {
    /// 前景色。
    pub fg: Option<Rgb>,
    /// 背景色；`None` 表示保留格子原有背景。
    pub bg: Option<Rgb>,
    /// 属性位。
    pub attrs: u8,
}

/// 线的字形族。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineStyle {
    /// 细线 `─│┌`。
    Light,
    /// 细线，拐角用圆角 `╭╮╰╯`。
    Round,
    /// 粗线 `━┃┏`。
    Heavy,
    /// 双线 `═║╔`。
    Double,
    /// 虚线 `┄┆`（拐角与交叉退回细线）。
    Dashed,
}

/// 方向位。
pub mod dir {
    /// 上。
    pub const N: u8 = 1;
    /// 右。
    pub const E: u8 = 2;
    /// 下。
    pub const S: u8 = 4;
    /// 左。
    pub const W: u8 = 8;
}

const LIGHT: [char; 16] = [
    ' ', '╵', '╶', '└', '╷', '│', '┌', '├', '╴', '┘', '─', '┴', '┐', '┤', '┬', '┼',
];
const HEAVY: [char; 16] = [
    ' ', '╹', '╺', '┗', '╻', '┃', '┏', '┣', '╸', '┛', '━', '┻', '┓', '┫', '┳', '╋',
];
const DOUBLE: [char; 16] = [
    ' ', '║', '═', '╚', '║', '║', '╔', '╠', '═', '╝', '═', '╩', '╗', '╣', '╦', '╬',
];

/// 框线字形 → (方向位, 字形族)。
fn decode(ch: char) -> Option<(u8, LineStyle)> {
    if ch == ' ' {
        return None;
    }
    for (table, style) in [
        (&LIGHT, LineStyle::Light),
        (&HEAVY, LineStyle::Heavy),
        (&DOUBLE, LineStyle::Double),
    ] {
        if let Some(i) = table.iter().position(|&c| c == ch)
            && i != 0
        {
            // 双线没有半截字形：`║` / `═` 总是贯通的。
            let bits = match (style, i) {
                (LineStyle::Double, 1 | 4) => 5,
                (LineStyle::Double, 2 | 8) => 10,
                _ => i as u8,
            };
            return Some((bits, style));
        }
    }
    use dir::*;
    Some(match ch {
        '╭' => (E | S, LineStyle::Round),
        '╮' => (W | S, LineStyle::Round),
        '╰' => (N | E, LineStyle::Round),
        '╯' => (N | W, LineStyle::Round),
        '┄' | '╌' => (E | W, LineStyle::Dashed),
        '┆' | '╎' => (N | S, LineStyle::Dashed),
        _ => return None,
    })
}

/// (方向位, 字形族) → 框线字形。
pub fn glyph(bits: u8, style: LineStyle) -> char {
    use dir::*;
    let bits = bits & 15;
    match style {
        LineStyle::Heavy => HEAVY[bits as usize],
        LineStyle::Double => DOUBLE[bits as usize],
        LineStyle::Round => match bits {
            b if b == E | S => '╭',
            b if b == W | S => '╮',
            b if b == N | E => '╰',
            b if b == N | W => '╯',
            b => LIGHT[b as usize],
        },
        LineStyle::Dashed => match bits {
            b if b == E | W || b == E || b == W => '┄',
            b if b == N | S || b == N || b == S => '┆',
            b => LIGHT[b as usize],
        },
        LineStyle::Light => LIGHT[bits as usize],
    }
}

/// 字符格画布。
///
/// 画布可以只是内容的一个窗口（[`Grid::set_origin`]）：写入类方法（`put`、`line_bits`、`dot`、`fill`……）
/// 与 [`Grid::at`] 用内容坐标，越出窗口的部分忽略；读出类方法（[`Grid::cell`]、`row_text`、`to_ansi`）
/// 按画布自己的格（左上角 `(0, 0)`）。原点默认 `(0, 0)`，两套坐标一致。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Grid {
    /// 宽（列）。
    width: usize,
    /// 高（行）。
    height: usize,
    /// 格子，按行。
    cells: Vec<Cell>,
    /// 不画盲文点的格子（节点框的内部）：斜线边穿过别的节点时不在框里留点。
    blocked: Vec<bool>,
    /// 画布左上角在内容里的格（只画视口时是视口偏移）。
    origin: (i64, i64),
}

impl Grid {
    /// 空白画布。
    pub fn new(width: usize, height: usize) -> Grid {
        Grid {
            width,
            height,
            cells: vec![Cell::default(); width * height],
            blocked: vec![false; width * height],
            origin: (0, 0),
        }
    }

    /// 设置画布左上角在内容里的格：之后的写入按内容坐标落到窗口里（只画视口用）；画完设回 `(0, 0)`，
    /// 画布就是一张普通的视口大小画布。
    ///
    /// 示例：`Grid::new(10, 5)` 后 `set_origin((100, 20))`，`put(103, 21, 'x', ..)` -> 画布 `(3, 1)` 是 `x`。
    pub fn set_origin(&mut self, origin: (i64, i64)) {
        self.origin = origin;
    }

    /// 画布左上角在内容里的格。示例：`Grid::new(1, 1).origin()` -> `(0, 0)`。
    pub fn origin(&self) -> (i64, i64) {
        self.origin
    }

    /// 窗口覆盖的内容格区间 `(x0, y0, x1, y1)`（右、下不含）。
    ///
    /// 示例：`Grid::new(10, 5)`、原点 `(100, 20)` -> `(100, 20, 110, 25)`。
    pub fn bounds(&self) -> (i64, i64, i64, i64) {
        let (x, y) = self.origin;
        (x, y, x + self.width as i64, y + self.height as i64)
    }

    /// 按内容坐标读一格（窗口外返回空白格）。
    ///
    /// 示例：原点 `(100, 20)`、画布 `(3, 1)` 是 `x` -> `at(103, 21).ch == 'x'`、`at(0, 0).ch == ' '`。
    pub fn at(&self, x: i64, y: i64) -> Cell {
        self.idx(x, y).map_or_else(Cell::default, |i| self.cells[i])
    }

    /// 宽（列）。
    pub fn width(&self) -> usize {
        self.width
    }

    /// 高（行）。
    pub fn height(&self) -> usize {
        self.height
    }

    /// 读一格（越界返回空白格）。
    pub fn cell(&self, x: usize, y: usize) -> Cell {
        if x < self.width && y < self.height {
            self.cells[y * self.width + x]
        } else {
            Cell::default()
        }
    }

    /// 内容坐标 -> 格子下标（窗口外 `None`）。示例：原点 `(0, 0)`、宽 4：`idx(1, 2) -> Some(9)`。
    fn idx(&self, x: i64, y: i64) -> Option<usize> {
        let (x, y) = (x - self.origin.0, y - self.origin.1);
        (x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height)
            .then(|| y as usize * self.width + x as usize)
    }

    /// 写一个字符（宽字符占两格；越界忽略；覆盖宽字符的一半时把另一半清成空格）。
    pub fn put(&mut self, x: i64, y: i64, ch: char, pen: Pen) {
        let w = ch.width().unwrap_or(0);
        if w == 0 {
            return;
        }
        if w == 2 && self.idx(x + 1, y).is_none() {
            return;
        }
        self.clear_wide_at(x, y);
        if w == 2 {
            self.clear_wide_at(x + 1, y);
        }
        let Some(i) = self.idx(x, y) else { return };
        let bg = pen.bg.or(self.cells[i].bg);
        self.cells[i] = Cell {
            ch,
            fg: pen.fg,
            bg,
            attrs: pen.attrs,
        };
        if w == 2
            && let Some(j) = self.idx(x + 1, y)
        {
            let bg = pen.bg.or(self.cells[j].bg);
            self.cells[j] = Cell {
                ch: CONTINUATION,
                fg: pen.fg,
                bg,
                attrs: pen.attrs,
            };
        }
    }

    /// 如果 (x, y) 是宽字符的某一半，把整个宽字符清成空格。
    fn clear_wide_at(&mut self, x: i64, y: i64) {
        let Some(i) = self.idx(x, y) else { return };
        if self.cells[i].ch == CONTINUATION {
            self.cells[i].ch = ' ';
            if let Some(j) = self.idx(x - 1, y) {
                self.cells[j].ch = ' ';
            }
        } else if self.cells[i].ch.width() == Some(2)
            && let Some(j) = self.idx(x + 1, y)
        {
            self.cells[i].ch = ' ';
            self.cells[j].ch = ' ';
        }
    }

    /// 在盲文子格上点一个点（每格 2×4 个子格；`sx`、`sy` 是子格坐标）：格子是空格或盲文时并入这一点，
    /// 已有框线、文字的格子不动（斜线不盖住节点与标签）。
    ///
    /// 示例：`dot(0, 0, None)` 在 (0,0) 格写 `⠁`；再 `dot(1, 3, None)` -> `⢁`。
    pub fn dot(&mut self, sx: i64, sy: i64, fg: Option<Rgb>) {
        const BITS: [[u32; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];
        let (x, y) = (sx.div_euclid(2), sy.div_euclid(4));
        let Some(i) = self.idx(x, y) else { return };
        if self.blocked.get(i).copied().unwrap_or(false) {
            return;
        }
        let cur = self.cells[i].ch as u32;
        let base = if cur == u32::from(' ') {
            0x2800
        } else if (0x2800..=0x28FF).contains(&cur) {
            cur
        } else {
            return;
        };
        let bit = BITS[sx.rem_euclid(2) as usize][sy.rem_euclid(4) as usize];
        if let Some(ch) = char::from_u32(base | bit) {
            self.cells[i].ch = ch;
            self.cells[i].fg = fg;
        }
    }

    /// 把一块区域标成"不画盲文点"（节点框的内部）：之后的 [`Grid::dot`] 跳过这些格子。
    ///
    /// 示例：`block(1, 1, 2, 1)` 后 `dot(2, 4, None)`（落在格子 (1, 1)）不画。
    pub fn block(&mut self, x: i64, y: i64, w: i64, h: i64) {
        for yy in y..y + h {
            for xx in x..x + w {
                if let Some(i) = self.idx(xx, yy) {
                    self.blocked[i] = true;
                }
            }
        }
    }

    /// 写一行文字，返回写到的列（不含）。超过 `max_x` 的部分截断。
    pub fn text(&mut self, x: i64, y: i64, text: &str, pen: Pen, max_x: i64) -> i64 {
        let mut cx = x;
        for ch in text.chars() {
            let w = ch.width().unwrap_or(0) as i64;
            if w == 0 {
                continue;
            }
            if cx + w > max_x {
                break;
            }
            self.put(cx, y, ch, pen);
            cx += w;
        }
        cx
    }

    /// 填背景色（并清空字形）。
    pub fn fill(&mut self, x: i64, y: i64, w: i64, h: i64, bg: Option<Rgb>) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.clear_wide_at(xx, yy);
                if let Some(i) = self.idx(xx, yy) {
                    self.cells[i] = Cell {
                        bg,
                        ..Cell::default()
                    };
                }
            }
        }
    }

    /// 从 `src` 的 `(sx, sy)`（`src` 的内容坐标）起复制 `w × h` 格到本画布的 `(dx, dy)`（两边越界的部分跳过）。
    ///
    /// 为什么要处理宽字符：视口的左右边可能切在宽字符中间；切下来的半个（只有后半格
    /// [`CONTINUATION`]，或前半格的后半在区域外）写成空格，否则终端会错位。
    ///
    /// 示例：`src` 一行 `"a你b"`（4 格）、`sx = 2, w = 2` -> 写入 `" b"`（切掉了"你"的前半）。
    pub fn blit(
        &mut self,
        src: &Grid,
        (sx, sy): (i64, i64),
        (w, h): (i64, i64),
        (dx, dy): (i64, i64),
    ) {
        for yy in 0..h {
            for xx in 0..w {
                let (x, y) = (sx + xx, sy + yy);
                if x < 0 || y < 0 {
                    continue;
                }
                let mut c = src.at(x, y);
                let cut_tail = xx == 0 && c.ch == CONTINUATION;
                let cut_head = xx == w - 1 && c.ch.width() == Some(2);
                if cut_tail || cut_head {
                    c.ch = ' ';
                }
                if let Some(i) = self.idx(dx + xx, dy + yy) {
                    self.cells[i] = c;
                }
            }
        }
    }

    /// 写一格（原样，不处理宽字符；调用方保证不切开宽字符）。越界忽略。
    ///
    /// 示例：`set(0, 0, Cell { ch: '▪', .. })` -> 左上角是 `▪`。
    pub fn set(&mut self, x: i64, y: i64, cell: Cell) {
        if let Some(i) = self.idx(x, y) {
            self.cells[i] = cell;
        }
    }

    /// 只改背景色，保留字形。
    pub fn tint(&mut self, x: i64, y: i64, w: i64, h: i64, bg: Rgb) {
        for yy in y..y + h {
            for xx in x..x + w {
                if let Some(i) = self.idx(xx, yy) {
                    self.cells[i].bg = Some(bg);
                }
            }
        }
    }

    /// 在一格里加方向位（与已有框线合并）。
    pub fn line_bits(&mut self, x: i64, y: i64, bits: u8, style: LineStyle, fg: Option<Rgb>) {
        let Some(i) = self.idx(x, y) else { return };
        let cur = self.cells[i];
        let (old, old_style) = decode(cur.ch).unwrap_or((0, style));
        let merged = old | bits;
        let style = if old == 0 {
            style
        } else {
            use LineStyle::*;
            let straight = merged == dir::N | dir::S || merged == dir::E | dir::W;
            match (old_style, style) {
                (a, b) if a == b => a,
                (Light | Round, Light | Round) => style,
                (Heavy, _) | (_, Heavy) => Heavy,
                (Double, _) | (_, Double) => Double,
                // 虚线与细线相接：直通时用新线型，拐角 / 路口退回细线。
                _ if straight => style,
                _ => Light,
            }
        };
        if cur.ch != ' ' && old == 0 {
            // 格子里是文字或别的字形：线不覆盖它。
            return;
        }
        self.clear_wide_at(x, y);
        let fg = if old != 0 && fg.is_none() { cur.fg } else { fg };
        self.cells[i].ch = glyph(merged, style);
        self.cells[i].fg = fg;
    }

    /// 已有框线的方向位。
    pub fn bits_at(&self, x: i64, y: i64) -> u8 {
        self.idx(x, y)
            .and_then(|i| decode(self.cells[i].ch))
            .map(|(b, _)| b)
            .unwrap_or(0)
    }

    /// 横线：`x0..=x1` 这些格，两端只朝内。
    pub fn hline(&mut self, x0: i64, x1: i64, y: i64, style: LineStyle, fg: Option<Rgb>) {
        let (a, b) = (x0.min(x1), x0.max(x1));
        for x in a..=b {
            let mut bits = 0;
            if x > a {
                bits |= dir::W;
            }
            if x < b {
                bits |= dir::E;
            }
            if a == b {
                bits = dir::E | dir::W;
            }
            self.line_bits(x, y, bits, style, fg);
        }
    }

    /// 竖线：`y0..=y1`。
    pub fn vline(&mut self, x: i64, y0: i64, y1: i64, style: LineStyle, fg: Option<Rgb>) {
        let (a, b) = (y0.min(y1), y0.max(y1));
        for y in a..=b {
            let mut bits = 0;
            if y > a {
                bits |= dir::N;
            }
            if y < b {
                bits |= dir::S;
            }
            if a == b {
                bits = dir::N | dir::S;
            }
            self.line_bits(x, y, bits, style, fg);
        }
    }

    /// 矩形边框（`w`、`h` ≥ 2）。
    pub fn frame(&mut self, x: i64, y: i64, w: i64, h: i64, style: LineStyle, fg: Option<Rgb>) {
        if w < 2 || h < 2 {
            return;
        }
        let (r, b) = (x + w - 1, y + h - 1);
        self.hline(x, r, y, style, fg);
        self.hline(x, r, b, style, fg);
        self.vline(x, y, b, style, fg);
        self.vline(r, y, b, style, fg);
    }

    /// 一行的纯文字（去掉行尾空格）。
    pub fn row_text(&self, y: usize) -> String {
        let mut s: String = (0..self.width)
            .map(|x| self.cell(x, y).ch)
            .filter(|&c| c != CONTINUATION)
            .collect();
        let trimmed = s.trim_end().len();
        s.truncate(trimmed);
        s
    }

    /// 纯文字（每行一行）。
    pub fn to_plain(&self) -> String {
        let mut out = String::new();
        for y in 0..self.height {
            out.push_str(&self.row_text(y));
            out.push('\n');
        }
        out
    }

    /// 带 24 位颜色 SGR 的文字，每行以 `\x1b[0m\n` 结尾。
    pub fn to_ansi(&self) -> String {
        let mut out = String::new();
        for y in 0..self.height {
            let mut cur: Option<(Option<Rgb>, Option<Rgb>, u8)> = None;
            for x in 0..self.width {
                let c = self.cell(x, y);
                if c.ch == CONTINUATION {
                    continue;
                }
                let key = (c.fg, c.bg, c.attrs);
                if cur != Some(key) {
                    out.push_str("\x1b[0");
                    if c.attrs & attr::BOLD != 0 {
                        out.push_str(";1");
                    }
                    if c.attrs & attr::DIM != 0 {
                        out.push_str(";2");
                    }
                    if c.attrs & attr::ITALIC != 0 {
                        out.push_str(";3");
                    }
                    if c.attrs & attr::UNDERLINE != 0 {
                        out.push_str(";4");
                    }
                    if let Some(Rgb(r, g, b)) = c.fg {
                        out.push_str(&format!(";38;2;{r};{g};{b}"));
                    }
                    if let Some(Rgb(r, g, b)) = c.bg {
                        out.push_str(&format!(";48;2;{r};{g};{b}"));
                    }
                    out.push('m');
                    cur = Some(key);
                }
                out.push(c.ch);
            }
            out.push_str("\x1b[0m\n");
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossing_lines_merge_into_junctions() {
        let mut g = Grid::new(5, 5);
        g.frame(0, 0, 5, 3, LineStyle::Light, None);
        g.vline(2, 2, 4, LineStyle::Light, None);
        assert_eq!(g.row_text(2), "└─┬─┘");
        g.hline(0, 4, 3, LineStyle::Light, None);
        assert_eq!(g.row_text(3), "╶─┼─╴");
    }

    #[test]
    fn wide_chars_take_two_cells_and_get_cleared_together() {
        let mut g = Grid::new(4, 1);
        g.text(0, 0, "你好", Pen::default(), 4);
        assert_eq!(g.row_text(0), "你好");
        g.put(1, 0, 'x', Pen::default());
        assert_eq!(g.row_text(0), " x好");
    }

    #[test]
    fn lines_do_not_overwrite_text() {
        let mut g = Grid::new(3, 1);
        g.text(1, 0, "a", Pen::default(), 3);
        g.hline(0, 2, 0, LineStyle::Light, None);
        assert_eq!(g.row_text(0), "╶a╴");
    }
}
