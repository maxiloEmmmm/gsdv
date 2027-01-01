//! 帧模型：每行 = 无样式底图 + 按顺序叠加的 ANSI overlay。
//!
//! 性能要点：
//! - 行比较是 `memcmp`，与变化字节数成正比，与屏幕大小无关；
//! - overlay 插入时缓存显示宽度，差量阶段不再解析 ANSI；
//! - overlay 文本可用 `Arc<str>` 共享，嵌入终端编码好的行零拷贝放进帧；
//! - [`Frame::reset`] 复用上一帧的全部内存。

use crate::geom::Rect;
use crate::style::Style;
use crate::text::{
    ansi_display_width, ansi_plain_columns, ansi_slice_columns, clip_text_to, display_width,
    pad_to_width,
};
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use unicode_width::UnicodeWidthChar;

/// 宽字符占据的第二格；输出底图时跳过。
pub(crate) const WIDE_FILL: char = '\0';

/// overlay 文本：自有字符串或共享字符串。
#[derive(Debug, Clone)]
pub enum OverlayText {
    /// 本帧格式化出来的字符串。
    Owned(String),
    /// 跨帧共享、零拷贝的字符串（例如嵌入终端的编码行）。
    Shared(Arc<str>),
}

impl Deref for OverlayText {
    type Target = str;

    fn deref(&self) -> &str {
        match self {
            OverlayText::Owned(text) => text,
            OverlayText::Shared(text) => text,
        }
    }
}

impl PartialEq for OverlayText {
    fn eq(&self, other: &Self) -> bool {
        if let (OverlayText::Shared(left), OverlayText::Shared(right)) = (self, other)
            && Arc::ptr_eq(left, right)
        {
            return true;
        }
        **self == **other
    }
}

impl Eq for OverlayText {}

impl From<String> for OverlayText {
    fn from(text: String) -> Self {
        OverlayText::Owned(text)
    }
}

impl From<Arc<str>> for OverlayText {
    fn from(text: Arc<str>) -> Self {
        OverlayText::Shared(text)
    }
}

impl From<&str> for OverlayText {
    fn from(text: &str) -> Self {
        OverlayText::Owned(text.to_string())
    }
}

/// 一段从指定列开始绘制的 ANSI 文本。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overlay {
    /// 起始列。
    pub x: u16,
    /// 显示宽度（插入时计算并缓存）。
    pub width: u16,
    /// ANSI 文本，应以 reset 结尾以免样式泄漏到后续输出。
    pub text: OverlayText,
}

impl Overlay {
    /// 覆盖的列区间 `[start, end)`。
    pub fn span(&self) -> (u16, u16) {
        (self.x, self.x.saturating_add(self.width))
    }
}

/// 一行内容。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Line {
    /// 无样式底图，每个元素是一列；宽字符的第二列是内部占位符。
    pub(crate) base: Vec<char>,
    /// 按绘制顺序排列的 overlay，后画的在上层。
    pub overlays: Vec<Overlay>,
}

impl Line {
    /// 清空内容但保留内存。
    pub fn clear(&mut self) {
        self.base.clear();
        self.overlays.clear();
    }

    /// 底图是否为空。
    pub fn base_is_empty(&self) -> bool {
        self.base.is_empty()
    }

    /// 底图转成可打印字符串（跳过宽字符占位）。
    pub fn base_text(&self) -> String {
        self.base.iter().filter(|ch| **ch != WIDE_FILL).collect()
    }

    /// 在底图 `x` 处写入最多 `width` 列文本，宽字符不切半。
    pub fn set_base_text(&mut self, x: u16, text: &str, width: u16) {
        let start = usize::from(x);
        let end = start + usize::from(width);
        if self.base.len() < end {
            self.base.resize(end, ' ');
        }
        // 覆盖起点若落在宽字符的第二格，先把被切开的宽字符清成空格。
        if start > 0 && self.base.get(start) == Some(&WIDE_FILL) {
            self.base[start - 1] = ' ';
        }
        let mut cursor = start;
        for ch in clip_text_to(text, usize::from(width)).chars() {
            let ch_width = UnicodeWidthChar::width(ch).unwrap_or(0).max(1);
            if cursor + ch_width > end {
                break;
            }
            self.base[cursor] = ch;
            if ch_width == 2 {
                self.base[cursor + 1] = WIDE_FILL;
            }
            cursor += ch_width;
        }
        // 结尾若切开了旧宽字符，把孤立的占位符清成空格。
        if self.base.get(cursor) == Some(&WIDE_FILL) && cursor == end {
            self.base[cursor] = ' ';
        }
    }

