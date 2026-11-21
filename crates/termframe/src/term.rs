//! 嵌入子终端渲染：把 `alacritty_terminal` grid 编码成 ANSI 行。
//!
//! 性能要点：
//! - 行编码只在可见样式变化时输出最少的 SGR 参数，行尾空白用 ECH；
//! - 普通输出只编码 damage 行；
//! - alacritty 滚动时总是报告整屏 damage，此时按格子内容哈希复用已编码的行，
//!   连续输出时大部分行不再重新编码；
//! - 行用 `Arc<str>` 表示，放进帧时零拷贝。

use crate::frame::Line as FrameLine;
use crate::geom::Rect;
use crate::style::Rgb;
use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::{Dimensions, Row};
use alacritty_terminal::index::Line;
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::{Term, TermDamage, TermMode};
use alacritty_terminal::vte::ansi::{Color, CursorShape};
use std::fmt::Write as _;
use std::sync::Arc;
use unicode_width::UnicodeWidthChar;

/// 行尾空白至少达到该列数才改写为 ECH，短空白直接发空格更省字节。
const MIN_ERASE_COLUMNS: usize = 8;

/// 把 cell 颜色解析成最终 RGB 的调色板，由应用实现（主题、反显、弱化都在这里处理）。
pub trait Palette {
    /// 返回 cell 最终的 (前景, 背景)。
    fn cell_colors(&self, cell: &Cell, colors: &Colors) -> (Rgb, Rgb);

    /// 调色板标识；变化时所有行重新编码（例如切换亮暗主题）。
    fn key(&self) -> u64 {
        0
    }
}

/// 子终端光标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermCursor {
    /// viewport 内的 (列, 行)。
    pub position: (usize, usize),
    /// 子程序是否请求显示光标。
    pub visible: bool,
}

/// 可直接绘制的子终端 viewport。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TermFrame {
    /// 每行编码好的 ANSI 文本，显示宽度均为 `cols`。
    pub rows: Vec<Arc<str>>,
    /// 列数。
    pub cols: u16,
    /// 输入锚点；查看历史时为 `None`。光标隐藏期间保留最后一个可见位置（供输入法定位）。
    pub cursor: Option<TermCursor>,
    /// 子程序是否接管鼠标滚轮（鼠标模式或备用屏的 alternate scroll）。
    pub terminal_scroll: bool,
    /// 可向上滚动的最大行数。
    pub max_scroll_offset: usize,
    /// 与 `rows` 对齐的格子内容哈希；跟随帧本身，替换整帧也不会错配。
    pub(crate) hashes: Vec<u64>,
}

/// 编码选项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncodeOptions {
    /// 允许用 ECH 擦除行尾空白（需要终端支持 BCE）。
    pub erase_chars: bool,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        Self { erase_chars: true }
    }
}

/// 一个子终端 viewport 的增量编码状态（每个显示位置一份）。
#[derive(Debug, Default)]
pub struct TermView {
    options: EncodeOptions,
    initialized: bool,
    sequence: u64,
    cols: usize,
    screen_rows: usize,
    palette_key: u64,
    scroll_offset: usize,
    sorted: Vec<(u64, u32)>,
    spare_rows: Vec<Arc<str>>,
    spare_hashes: Vec<u64>,
    damaged: Vec<usize>,
    scratch: String,
    hash_buffer: Vec<u8>,
    /// 剩余跳过哈希复用的整屏重建次数（猛刷时复用率太低，哈希是纯开销）。
    skip_hash_rebuilds: u8,
    /// 统计：复用的行数 / 重新编码的行数（自上次读取后累计）。
    reused_rows: u64,
    encoded_rows: u64,
}

impl TermView {
    /// 创建编码状态。
    pub fn new(options: EncodeOptions) -> Self {
        Self {
            options,
            ..Self::default()
        }
    }

    /// 输出序号与上次不同（需要加锁更新）。调用方据此避免无谓加锁。
    pub fn needs_update(&self, sequence: u64) -> bool {
        !self.initialized || self.sequence != sequence
    }

