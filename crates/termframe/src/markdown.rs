//! Markdown 转带类型的终端行（pulldown-cmark），带解析缓存。
//!
//! 支持标题、段落、引用、代码块、有序/无序/任务列表、链接（地址写在后面；gsdv 自己打开的只显示文字、
//! 可点，规则归 [`markdoc::refs`]）、行内代码、公式（粗体 `[公式@gui]` 占位）、
//! 只在 GUI 里绘制的块（```` ```tikz ```` / ```` ```typst ```` / ```` ```svg ````，独占一行粗体占位 `[View in the GUI]`）、分隔线，
//! 按显示宽度折行（宽字符不切半）。
//!
//! 自定义围栏块：实现 [`FencedBlockRenderer`] 可以接管指定语言的围栏代码块（例如 ```` ```chart ````），
//! 解析时为它预留若干行，绘制时只把可见部分（带裁剪偏移）交给渲染器。

use crate::frame::{Line, styled_text};
use crate::geom::Rect;
use crate::style::{Rgb, Style};
use crate::text::clip_text_to;
use markdoc::events::{fix_task_items, keep_field_line_breaks, task_marker};
use markdoc::fence::Occurrences;
use markdoc::layout;
use markdoc::math::MATH_PLACEHOLDER;
use markdoc::refs;
use pulldown_cmark::{BlockQuoteKind, CodeBlockKind, Event, HeadingLevel, Tag, TagEnd};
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
    /// 表格的表头行（表体行是 [`LineKind::Body`]，表头下的分隔线是 [`LineKind::Rule`]）。
    TableHeader,
    /// 自定义围栏块的占位行：`block` 是 [`MarkdownDocument::blocks`] 下标，`row` 是块内行号。
    Block {
        /// 块下标。
        block: u32,
        /// 块内行号。
        row: u16,
    },
}

/// 一行渲染结果（显示宽度不超过折行宽度）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarkdownLine {
    /// 文本。
    pub text: String,
    /// 类型。
    pub kind: LineKind,
    /// 报告布局（[`markdoc::layout`]）中同一屏幕行上其他位置的片段；普通文档为空。
    pub parts: Vec<LinePart>,
}

/// 布局行里的一个定位片段。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinePart {
    /// 相对文档左边的列偏移。
    pub x: u16,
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
    /// 修订里插入的文字（[`markdoc::track`]）。
    pub inserted: Rgb,
    /// 修订里删除的文字（画删除线）。
    pub deleted: Rgb,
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
            LineKind::TableHeader => (self.body, true),
            LineKind::Body | LineKind::Block { .. } => (self.body, false),
        };
        Style::new()
            .fg(fg)
            .bg(self.background)
            .attr(Style::BOLD, bold)
    }
}

/// 被自定义渲染器接管的围栏块（解析结果的一部分）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FencedBlock {
    /// 围栏 info 字符串（例如 `chart`）。
    pub info: String,
    /// 块内原文。
    pub source: String,
    /// 稳定标识：见 [`markdoc::fence::fenced_block_id`]。
    pub id: u64,
    /// 预留行数（至少 1）。
    pub height: u16,
    /// 第一行在 [`MarkdownDocument::lines`] 中的下标。
    pub first_line: usize,
    /// 相对文档左边的列偏移（分栏布局中的列位置；普通文档为 0）。
    pub x: u16,
    /// 块可用宽度（分栏布局中为列宽）。
    pub width: u16,
}

/// 自定义围栏块渲染器。
///
/// 解析阶段调用 [`measure`](Self::measure)（结果随解析缓存，必须廉价、只依赖参数与
/// [`layout_key`](Self::layout_key) 涵盖的状态）；绘制阶段只为可见部分调用 [`draw`](Self::draw)。
pub trait FencedBlockRenderer {
    /// 接管该块时返回预留行数；`None` 表示按普通代码块渲染。
    fn measure(&self, info: &str, source: &str, id: u64, width: u16) -> Option<u16>;

    /// 只在 GUI 里绘制的块（TikZ、Typst、画板）在这里的那一行字，按界面语言；文字变了 [`Self::layout_key`]
    /// 也要变。示例：中文界面 -> `[gui中查看]`。
    fn gui_only(&self) -> &str {
        markdoc::fence::GUI_ONLY
    }

    /// 影响 `measure` 结果的外部状态摘要（例如视口高度、块的显示模式），参与解析缓存键。
    fn layout_key(&self) -> u64 {
        0
    }