    /// 追加 overlay，自动计算显示宽度。
    pub fn push_raw(&mut self, x: u16, text: impl Into<OverlayText>) {
        let text = text.into();
        let width = u16::try_from(ansi_display_width(&text)).unwrap_or(u16::MAX);
        self.overlays.push(Overlay { x, width, text });
    }

    /// 追加已知显示宽度的 overlay（不解析 ANSI，最快）。
    pub fn push_raw_with_width(&mut self, x: u16, width: u16, text: impl Into<OverlayText>) {
        self.overlays.push(Overlay {
            x,
            width,
            text: text.into(),
        });
    }

    /// 把本行的列区间 `[start, start + width)` 画到 `dest` 的 `dest_x` 处：底图与 overlay 都按列裁剪，
    /// 被边界切开的宽字符换成空格，overlay 保持原有的叠放顺序。
    ///
    /// 适用场景：横向滚动的离屏画布贴到屏幕。示例：画布第 40..120 列 -> 屏幕第 10..90 列。
    pub fn blit_columns(&self, start: u16, width: u16, dest: &mut Line, dest_x: u16) {
        let end = start.saturating_add(width);
        let (lo, hi) = (usize::from(start), usize::from(end).min(self.base.len()));
        if lo < hi {
            let mut text = String::with_capacity(hi - lo);
            for (column, ch) in self.base[lo..hi].iter().enumerate() {
                let at = lo + column;
                let cut_left = *ch == WIDE_FILL;
                let cut_right = at + 1 == hi
                    && self.base.get(at + 1) == Some(&WIDE_FILL)
                    && hi < self.base.len();
                if cut_left || cut_right {
                    text.push(' ');
                } else {
                    text.push(*ch);
                }
            }
            dest.set_base_text(dest_x, &text, (hi - lo) as u16);
        }
        for overlay in &self.overlays {
            let (from, to) = overlay.span();
            let (lo, hi) = (from.max(start), to.min(end));
            if lo >= hi {
                continue;
            }
            let x = dest_x + (lo - start);
            let text = if lo == from && hi == to {
                overlay.text.clone()
            } else {
                OverlayText::Owned(ansi_slice_columns(
                    &overlay.text,
                    usize::from(lo - from),
                    usize::from(hi - lo),
                ))
            };
            dest.overlays.push(Overlay {
                x,
                width: hi - lo,
                text,
            });
        }
    }

    /// The text one sees in `width` columns from `start`, without its styles; a wide character cut
    /// by either end is a space. Example: "│ 复制 ok" from column 2, 4 wide -> "复制".
    pub fn plain_columns(&self, start: u16, width: u16) -> String {
        let mut part = Line::default();
        self.blit_columns(start, width, &mut part, 0);
        let mut seen = Line::default();
        seen.set_base_text(0, &part.base_text(), width);
        for overlay in &part.overlays {
            // One char per column there: behind a wide one stands a blank for its second.
            let columns = ansi_plain_columns(&overlay.text);
            let mut columns = columns.chars();
            let mut text = String::new();
            while let Some(ch) = columns.next() {
                text.push(ch);
                for _ in 1..UnicodeWidthChar::width(ch).unwrap_or(1) {
                    columns.next();
                }
            }
            let text = pad_to_width(&text, overlay.width);
            seen.set_base_text(overlay.x, &text, overlay.width);
        }
        seen.base_text()
    }

    /// 追加带样式的文本 overlay。
    pub fn push_styled(&mut self, x: u16, text: &str, style: Style) {
        let width = u16::try_from(display_width(text)).unwrap_or(u16::MAX);
        let mut out = String::with_capacity(text.len() + 40);
        style.paint_into(text, &mut out);
        self.overlays.push(Overlay {
            x,
            width,
            text: OverlayText::Owned(out),
        });
    }
}

/// 一整帧。
#[derive(Debug, Clone, Default)]
pub struct Frame {
    width: u16,
    lines: Vec<Line>,
}

impl Frame {
    /// 创建指定尺寸的空帧。
    pub fn new(size: (u16, u16)) -> Self {
        let mut frame = Frame::default();
        frame.reset(size);
        frame
    }

    /// 清空并调整尺寸，复用全部已分配内存。
    pub fn reset(&mut self, (width, height): (u16, u16)) {
        self.width = width;
        self.lines.resize_with(usize::from(height), Line::default);
        for line in &mut self.lines {
            line.clear();
        }
    }

