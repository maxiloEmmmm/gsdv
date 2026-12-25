//! Markdown 解析的唯一入口：pulldown-cmark（[`crate::options`] 的选项）加 gsdv 的公式规则。
//!
//! 所有消费者（GUI 预览、TUI 排版、Live Panel 测量、围栏块收集、图片路径、chart 检查）都从这里取事件，
//! 不直接构造 `Parser`，保证同一段文字在各处解析一致。
//!
//! 公式规则：pulldown-cmark 的 `$` 规则（行内公式首尾紧贴非空白、不能为空；`$$…$$` 为块公式），
//! 外加一条收紧：**闭合 `$` 后面紧跟 ASCII 字母或数字时，这对 `$` 不算行内公式**。
//! 这样 shell 变量（`@$HOME/a.md` 换行 `@$HOME/b.md`、`export A=$HOME/x; B=$PATH`）不会被吞成公式；
//! `设 $x^2+1$ 的值`、`面积是 $\pi r^2$。` 仍是公式；`costs $5 and $10` 本来就不是公式；
//! 行内代码里的 `$` 不受影响。代价：`$a$b` 这类闭合 `$` 紧贴字母的写法也按文字显示。
//!
//! 被退回的片段按原文显示：取源码里这对 `$` 覆盖的字节（不用公式内容重新拼），片段内的换行变成
//! 软换行（续行去掉行首缩进）。片段内的其他 Markdown 语法（强调、链接等）已经被公式吞掉，按字面显示；
//! 片段里的 `$` 不会再开启新的公式；跨行片段在引用块里会带出续行的 `>`。

use crate::options::parse_options;
use pulldown_cmark::{CowStr, Event, Parser, TextMergeStream};
use std::ops::Range;

/// 解析 Markdown，返回事件及其在源码中的字节范围（已应用公式规则）。
///
/// 适用场景：需要源码位置的消费者（如 chart 检查报行号）。
/// 示例：`"设 $x$ 的值"` -> `[Start(Paragraph), Text("设 "), InlineMath("x") @ 4..7, Text(" 的值"), …]`。
pub fn events_with_offsets(markdown: &str) -> Vec<(Event<'_>, Range<usize>)> {
    let mut out = Vec::new();
    for (event, range) in Parser::new_ext(markdown, parse_options()).into_offset_iter() {
        match event {
            Event::InlineMath(_) if closes_before_word(markdown, &range) => {
                push_source_text(markdown, range, &mut out);
            }
            event => out.push((event, range)),
        }
    }
    out
}

/// 解析 Markdown，返回事件（已应用公式规则）。
///
/// 适用场景：只关心事件的消费者（渲染、测量、收集围栏块）。
/// 示例：`"@$HOME/a.md\n@$HOME/b.md"` -> 段落文字 `@`、`$HOME/a.md`、软换行、`@$HOME/b.md`，没有公式。
pub fn events(markdown: &str) -> Vec<Event<'_>> {
    let events = events_with_offsets(markdown);
    // 解析器在可能的分隔符处切开文字；合回一段，跨过 `_` 的文件名才认得出来。
    TextMergeStream::new(events.into_iter().map(|(event, _)| event)).collect()
}

/// 行内公式的闭合 `$`（范围末字节）后面紧跟 ASCII 字母或数字。
///
/// 示例：源码 `$a$b`、范围 `0..3` -> `true`；`$x$ 的` -> `false`。
fn closes_before_word(markdown: &str, range: &Range<usize>) -> bool {
    markdown
        .as_bytes()
        .get(range.end)
        .is_some_and(u8::is_ascii_alphanumeric)
}

/// 把退回的公式片段按源码原文追加为文字：每个换行变成软换行，续行去掉行首空白，非末行去掉行尾空白与 `\r`。
///
/// 示例：`"$HOME/a.md\n@$"` -> `Text("$HOME/a.md")`、`SoftBreak`、`Text("@$")`。
fn push_source_text<'a>(
    markdown: &'a str,
    range: Range<usize>,
    out: &mut Vec<(Event<'a>, Range<usize>)>,
) {
    let base = markdown.as_ptr() as usize;
    let mut lines = markdown[range].split('\n').peekable();
    let mut first = true;
    while let Some(line) = lines.next() {
        let last = lines.peek().is_none();
        let mut text = if first { line } else { line.trim_start() };
        if !last {
            text = text.trim_end();
        }
        // 片段都是源码的子串：字节位置由指针差得出。
        let start = text.as_ptr() as usize - base;
        if !text.is_empty() {
            out.push((
                Event::Text(CowStr::Borrowed(text)),
                start..start + text.len(),
            ));
        }
        if !last {
            let newline = line.as_ptr() as usize - base + line.len();
            out.push((Event::SoftBreak, newline..newline + 1));
        }
        first = false;
    }
}