    /// 绘制块的可见部分：`area` 是屏幕上的可见矩形，`skip` 是块顶部被滚出可见区的行数，
    /// 即 `area.y` 对应块内第 `skip` 行。
    fn draw(&mut self, lines: &mut [Line], block: &FencedBlock, area: Rect, skip: u16);
}

/// 不接管任何围栏块的渲染器。
#[derive(Debug, Clone, Copy, Default)]
pub struct NoFencedBlocks;

impl FencedBlockRenderer for NoFencedBlocks {
    fn measure(&self, _: &str, _: &str, _: u64, _: u16) -> Option<u16> {
        None
    }

    fn draw(&mut self, _: &mut [Line], _: &FencedBlock, _: Rect, _: u16) {}
}

/// 解析结果：渲染行与自定义块。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarkdownDocument {
    /// 渲染行（自定义块用 [`LineKind::Block`] 占位）。
    pub lines: Vec<MarkdownLine>,
    /// 被接管的围栏块。
    pub blocks: Vec<FencedBlock>,
    /// 可点引用的目标，行文字里的 [`LINK_START`] 后面是下标，例如 `["docs/x.md"]`。
    pub links: Vec<String>,
}

/// 画出来的一段可点引用；折成两行时是两段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkArea {
    /// 屏幕上的位置。
    pub rect: Rect,
    /// 目标，例如 `docs/x.md`、`panel:0b8e…`。
    pub target: String,
}

/// 解析 Markdown 并按 `width` 折行。
pub fn markdown_lines(markdown: &str, width: u16) -> Vec<MarkdownLine> {
    markdown_document(markdown, width, &NoFencedBlocks).lines
}

/// 解析 Markdown 并按 `width` 折行；`renderer` 接管的围栏块预留占位行。
///
/// 含报告布局（`:::: row` / `::: col` / `::: box`，见 [`markdoc::layout`]）时按列宽分别排版，
/// 再并排合成到同一组行里（列片段见 [`MarkdownLine::parts`]）。
pub fn markdown_document(
    markdown: &str,
    width: u16,
    renderer: &dyn FencedBlockRenderer,
) -> MarkdownDocument {
    let mut blocks = Vec::new();
    let mut links = Vec::new();
    let mut occurrences = Occurrences::default();
    let lines = if layout::has_layout(markdown) {
        let nodes = layout::parse(markdown);
        columns::nodes_lines(
            &nodes,
            width,
            &mut columns::Context {
                renderer,
                occurrences: &mut occurrences,
                blocks: &mut blocks,
                links: &mut links,
            },
        )
    } else {
        flow_lines(
            markdown,
            width,
            renderer,
            &mut occurrences,
            &mut blocks,
            &mut links,
        )
    };
    MarkdownDocument {
        lines,
        blocks,
        links,
    }
}

