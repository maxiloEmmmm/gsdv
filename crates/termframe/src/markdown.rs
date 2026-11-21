//! Markdown 转带类型的终端行（pulldown-cmark），带解析缓存。
//!
//! 支持标题、段落、引用、代码块、有序/无序/任务列表、链接地址、行内代码、数学、分隔线，
//! 按显示宽度折行（宽字符不切半）。

use crate::frame::{Line, styled_text};
use crate::geom::Rect;
use crate::style::{Rgb, Style};
use crate::text::clip_text_to;
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use unicode_width::UnicodeWidthChar;

/// 行类型。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LineKind {
    /// 正文。
    #[default]
    Body,
    /// 标题（1-6 级）。
    Heading(u8),
    /// 引用。
    Quote,
    /// 代码。
    Code,
    /// 分隔线。
    Rule,
}

/// 一行渲染结果（显示宽度不超过折行宽度）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarkdownLine {
    /// 文本。
    pub text: String,
    /// 类型。
    pub kind: LineKind,
}

/// 配色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkdownPalette {
    /// 背景。
    pub background: Rgb,
    /// 正文。
    pub body: Rgb,
    /// 一二级标题。
    pub heading: Rgb,
    /// 三级及以下标题。
    pub subheading: Rgb,
    /// 引用、空状态。
    pub muted: Rgb,
    /// 代码。
    pub code: Rgb,
    /// 分隔线。
    pub rule: Rgb,
}

impl MarkdownPalette {
    /// 某类行的样式。
    pub fn style(&self, kind: LineKind) -> Style {
        let (fg, bold) = match kind {
            LineKind::Heading(level) if level <= 2 => (self.heading, true),
            LineKind::Heading(_) => (self.subheading, true),
            LineKind::Quote => (self.muted, false),
            LineKind::Code => (self.code, false),
            LineKind::Rule => (self.rule, false),
            LineKind::Body => (self.body, false),
        };
        Style::new()
            .fg(fg)
            .bg(self.background)
            .attr(Style::BOLD, bold)
    }
}

/// 解析 Markdown 并按 `width` 折行。
pub fn markdown_lines(markdown: &str, width: u16) -> Vec<MarkdownLine> {
    let mut options = Options::empty();
    options
        .insert(Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS);
    let mut out = Builder {
        lines: Vec::new(),
        current: String::new(),
        width,
    };
    let mut kind = LineKind::Body;
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut links: Vec<String> = Vec::new();
    let mut quote_depth = 0_usize;
    let mut in_code = false;
    for event in Parser::new_ext(markdown, options) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                out.flush(kind);
                kind = LineKind::Heading(heading_level(level));
            }
            Event::End(TagEnd::Heading(_)) => {
                out.flush(kind);
                kind = LineKind::Body;
            }
            Event::Start(Tag::Paragraph) => {
                if quote_depth > 0 && out.current.is_empty() {
                    out.current.push_str(&"│ ".repeat(quote_depth));
                    kind = LineKind::Quote;
                }
            }
            Event::End(TagEnd::Paragraph) => {
                out.flush(kind);
                kind = if in_code {
                    LineKind::Code
                } else {
                    LineKind::Body
                };
            }
            Event::Start(Tag::BlockQuote(_)) => quote_depth += 1,
            Event::End(TagEnd::BlockQuote(_)) => quote_depth = quote_depth.saturating_sub(1),
            Event::Start(Tag::CodeBlock(_)) => {
                out.flush(kind);
                in_code = true;
                kind = LineKind::Code;
            }
            Event::End(TagEnd::CodeBlock) => {
                out.flush(kind);
                in_code = false;
                kind = LineKind::Body;
            }
            Event::Start(Tag::List(start)) => lists.push(start),
            Event::End(TagEnd::List(_)) => {
                lists.pop();
                out.flush(kind);
            }
            Event::Start(Tag::Item) => {
                out.flush(kind);
                out.current
                    .push_str(&"  ".repeat(lists.len().saturating_sub(1)));
                let marker = lists
                    .last_mut()
                    .and_then(|next| {
                        let number = (*next)?;
                        *next = Some(number.saturating_add(1));
                        Some(format!("{number}. "))
                    })
                    .unwrap_or_else(|| "• ".to_string());
                out.current.push_str(&marker);
            }
            Event::End(TagEnd::Item) => out.flush(kind),
            Event::Start(Tag::Link { dest_url, .. }) => links.push(dest_url.into_string()),
            Event::End(TagEnd::Link) => {
                if let Some(url) = links.pop()
                    && !url.is_empty()
                {
                    out.current.push_str(" (");
                    out.current.push_str(&url);
                    out.current.push(')');
                }
            }
            Event::Text(text) => {
                if in_code {
                    let mut parts = text.split('\n').peekable();
                    while let Some(part) = parts.next() {
                        out.current.push_str(part);
                        if parts.peek().is_some() {
                            out.flush(kind);
                        }
                    }
                } else {
                    out.current.push_str(&text);
                }
            }
            Event::Code(text) => {
                out.current.push('`');
                out.current.push_str(&text);
                out.current.push('`');
            }
            Event::InlineMath(text) => {
                out.current.push('$');
                out.current.push_str(&text);
                out.current.push('$');
            }
            Event::DisplayMath(text) => {
                out.flush(kind);
                out.current.push_str(&text);
                out.flush(LineKind::Code);
            }
            Event::SoftBreak | Event::HardBreak => out.flush(kind),
            Event::Rule => {
                out.flush(kind);
                out.lines.push(MarkdownLine {
                    text: "─".repeat(usize::from(width)),
                    kind: LineKind::Rule,
                });
            }
            Event::TaskListMarker(checked) => {
                out.current.push_str(if checked { "[x] " } else { "[ ] " });
            }
            Event::FootnoteReference(label) => {
                out.current.push_str("[^");
                out.current.push_str(&label);
                out.current.push(']');
            }
            Event::Html(text) | Event::InlineHtml(text) => out.current.push_str(&text),
            Event::Start(_) | Event::End(_) => {}
        }
    }
    out.flush(kind);
    out.lines
}