    /// 读取并清零编码统计 `(复用行, 重新编码行)`。
    pub fn take_stats(&mut self) -> (u64, u64) {
        let stats = (self.reused_rows, self.encoded_rows);
        self.reused_rows = 0;
        self.encoded_rows = 0;
        stats
    }

    /// 按 damage 增量更新 `frame`，返回画面是否变化。
    ///
    /// `sequence` 是宿主维护的输出序号；`scroll_offset` 是查看历史的偏移（0 为跟随底部）。
    pub fn update<T: EventListener>(
        &mut self,
        term: &mut Term<T>,
        sequence: u64,
        scroll_offset: usize,
        palette: &dyn Palette,
        frame: &mut TermFrame,
    ) -> bool {
        let cols = term.grid().columns();
        let screen_rows = term.grid().screen_lines();
        self.damaged.clear();
        let full_damage = match term.damage() {
            TermDamage::Full => true,
            TermDamage::Partial(lines) => {
                self.damaged.extend(lines.map(|damage| damage.line));
                false
            }
        };
        let rebuild = !self.initialized
            || full_damage
            || scroll_offset > 0
            || scroll_offset != self.scroll_offset
            || cols != self.cols
            || screen_rows != self.screen_rows
            || palette.key() != self.palette_key
            || frame.rows.len() != screen_rows;
        let mut changed;
        if rebuild {
            // 视口与 grid 的对应关系可能整体移动，不能复用局部行下标。
            changed = self.rebuild(term, scroll_offset, palette, frame);
        } else {
            changed = false;
            let content = term.renderable_content();
            let colors = content.colors;
            let grid = term.grid();
            for index in 0..self.damaged.len() {
                let row_index = self.damaged[index];
                if row_index >= screen_rows {
                    continue;
                }
                let row = &grid[Line(row_index as i32)];
                let hashed = frame.hashes.len() == frame.rows.len();
                let hash = if hashed {
                    let salt = self.salt(palette);
                    let hash = row_hash(row, salt, &mut self.hash_buffer);
                    if frame.hashes[row_index] == hash {
                        continue;
                    }
                    hash
                } else {
                    0
                };
                self.scratch.clear();
                encode_row(row, colors, palette, cols, self.options, &mut self.scratch);
                self.encoded_rows += 1;
                if *frame.rows[row_index] != *self.scratch {
                    frame.rows[row_index] = Arc::from(self.scratch.as_str());
                    changed = true;
                }
                if hashed {
                    frame.hashes[row_index] = hash;
                }
            }
            changed |= apply_meta(term, 0, frame);
        }
        term.reset_damage();
        self.initialized = true;
        self.sequence = sequence;
        self.cols = cols;
        self.screen_rows = screen_rows;
        self.palette_key = palette.key();
        self.scroll_offset = scroll_offset;
        changed
    }