/// 普通（无布局）Markdown 排版；块的 `first_line` 相对本次输出。
fn flow_lines(
    markdown: &str,
    width: u16,
    renderer: &dyn FencedBlockRenderer,
    occurrences: &mut Occurrences,
    blocks: &mut Vec<FencedBlock>,
    targets: &mut Vec<String>,
) -> Vec<MarkdownLine> {
    let mut out = Builder {
        lines: Vec::new(),
        current: String::new(),
        width,
        hang: 0,
    };
    // 带 info 的围栏块：先收集原文，结束时决定交给渲染器还是按代码行输出。
    let mut fenced: Option<(String, String)> = None;
    let mut kind = LineKind::Body;
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut links: Vec<String> = Vec::new();
    let mut quote_depth = 0_usize;
    let mut in_code = false;
    // 表格：单元格文本先收进 `out.current`，单元格结束时移入当前行，表格结束时按列宽排版。
    let mut table: Option<Vec<Vec<String>>> = None;
    let mut header_rows = 0_usize;
    for event in keep_field_line_breaks(fix_task_items(markdoc::parse::events(markdown))) {
        if let Some((_, source)) = &mut fenced {
            match event {
                Event::Text(text) => {
                    source.push_str(&text);
                    continue;
                }
                Event::End(TagEnd::CodeBlock) => {
                    let (info, source) = fenced.take().expect("刚刚检查过");
                    let id = occurrences.id(&info, &source);
                    out.flush(kind);
                    in_code = false;
                    kind = LineKind::Body;
                    // TikZ 图块、Typst 块、画板：终端不绘制，独占一行粗体占位（规则归 markdoc::fence）。
                    if markdoc::fence::is_gui_only(&info) {
                        out.current.push_str(&" ".repeat(out.hang));
                        push_bold(&mut out.current, renderer.gui_only());
                        out.flush(kind);
                        continue;
                    }
                    match renderer.measure(&info, &source, id, width) {
                        Some(height) => {
                            let height = height.max(1);
                            let block = u32::try_from(blocks.len()).unwrap_or(u32::MAX);
                            blocks.push(FencedBlock {
                                info,
                                source,
                                id,
                                height,
                                first_line: out.lines.len(),
                                x: 0,
                                width,
                            });
                            for row in 0..height {
                                out.lines.push(MarkdownLine {
                                    kind: LineKind::Block { block, row },
                                    ..MarkdownLine::default()
                                });
                            }
                        }
                        None => {
                            for line in source.strip_suffix('\n').unwrap_or(&source).split('\n') {
                                out.current.push_str(line);
                                out.flush(LineKind::Code);
                            }
                        }
                    }
                    continue;
                }
                _ => {}
            }
        }
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info)))
                if !info.trim().is_empty() =>
            {
                out.flush(kind);
                in_code = true;
                kind = LineKind::Code;
                fenced = Some((info.trim().to_string(), String::new()));
            }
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
            Event::Start(Tag::BlockQuote(quote)) => {
                quote_depth += 1;
                // GFM 提示块（`> [!NOTE]`）：标记被解析器吃掉，补一行类型标签。
                if let Some(quote) = quote {
                    out.flush(kind);
                    out.current.push_str(&"│ ".repeat(quote_depth));
                    out.current.push_str(quote_label(quote));
                    out.flush(LineKind::Quote);
                }
            }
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
            Event::Start(Tag::Table(_)) => {
                out.flush(kind);
                table = Some(Vec::new());
                header_rows = 0;
            }
            Event::Start(Tag::TableHead | Tag::TableRow) => {
                if let Some(rows) = &mut table {
                    rows.push(Vec::new());
                }
            }
            Event::End(TagEnd::TableHead) => header_rows = table.as_ref().map_or(0, Vec::len),
            Event::Start(Tag::TableCell) => out.current.clear(),
            Event::End(TagEnd::TableCell) => {
                let cell = std::mem::take(&mut out.current);
                if let Some(row) = table.as_mut().and_then(|rows| rows.last_mut()) {
                    row.push(cell.trim().to_string());
                }
            }
            Event::End(TagEnd::Table) => {
                if let Some(rows) = table.take() {
                    out.lines
                        .extend(table_lines(&rows, header_rows, usize::from(width.max(1))));
                }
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
                // 折行的续行与标记后的文字对齐（悬挂缩进）。
                out.hang = display_width(&out.current);
            }
            Event::End(TagEnd::Item) => {
                out.flush(kind);
                out.hang = 0;
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                if refs::opens(&dest_url) {
                    push_link_start(&mut out.current, targets, &dest_url);
                }
                links.push(dest_url.into_string());
            }
            Event::End(TagEnd::Link) => {
                if let Some(url) = links.pop()
                    && !url.is_empty()
                {
                    if refs::opens(&url) {
                        out.current.push(LINK_END);
                        continue;
                    }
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
                    push_text(&mut out.current, targets, &text, links.is_empty());
                }
            }
            Event::Code(text) => {
                out.current.push('`');
                push_text(&mut out.current, targets, &text, links.is_empty());
                out.current.push('`');
            }
            // 终端不绘制公式：行内公式在文字流里显示粗体占位（像一个词一样折行）。
            Event::InlineMath(_) => push_bold(&mut out.current, MATH_PLACEHOLDER),
            // 块公式独占一行（前文先成行、后文另起一行，同硬换行的悬挂缩进）；
            // 表格单元格与标题里放不下独立行，按行内处理。
            Event::DisplayMath(_) => {
                if table.is_some() || matches!(kind, LineKind::Heading(_)) {
                    push_bold(&mut out.current, MATH_PLACEHOLDER);
                } else {
                    out.flush(kind);
                    out.current.push_str(&" ".repeat(out.hang));
                    push_bold(&mut out.current, MATH_PLACEHOLDER);
                    out.flush(kind);
                    out.current.push_str(&" ".repeat(out.hang));
                }
            }
            // CommonMark：软换行是一个空格（段落按宽度重新折行），硬换行才换行。
            Event::SoftBreak => out.current.push(' '),
            Event::HardBreak => {
                out.flush(kind);
                out.current.push_str(&" ".repeat(out.hang));
            }
            Event::Rule => {
                out.flush(kind);
                out.lines.push(MarkdownLine {
                    text: "─".repeat(usize::from(width)),
                    kind: LineKind::Rule,
                    ..MarkdownLine::default()
                });
            }
            Event::TaskListMarker(checked) => {
                out.current.push_str(task_marker(checked));
                out.hang = display_width(&out.current);
            }
            Event::FootnoteReference(label) => {
                out.current.push_str("[^");
                out.current.push_str(&label);
                out.current.push(']');
            }
            // 脚注定义：标签作为行首前缀，正文随后的段落接在同一行。
            Event::Start(Tag::FootnoteDefinition(label)) => {
                out.flush(kind);
                out.current.push_str("[^");
                out.current.push_str(&label);
                out.current.push_str("]: ");
            }
            // 修订标记变成零宽标记字符，绘制时插入画绿色、删除画红色加删除线。
            Event::InlineHtml(text) => match markdoc::track::mark(&text) {
                Some(mark) => out.current.push(track_char(mark)),
                None => out.current.push_str(&text),
            },
            Event::Html(text) => out.current.push_str(&text),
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
    /// 列表项续行的悬挂缩进（显示宽度）。
    hang: usize,
}

