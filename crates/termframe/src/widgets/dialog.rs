//! 模态对话框：表单（文本/单选字段）与确认框。
//!
//! 对话框只管输入与绘制；提交时把控制权还给应用（校验、执行动作由应用决定）。

use crate::frame::{Line, draw_box, styled_text};
use crate::geom::Rect;
use crate::style::{Rgb, Style};
use crate::text::{clip_text_to, display_width};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// 对话框默认配色（浅字深底）。
pub const DIALOG_STYLE: Style = Style {
    fg: Some(Rgb(230, 237, 243)),
    bg: Some(Rgb(24, 33, 43)),
    attrs: 0,
};

/// 表单字段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormField {
    /// 文本输入。
    Text {
        /// 标签。
        label: String,
        /// 当前值。
        value: String,
    },
    /// 在固定选项中循环选择。
    Choice {
        /// 标签。
        label: String,
        /// 选项。
        options: Vec<String>,
        /// 选中下标。
        selected: usize,
    },
    /// 分区标题：只显示，不能选中。
    Section {
        /// 标题。
        label: String,
    },
}

/// 标签补到 18 列，值对齐；更长的照原样。示例：`"模型"` -> `"模型"` 加 14 个空格。
fn pad_label(label: &str) -> String {
    let padding = 18_usize.saturating_sub(display_width(label));
    format!("{label}{:padding$}", "")
}

/// 对话框交互结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogEvent {
    /// 继续显示。
    None,
    /// 用户提交/确认。
    Submit,
    /// 用户点了表单的第二个提交按钮（[`Form::second_submit`]）。
    SecondSubmit,
    /// 用户取消。
    Cancel,
}

/// 表单对话框；`S` 是应用定义的提交目标。
#[derive(Debug, Clone, PartialEq)]
pub struct Form<S> {
    /// 标题。
    pub title: String,
    /// 字段。
    pub fields: Vec<FormField>,
    /// 当前字段。
    pub active: usize,
    /// 提交目标。
    pub submit: S,
    /// 第二个提交按钮的文字，画在提交与取消之间，例如 `"[批量提交]"`；None 时没有。
    pub second_submit: Option<String>,
    /// 校验错误（由应用设置）。
    pub error: Option<String>,
}

impl<S> Form<S> {
    /// 屏幕居中的位置。
    pub fn rect(&self, (width, height): (u16, u16)) -> Rect {
        let dialog_height = u16::try_from(self.fields.len())
            .unwrap_or(1)
            .saturating_add(6);
        let dialog_width = 72_u16.min(width.saturating_sub(4)).max(36);
        Rect::new(
            width.saturating_sub(dialog_width) / 2,
            height.saturating_sub(dialog_height) / 2,
            dialog_width,
            dialog_height,
        )
    }

    /// 第二个提交按钮占的列数（含右边两格间隔），没有时为 0；取消和提示右移这么多。
    /// 示例：`"[批量提交]"` -> 12。
    fn second_width(&self) -> u16 {
        self.second_submit
            .as_deref()
            .map_or(0, |text| display_width(text) as u16 + 2)
    }

    /// 换到下一个（`forward`）或上一个能编辑的字段，跳过分区标题。
    /// 示例：[Text, Section, Text] 在 0 上按 Tab -> 2。
    fn step(&mut self, forward: bool) {
        let len = self.fields.len();
        for _ in 0..len {
            self.active = (self.active + if forward { 1 } else { len - 1 }) % len;
            if !matches!(self.fields[self.active], FormField::Section { .. }) {
                return;
            }
        }
    }

    /// 当前单选字段循环切换。
    pub fn adjust_choice(&mut self, forward: bool) {
        if let Some(FormField::Choice {
            options, selected, ..
        }) = self.fields.get_mut(self.active)
            && !options.is_empty()
        {
            *selected = if forward {
                (*selected + 1) % options.len()
            } else {
                (*selected + options.len() - 1) % options.len()
            };
        }
    }

    /// 键盘：Tab/BackTab 切换字段，方向键切换选项，字符编辑文本，Enter 提交，Esc 取消。
    pub fn handle_key(&mut self, key: &KeyEvent) -> DialogEvent {
        match key.code {
            KeyCode::Esc => return DialogEvent::Cancel,
            KeyCode::Enter => return DialogEvent::Submit,
            KeyCode::Tab => self.step(true),
            KeyCode::BackTab => self.step(false),
            KeyCode::Up | KeyCode::Left => self.adjust_choice(false),
            KeyCode::Down | KeyCode::Right => self.adjust_choice(true),
            KeyCode::Backspace => {
                if let Some(FormField::Text { value, .. }) = self.fields.get_mut(self.active) {
                    value.pop();
                }
            }
            KeyCode::Char(ch)
                if !key.modifiers.intersects(
                    KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER,
                ) =>
            {
                if let Some(FormField::Text { value, .. }) = self.fields.get_mut(self.active) {
                    value.push(ch);
                }
            }
            _ => {}
        }
        DialogEvent::None
    }

