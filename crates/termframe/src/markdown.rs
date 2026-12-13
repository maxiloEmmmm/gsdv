//! Markdown 转带类型的终端行（pulldown-cmark），带解析缓存。
//!
//! 支持标题、段落、引用、代码块、有序/无序/任务列表、链接地址、行内代码、数学、分隔线，
//! 按显示宽度折行（宽字符不切半）。
//!
//! 自定义围栏块：实现 [`FencedBlockRenderer`] 可以接管指定语言的围栏代码块（例如 ```` ```chart ````），
//! 解析时为它预留若干行，绘制时只把可见部分（带裁剪偏移）交给渲染器。

use crate::frame::{Line, styled_text};
use crate::geom::Rect;
use crate::md_layout;
use crate::style::{Rgb, Style};
use crate::text::clip_text_to;
use pulldown_cmark::{
    BlockQuoteKind, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd,
};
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
    /// 报告布局（[`crate::md_layout`]）中同一屏幕行上其他位置的片段；普通文档为空。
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
    /// 稳定标识：见 [`fenced_block_id`]。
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

/// 文档中的一个围栏代码块（未经渲染器筛选），用于宿主在后台预处理。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FencedSource {
    /// 围栏 info 字符串。
    pub info: String,
    /// 块内原文。
    pub source: String,
    /// 稳定标识：见 [`fenced_block_id`]。
    pub id: u64,
}

/// 自定义围栏块渲染器。
///
/// 解析阶段调用 [`measure`](Self::measure)（结果随解析缓存，必须廉价、只依赖参数与
/// [`layout_key`](Self::layout_key) 涵盖的状态）；绘制阶段只为可见部分调用 [`draw`](Self::draw)。
pub trait FencedBlockRenderer {
    /// 接管该块时返回预留行数；`None` 表示按普通代码块渲染。
    fn measure(&self, info: &str, source: &str, id: u64, width: u16) -> Option<u16>;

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

/// 围栏块的稳定标识：由 info 与原文决定，同一文档中完全相同的块按出现次序区分。
///
/// 只改动其他段落时标识不变，宿主可以据此保留块的交互状态与后台结果。
pub fn fenced_block_id(info: &str, source: &str, occurrence: usize) -> u64 {
    let mut hasher = xxhash_rust::xxh3::Xxh3::new();
    hasher.update(info.as_bytes());
    hasher.update(&[0]);
    hasher.update(source.as_bytes());
    hasher.update(&(occurrence as u64).to_le_bytes());
    hasher.digest()
}

/// 按出现次序给相同块编号。
#[derive(Default)]
struct Occurrences(std::collections::HashMap<(String, u64), usize>);

impl Occurrences {
    fn id(&mut self, info: &str, source: &str) -> u64 {
        let content = xxhash_rust::xxh3::xxh3_64(source.as_bytes());
        let count = self.0.entry((info.to_string(), content)).or_insert(0);
        let id = fenced_block_id(info, source, *count);
        *count += 1;
        id
    }
}

/// gsdv 全部 Markdown 解析共用的 pulldown-cmark 选项（唯一来源）：GUI 预览、TUI 排版、
/// Live Panel 测量、图片路径收集与 chart 检查都调用它，保证同一段文字在各处解析一致。
///
/// CJK 友好强调让全角标点旁的 `**` 能闭合。
/// 示例：`**TFM（TeX Font Metric）**是一个文件` -> 粗体 `TFM（TeX Font Metric）` + 文本 `是一个文件`。
pub fn parse_options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_SMART_PUNCTUATION
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_GFM
        | Options::ENABLE_CJK_FRIENDLY_EMPHASIS
}

/// 列出文档中所有带 info 的围栏代码块（与解析时的标识一致）。
pub fn fenced_sources(markdown: &str) -> Vec<FencedSource> {
    let mut out = Vec::new();
    let mut occurrences = Occurrences::default();
    if md_layout::has_layout(markdown) {
        let nodes = md_layout::parse(markdown);
        for leaf in md_layout::markdown_leaves(&nodes) {
            collect_fenced_sources(leaf, &mut occurrences, &mut out);
        }
    } else {
        collect_fenced_sources(markdown, &mut occurrences, &mut out);
    }
    out
}