impl Builder {
    fn flush(&mut self, kind: LineKind) {
        if self.current.is_empty() || self.current.chars().all(|ch| ch == ' ') {
            self.current.clear();
            return;
        }
        let wrapped = if kind == LineKind::Code {
            wrap_display_text(&self.current, self.width.max(1))
        } else {
            wrap_words(&self.current, self.width.max(1), self.hang)
        };
        for text in carry_marks(wrapped) {
            self.lines.push(MarkdownLine {
                text,
                kind,
                ..MarkdownLine::default()
            });
        }
        self.current.clear();
    }
}

/// 表格排版：列宽与折行归 [`crate::table`]，放不下的单元格折成多行，整行随最高的单元格增高，`│` 贯穿
/// 每一行；有折行时表体各行之间加一条分隔线。连最小可读宽度都放不下时改成逐行的 `表头: 值`。
///
/// 示例：宽 20 的 `| id | text |` 表里一格 30 列文字 -> `"1  │ alpha beta"`、`"   │ gamma delta"`…
fn table_lines(rows: &[Vec<String>], header_rows: usize, width: usize) -> Vec<MarkdownLine> {
    // 分隔符 ` │ ` 占 3 列。
    const SEPARATOR: &str = " │ ";
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    if columns == 0 {
        return Vec::new();
    }
    let cells: Vec<&[String]> = rows.iter().map(Vec::as_slice).collect();
    let widths = width
        .checked_sub(3 * (columns - 1))
        .and_then(|budget| crate::table::column_widths(&cells, budget));
    let Some(widths) = widths else {
        return record_lines(rows, header_rows, width);
    };
    // 每行每格折好的文字；一行的高度是最高的一格。
    let wrapped: Vec<Vec<Vec<String>>> = rows
        .iter()
        .map(|row| {
            row.iter()
                .zip(&widths)
                .map(|(cell, &width)| crate::table::cell_lines(cell, width, 0))
                .collect()
        })
        .collect();
    let height = |row: &[Vec<String>]| row.iter().map(Vec::len).max().unwrap_or(1);
    let tall = wrapped.iter().any(|row| height(row) > 1);
    let rule = widths
        .iter()
        .map(|&width| "─".repeat(width))
        .collect::<Vec<_>>()
        .join("─┼─");
    let mut lines = Vec::with_capacity(rows.len() + 1);
    for (index, row) in wrapped.iter().enumerate() {
        let kind = if index < header_rows {
            LineKind::TableHeader
        } else {
            LineKind::Body
        };
        for at in 0..height(row) {
            let mut text = String::with_capacity(width);
            for (column, &cell_width) in widths.iter().enumerate() {
                if column > 0 {
                    text.push_str(SEPARATOR);
                }
                let line = row.get(column).and_then(|cell| cell.get(at));
                let line = line.map_or("", String::as_str);
                text.push_str(line);
                let pad = cell_width.saturating_sub(crate::text::display_width(line));
                text.extend(std::iter::repeat_n(' ', pad));
            }
            text.truncate(text.trim_end().len());
            lines.push(table_line(text, kind));
        }
        let between = tall && index >= header_rows && index + 1 < rows.len();
        if index + 1 == header_rows || between {
            lines.push(table_line(rule.clone(), LineKind::Rule));
        }
    }
    lines
}