    /// 粘贴到当前文本字段。
    pub fn paste(&mut self, text: &str) {
        if let Some(FormField::Text { value, .. }) = self.fields.get_mut(self.active) {
            value.push_str(text);
        }
    }

    /// 左键点击：点字段切换并推进选项；点 `[Submit]`、第二个提交按钮或 `[Cancel]`。
    pub fn handle_click(&mut self, column: u16, row: u16, screen: (u16, u16)) -> DialogEvent {
        let rect = self.rect(screen);
        let field_start = rect.y + 2;
        let field_end = field_start + self.fields.len() as u16;
        if row >= field_start && row < field_end {
            let clicked = usize::from(row - field_start);
            if !matches!(self.fields[clicked], FormField::Section { .. }) {
                self.active = clicked;
                self.adjust_choice(true);
            }
        } else if row == rect.bottom() - 2 && column >= rect.x + 2 {
            let second = self.second_width();
            if column < rect.x + 13 {
                return DialogEvent::Submit;
            } else if second > 0 && column < rect.x + 13 + second {
                return DialogEvent::SecondSubmit;
            } else if column < rect.x + 24 + second {
                return DialogEvent::Cancel;
            }
        }
        DialogEvent::None
    }

    /// 绘制。
    pub fn draw(&self, lines: &mut [Line], screen: (u16, u16), style: Style) {
        self.draw_localized(
            lines,
            screen,
            style,
            "[Submit]",
            "[Cancel]",
            "Tab: Next  ↑↓: Choose",
        );
    }

    /// Draw the form with caller-supplied captions, e.g. "[保存]" at the submit hit area.
    pub fn draw_localized(
        &self,
        lines: &mut [Line],
        screen: (u16, u16),
        style: Style,
        submit: &str,
        cancel: &str,
        hint: &str,
    ) {
        let rect = self.rect(screen);
        draw_box(lines, rect, &self.title, style);
        let inner = usize::from(rect.width - 4);
        for (index, field) in self.fields.iter().enumerate() {
            let marker = if index == self.active { "›" } else { " " };
            let line = match field {
                FormField::Section { label } => format!("── {label} ──"),
                FormField::Text { label, value } => format!(
                    "{marker} {} {}",
                    pad_label(label),
                    clip_text_to(value, usize::from(rect.width - 25))
                ),
                FormField::Choice {
                    label,
                    options,
                    selected,
                } => format!(
                    "{marker} {} < {} >",
                    pad_label(label),
                    options.get(*selected).map(String::as_str).unwrap_or("")
                ),
            };
            styled_text(
                lines,
                rect.y + 2 + index as u16,
                rect.x + 2,
                clip_text_to(&line, inner),
                style,
            );
        }
        if let Some(error) = self.error.as_deref() {
            styled_text(
                lines,
                rect.bottom() - 3,
                rect.x + 2,
                clip_text_to(error, inner),
                style,
            );
        }
        styled_text(lines, rect.bottom() - 2, rect.x + 2, submit, style);
        let second = self.second_width();
        if let Some(text) = self.second_submit.as_deref() {
            styled_text(lines, rect.bottom() - 2, rect.x + 14, text, style);
        }
        styled_text(
            lines,
            rect.bottom() - 2,
            rect.x + 14 + second,
            cancel,
            style,
        );
        styled_text(
            lines,
            rect.bottom() - 2,
            rect.x + 25 + second,
            clip_text_to(hint, usize::from(rect.width.saturating_sub(27 + second))),
            style,
        );
    }

    /// 按标签读取文本字段的值。
    pub fn text(&self, label: &str) -> Option<&str> {
        self.fields.iter().find_map(|field| match field {
            FormField::Text { label: name, value } if name == label => Some(value.as_str()),
            _ => None,
        })
    }

    /// 按标签读取单选字段的当前选项。
    pub fn choice(&self, label: &str) -> Option<&str> {
        self.fields.iter().find_map(|field| match field {
            FormField::Choice {
                label: name,
                options,
                selected,
            } if name == label => options.get(*selected).map(String::as_str),
            _ => None,
        })
    }
}

