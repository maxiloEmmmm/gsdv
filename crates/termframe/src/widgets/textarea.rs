//! 多行文本编辑：插入、删除、按显示列上下移动、Home/End、滚动跟随光标、宽字符。

use crate::frame::{Line, styled_text};
use crate::geom::Rect;
use crate::style::Style;
use crate::text::{clip_text_to, display_width};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use unicode_width::UnicodeWidthChar;

/// 按键处理结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEvent {
    /// 内容变化。
    Edited,
    /// 只移动了光标。
    Moved,
    /// 用户按 Esc 退出编辑。
    Escape,
    /// 未处理的按键。
    Ignored,
}

/// 多行文本编辑器状态。`cursor` 是 UTF-8 字节下标。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextArea {
    /// 文本。
    pub text: String,
    /// 光标字节下标。
    pub cursor: usize,
    /// 第一行可见行。
    pub scroll: usize,
    /// 横向滚动的显示列。
    pub horizontal_scroll: usize,
    /// 上下移动时保持的首选显示列。
    pub preferred_column: Option<usize>,
    /// 下次绘制时让视口跟随光标。
    pub follow_cursor: bool,
}

impl TextArea {
    /// 以文本创建，光标在开头。
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    fn previous_boundary(&self) -> usize {
        self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index)
    }

    fn next_boundary(&self) -> usize {
        self.text[self.cursor..]
            .char_indices()
            .nth(1)
            .map_or(self.text.len(), |(index, _)| self.cursor + index)
    }

    fn line_start(&self) -> usize {
        self.text[..self.cursor]
            .rfind('\n')
            .map_or(0, |index| index + 1)
    }

    /// 在光标处插入文本（粘贴）。
    pub fn insert_str(&mut self, text: &str) {
        self.text.insert_str(self.cursor, text);
        self.cursor += text.len();
        self.preferred_column = None;
        self.follow_cursor = true;
    }

    /// 处理编辑按键。
    pub fn handle_key(&mut self, key: &KeyEvent) -> TextEvent {
        let event = match key.code {
            KeyCode::Char(ch)
                if !key.modifiers.intersects(
                    KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER,
                ) =>
            {
                self.text.insert(self.cursor, ch);
                self.cursor += ch.len_utf8();
                TextEvent::Edited
            }
            KeyCode::Enter => {
                self.text.insert(self.cursor, '\n');
                self.cursor += 1;
                TextEvent::Edited
            }
            KeyCode::Backspace => {
                if self.cursor == 0 {
                    return TextEvent::Moved;
                }
                let previous = self.previous_boundary();
                self.text.replace_range(previous..self.cursor, "");
                self.cursor = previous;
                TextEvent::Edited
            }
            KeyCode::Delete => {
                if self.cursor >= self.text.len() {
                    return TextEvent::Moved;
                }
                let next = self.next_boundary();
                self.text.replace_range(self.cursor..next, "");
                TextEvent::Edited
            }
            KeyCode::Left => {
                self.cursor = self.previous_boundary();
                TextEvent::Moved
            }
            KeyCode::Right => {
                self.cursor = self.next_boundary();
                TextEvent::Moved
            }
            KeyCode::Up | KeyCode::Down => {
                self.move_vertically(key.code == KeyCode::Down);
                self.follow_cursor = true;
                return TextEvent::Moved;
            }
            KeyCode::Home => {
                self.cursor = self.line_start();
                TextEvent::Moved
            }
            KeyCode::End => {
                self.cursor = self.text[self.cursor..]
                    .find('\n')
                    .map_or(self.text.len(), |index| self.cursor + index);
                TextEvent::Moved
            }
            KeyCode::Esc => return TextEvent::Escape,
            _ => return TextEvent::Ignored,
        };
        self.preferred_column = None;
        self.follow_cursor = true;
        event
    }

    /// 上下移动一行，尽量保持首选显示列。
    pub fn move_vertically(&mut self, down: bool) {
        let current_start = self.line_start();
        let current_column = display_width(&self.text[current_start..self.cursor]);
        let preferred = *self.preferred_column.get_or_insert(current_column);
        let target = if down {
            let current_end = self.text[self.cursor..]
                .find('\n')
                .map_or(self.text.len(), |index| self.cursor + index);
            if current_end == self.text.len() {
                return;
            }
            let start = current_end + 1;
            let end = self.text[start..]
                .find('\n')
                .map_or(self.text.len(), |index| start + index);
            start + byte_index_at_column(&self.text[start..end], preferred)
        } else {
            if current_start == 0 {
                return;
            }
            let end = current_start - 1;
            let start = self.text[..end].rfind('\n').map_or(0, |index| index + 1);
            start + byte_index_at_column(&self.text[start..end], preferred)
        };
        self.cursor = target;
    }

    /// 光标所在 (行, 显示列)。
    pub fn cursor_line_column(&self) -> (usize, usize) {
        let line = self.text[..self.cursor]
            .bytes()
            .filter(|byte| *byte == b'\n')
            .count();
        (
            line,
            display_width(&self.text[self.line_start()..self.cursor]),
        )
    }

    /// 绘制到矩形；光标格反色显示。返回光标在屏幕上的位置（若可见）。
    pub fn draw(
        &mut self,
        lines: &mut [Line],
        rect: Rect,
        text: Style,
        cursor: Style,
    ) -> Option<(u16, u16)> {
        let line_count = self.text.split('\n').count();
        let (cursor_line, cursor_column) = self.cursor_line_column();
        let height = usize::from(rect.height);
        self.scroll = self.scroll.min(line_count.saturating_sub(height));
        if self.follow_cursor {
            if cursor_line < self.scroll {
                self.scroll = cursor_line;
            } else if cursor_line >= self.scroll + height {
                self.scroll = cursor_line.saturating_sub(height.saturating_sub(1));
            }
            let width = usize::from(rect.width.max(1));
            if cursor_column < self.horizontal_scroll {
                self.horizontal_scroll = cursor_column;
            } else if cursor_column >= self.horizontal_scroll + width {
                self.horizontal_scroll = cursor_column.saturating_sub(width - 1);
            }
            self.follow_cursor = false;
        }
        for (screen, line) in self
            .text
            .split('\n')
            .skip(self.scroll)
            .take(height)
            .enumerate()
        {
            styled_text(
                lines,
                rect.y + screen as u16,
                rect.x,
                clip_text_to(
                    text_from_column(line, self.horizontal_scroll),
                    usize::from(rect.width),
                ),
                text,
            );
        }
        let column = cursor_column.saturating_sub(self.horizontal_scroll) as u16;
        let y = rect.y + cursor_line.saturating_sub(self.scroll) as u16;
        if cursor_line < self.scroll || y >= rect.bottom() || column >= rect.width {
            return None;
        }
        let mut buffer = [0_u8; 4];
        let under = self.text[self.cursor..]
            .chars()
            .next()
            .filter(|ch| *ch != '\n')
            .map_or(" ", |ch| ch.encode_utf8(&mut buffer));
        styled_text(lines, y, rect.x + column, under, cursor);
        Some((rect.x + column, y))
    }
}