/// 列太多、连最小可读宽度都放不下的表格：每行列成若干 `表头: 值`（续行缩进 2 列，空单元格不写），行间一条
/// 分隔线；只有表头时每个表头一行。
///
/// 示例：表头 `a`、`b`，一行 `1`、`2` -> `"a: 1"`、`"b: 2"`（表头加粗）。
fn record_lines(rows: &[Vec<String>], header_rows: usize, width: usize) -> Vec<MarkdownLine> {
    let mut lines = Vec::new();
    let mut push = |text: &str, kind| {
        let wrapped = crate::table::cell_lines(text, width, 2);
        lines.extend(wrapped.into_iter().map(|text| table_line(text, kind)));
    };
    let (headers, body) = rows.split_at(header_rows.min(rows.len()));
    let names = headers.last().map_or(&[][..], Vec::as_slice);
    if body.is_empty() {
        for name in names {
            push(name, LineKind::TableHeader);
        }
    }
    for (index, row) in body.iter().enumerate() {
        if index > 0 {
            push(&"─".repeat(width), LineKind::Rule);
        }
        for (column, cell) in row.iter().enumerate().filter(|(_, cell)| !cell.is_empty()) {
            match names.get(column).filter(|name| !name.is_empty()) {
                Some(name) => {
                    // 名字整段加粗，它自己的粗体标记去掉。
                    let name = name.replace([BOLD_START, BOLD_END], "");
                    push(
                        &format!("{BOLD_START}{name}:{BOLD_END} {cell}"),
                        LineKind::Body,
                    );
                }
                None => push(cell, LineKind::Body),
            }
        }
    }
    lines
}

/// 表格的一行。示例：`("a │ b", LineKind::Body)` -> 没有布局片段的正文行。
fn table_line(text: String, kind: LineKind) -> MarkdownLine {
    MarkdownLine {
        text,
        kind,
        ..MarkdownLine::default()
    }
}