struct Builder {
    lines: Vec<MarkdownLine>,
    current: String,
    width: u16,
}

impl Builder {
    fn flush(&mut self, kind: LineKind) {
        if self.current.is_empty() {
            return;
        }
        for text in wrap_display_text(&self.current, self.width.max(1)) {
            self.lines.push(MarkdownLine { text, kind });
        }
        self.current.clear();
    }
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// 按显示宽度折行，宽字符不切半。
pub fn wrap_display_text(text: &str, width: u16) -> Vec<String> {
    let limit = usize::from(width.max(1));
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut used = 0_usize;
    for ch in text.chars() {
        let char_width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used > 0 && used + char_width > limit {
            lines.push(std::mem::take(&mut current));
            used = 0;
        }
        current.push(ch);
        used += char_width;
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// 解析结果缓存：按（内容哈希, 宽度）保留最近若干份，避免每帧重新解析。
#[derive(Debug, Clone, Default)]
pub struct MarkdownCache {
    entries: Vec<(u64, u16, Vec<MarkdownLine>)>,
}

/// 缓存条目上限。
const CACHE_ENTRIES: usize = 8;

impl MarkdownCache {
    /// 取得（必要时解析）渲染行。
    pub fn lines(&mut self, markdown: &str, width: u16) -> &[MarkdownLine] {
        let hash = xxhash_rust::xxh3::xxh3_64(markdown.as_bytes());
        if let Some(index) = self
            .entries
            .iter()
            .position(|(entry_hash, entry_width, _)| *entry_hash == hash && *entry_width == width)
        {
            // 命中移到队首（最近使用）。
            let entry = self.entries.remove(index);
            self.entries.insert(0, entry);
        } else {
            self.entries
                .insert(0, (hash, width, markdown_lines(markdown, width)));
            self.entries.truncate(CACHE_ENTRIES);
        }
        &self.entries[0].2
    }
}

/// 在矩形里绘制 Markdown，`scroll` 会被夹在有效范围内；空内容显示 `(empty)`。
pub fn draw(
    lines: &mut [Line],
    cache: &mut MarkdownCache,
    markdown: &str,
    rect: Rect,
    scroll: &mut usize,
    palette: &MarkdownPalette,
) {
    if rect.is_empty() {
        return;
    }
    let rendered = cache.lines(markdown, rect.width.max(1));
    *scroll = (*scroll).min(rendered.len().saturating_sub(usize::from(rect.height)));
    if rendered.is_empty() {
        styled_text(
            lines,
            rect.y,
            rect.x,
            "(empty)",
            Style::new().fg(palette.muted).bg(palette.background),
        );
        return;
    }
    for (screen, line) in rendered
        .iter()
        .skip(*scroll)
        .take(usize::from(rect.height))
        .enumerate()
    {
        styled_text(
            lines,
            rect.y + screen as u16,
            rect.x,
            clip_text_to(&line.text, usize::from(rect.width)),
            palette.style(line.kind),
        );
    }
}

#[cfg(test)]
#[path = "markdown_test.rs"]
mod tests;