/// 单行文本输入（基于 [`TextArea`]，不接受换行）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextInput {
    inner: TextArea,
}

impl TextInput {
    /// 以文本创建，光标在末尾。
    pub fn new(text: impl Into<String>) -> Self {
        let mut inner = TextArea::new(text.into().replace('\n', " "));
        inner.cursor = inner.text.len();
        Self { inner }
    }

    /// 当前文本。
    pub fn value(&self) -> &str {
        &self.inner.text
    }

    /// 处理按键（Enter 视为未处理，交给外层提交）。
    pub fn handle_key(&mut self, key: &KeyEvent) -> TextEvent {
        if matches!(key.code, KeyCode::Enter | KeyCode::Up | KeyCode::Down) {
            return TextEvent::Ignored;
        }
        self.inner.handle_key(key)
    }

    /// 粘贴（换行替换为空格）。
    pub fn paste(&mut self, text: &str) {
        self.inner.insert_str(&text.replace(['\r', '\n'], " "));
    }

    /// 绘制单行；返回光标屏幕位置。
    pub fn draw(
        &mut self,
        lines: &mut [Line],
        x: u16,
        y: u16,
        width: u16,
        text: Style,
        cursor: Style,
    ) -> Option<(u16, u16)> {
        self.inner
            .draw(lines, Rect::new(x, y, width, 1), text, cursor)
    }
}

/// 一行里显示列 `target` 对应的字节下标。
pub fn byte_index_at_column(line: &str, target: usize) -> usize {
    let mut column = 0_usize;
    for (index, ch) in line.char_indices() {
        let width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if target < column + width.max(1) {
            return index;
        }
        column += width;
    }
    line.len()
}

/// 从显示列 `target` 开始的子串（宽字符不切半）。
fn text_from_column(text: &str, target: usize) -> &str {
    let mut column = 0_usize;
    for (index, ch) in text.char_indices() {
        if column >= target {
            return &text[index..];
        }
        // 与零宽字符计 1 列的编辑器坐标保持一致。
        column += UnicodeWidthChar::width(ch).unwrap_or(0).max(1);
    }
    ""
}