/// GFM 提示块类型的显示标签。示例：`BlockQuoteKind::Warning` -> `"Warning"`。
fn quote_label(kind: BlockQuoteKind) -> &'static str {
    match kind {
        BlockQuoteKind::Note => "Note",
        BlockQuoteKind::Tip => "Tip",
        BlockQuoteKind::Important => "Important",
        BlockQuoteKind::Warning => "Warning",
        BlockQuoteKind::Caution => "Caution",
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

pub use crate::text::wrap_display_text;

/// 行内粗体片段的起始标记：控制字符（显示宽度 0），只出现在 [`MarkdownLine::text`] / [`LinePart::text`]
/// 里，[`draw_with`] 绘制时在标记处切段、片段内加粗，不会输出到终端。
pub const BOLD_START: char = '\u{2}';

/// 行内粗体片段的结束标记，见 [`BOLD_START`]。
pub const BOLD_END: char = '\u{3}';

/// 修订插入段的起始标记：控制字符（显示宽度 0），只出现在行文本里，绘制时那一段画
/// [`MarkdownPalette::inserted`]；来自 [`markdoc::track`] 的 `<ins>`。
pub const INS_START: char = '\u{11}';

/// 修订插入段的结束标记，见 [`INS_START`]。
pub const INS_END: char = '\u{12}';

/// 修订删除段的起始标记：绘制时那一段画 [`MarkdownPalette::deleted`] 加删除线（SGR 9）。
pub const DEL_START: char = '\u{13}';

/// 修订删除段的结束标记，见 [`DEL_START`]。
pub const DEL_END: char = '\u{14}';

/// 可点引用的起始标记，后面跟 [`LINK_DIGITS`] 个零宽字符写的 [`MarkdownDocument::links`] 下标。
pub const LINK_START: char = '\u{15}';

/// 可点引用的结束标记，见 [`LINK_START`]。
pub const LINK_END: char = '\u{16}';

/// 下标的位数（十六进制，65536 个引用以内）。
const LINK_DIGITS: usize = 4;

/// 下标的数字 0：之后 16 个变体选择符都是零宽字符。
const LINK_ZERO: u32 = 0xFE00;

/// 开始一段可点引用。示例：第 18 个引用 `docs/x.md` -> 起始标记加 `0011` 四个零宽数字。
fn push_link_start(current: &mut String, targets: &mut Vec<String>, target: &str) {
    let index = targets.len();
    targets.push(target.to_owned());
    current.push(LINK_START);
    for digit in (0..LINK_DIGITS).rev() {
        let value = (index >> (4 * digit)) as u32 & 0xf;
        current.extend(char::from_u32(LINK_ZERO + value));
    }
}

/// 追加一段文字；`find` 时文字里写出的引用可点（链接的文字已经属于它的链接）。
/// 示例：`"见 docs/x.md"` -> `"见 "`、可点的 `"docs/x.md"`。
fn push_text(current: &mut String, targets: &mut Vec<String>, text: &str, find: bool) {
    if !find {
        current.push_str(text);
        return;
    }
    for (range, reference) in refs::pieces(text) {
        let text = &text[range];
        if reference {
            push_link_start(current, targets, text);
        }
        current.push_str(text);
        if reference {
            current.push(LINK_END);
        }
    }
}

/// 修订标记对应的标记字符。示例：`Mark::InsOpen` -> [`INS_START`]。
fn track_char(mark: markdoc::track::Mark) -> char {
    use markdoc::track::Mark;
    match mark {
        Mark::InsOpen => INS_START,
        Mark::InsClose => INS_END,
        Mark::DelOpen => DEL_START,
        Mark::DelClose => DEL_END,
    }
}

/// 折行后让跨行的修订段、可点引用与粗体（比一行还长被硬断的）在每一行各自成对：上一行没闭合的段在行尾闭合、下一行开头重开，
/// 每一行单独绘制也保持样式。示例：`["a\u{11}bc", "de\u{12}f"]` -> `["a\u{11}bc\u{12}",
/// "\u{11}de\u{12}f"]`。
pub(crate) fn carry_marks(lines: Vec<String>) -> Vec<String> {
    let mut track: Option<(char, char)> = None;
    let mut bold = false;
    // 没闭合的引用：它的起始标记连同下标。
    let mut link = String::new();
    lines
        .into_iter()
        .map(|line| {
            let mut out = String::with_capacity(line.len() + 2);
            out.push_str(&link);
            out.extend(track.map(|(start, _)| start));
            out.extend(bold.then_some(BOLD_START));
            for (at, ch) in line.char_indices() {
                match ch {
                    INS_START => track = Some((INS_START, INS_END)),
                    DEL_START => track = Some((DEL_START, DEL_END)),
                    INS_END | DEL_END => track = None,
                    LINK_START => link = line[at..].chars().take(1 + LINK_DIGITS).collect(),
                    LINK_END => link.clear(),
                    BOLD_START => bold = true,
                    BOLD_END => bold = false,
                    _ => {}
                }
                out.push(ch);
            }
            out.extend(bold.then_some(BOLD_END));
            out.extend(track.map(|(_, end)| end));
            if !link.is_empty() {
                out.push(LINK_END);
            }
            out
        })
        .collect()
}

/// 在文字流里追加一段粗体文字（公式占位 [`MATH_PLACEHOLDER`]、GUI 图块占位 `[View in the GUI]`）。
///
/// 示例：`("面积 ", "[公式@gui]")` -> `"面积 \u{2}[公式@gui]\u{3}"`（绘制为 `面积 ` + 粗体 `[公式@gui]`）。
fn push_bold(current: &mut String, text: &str) {
    current.push(BOLD_START);
    current.push_str(text);
    current.push(BOLD_END);
}

/// 绘制一行文字：[`BOLD_START`]…[`BOLD_END`] 之间加粗，[`INS_START`]…[`INS_END`] 画插入色，
/// [`DEL_START`]…[`DEL_END`] 画删除色加删除线，[`LINK_START`]…[`LINK_END`] 画标题色加下划线，返回
/// 每段引用的（列, 宽度, 下标）；标记本身不输出，`text` 已按宽度裁剪（截掉的结束标记让样式延续到行尾）。
///
/// 示例：`"a \u{2}[公式@gui]\u{3} b"` -> overlay `"a "`、粗体 `"[公式@gui]"`、`" b"`；
/// `"超时 \u{13}30\u{14}\u{11}60\u{12}"` -> `"超时 "`、红色删除线 `"30"`、绿色 `"60"`。
fn draw_marked_text(
    lines: &mut [Line],
    y: u16,
    x: u16,
    text: &str,
    style: Style,
    palette: &MarkdownPalette,
) -> Vec<(u16, u16, usize)> {
    const MARKS: [char; 8] = [
        BOLD_START, BOLD_END, INS_START, INS_END, DEL_START, DEL_END, LINK_START, LINK_END,
    ];
    let mut areas = Vec::new();
    if !text.contains(MARKS) {
        styled_text(lines, y, x, text, style);
        return areas;
    }
    let mut x = x;
    let (mut bold, mut track, mut link) = (false, None, None);
    let mut segment = String::new();
    let mut flush = |segment: &mut String, bold: bool, track: Option<char>, link: Option<usize>| {
        if segment.is_empty() {
            return;
        }
        let mut current = style.attr(Style::BOLD, bold || style.attrs & Style::BOLD != 0);
        let width = display_width(segment) as u16;
        if let Some(index) = link {
            current = current.fg(palette.heading).underline();
            areas.push((x, width, index));
        }
        match track {
            Some(INS_START) => current = current.fg(palette.inserted),
            Some(_) => current = current.fg(palette.deleted).strike(),
            None => {}
        }
        styled_text(lines, y, x, segment, current);
        x = x.saturating_add(width);
        segment.clear();
    };
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if !MARKS.contains(&ch) {
            segment.push(ch);
            continue;
        }
        flush(&mut segment, bold, track, link);
        match ch {
            BOLD_START => bold = true,
            BOLD_END => bold = false,
            INS_START | DEL_START => track = Some(ch),
            LINK_START => {
                let digits = chars.by_ref().take(LINK_DIGITS);
                let digit = |ch: char| u32::from(ch).wrapping_sub(LINK_ZERO) as usize & 0xf;
                link = Some(digits.fold(0, |index, ch| index << 4 | digit(ch)));
            }
            LINK_END => link = None,
            _ => track = None,
        }
    }
    flush(&mut segment, bold, track, link);
    areas
}