fn collect_fenced_sources(
    markdown: &str,
    occurrences: &mut Occurrences,
    out: &mut Vec<FencedSource>,
) {
    let mut current: Option<(String, String)> = None;
    for event in Parser::new_ext(markdown, parse_options()) {
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info)))
                if !info.trim().is_empty() =>
            {
                current = Some((info.trim().to_string(), String::new()));
            }
            Event::Text(text) => {
                if let Some((_, source)) = &mut current {
                    source.push_str(&text);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((info, source)) = current.take() {
                    let id = occurrences.id(&info, &source);
                    out.push(FencedSource { info, source, id });
                }
            }
            _ => {}
        }
    }
}

/// 解析结果：渲染行与自定义块。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarkdownDocument {
    /// 渲染行（自定义块用 [`LineKind::Block`] 占位）。
    pub lines: Vec<MarkdownLine>,
    /// 被接管的围栏块。
    pub blocks: Vec<FencedBlock>,
}

/// 解析 Markdown 并按 `width` 折行。
pub fn markdown_lines(markdown: &str, width: u16) -> Vec<MarkdownLine> {
    markdown_document(markdown, width, &NoFencedBlocks).lines
}

/// 解析 Markdown 并按 `width` 折行；`renderer` 接管的围栏块预留占位行。
///
/// 含报告布局（`:::: row` / `::: col` / `::: box`，见 [`crate::md_layout`]）时按列宽分别排版，
/// 再并排合成到同一组行里（列片段见 [`MarkdownLine::parts`]）。
pub fn markdown_document(
    markdown: &str,
    width: u16,
    renderer: &dyn FencedBlockRenderer,
) -> MarkdownDocument {
    let mut blocks = Vec::new();
    let mut occurrences = Occurrences::default();
    let lines = if md_layout::has_layout(markdown) {
        let nodes = md_layout::parse(markdown);
        columns::nodes_lines(
            &nodes,
            width,
            &mut columns::Context {
                renderer,
                occurrences: &mut occurrences,
                blocks: &mut blocks,
            },
        )
    } else {
        flow_lines(markdown, width, renderer, &mut occurrences, &mut blocks)
    };
    MarkdownDocument { lines, blocks }
}

/// 普通（无布局）Markdown 排版；块的 `first_line` 相对本次输出。
fn flow_lines(
    markdown: &str,
    width: u16,
    renderer: &dyn FencedBlockRenderer,
    occurrences: &mut Occurrences,
    blocks: &mut Vec<FencedBlock>,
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
    for event in keep_field_line_breaks(fix_task_items(
        Parser::new_ext(markdown, parse_options()).collect(),
    )) {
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
                    in_code = false;
                    kind = LineKind::Body;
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
        for text in wrapped {
            self.lines.push(MarkdownLine {
                text,
                kind,
                ..MarkdownLine::default()
            });
        }
        self.current.clear();
    }
}

/// 表格排版：列宽取单元格最大显示宽度，放不下时依次收窄最宽的列（单元格截断加 `…`）。
fn table_lines(rows: &[Vec<String>], header_rows: usize, width: usize) -> Vec<MarkdownLine> {
    const SEPARATOR: &str = " │ ";
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    if columns == 0 {
        return Vec::new();
    }
    let mut widths = vec![1_usize; columns];
    for row in rows {
        for (index, cell) in row.iter().enumerate() {
            widths[index] = widths[index].max(crate::text::display_width(cell));
        }
    }
    // 分隔符 ` │ ` 占 3 列。
    let budget = width.saturating_sub(3 * (columns - 1));
    while widths.iter().sum::<usize>() > budget {
        let (index, widest) = widths
            .iter()
            .copied()
            .enumerate()
            .max_by_key(|(_, width)| *width)
            .expect("至少一列");
        if widest <= 3 {
            break;
        }
        widths[index] = widest - 1;
    }
    let render_row = |row: &[String]| {
        let cells: Vec<String> = widths
            .iter()
            .enumerate()
            .map(|(index, &cell_width)| {
                fit_cell(row.get(index).map_or("", String::as_str), cell_width)
            })
            .collect();
        cells.join(SEPARATOR).trim_end().to_string()
    };
    let mut lines = Vec::with_capacity(rows.len() + 1);
    for (index, row) in rows.iter().enumerate() {
        let kind = if index < header_rows {
            LineKind::TableHeader
        } else {
            LineKind::Body
        };
        for text in wrap_display_text(&render_row(row), width as u16) {
            lines.push(MarkdownLine {
                text,
                kind,
                ..MarkdownLine::default()
            });
        }
        if index + 1 == header_rows {
            let rule = widths
                .iter()
                .map(|&cell_width| "─".repeat(cell_width))
                .collect::<Vec<_>>()
                .join("─┼─");
            lines.push(MarkdownLine {
                text: wrap_display_text(&rule, width as u16)
                    .into_iter()
                    .next()
                    .unwrap_or_default(),
                kind: LineKind::Rule,
                ..MarkdownLine::default()
            });
        }
    }
    lines
}