    /// 重新生成整个 viewport；内容未变的行按哈希复用已编码结果。
    fn rebuild<T: EventListener>(
        &mut self,
        term: &Term<T>,
        scroll_offset: usize,
        palette: &dyn Palette,
        frame: &mut TermFrame,
    ) -> bool {
        let salt = self.salt(palette);
        let grid = term.grid();
        let content = term.renderable_content();
        let colors = content.colors;
        let cols = grid.columns();
        let screen_rows = grid.screen_lines();
        let max_scroll_offset = grid.history_size();
        let scroll_offset = scroll_offset.min(max_scroll_offset);
        let bottom = grid.bottommost_line().0 - scroll_offset as i32;
        let top = (bottom - (screen_rows as i32 - 1)).max(grid.topmost_line().0);

        // 旧行按哈希排序，供新行查找复用。
        self.sorted.clear();
        let use_hash = self.skip_hash_rebuilds == 0;
        self.skip_hash_rebuilds = self.skip_hash_rebuilds.saturating_sub(1);
        let reusable = use_hash && frame.hashes.len() == frame.rows.len();
        self.sorted.extend(
            frame
                .hashes
                .iter()
                .filter(|_| reusable)
                .enumerate()
                .map(|(index, hash)| (*hash, index as u32)),
        );
        self.sorted.sort_unstable();
        self.spare_rows.clear();
        self.spare_hashes.clear();
        let missing = screen_rows.saturating_sub((bottom - top + 1).max(0) as usize);
        let blank: Option<Arc<str>> = (missing > 0).then(|| Arc::from(" ".repeat(cols).as_str()));
        for _ in 0..missing {
            self.spare_rows.push(blank.clone().unwrap_or_default());
            self.spare_hashes.push(0);
        }
        let mut reused_here = 0_usize;
        for line in top..=bottom {
            let row = &grid[Line(line)];
            let hash = if use_hash {
                row_hash(row, salt, &mut self.hash_buffer)
            } else {
                0
            };
            let start = self.sorted.partition_point(|(h, _)| *h < hash);
            let reused = self.sorted[start..]
                .iter()
                .take_while(|(h, _)| use_hash && *h == hash)
                .map(|(_, index)| *index as usize)
                .find(|index| *index < frame.rows.len());
            reused_here += usize::from(reused.is_some());
            let encoded = match reused {
                Some(index) => {
                    self.reused_rows += 1;
                    frame.rows[index].clone()
                }
                None => {
                    self.scratch.clear();
                    encode_row(row, colors, palette, cols, self.options, &mut self.scratch);
                    self.encoded_rows += 1;
                    Arc::from(self.scratch.as_str())
                }
            };
            self.spare_rows.push(encoded);
            self.spare_hashes.push(hash);
        }
        if !use_hash {
            // 未计算哈希：清空，局部更新退回"编码后比较字符串"。
            self.spare_hashes.clear();
        } else if reusable && reused_here * 8 < screen_rows {
            // 复用率低于 1/8：接下来 8 次重建跳过哈希，之后再试探。
            self.skip_hash_rebuilds = 8;
        }
        let changed_rows = frame.rows != self.spare_rows;
        std::mem::swap(&mut frame.rows, &mut self.spare_rows);
        std::mem::swap(&mut frame.hashes, &mut self.spare_hashes);
        frame.cols = u16::try_from(cols).unwrap_or(u16::MAX);
        let changed_meta = apply_meta(term, scroll_offset, frame);
        changed_rows || changed_meta
    }

    /// 哈希盐：调色板、编码选项和列数变化都会使旧行失效。
    fn salt(&self, palette: &dyn Palette) -> u64 {
        palette.key().wrapping_mul(31) ^ u64::from(self.options.erase_chars)
    }
}

/// 一次性生成 viewport（不保留增量状态）。
pub fn snapshot<T: EventListener>(
    term: &Term<T>,
    scroll_offset: usize,
    palette: &dyn Palette,
    options: EncodeOptions,
) -> TermFrame {
    let mut view = TermView::new(options);
    let mut frame = TermFrame::default();
    view.rebuild(term, scroll_offset, palette, &mut frame);
    frame
}

/// 更新光标、滚轮接管与历史上限，返回是否变化。
fn apply_meta<T: EventListener>(
    term: &Term<T>,
    scroll_offset: usize,
    frame: &mut TermFrame,
) -> bool {
    let content = term.renderable_content();
    let next_cursor = (scroll_offset == 0)
        .then(|| {
            Some(TermCursor {
                position: (
                    content.cursor.point.column.0,
                    usize::try_from(content.cursor.point.line.0).ok()?,
                ),
                visible: content.cursor.shape != CursorShape::Hidden,
            })
        })
        .flatten();
    // 子程序忙碌时会隐藏光标并到处移动；保留最后一个可见位置作为输入法锚点。
    let cursor = next_cursor.map(|next| {
        if next.visible {
            next
        } else {
            TermCursor {
                position: frame.cursor.map_or(next.position, |cursor| cursor.position),
                visible: false,
            }
        }
    });
    let terminal_scroll = owns_scroll(term);
    let max_scroll_offset = term.grid().history_size();
    let changed = frame.cursor != cursor
        || frame.terminal_scroll != terminal_scroll
        || frame.max_scroll_offset != max_scroll_offset;
    frame.cursor = cursor;
    frame.terminal_scroll = terminal_scroll;
    frame.max_scroll_offset = max_scroll_offset;
    changed
}