fn display_width(text: &str) -> usize {
    text.chars()
        .map(|ch| UnicodeWidthChar::width(ch).unwrap_or(0))
        .sum()
}

/// 按词折行：在空格处（以及 CJK 等宽字符前后）断行，单词比一行还长时按显示宽度硬断；
/// 续行前面加 `hang` 个空格（列表项悬挂缩进，`hang` 不小于宽度时不缩进）。行首缩进保留，行尾空格去掉。
///
/// 示例：`wrap_words("• alpha beta gamma", 12, 2)` -> `["• alpha beta", "  gamma"]`。
pub fn wrap_words(text: &str, width: u16, hang: usize) -> Vec<String> {
    let limit = usize::from(width.max(1));
    let hang = if hang + 4 <= limit { hang } else { 0 };
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut used = 0_usize;
    // 行首（第一行为 0，续行为悬挂缩进）：至少放下一个字符才断行。
    let mut line_start = 0_usize;
    // 当前行最近的断点：(尾部起始字节, 断点前的显示宽度)。
    let mut brk: Option<(usize, usize)> = None;
    let mut seen_text = false;
    // 处在粗体片段（[`BOLD_START`]…[`BOLD_END`]，例如公式占位）里：片段内不设断点，整体换到下一行。
    let mut atomic = false;
    for ch in text.chars() {
        let char_width = UnicodeWidthChar::width(ch).unwrap_or(0);
        match ch {
            BOLD_START => atomic = true,
            BOLD_END => atomic = false,
            _ => {}
        }
        if ch == ' ' {
            if used >= limit {
                // 行满后的空格就是断行处。
                lines.push(current.trim_end_matches(' ').to_string());
                current = " ".repeat(hang);
                used = hang;
                line_start = hang;
                brk = None;
                seen_text = false;
                continue;
            }
            current.push(' ');
            used += 1;
            if seen_text {
                brk = Some((current.len(), used - 1));
            }
            continue;
        }
        if char_width == 2 && seen_text && !atomic {
            brk = Some((current.len(), used));
        }
        while used + char_width > limit && used > line_start {
            let tail = match brk {
                // 断点要在悬挂缩进（列表标记）之后，否则硬断。
                Some((at, before)) if before > hang => current.split_off(at),
                _ => String::new(),
            };
            lines.push(current.trim_end_matches(' ').to_string());
            let tail = tail.trim_start_matches(' ');
            current = " ".repeat(hang);
            current.push_str(tail);
            used = hang + display_width(tail);
            line_start = hang;
            brk = None;
        }
        current.push(ch);
        used += char_width;
        seen_text = true;
        if char_width == 2 && !atomic {
            brk = Some((current.len(), used));
        }
    }
    let current = current.trim_end_matches(' ');
    if !current.trim_start_matches(' ').is_empty() {
        lines.push(current.to_string());
    }
    lines
}

/// 解析结果缓存：按（内容哈希, 宽度, 渲染器布局键）保留最近若干份，避免每帧重新解析。
#[derive(Debug, Clone, Default)]
pub struct MarkdownCache {
    entries: Vec<(u64, u16, u64, MarkdownDocument)>,
}

/// 缓存条目上限。
const CACHE_ENTRIES: usize = 8;

impl MarkdownCache {
    /// 取得（必要时解析）渲染行。
    pub fn lines(&mut self, markdown: &str, width: u16) -> &[MarkdownLine] {
        &self.document(markdown, width, &NoFencedBlocks).lines
    }