/// 单元格补齐到 `width` 列；过长时截断并以 `…` 结尾。
fn fit_cell(text: &str, width: usize) -> String {
    let used = crate::text::display_width(text);
    if used <= width {
        return format!("{text}{}", " ".repeat(width - used));
    }
    let mut out = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let char_width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + char_width + 1 > width {
            break;
        }
        out.push(ch);
        used += char_width;
    }
    out.push('…');
    used += 1;
    out.push_str(&" ".repeat(width.saturating_sub(used)));
    out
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

/// 段落里连续的「键: 值」短行（如状态文件的 `Phase: …` / `Plan: …`）保持分行：把这两行之间的软换行
/// 改成硬换行。其余软换行按 CommonMark 当作空格。前后两行都得像字段行才算，单独一行的冒号不受影响。
pub fn keep_field_line_breaks(mut events: Vec<Event<'_>>) -> Vec<Event<'_>> {
    // 每个软换行的位置，以及它前后两行的纯文本（同一段落内）。
    let mut line = String::new();
    let mut breaks: Vec<(usize, String)> = Vec::new();
    let mut flips: Vec<usize> = Vec::new();
    for (index, event) in events.iter().enumerate() {
        match event {
            Event::Text(text) | Event::Code(text) => line.push_str(text),
            Event::SoftBreak => breaks.push((index, std::mem::take(&mut line))),
            Event::HardBreak | Event::Start(Tag::Paragraph) => {
                breaks.clear();
                line.clear();
            }
            Event::End(TagEnd::Paragraph) => {
                let lines: Vec<&str> = breaks
                    .iter()
                    .map(|(_, text)| text.as_str())
                    .chain(std::iter::once(line.as_str()))
                    .collect();
                for (k, (at, _)) in breaks.iter().enumerate() {
                    if is_field_line(lines[k]) && is_field_line(lines[k + 1]) {
                        flips.push(*at);
                    }
                }
                breaks.clear();
                line.clear();
            }
            _ => {}
        }
    }
    for at in flips {
        events[at] = Event::HardBreak;
    }
    events
}

/// 「键: 值」形式的短行：键是 1～3 个词（≤ 24 个字符，不含 URL），后跟半角或全角冒号。
pub fn is_field_line(line: &str) -> bool {
    let line = line.trim();
    let Some(colon) = line.find([':', '：']) else {
        return false;
    };
    // 键可能带强调标记（`**Status:** done` 的原文形式），比较前去掉。
    let key = line[..colon]
        .trim()
        .trim_matches(|c| matches!(c, '*' | '_' | '`'));
    let rest = &line[colon..];
    let after = rest.chars().skip(1).find(|c| !matches!(c, '*' | '_' | '`'));
    !key.is_empty()
        && key.chars().count() <= 24
        && key.split_whitespace().count() <= 3
        && key
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '/' | '.' | '(' | ')'))
        && after.is_none_or(|c| c.is_whitespace() || rest.starts_with('：'))
}