/// 子程序是否接管鼠标滚轮。
pub fn owns_scroll<T>(term: &Term<T>) -> bool {
    term.mode().intersects(TermMode::MOUSE_MODE)
        || term
            .mode()
            .contains(TermMode::ALTERNATE_SCROLL | TermMode::ALT_SCREEN)
}

/// 宿主终端实际会显示的样式：前景、背景、下划线、删除线。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct VisibleStyle {
    fg: Rgb,
    bg: Rgb,
    underline: bool,
    strikeout: bool,
}

/// 把一行 cell 编码为 ANSI（显示宽度恰为 `cols`）。
///
/// 只在可见样式变化时输出最少的 SGR 参数；行尾同样式空白改写为 ECH。
pub fn encode_row(
    row: &Row<Cell>,
    colors: &Colors,
    palette: &dyn Palette,
    cols: usize,
    options: EncodeOptions,
    out: &mut String,
) {
    let mut current: Option<VisibleStyle> = None;
    // 相邻 cell 原始属性相同时最终样式必然相同，跳过调色板解析。
    let mut last_raw: Option<(Color, Color, Flags)> = None;
    let mut used = 0;
    let mut blank_run: Option<(usize, usize)> = None;
    for cell in row {
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        let raw = (cell.fg, cell.bg, cell.flags);
        if last_raw != Some(raw) {
            last_raw = Some(raw);
            let (fg, bg) = palette.cell_colors(cell, colors);
            let style = VisibleStyle {
                fg,
                bg,
                underline: cell.flags.intersects(Flags::ALL_UNDERLINES),
                strikeout: cell.flags.contains(Flags::STRIKEOUT),
            };
            if current != Some(style) {
                push_style(out, current, style);
                current = Some(style);
                blank_run = None;
            }
        }
        let zerowidth = cell.zerowidth().unwrap_or_default();
        let hidden = cell.flags.contains(Flags::HIDDEN) || cell.c.is_control();
        let blank = (cell.c == ' ' || hidden)
            && zerowidth.is_empty()
            && current.is_some_and(|style| !style.underline && !style.strikeout);
        if blank {
            let start = blank_run.map_or(out.len(), |(start, _)| start);
            let columns = blank_run.map_or(0, |(_, columns)| columns);
            blank_run = Some((start, columns + 1));
            out.push(' ');
        } else {
            blank_run = None;
            out.push(if hidden { ' ' } else { cell.c });
            for mark in zerowidth {
                out.push(*mark);
            }
        }
        used += UnicodeWidthChar::width(cell.c).unwrap_or(1).max(1);
    }
    // 行尾空白用 ECH 按当前背景擦除；光标不移动也不会触发自动换行。
    if options.erase_chars
        && let Some((start, columns)) = blank_run
        && columns >= MIN_ERASE_COLUMNS
    {
        out.truncate(start);
        let _ = write!(out, "\x1b[{columns}X");
    }
    out.push_str("\x1b[0m");
    if used < cols {
        out.extend(std::iter::repeat_n(' ', cols - used));
    }
}