/// 确认框；`A` 是确认后执行的动作。
#[derive(Debug, Clone, PartialEq)]
pub struct Confirm<A> {
    /// 提示文字。
    pub message: String,
    /// 确认后的动作。
    pub action: A,
}

impl<A> Confirm<A> {
    /// 构造。
    pub fn new(message: impl Into<String>, action: A) -> Self {
        Self {
            message: message.into(),
            action,
        }
    }

    /// 屏幕居中的位置：提示折成几行就高几行，例如一行 -> 高 5，三行 -> 高 7。
    pub fn rect(&self, (width, height): (u16, u16)) -> Rect {
        let dialog_width = (display_width(&self.message) + 6).clamp(32, 70) as u16;
        let rows = self.message_lines(dialog_width).len().max(1) as u16;
        Rect::new(
            width.saturating_sub(dialog_width) / 2,
            height.saturating_sub(4 + rows) / 2,
            dialog_width,
            4 + rows,
        )
    }

    /// 提示按框内宽度折行（框宽 `dialog_width`，左右各留 2 格）。
    /// 示例：70 宽框里 110 格的中文提示 -> 两行。
    fn message_lines(&self, dialog_width: u16) -> Vec<String> {
        crate::text::wrap_display_text(&self.message, dialog_width.saturating_sub(4))
    }

    /// 按钮所在行：提示最后一行的下一行，例如一行提示 -> rect.y + 3。
    fn button_row(&self, rect: Rect) -> u16 {
        rect.y + rect.height - 2
    }

    /// 键盘：Enter/y 确认，Esc/n 取消。
    pub fn handle_key(&self, key: &KeyEvent) -> DialogEvent {
        match key.code {
            KeyCode::Enter | KeyCode::Char('y') => DialogEvent::Submit,
            KeyCode::Esc | KeyCode::Char('n') => DialogEvent::Cancel,
            _ => DialogEvent::None,
        }
    }

    /// 左键点击 `[Confirm]` / `[Cancel]`。
    pub fn handle_click(&self, column: u16, row: u16, screen: (u16, u16)) -> DialogEvent {
        let rect = self.rect(screen);
        if row != self.button_row(rect) {
            return DialogEvent::None;
        }
        if column >= rect.x + 2 && column < rect.x + 13 {
            DialogEvent::Submit
        } else if column >= rect.x + 14 {
            DialogEvent::Cancel
        } else {
            DialogEvent::None
        }
    }

    /// 绘制。
    pub fn draw(&self, lines: &mut [Line], screen: (u16, u16), style: Style) {
        self.draw_localized(lines, screen, style, "Confirm", "[Confirm]", "[Cancel]");
    }

    /// Draw translated confirmation controls, e.g. "[確認]" at the original button location.
    pub fn draw_localized(
        &self,
        lines: &mut [Line],
        screen: (u16, u16),
        style: Style,
        title: &str,
        confirm: &str,
        cancel: &str,
    ) {
        let rect = self.rect(screen);
        draw_box(lines, rect, title, style);
        for (at, text) in self.message_lines(rect.width).iter().enumerate() {
            styled_text(lines, rect.y + 2 + at as u16, rect.x + 2, text, style);
        }
        let buttons = self.button_row(rect);
        styled_text(lines, buttons, rect.x + 2, confirm, style);
        styled_text(lines, buttons, rect.x + 15, cancel, style);
    }
}

/// 模态层栈：最上层接收输入并最后绘制。
#[derive(Debug, Clone)]
pub struct LayerStack<L> {
    layers: Vec<L>,
}

impl<L> Default for LayerStack<L> {
    fn default() -> Self {
        Self { layers: Vec::new() }
    }
}

impl<L> LayerStack<L> {
    /// 压入新层。
    pub fn push(&mut self, layer: L) {
        self.layers.push(layer);
    }

    /// 弹出最上层。
    pub fn pop(&mut self) -> Option<L> {
        self.layers.pop()
    }

    /// 最上层（接收输入）。
    pub fn top(&self) -> Option<&L> {
        self.layers.last()
    }

    /// 最上层（可变）。
    pub fn top_mut(&mut self) -> Option<&mut L> {
        self.layers.last_mut()
    }

    /// 是否没有任何层。
    pub fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }

    /// 自底向上遍历（绘制顺序）。
    pub fn iter(&self) -> impl Iterator<Item = &L> {
        self.layers.iter()
    }

    /// 清空。
    pub fn clear(&mut self) {
        self.layers.clear();
    }
}