    /// 帧尺寸 `(宽, 高)`。
    pub fn size(&self) -> (u16, u16) {
        (self.width, self.lines.len() as u16)
    }

    /// 所有行。
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    pub(crate) fn lines_vec_mut(&mut self) -> &mut Vec<Line> {
        &mut self.lines
    }

    /// 在底图写入文本。
    pub fn base_text(&mut self, x: u16, y: u16, text: &str, width: u16) {
        set_base_text(&mut self.lines, y, x, text, width);
    }

    /// 写入带样式的文本 overlay。
    pub fn text(&mut self, x: u16, y: u16, text: &str, style: Style) {
        styled_text(&mut self.lines, y, x, text, style);
    }

    /// 写入原始 ANSI overlay。
    pub fn raw(&mut self, x: u16, y: u16, text: impl Into<OverlayText>) {
        if let Some(line) = self.lines.get_mut(usize::from(y)) {
            line.push_raw(x, text);
        }
    }

    /// 写入已知宽度的原始 ANSI overlay。
    pub fn raw_with_width(&mut self, x: u16, y: u16, width: u16, text: impl Into<OverlayText>) {
        if let Some(line) = self.lines.get_mut(usize::from(y)) {
            line.push_raw_with_width(x, width, text);
        }
    }

    /// 用样式填充矩形。
    pub fn fill(&mut self, rect: Rect, style: Style) {
        fill(&mut self.lines, rect, style);
    }

    /// 绘制带标题的方框，内部用样式填充。
    pub fn draw_box(&mut self, rect: Rect, title: &str, style: Style) {
        draw_box(&mut self.lines, rect, title, style);
    }
}

impl Deref for Frame {
    type Target = [Line];

    fn deref(&self) -> &[Line] {
        &self.lines
    }
}

impl DerefMut for Frame {
    fn deref_mut(&mut self) -> &mut [Line] {
        &mut self.lines
    }
}

/// 在第 `y` 行底图的 `x` 处写入最多 `width` 列文本。
pub fn set_base_text(lines: &mut [Line], y: u16, x: u16, text: &str, width: u16) {
    if let Some(line) = lines.get_mut(usize::from(y)) {
        line.set_base_text(x, text, width);
    }
}

/// 在底图写入单个字符（例如分隔线）。
pub fn put_char(lines: &mut [Line], y: u16, x: u16, value: char) {
    let mut buffer = [0_u8; 4];
    set_base_text(lines, y, x, value.encode_utf8(&mut buffer), 1);
}

/// 追加带样式的文本 overlay。
pub fn styled_text(lines: &mut [Line], y: u16, x: u16, text: &str, style: Style) {
    if let Some(line) = lines.get_mut(usize::from(y)) {
        line.push_styled(x, text, style);
    }
}

/// 用样式填充矩形（每行一个空格 overlay）。
pub fn fill(lines: &mut [Line], rect: Rect, style: Style) {
    if rect.is_empty() {
        return;
    }
    let blank = style.paint(&" ".repeat(usize::from(rect.width)));
    let blank: Arc<str> = Arc::from(blank);
    for y in rect.y..rect.bottom() {
        if let Some(line) = lines.get_mut(usize::from(y)) {
            line.push_raw_with_width(rect.x, rect.width, blank.clone());
        }
    }
}

/// 绘制带标题的方框：顶边 `┌ title───┐`，内部填充，底边 `└───┘`。
pub fn draw_box(lines: &mut [Line], rect: Rect, title: &str, style: Style) {
    let width = rect.width;
    if width < 2 || rect.height == 0 {
        return;
    }
    let title = clip_text_to(title, usize::from(width.saturating_sub(4)));
    let top_fill = width
        .saturating_sub(3)
        .saturating_sub(display_width(title) as u16);
    styled_text(
        lines,
        rect.y,
        rect.x,
        &format!("┌ {title}{}┐", "─".repeat(usize::from(top_fill))),
        style,
    );
    if rect.height >= 2 {
        let middle: Arc<str> =
            Arc::from(style.paint(&format!("│{}│", " ".repeat(usize::from(width - 2)))));
        for row in 1..rect.height - 1 {
            if let Some(line) = lines.get_mut(usize::from(rect.y + row)) {
                line.push_raw_with_width(rect.x, width, middle.clone());
            }
        }
        styled_text(
            lines,
            rect.y + rect.height - 1,
            rect.x,
            &format!("└{}┘", "─".repeat(usize::from(width - 2))),
            style,
        );
    }
}