/// 修正 pulldown-cmark 0.12 对 `- [x] 1. step` 的解析：它把 `1. step` 当成嵌套的有序列表，任务标记落在
/// 内层项里（外层只剩一个空的 `•`）。GFM（GitHub）把它渲染成外层任务项、文字为 `1. step`。
///
/// 匹配 `Start(Item) Start(List) Start(Item) [Start(Paragraph)] TaskListMarker … End(Item) End(List) End(Item)`
/// （内层列表只有这一项）时，去掉内层列表与内层项，把序号（`1. `，无序为 `- `）作为文字放回任务标记之后。
///
/// 示例：`- [x] 1. step` -> `Start(Item) TaskListMarker(true) Text("1. ") Text("step") End(Item)`。
pub fn fix_task_items(events: Vec<Event<'_>>) -> Vec<Event<'_>> {
    let mut drop = vec![false; events.len()];
    let mut insert: Vec<(usize, String)> = Vec::new();
    for start in 0..events.len() {
        let (
            Some(Event::Start(Tag::Item)),
            Some(Event::Start(Tag::List(first))),
            Some(Event::Start(Tag::Item)),
        ) = (
            events.get(start),
            events.get(start + 1),
            events.get(start + 2),
        )
        else {
            continue;
        };
        let marker = match (events.get(start + 3), events.get(start + 4)) {
            (Some(Event::TaskListMarker(_)), _) => start + 3,
            (Some(Event::Start(Tag::Paragraph)), Some(Event::TaskListMarker(_))) => start + 4,
            _ => continue,
        };
        // 内层项的结束位置（按嵌套深度）。
        let mut depth = 0_usize;
        let mut inner_end = None;
        for (index, event) in events.iter().enumerate().skip(start + 2) {
            match event {
                Event::Start(_) => depth += 1,
                Event::End(_) => {
                    depth -= 1;
                    if depth == 0 {
                        inner_end = Some(index);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(inner_end) = inner_end else {
            continue;
        };
        if !matches!(events.get(inner_end + 1), Some(Event::End(TagEnd::List(_))))
            || !matches!(events.get(inner_end + 2), Some(Event::End(TagEnd::Item)))
        {
            continue;
        }
        for index in [start + 1, start + 2, inner_end, inner_end + 1] {
            drop[index] = true;
        }
        let prefix = match first {
            Some(number) => format!("{number}. "),
            None => "- ".to_string(),
        };
        insert.push((marker, prefix));
    }
    if insert.is_empty() {
        return events;
    }
    let mut out = Vec::with_capacity(events.len() + insert.len());
    for (index, event) in events.into_iter().enumerate() {
        if drop[index] {
            continue;
        }
        out.push(event);
        if let Some((_, prefix)) = insert.iter().find(|(at, _)| *at == index) {
            out.push(Event::Text(prefix.clone().into()));
        }
    }
    out
}

/// GFM 任务列表标记：单格宽的 ☑ / ☐（East Asian Width 为 Neutral，终端里占 1 列）后跟一个空格。
///
/// 示例：`- [x] done` -> `• ☑ done`。
pub fn task_marker(checked: bool) -> &'static str {
    if checked { "☑ " } else { "☐ " }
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
    for ch in text.chars() {
        let char_width = UnicodeWidthChar::width(ch).unwrap_or(0);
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
        if char_width == 2 && seen_text {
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
        if char_width == 2 {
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

/// 在矩形里绘制 Markdown，`scroll` 会被夹在有效范围内；空内容显示 `(empty)`。
pub fn draw(
    lines: &mut [Line],
    cache: &mut MarkdownCache,
    markdown: &str,
    rect: Rect,
    scroll: &mut usize,
    palette: &MarkdownPalette,
) {
    draw_with(
        lines,
        cache,
        markdown,
        rect,
        scroll,
        palette,
        &mut NoFencedBlocks,
    );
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
) {
    if rect.is_empty() {
        return;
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
        return;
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
    for (screen, line) in visible.iter().enumerate() {
        let y = rect.y + screen as u16;
        match line.kind {
            LineKind::Block { block, row } => note_block(block, y, row),
            kind => styled_text(
                lines,
                y,
                rect.x,
                clip_text_to(&line.text, usize::from(rect.width)),
                palette.style(kind),
            ),
        }
        for part in &line.parts {
            if part.x >= rect.width {
                continue;
            }
            match part.kind {
                LineKind::Block { block, row } => note_block(block, y, row),
                kind => styled_text(
                    lines,
                    y,
                    rect.x + part.x,
                    clip_text_to(&part.text, usize::from(rect.width - part.x)),
                    palette.style(kind),
                ),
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
}

#[path = "markdown_columns.rs"]
mod columns;

#[cfg(test)]
#[path = "markdown_test.rs"]
mod tests;