    /// 取得（必要时解析）带自定义围栏块的解析结果。
    pub fn document(
        &mut self,
        markdown: &str,
        width: u16,
        renderer: &dyn FencedBlockRenderer,
    ) -> &MarkdownDocument {
        let hash = xxhash_rust::xxh3::xxh3_64(markdown.as_bytes());
        let layout = renderer.layout_key();
        if let Some(index) = self
            .entries
            .iter()
            .position(|(h, w, l, _)| *h == hash && *w == width && *l == layout)
        {
            // 命中移到队首（最近使用）。
            let entry = self.entries.remove(index);
            self.entries.insert(0, entry);
        } else {
            self.entries.insert(
                0,
                (
                    hash,
                    width,
                    layout,
                    markdown_document(markdown, width, renderer),
                ),
            );
            self.entries.truncate(CACHE_ENTRIES);
        }
        &self.entries[0].3
    }
}

/// 在矩形里绘制 Markdown，`scroll` 会被夹在有效范围内；空内容显示 `(empty)`。返回画出的可点引用。
pub fn draw(
    lines: &mut [Line],
    cache: &mut MarkdownCache,
    markdown: &str,
    rect: Rect,
    scroll: &mut usize,
    palette: &MarkdownPalette,
) -> Vec<LinkArea> {
    draw_with(
        lines,
        cache,
        markdown,
        rect,
        scroll,
        palette,
        &mut NoFencedBlocks,
    )
}

/// 同 [`draw`]，自定义围栏块交给 `renderer` 绘制可见部分（部分滚出视口时按行裁剪）。
pub fn draw_with(
    lines: &mut [Line],
    cache: &mut MarkdownCache,
    markdown: &str,
    rect: Rect,
    scroll: &mut usize,
    palette: &MarkdownPalette,
    renderer: &mut dyn FencedBlockRenderer,
) -> Vec<LinkArea> {
    let mut areas = Vec::new();
    if rect.is_empty() {
        return areas;
    }
    let document = cache.document(markdown, rect.width.max(1), &*renderer);
    let rendered = &document.lines;
    *scroll = (*scroll).min(rendered.len().saturating_sub(usize::from(rect.height)));
    if rendered.is_empty() {
        styled_text(
            lines,
            rect.y,
            rect.x,
            "(empty)",
            Style::new().fg(palette.muted).bg(palette.background),
        );
        return areas;
    }
    let visible = &rendered[*scroll..rendered.len().min(*scroll + usize::from(rect.height))];
    // 每个可见块的（块下标, 首个可见屏幕行, 块内起始行, 可见行数）：文本画完后每块绘制一次。
    let mut runs: Vec<(u32, u16, u16, u16)> = Vec::new();
    let mut note_block = |block: u32, y: u16, row: u16| match runs
        .iter_mut()
        .find(|(b, start, _, count)| *b == block && *start + *count == y)
    {
        Some(run) => run.3 += 1,
        None => runs.push((block, y, row, 1)),
    };
    let mut note_links = |y: u16, links: Vec<(u16, u16, usize)>| {
        areas.extend(links.into_iter().filter_map(|(x, width, index)| {
            let target = document.links.get(index)?.clone();
            let rect = Rect::new(x, y, width, 1);
            Some(LinkArea { rect, target })
        }));
    };
    for (screen, line) in visible.iter().enumerate() {
        let y = rect.y + screen as u16;
        match line.kind {
            LineKind::Block { block, row } => note_block(block, y, row),
            kind => {
                let text = clip_text_to(&line.text, usize::from(rect.width));
                let style = palette.style(kind);
                let links = draw_marked_text(lines, y, rect.x, text, style, palette);
                note_links(y, links);
            }
        }
        for part in &line.parts {
            if part.x >= rect.width {
                continue;
            }
            match part.kind {
                LineKind::Block { block, row } => note_block(block, y, row),
                kind => {
                    let text = clip_text_to(&part.text, usize::from(rect.width - part.x));
                    let (x, style) = (rect.x + part.x, palette.style(kind));
                    let links = draw_marked_text(lines, y, x, text, style, palette);
                    note_links(y, links);
                }
            }
        }
    }
    for (block, y, row, count) in runs {
        if let Some(fenced) = document.blocks.get(block as usize) {
            if fenced.x >= rect.width {
                continue;
            }
            let width = fenced.width.max(1).min(rect.width - fenced.x);
            let area = Rect::new(rect.x + fenced.x, y, width, count);
            renderer.draw(lines, fenced, area, row);
        }
    }
    areas
}

#[path = "markdown_columns.rs"]
mod columns;

#[cfg(test)]
#[path = "markdown_test.rs"]
mod tests;