/// 写入从上一个样式切换到下一个样式所需的最少 SGR 参数。
fn push_style(out: &mut String, previous: Option<VisibleStyle>, style: VisibleStyle) {
    out.push_str("\x1b[");
    let mut separator = false;
    let mut param = |out: &mut String, args: std::fmt::Arguments<'_>| {
        if separator {
            out.push(';');
        }
        separator = true;
        let _ = out.write_fmt(args);
    };
    // 行首没有已知样式：先 reset，再完整写入。
    let reset = previous.is_none();
    if reset {
        param(out, format_args!("0"));
    }
    let Rgb(r, g, b) = style.fg;
    if reset || previous.is_some_and(|previous| previous.fg != style.fg) {
        param(out, format_args!("38;2;{r};{g};{b}"));
    }
    let Rgb(r, g, b) = style.bg;
    if reset || previous.is_some_and(|previous| previous.bg != style.bg) {
        param(out, format_args!("48;2;{r};{g};{b}"));
    }
    let (underline, strikeout) = previous
        .map(|previous| (previous.underline, previous.strikeout))
        .unwrap_or_default();
    if style.underline != underline {
        param(
            out,
            format_args!("{}", if style.underline { 4 } else { 24 }),
        );
    }
    if style.strikeout != strikeout {
        param(
            out,
            format_args!("{}", if style.strikeout { 9 } else { 29 }),
        );
    }
    out.push('m');
}

/// 一行格子内容的哈希（字符、颜色、属性、组合字符）。
///
/// 先把格子写进复用缓冲区，再对整行做一次 xxh3；逐格调用哈希器的固定开销在猛刷时不可忽略。
fn row_hash(row: &Row<Cell>, salt: u64, buffer: &mut Vec<u8>) -> u64 {
    buffer.clear();
    for cell in row {
        let mut bytes = [0_u8; 16];
        bytes[..4].copy_from_slice(&u32::from(cell.c).to_le_bytes());
        bytes[4..6].copy_from_slice(&cell.flags.bits().to_le_bytes());
        encode_color(cell.fg, &mut bytes[6..11]);
        encode_color(cell.bg, &mut bytes[11..16]);
        buffer.extend_from_slice(&bytes);
        if let Some(marks) = cell.zerowidth() {
            for mark in marks {
                buffer.extend_from_slice(&u32::from(*mark).to_le_bytes());
            }
        }
    }
    xxhash_rust::xxh3::xxh3_64_with_seed(buffer, salt)
}

fn encode_color(color: Color, out: &mut [u8]) {
    match color {
        Color::Named(named) => {
            out[0] = 0;
            out[1..3].copy_from_slice(&(named as u16).to_le_bytes());
        }
        Color::Spec(rgb) => {
            out[0] = 1;
            out[1] = rgb.r;
            out[2] = rgb.g;
            out[3] = rgb.b;
        }
        Color::Indexed(index) => {
            out[0] = 2;
            out[1] = index;
        }
    }
}

/// 把子终端 viewport 画进帧；`underline` 为 `(行, 起始列, 结束列)` 的 hover 下划线。
///
/// 行零拷贝放入帧（共享 `Arc<str>`）。
pub fn draw(
    lines: &mut [FrameLine],
    rect: Rect,
    term: &TermFrame,
    underline: Option<(usize, usize, usize)>,
) {
    for (offset, row) in term.rows.iter().take(usize::from(rect.height)).enumerate() {
        let Some(line) = lines.get_mut(usize::from(rect.y) + offset) else {
            break;
        };
        match underline {
            Some((target, start, end)) if target == offset => line.push_raw_with_width(
                rect.x,
                term.cols,
                crate::text::underline_ansi_columns(row, start, end),
            ),
            _ => line.push_raw_with_width(rect.x, term.cols, row.clone()),
        }
    }
}

/// 把子终端光标映射到屏幕坐标（夹在矩形内）。
pub fn cursor_position(rect: Rect, term: &TermFrame) -> Option<(u16, u16)> {
    let (col, row) = term.cursor?.position;
    Some((
        rect.x.saturating_add(
            u16::try_from(col)
                .unwrap_or(u16::MAX)
                .min(rect.width.saturating_sub(1)),
        ),
        rect.y.saturating_add(
            u16::try_from(row)
                .unwrap_or(u16::MAX)
                .min(rect.height.saturating_sub(1)),
        ),
    ))
}

#[cfg(test)]
#[path = "term_test.rs"]
mod tests;
