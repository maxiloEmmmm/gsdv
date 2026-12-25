use crate::workspace::markdown_chart::{self, ChartBlock, ChartOccurrences, ChartRenderContext};
use crate::workspace::math_paint::MathPaint;
use crate::workspace::reference_link;
use crate::workspace::tikz_picture::Picture;
use crate::workspace::typst_doc::TypstDoc;
use crate::workspace::{chart_block, math_block, math_inline, theme, tikz_block, typst_block};
use crate::workspace::{local_image, local_image::LocalImageRef};
use eframe::egui::{
    self, Align, Color32, FontId, Frame, Label, Margin, Pos2, Rect, RichText, Stroke, TextFormat,
    Ui, Vec2, text::LayoutJob,
};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Tag, TagEnd};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct InlineStyle {
    strong: bool,
    emphasis: bool,
    strikethrough: bool,
    code: bool,
    link: Option<String>,
    image: Option<String>,
    /// Inside a track-changes insertion (`<ins>`, [`markdoc::track`]): drawn green.
    inserted: bool,
    /// Inside a track-changes deletion (`<del>`): drawn red and struck through.
    deleted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct InlineSpan {
    text: String,
    style: InlineStyle,
    /// 公式段（`text` 是 LaTeX 源码）。
    math: Option<MathSpan>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MarkdownList {
    start: Option<u64>,
    pub(crate) items: Vec<MarkdownListItem>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MarkdownListItem {
    checked: Option<bool>,
    pub(crate) blocks: Vec<MarkdownBlock>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TableAlignment {
    #[default]
    None,
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MarkdownTable {
    alignments: Vec<TableAlignment>,
    headers: Vec<Vec<InlineSpan>>,
    rows: Vec<Vec<Vec<InlineSpan>>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MarkdownBlock {
    Paragraph(Vec<InlineSpan>),
    Heading {
        level: u8,
        spans: Vec<InlineSpan>,
    },
    List(MarkdownList),
    CodeBlock {
        language: Option<String>,
        text: String,
    },
    Table(MarkdownTable),
    Quote(Vec<MarkdownBlock>),
    FootnoteDefinition {
        label: String,
        blocks: Vec<MarkdownBlock>,
    },
    Rule,
    Image {
        /// Markdown 中的原始图片地址。
        source: String,
        /// 图片替代文本。
        alt: String,
        /// 相对路径解析后的绝对路径。
        path: Option<std::path::PathBuf>,
        /// 后台加载完成后的 GUI 纹理引用。
        image: Option<LocalImageRef>,
    },
    /// ```` ```chart ```` 围栏块（见 `markdown_chart`）。
    Chart(ChartBlock),
    /// ```` ```mermaid ```` 围栏块（见 `markdown_diagram`）。
    Diagram(crate::workspace::markdown_diagram::DiagramBlock),
    /// 报告布局：`:::: row` / `::: col` / `::: box`（见 `markdoc::layout`）。
    Layout(layout::LayoutBlock),
    /// 块公式（`$$…$$`、```` ```math ````，见 `markdown_preview_math`）。
    Math(MathBlock),
    /// ```` ```tikz ```` 图块（见 `markdown_preview_tikz`、`tikz_block`）。
    Tikz(TikzBlock),
    /// ```` ```typst ```` 块（见 `markdown_preview_typst`、`typst_block`）。
    Typst(TypstBlock),
}

/// 预览绘制用到的派生状态。都为 `None` 时 chart 块按代码块显示、公式、TikZ 图与 Typst 块显示源码（例如 workflow 片段预览）。
#[derive(Default)]
pub(crate) struct PreviewRenderContext<'a, 'c> {
    /// chart / 图表块的状态与命令收集。
    pub(crate) charts: Option<&'a mut ChartRenderContext<'c>>,
    /// 文档的公式排版结果、公式纹理与光栅请求收集。
    pub(crate) math: Option<&'a MathPaint<'c>>,
    /// 文档的 TikZ 图排版结果、图纹理与光栅请求收集（图序号见 `markdown_preview_tikz`）。
    pub(crate) tikz: Option<&'a MathPaint<'c, Picture>>,
    /// 文档的 Typst 块编译结果、纹理与光栅请求收集（块序号见 `markdown_preview_typst`）。
    pub(crate) typst: Option<&'a MathPaint<'c, TypstDoc>>,
    /// Typst 组件还没就绪时块上方的提示（下载进度、不可用原因，`ComponentStatus::notice`）。
    pub(crate) typst_notice: Option<&'a str>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct MarkdownRenderMetrics {
    pub(crate) heading_offsets: Vec<f32>,
    pub(crate) block_tops: Vec<f32>,
    pub(crate) block_bottoms: Vec<f32>,
    pub(crate) content_height: f32,
}

enum BlockContext {
    Document(Vec<MarkdownBlock>),
    Paragraph(Vec<InlineSpan>),
    Heading {
        level: u8,
        spans: Vec<InlineSpan>,
    },
    List(MarkdownList),
    Item(MarkdownListItem),
    Quote(Vec<MarkdownBlock>),
    CodeBlock {
        language: Option<String>,
        text: String,
    },
    FootnoteDefinition {
        label: String,
        blocks: Vec<MarkdownBlock>,
    },
    Table {
        alignments: Vec<TableAlignment>,
        headers: Vec<Vec<InlineSpan>>,
        rows: Vec<Vec<Vec<InlineSpan>>>,
        in_head: bool,
    },
    TableRow(Vec<Vec<InlineSpan>>),
    TableCell(Vec<InlineSpan>),
}

/// Parses Markdown into reusable blocks for render-only preview frames.
pub(crate) fn parse(markdown: &str) -> Vec<MarkdownBlock> {
    parse_markdown(markdown)
}

/// 按文档顺序访问每个块：先访问块本身，再进入 list、quote、footnote、layout 的子块。
///
/// 适用场景：收集或遍历嵌套块。示例：quote 里一张图 -> 依次访问 `Quote`、`Image`。
pub(crate) fn for_each_block<'a>(
    blocks: &'a [MarkdownBlock],
    visit: &mut impl FnMut(&'a MarkdownBlock),
) {
    for block in blocks {
        visit(block);
        match block {
            MarkdownBlock::List(list) => {
                for item in &list.items {
                    for_each_block(&item.blocks, visit);
                }
            }
            MarkdownBlock::Quote(children)
            | MarkdownBlock::FootnoteDefinition {
                blocks: children, ..
            } => for_each_block(children, visit),
            MarkdownBlock::Layout(layout) => {
                for children in layout.children() {
                    for_each_block(children, visit);
                }
            }
            // 叶子块：新增容器变体时必须在这里决定是否下钻。
            MarkdownBlock::Paragraph(_)
            | MarkdownBlock::Heading { .. }
            | MarkdownBlock::CodeBlock { .. }
            | MarkdownBlock::Table(_)
            | MarkdownBlock::Image { .. }
            | MarkdownBlock::Chart(_)
            | MarkdownBlock::Diagram(_)
            | MarkdownBlock::Math(_)
            | MarkdownBlock::Tikz(_)
            | MarkdownBlock::Typst(_)
            | MarkdownBlock::Rule => {}
        }
    }
}

/// [`for_each_block`] 的可变版本，顺序相同。
///
/// 适用场景：就地编号或装饰嵌套块。示例：list 里的公式块 -> 被访问并写入序号。
pub(crate) fn for_each_block_mut(
    blocks: &mut [MarkdownBlock],
    visit: &mut impl FnMut(&mut MarkdownBlock),
) {
    for block in blocks {
        visit(block);
        match block {
            MarkdownBlock::List(list) => {
                for item in &mut list.items {
                    for_each_block_mut(&mut item.blocks, visit);
                }
            }
            MarkdownBlock::Quote(children)
            | MarkdownBlock::FootnoteDefinition {
                blocks: children, ..
            } => for_each_block_mut(children, visit),
            MarkdownBlock::Layout(layout) => {
                for children in layout.children_mut() {
                    for_each_block_mut(children, visit);
                }
            }
            MarkdownBlock::Paragraph(_)
            | MarkdownBlock::Heading { .. }
            | MarkdownBlock::CodeBlock { .. }
            | MarkdownBlock::Table(_)
            | MarkdownBlock::Image { .. }
            | MarkdownBlock::Chart(_)
            | MarkdownBlock::Diagram(_)
            | MarkdownBlock::Math(_)
            | MarkdownBlock::Tikz(_)
            | MarkdownBlock::Typst(_)
            | MarkdownBlock::Rule => {}
        }
    }
}

/// 收集 Markdown block 中的全部本地图片源地址。
///
/// 适用场景：解析结束后批量派发图片加载。示例：嵌套引用中的图片也会被返回。
pub(crate) fn image_sources(blocks: &[MarkdownBlock]) -> Vec<&str> {
    let mut sources = Vec::new();
    for_each_block(blocks, &mut |block| {
        if let MarkdownBlock::Image { source, .. } = block {
            sources.push(source.as_str());
        }
    });
    sources
}

/// 按文档顺序收集全部 chart 块（含 list、quote、footnote 里的）。
///
/// 适用场景：解析结果到达后同步 chart 状态。示例：嵌套 list 里的 chart -> 被收集。
pub(crate) fn collect_chart_blocks<'a>(blocks: &'a [MarkdownBlock], out: &mut Vec<&'a ChartBlock>) {
    for_each_block(blocks, &mut |block| {
        if let MarkdownBlock::Chart(chart) = block {
            out.push(chart);
        }
    });
}

/// 把图片缓存中的纹理引用装饰到已解析 Markdown block。
///
/// 适用场景：图片加载完成后只更新轻量 render 状态。示例：source -> TextureId。
pub(crate) fn decorate_images(
    blocks: &mut [MarkdownBlock],
    markdown_file: &std::path::Path,
    store: local_image::LocalImages<'_>,
) {
    for_each_block_mut(blocks, &mut |block| {
        if let MarkdownBlock::Image {
            source,
            path,
            image,
            ..
        } = block
        {
            *path = local_image::resolve_markdown_image(markdown_file, source);
            *image = path
                .as_deref()
                .and_then(|resolved| store.image_ref(resolved));
        }
    });
}

/// Renders pre-parsed Markdown blocks and returns heading top offsets.
pub(crate) fn render_blocks_with_heading_offsets(
    ui: &mut Ui,
    blocks: &[MarkdownBlock],
    width: f32,
    mode: theme::ThemeMode,
) -> Vec<f32> {
    render_blocks_with_metrics(
        ui,
        blocks,
        width,
        mode,
        &mut PreviewRenderContext::default(),
    )
    .heading_offsets
}

/// Renders pre-parsed Markdown blocks and records block positions.
///
/// `ctx.charts` 为 `None` 时 chart 块按普通代码块显示，`ctx.math` 为 `None` 时公式显示源码
/// （例如 workflow 片段预览）。
pub(crate) fn render_blocks_with_metrics(
    ui: &mut Ui,
    blocks: &[MarkdownBlock],
    width: f32,
    mode: theme::ThemeMode,
    ctx: &mut PreviewRenderContext<'_, '_>,
) -> MarkdownRenderMetrics {
    let width = render_width(width);
    let mut metrics = MarkdownRenderMetrics::default();

    ui.set_width(width);
    ui.vertical(|ui| {
        ui.set_width(width);
        let origin_y = ui.cursor().top();
        let mut heading_offsets = Vec::new();
        render_blocks(
            ui,
            blocks,
            width,
            mode,
            0,
            &mut heading_offsets,
            origin_y,
            ctx,
            Some(&mut metrics),
        );
        metrics.heading_offsets = heading_offsets;
        metrics.content_height = (ui.cursor().top() - origin_y).max(0.0);
    });
    metrics
}

/// Renders only the Markdown blocks intersecting the current viewport.
pub(crate) fn render_blocks_virtualized(
    ui: &mut Ui,
    blocks: &[MarkdownBlock],
    width: f32,
    mode: theme::ThemeMode,
    ctx: &mut PreviewRenderContext<'_, '_>,
    metrics: &MarkdownRenderMetrics,
    viewport_top: f32,
    viewport_height: f32,
) {
    let width = render_width(width);
    let viewport_bottom = viewport_top + viewport_height;
    let overscan = viewport_height.max(240.0) * 0.5;
    let visible_top = (viewport_top - overscan).max(0.0);
    let visible_bottom = viewport_bottom + overscan;
    let mut first = None;
    let mut last = None;
    for (index, (top, bottom)) in metrics
        .block_tops
        .iter()
        .zip(metrics.block_bottoms.iter())
        .enumerate()
    {
        if *bottom >= visible_top && *top <= visible_bottom {
            first.get_or_insert(index);
            last = Some(index);
        }
    }
    let Some(first) = first else {
        ui.add_space(metrics.content_height.max(0.0));
        return;
    };
    let last = last.unwrap_or(first);

    ui.set_width(width);
    ui.vertical(|ui| {
        ui.set_width(width);
        let origin_y = ui.cursor().top();
        ui.add_space(metrics.block_tops.get(first).copied().unwrap_or_default());
        let mut ignored_heading_offsets = Vec::new();
        render_blocks_range(
            ui,
            blocks,
            first..=last,
            width,
            mode,
            0,
            &mut ignored_heading_offsets,
            origin_y,
            ctx,
            None,
        );
        let consumed = (ui.cursor().top() - origin_y).max(0.0);
        ui.add_space((metrics.content_height - consumed).max(0.0));
    });
}

fn render_width(width: f32) -> f32 {
    width.round().max(80.0)
}

fn parse_markdown(markdown: &str) -> Vec<MarkdownBlock> {
    let (front_matter, markdown) = split_yaml_front_matter(markdown).unwrap_or((None, markdown));
    let mut chart_occurrences = ChartOccurrences::default();
    let parsed_blocks = if markdoc::layout::has_layout(markdown) {
        layout::parse_layout(markdown, &mut chart_occurrences)
    } else {
        parse_flow(markdown, &mut chart_occurrences)
    };

    let mut blocks = if let Some(front_matter) = front_matter {
        let mut blocks = vec![MarkdownBlock::CodeBlock {
            language: Some("yaml".to_string()),
            text: front_matter,
        }];
        blocks.extend(parsed_blocks);
        blocks
    } else {
        parsed_blocks
    };
    math::number_math(&mut blocks);
    tikz::number_tikz_from(&mut blocks, 0);
    typst::number_typst_from(&mut blocks, 0);
    blocks
}

/// 解析不含布局标记的 Markdown 片段；`chart_occurrences` 在整篇文档内共享。
fn parse_flow(markdown: &str, chart_occurrences: &mut ChartOccurrences) -> Vec<MarkdownBlock> {
    let mut stack = vec![BlockContext::Document(Vec::new())];
    let mut inline_style = InlineStyle::default();
    let mut inline_style_stack = Vec::new();

    let events = markdoc::events::keep_field_line_breaks(markdoc::events::fix_task_items(
        markdoc::parse::events(markdown),
    ));
    for event in events {
        match event {
            Event::Start(tag) => {
                start_tag(tag, &mut stack, &mut inline_style, &mut inline_style_stack)
            }
            Event::End(tag) => end_tag(
                tag,
                &mut stack,
                &mut inline_style,
                &mut inline_style_stack,
                chart_occurrences,
            ),
            // Track-changes marks style the text between them; other HTML shows as text.
            Event::InlineHtml(text) if markdoc::track::mark(&text).is_some() => {
                use markdoc::track::Mark;
                match markdoc::track::mark(&text) {
                    Some(Mark::InsOpen) => {
                        push_inline_style(&mut inline_style, &mut inline_style_stack, |style| {
                            style.inserted = true;
                        })
                    }
                    Some(Mark::DelOpen) => {
                        push_inline_style(&mut inline_style, &mut inline_style_stack, |style| {
                            style.deleted = true;
                        })
                    }
                    _ => {
                        if let Some(previous) = inline_style_stack.pop() {
                            inline_style = previous;
                        }
                    }
                }
            }
            Event::Text(text) | Event::InlineHtml(text) | Event::Html(text) => {
                append_text(&mut stack, text.as_ref(), &inline_style);
            }
            Event::Code(text) => {
                let mut style = inline_style.clone();
                style.code = true;
                append_text(&mut stack, text.as_ref(), &style);
            }
            Event::InlineMath(text) => {
                math::append_math(&mut stack, text.as_ref(), false, &inline_style)
            }
            Event::DisplayMath(text) => {
                math::append_math(&mut stack, text.as_ref(), true, &inline_style)
            }
            // CommonMark：软换行是一个空格（由预览按宽度折行），硬换行才换行。
            Event::SoftBreak => append_text(&mut stack, " ", &inline_style),
            Event::HardBreak => append_text(&mut stack, "\n", &inline_style),
            Event::Rule => append_block(&mut stack, MarkdownBlock::Rule),
            Event::FootnoteReference(note) => {
                append_text(&mut stack, &format!("[^{note}]"), &inline_style)
            }
            Event::TaskListMarker(checked) => set_current_task_marker(&mut stack, checked),
        }
    }

    match stack.pop() {
        Some(BlockContext::Document(blocks)) => blocks,
        _ => Vec::new(),
    }
}

fn split_yaml_front_matter(markdown: &str) -> Option<(Option<String>, &str)> {
    let first_line_end = markdown.find('\n')?;
    let first_line = markdown[..first_line_end].trim_end_matches('\r');
    if first_line != "---" {
        return None;
    }

    let mut offset = first_line_end + 1;
    while offset < markdown.len() {
        let line_start = offset;
        let line_end = markdown[offset..]
            .find('\n')
            .map(|index| offset + index + 1)
            .unwrap_or(markdown.len());
        let line = markdown[line_start..line_end].trim_end_matches(['\r', '\n']);
        if line == "---" {
            return Some((
                Some(markdown[..line_end].to_string()),
                &markdown[line_end..],
            ));
        }
        offset = line_end;
    }

    None
}

fn start_tag(
    tag: Tag<'_>,
    stack: &mut Vec<BlockContext>,
    inline_style: &mut InlineStyle,
    inline_style_stack: &mut Vec<InlineStyle>,
) {
    match tag {
        Tag::Paragraph => stack.push(BlockContext::Paragraph(Vec::new())),
        Tag::Heading { level, .. } => stack.push(BlockContext::Heading {
            level: heading_level(level),
            spans: Vec::new(),
        }),
        Tag::List(start) => stack.push(BlockContext::List(MarkdownList {
            start,
            items: Vec::new(),
        })),
        Tag::Item => stack.push(BlockContext::Item(MarkdownListItem::default())),
        Tag::BlockQuote(_) => stack.push(BlockContext::Quote(Vec::new())),
        Tag::CodeBlock(kind) => stack.push(BlockContext::CodeBlock {
            language: code_block_language(kind),
            text: String::new(),
        }),
        Tag::FootnoteDefinition(label) => stack.push(BlockContext::FootnoteDefinition {
            label: label.to_string(),
            blocks: Vec::new(),
        }),
        Tag::Table(alignments) => stack.push(BlockContext::Table {
            alignments: alignments
                .into_iter()
                .map(table_alignment_from_pulldown)
                .collect(),
            headers: Vec::new(),
            rows: Vec::new(),
            in_head: false,
        }),
        Tag::TableHead => {
            if let Some(BlockContext::Table { in_head, .. }) = stack.last_mut() {
                *in_head = true;
            }
        }
        Tag::TableRow => stack.push(BlockContext::TableRow(Vec::new())),
        Tag::TableCell => stack.push(BlockContext::TableCell(Vec::new())),
        Tag::Emphasis => push_inline_style(inline_style, inline_style_stack, |style| {
            style.emphasis = true;
        }),
        Tag::Strong => push_inline_style(inline_style, inline_style_stack, |style| {
            style.strong = true;
        }),
        Tag::Strikethrough => push_inline_style(inline_style, inline_style_stack, |style| {
            style.strikethrough = true;
        }),
        Tag::Link { dest_url, .. } => {
            let url = dest_url.to_string();
            push_inline_style(inline_style, inline_style_stack, move |style| {
                style.link = Some(url);
            });
        }
        Tag::Image { dest_url, .. } => {
            let url = dest_url.to_string();
            push_inline_style(inline_style, inline_style_stack, move |style| {
                style.image = Some(url);
            });
        }
        Tag::HtmlBlock
        | Tag::DefinitionList
        | Tag::DefinitionListTitle
        | Tag::DefinitionListDefinition
        | Tag::MetadataBlock(_)
        // 以下由 markdoc 未开启的扩展产生，不会出现。
        | Tag::ContainerBlock(..)
        | Tag::Highlight
        | Tag::Superscript
        | Tag::Subscript => {}
    }
}

fn end_tag(
    tag: TagEnd,
    stack: &mut Vec<BlockContext>,
    inline_style: &mut InlineStyle,
    inline_style_stack: &mut Vec<InlineStyle>,
    chart_occurrences: &mut ChartOccurrences,
) {
    match tag {
        TagEnd::Paragraph => {
            if let Some(BlockContext::Paragraph(spans)) = stack.pop()
                && !spans.is_empty()
            {
                append_block(stack, paragraph_or_image(spans));
            }
        }
        TagEnd::Heading(_) => {
            if let Some(BlockContext::Heading { level, spans }) = stack.pop()
                && !spans.is_empty()
            {
                append_block(stack, MarkdownBlock::Heading { level, spans });
            }
        }
        TagEnd::List(_) => {
            if let Some(BlockContext::List(list)) = stack.pop() {
                append_block(stack, MarkdownBlock::List(list));
            }
        }
        TagEnd::Item => {
            if let Some(BlockContext::Item(item)) = stack.pop()
                && let Some(BlockContext::List(list)) = stack.last_mut()
            {
                list.items.push(item);
            }
        }
        TagEnd::BlockQuote(_) => {
            if let Some(BlockContext::Quote(blocks)) = stack.pop() {
                append_block(stack, MarkdownBlock::Quote(blocks));
            }
        }
        TagEnd::CodeBlock => {
            if let Some(BlockContext::CodeBlock { language, text }) = stack.pop() {
                let block = match language {
                    Some(info) if chart_block::is_chart_fence(&info) => {
                        MarkdownBlock::Chart(chart_occurrences.block(&info, text))
                    }
                    Some(info) if math::is_math_fence(&info) => math::math_block(text),
                    Some(info) if markdoc::tikz::is_tikz_fence(&info) => tikz::tikz_block(text),
                    Some(info) if markdoc::typst::is_typst_fence(&info) => typst::typst_block(text),
                    Some(info) if crate::workspace::markdown_diagram::is_diagram_fence(&info) => {
                        MarkdownBlock::Diagram(
                            crate::workspace::markdown_diagram::DiagramBlock::new(
                                chart_occurrences.id(&info, &text),
                                &info,
                                text,
                            ),
                        )
                    }
                    language => MarkdownBlock::CodeBlock { language, text },
                };
                append_block(stack, block);
            }
        }
        TagEnd::FootnoteDefinition => {
            if let Some(BlockContext::FootnoteDefinition { label, blocks }) = stack.pop() {
                append_block(stack, MarkdownBlock::FootnoteDefinition { label, blocks });
            }
        }
        TagEnd::Table => {
            if let Some(BlockContext::Table {
                alignments,
                headers,
                rows,
                ..
            }) = stack.pop()
            {
                append_block(
                    stack,
                    MarkdownBlock::Table(MarkdownTable {
                        alignments,
                        headers,
                        rows,
                    }),
                );
            }
        }
        TagEnd::TableHead => {
            if let Some(BlockContext::Table { in_head, .. }) = stack.last_mut() {
                *in_head = false;
            }
        }
        TagEnd::TableRow => {
            if let Some(BlockContext::TableRow(cells)) = stack.pop()
                && let Some(BlockContext::Table {
                    headers,
                    rows,
                    in_head,
                    ..
                }) = stack.last_mut()
            {
                if *in_head {
                    *headers = cells;
                } else {
                    rows.push(cells);
                }
            }
        }
        TagEnd::TableCell => {
            if let Some(BlockContext::TableCell(spans)) = stack.pop() {
                match stack.last_mut() {
                    Some(BlockContext::TableRow(cells)) => cells.push(spans),
                    Some(BlockContext::Table {
                        headers, in_head, ..
                    }) if *in_head => headers.push(spans),
                    _ => {}
                }
            }
        }
        TagEnd::Emphasis
        | TagEnd::Strong
        | TagEnd::Strikethrough
        | TagEnd::Link
        | TagEnd::Image => {
            if let Some(previous) = inline_style_stack.pop() {
                *inline_style = previous;
            }
        }
        TagEnd::HtmlBlock
        | TagEnd::DefinitionList
        | TagEnd::DefinitionListTitle
        | TagEnd::DefinitionListDefinition
        | TagEnd::MetadataBlock(_)
        // 以下由 markdoc 未开启的扩展产生，不会出现。
        | TagEnd::ContainerBlock(_)
        | TagEnd::Highlight
        | TagEnd::Superscript
        | TagEnd::Subscript => {}
    }
}

/// 将纯图片段落提升为图片 block，混排内容仍按普通段落显示 alt 文本。
///
/// 适用场景：CommonMark 的 `![alt](path)`。示例：单图段落 -> Image block。
fn paragraph_or_image(spans: Vec<InlineSpan>) -> MarkdownBlock {
    let source = spans
        .first()
        .and_then(|span| span.style.image.as_ref())
        .cloned();
    let pure_image = source.as_ref().is_some_and(|source| {
        spans
            .iter()
            .all(|span| span.style.image.as_deref() == Some(source.as_str()))
    });
    if pure_image {
        MarkdownBlock::Image {
            source: source.unwrap_or_default(),
            alt: spans.iter().map(|span| span.text.as_str()).collect(),
            path: None,
            image: None,
        }
    } else {
        MarkdownBlock::Paragraph(spans)
    }
}

fn push_inline_style(
    inline_style: &mut InlineStyle,
    inline_style_stack: &mut Vec<InlineStyle>,
    mutate: impl FnOnce(&mut InlineStyle),
) {
    inline_style_stack.push(inline_style.clone());
    mutate(inline_style);
}

fn append_text(stack: &mut [BlockContext], text: &str, style: &InlineStyle) {
    if text.is_empty() {
        return;
    }

    if let Some(BlockContext::CodeBlock { text: content, .. }) = stack.last_mut() {
        content.push_str(text);
        return;
    }

    // A reference written out is a link of its own; the text of a link belongs to that link.
    let pieces = match style.link {
        Some(_) => vec![(0..text.len(), false)],
        None => markdoc::refs::pieces(text),
    };
    for (range, reference) in pieces {
        let text = text[range].to_string();
        let mut style = style.clone();
        if reference {
            style.link = Some(text.clone());
        }
        let math = None;
        append_span(stack, InlineSpan { text, style, math });
    }
}

/// 把一个行内段加到当前上下文（段落、标题、单元格；紧凑列表项等块上下文里接到末尾段落）。
/// 示例：紧凑列表项里的 `$x$` -> 列表项的段落里多一个公式段。
fn append_span(stack: &mut [BlockContext], span: InlineSpan) {
    match stack.last_mut() {
        Some(BlockContext::Paragraph(spans)) | Some(BlockContext::Heading { spans, .. }) => {
            spans.push(span);
        }
        Some(BlockContext::TableCell(spans)) => spans.push(span),
        Some(BlockContext::Document(blocks))
        | Some(BlockContext::Item(MarkdownListItem { blocks, .. }))
        | Some(BlockContext::Quote(blocks))
        | Some(BlockContext::FootnoteDefinition { blocks, .. }) => {
            append_span_to_blocks(blocks, span)
        }
        _ => {}
    }
}

fn append_block(stack: &mut [BlockContext], block: MarkdownBlock) {
    match stack.last_mut() {
        Some(BlockContext::Document(blocks))
        | Some(BlockContext::Item(MarkdownListItem { blocks, .. }))
        | Some(BlockContext::Quote(blocks))
        | Some(BlockContext::FootnoteDefinition { blocks, .. }) => blocks.push(block),
        _ => {}
    }
}

fn append_span_to_blocks(blocks: &mut Vec<MarkdownBlock>, span: InlineSpan) {
    if let Some(MarkdownBlock::Paragraph(spans)) = blocks.last_mut() {
        spans.push(span);
    } else {
        blocks.push(MarkdownBlock::Paragraph(vec![span]));
    }
}

fn set_current_task_marker(stack: &mut [BlockContext], checked: bool) {
    if let Some(BlockContext::Item(item)) = stack
        .iter_mut()
        .rev()
        .find(|context| matches!(context, BlockContext::Item(_)))
    {
        item.checked = Some(checked);
    }
}

fn render_blocks(
    ui: &mut Ui,
    blocks: &[MarkdownBlock],
    width: f32,
    mode: theme::ThemeMode,
    depth: usize,
    heading_offsets: &mut Vec<f32>,
    origin_y: f32,
    ctx: &mut PreviewRenderContext<'_, '_>,
    metrics: Option<&mut MarkdownRenderMetrics>,
) {
    render_blocks_range(
        ui,
        blocks,
        0..=blocks.len().saturating_sub(1),
        width,
        mode,
        depth,
        heading_offsets,
        origin_y,
        ctx,
        metrics,
    );
}

fn render_blocks_range(
    ui: &mut Ui,
    blocks: &[MarkdownBlock],
    range: std::ops::RangeInclusive<usize>,
    width: f32,
    mode: theme::ThemeMode,
    depth: usize,
    heading_offsets: &mut Vec<f32>,
    origin_y: f32,
    ctx: &mut PreviewRenderContext<'_, '_>,
    mut metrics: Option<&mut MarkdownRenderMetrics>,
) {
    if blocks.is_empty() {
        return;
    }
    let start = *range.start();
    let end = (*range.end()).min(blocks.len() - 1);
    for index in start..=end {
        let block = &blocks[index];
        let block_top = (ui.cursor().top() - origin_y).max(0.0);
        match block {
            MarkdownBlock::Paragraph(spans) => {
                render_inline(
                    ui,
                    spans,
                    width,
                    BODY_SIZE,
                    false,
                    Align::LEFT,
                    mode,
                    ctx.math,
                );
            }
            MarkdownBlock::Heading { level, spans } => {
                ui.add_space(if *level == 1 { 4.0 } else { 2.0 });
                heading_offsets.push((ui.cursor().top() - origin_y).max(0.0));
                render_inline(
                    ui,
                    spans,
                    width,
                    heading_size(*level),
                    true,
                    Align::LEFT,
                    mode,
                    ctx.math,
                );
            }
            MarkdownBlock::List(list) => {
                render_list(ui, list, width, mode, depth, heading_offsets, origin_y, ctx);
            }
            MarkdownBlock::CodeBlock { language, text } => {
                render_code_block(ui, language.as_deref(), text, width, mode);
            }
            MarkdownBlock::Table(table) => {
                render_table(ui, table, width, mode, ctx.math);
            }
            MarkdownBlock::Quote(children) => {
                render_quote(
                    ui,
                    children,
                    width,
                    mode,
                    depth,
                    heading_offsets,
                    origin_y,
                    ctx,
                );
            }
            MarkdownBlock::FootnoteDefinition { label, blocks } => {
                render_footnote_definition(
                    ui,
                    label,
                    blocks,
                    width,
                    mode,
                    depth,
                    heading_offsets,
                    origin_y,
                    ctx,
                );
            }
            MarkdownBlock::Rule => {
                ui.separator();
            }
            MarkdownBlock::Image {
                source, alt, image, ..
            } => render_image(ui, source, alt, *image, width, mode),
            MarkdownBlock::Chart(chart) => match ctx.charts.as_deref_mut() {
                Some(charts) => markdown_chart::render_chart_block(ui, chart, width, mode, charts),
                None => render_code_block(ui, Some("chart"), &chart.source, width, mode),
            },
            MarkdownBlock::Diagram(diagram) => {
                ui.push_id(("markdown-diagram", diagram.id), |ui| {
                    crate::workspace::markdown_diagram::render_diagram_block(
                        ui,
                        diagram,
                        width,
                        mode,
                        ctx.charts.as_deref_mut(),
                    );
                });
            }
            MarkdownBlock::Layout(block) => layout::render_layout(
                ui,
                block,
                width,
                mode,
                depth,
                heading_offsets,
                origin_y,
                ctx,
            ),
            MarkdownBlock::Math(block) => {
                math_block::render_math_block(ui, block, BODY_SIZE, width, mode, ctx.math);
            }
            MarkdownBlock::Tikz(block) => {
                tikz_block::render_tikz_block(ui, block, BODY_SIZE, width, mode, ctx.tikz);
            }
            MarkdownBlock::Typst(block) => {
                typst_block::render_typst_block(
                    ui,
                    block,
                    BODY_SIZE,
                    width,
                    mode,
                    ctx.typst,
                    ctx.typst_notice,
                );
            }
        }

        let mut block_bottom = (ui.cursor().top() - origin_y).max(block_top);
        if index + 1 < blocks.len() {
            ui.add_space(block_spacing(block));
            block_bottom = (ui.cursor().top() - origin_y).max(block_bottom);
        }
        if let Some(metrics) = metrics.as_deref_mut() {
            metrics.block_tops.push(block_top);
            metrics.block_bottoms.push(block_bottom);
        }
    }
}

/// 正文字号（point）；公式按它缩放（每 TeX pt = 字号 / 10 point）。
const BODY_SIZE: f32 = 15.0;

fn block_spacing(block: &MarkdownBlock) -> f32 {
    match block {
        MarkdownBlock::Paragraph(_) => 8.0,
        MarkdownBlock::Heading { .. } => 10.0,
        MarkdownBlock::List(_) => 6.0,
        MarkdownBlock::CodeBlock { .. } | MarkdownBlock::Math(_) => 10.0,
        MarkdownBlock::Table(_) => 12.0,
        MarkdownBlock::Image { .. }
        | MarkdownBlock::Chart(_)
        | MarkdownBlock::Diagram(_)
        | MarkdownBlock::Tikz(_)
        | MarkdownBlock::Typst(_)
        | MarkdownBlock::Layout(_) => 12.0,
        MarkdownBlock::Quote(_)
        | MarkdownBlock::FootnoteDefinition { .. }
        | MarkdownBlock::Rule => 8.0,
    }
}

/// 绘制已加载图片，加载期间保持稳定占位高度。
///
/// 适用场景：GUI Markdown preview。示例：宽图 -> 等比缩到内容宽度。
fn render_image(
    ui: &mut Ui,
    source: &str,
    alt: &str,
    image: Option<LocalImageRef>,
    width: f32,
    mode: theme::ThemeMode,
) {
    if let Some(image) = image {
        let original = Vec2::new(image.width as f32, image.height as f32);
        let max_height = 640.0_f32.min(ui.available_height().max(160.0));
        let scale = (width / original.x)
            .min(max_height / original.y)
            .clamp(0.01, 1.0);
        ui.add(egui::Image::new((image.texture_id, original * scale)));
        if !alt.trim().is_empty() {
            ui.label(RichText::new(alt).small().color(theme::muted_for(mode)));
        }
        return;
    }
    Frame::new()
        .fill(theme::bg_for(mode).gamma_multiply(1.15))
        .stroke(Stroke::new(1.0, theme::muted_for(mode).gamma_multiply(0.5)))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_SM))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width(width.min(360.0));
            ui.label(
                RichText::new(if alt.trim().is_empty() { source } else { alt })
                    .color(theme::muted_for(mode)),
            );
        });
}

/// 有序列表序号列宽。
const ORDERED_MARKER_WIDTH: f32 = 34.0;
/// 任务复选框列宽。
const TASK_MARKER_WIDTH: f32 = 22.0;

fn render_list(
    ui: &mut Ui,
    list: &MarkdownList,
    width: f32,
    mode: theme::ThemeMode,
    depth: usize,
    heading_offsets: &mut Vec<f32>,
    origin_y: f32,
    ctx: &mut PreviewRenderContext<'_, '_>,
) {
    let has_tasks = list.items.iter().any(|item| item.checked.is_some());
    let marker_width = if has_tasks && list.start.is_some() {
        // 有序任务列表：序号 + 复选框（`1. [x] done` -> `1. ☑ done`）。
        ORDERED_MARKER_WIDTH + TASK_MARKER_WIDTH
    } else if has_tasks {
        TASK_MARKER_WIDTH
    } else if list.start.is_some() {
        ORDERED_MARKER_WIDTH
    } else {
        18.0
    };
    let gap = 8.0;
    let text_width = (width - marker_width - gap).max(80.0);
    for (number, item) in (list.start.unwrap_or(1)..).zip(&list.items) {
        ui.horizontal_top(|ui| {
            ui.set_width(width);
            draw_list_marker(
                ui,
                list.start.map(|_| number),
                item.checked,
                depth,
                marker_width,
                mode,
            );
            ui.add_space(gap);
            ui.vertical(|ui| {
                ui.set_width(text_width);
                render_blocks(
                    ui,
                    &item.blocks,
                    text_width,
                    mode,
                    depth + 1,
                    heading_offsets,
                    origin_y,
                    ctx,
                    None,
                );
            });
        });
    }
}

fn draw_list_marker(
    ui: &mut Ui,
    number: Option<u64>,
    checked: Option<bool>,
    depth: usize,
    width: f32,
    mode: theme::ThemeMode,
) {
    let height = ui.text_style_height(&egui::TextStyle::Body).max(18.0);
    if let Some(checked) = checked {
        let mut width = width;
        if let Some(number) = number {
            ui.add_sized(
                [ORDERED_MARKER_WIDTH, height],
                Label::new(
                    RichText::new(format!("{number}."))
                        .color(theme::primary_for(mode))
                        .size(14.0),
                ),
            );
            width = (width - ORDERED_MARKER_WIDTH).max(TASK_MARKER_WIDTH);
        }
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
        let side = 13.0;
        let box_rect = egui::Rect::from_center_size(rect.center(), Vec2::splat(side));
        ui.painter().rect(
            box_rect,
            egui::CornerRadius::same(3),
            if checked {
                theme::primary_for(mode).gamma_multiply(0.25)
            } else {
                Color32::TRANSPARENT
            },
            Stroke::new(1.2, theme::primary_for(mode)),
            egui::StrokeKind::Outside,
        );
        if checked {
            ui.painter().line_segment(
                [
                    box_rect.left_center() + Vec2::new(3.0, 0.0),
                    box_rect.center() + Vec2::new(-1.0, 4.0),
                ],
                Stroke::new(1.4, theme::primary_for(mode)),
            );
            ui.painter().line_segment(
                [
                    box_rect.center() + Vec2::new(-1.0, 4.0),
                    box_rect.right_top() + Vec2::new(-2.5, 3.0),
                ],
                Stroke::new(1.4, theme::primary_for(mode)),
            );
        }
        return;
    }

    if let Some(number) = number {
        ui.add_sized(
            [width, height],
            Label::new(
                RichText::new(format!("{number}."))
                    .color(theme::primary_for(mode))
                    .size(14.0),
            ),
        );
        return;
    }

    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    let center = rect.center();
    let radius = 3.7;
    let color = theme::primary_for(mode);
    if depth == 0 {
        ui.painter().circle_filled(center, radius, color);
    } else {
        ui.painter().circle(
            center,
            radius,
            Color32::TRANSPARENT,
            Stroke::new(1.1, color),
        );
    }
}

fn render_table(
    ui: &mut Ui,
    table: &MarkdownTable,
    width: f32,
    mode: theme::ThemeMode,
    math: Option<&MathPaint<'_>>,
) {
    let columns = table_column_count(table);
    if columns == 0 {
        return;
    }

    let table_width = width.max(120.0);
    let column_widths = table_column_widths(table_width, columns);
    let padding = Vec2::new(10.0, 7.0);
    let border = theme::muted_for(mode).gamma_multiply(0.45);
    let header_fill = theme::bg_for(mode).gamma_multiply(1.35);

    let header_height = table_row_height(
        ui,
        &table.headers,
        &column_widths,
        true,
        padding,
        mode,
        math,
    );
    let body_heights = table
        .rows
        .iter()
        .map(|row| table_row_height(ui, row, &column_widths, false, padding, mode, math))
        .collect::<Vec<_>>();
    let total_height = header_height + body_heights.iter().sum::<f32>();

    let (outer_rect, _) =
        ui.allocate_exact_size(Vec2::new(table_width, total_height), egui::Sense::hover());
    let painter = ui.painter();

    painter.rect(
        outer_rect,
        egui::CornerRadius::same(theme::RADIUS_SM),
        Color32::TRANSPARENT,
        Stroke::new(1.0, border),
        egui::StrokeKind::Outside,
    );

    let header_rect = Rect::from_min_max(
        outer_rect.left_top(),
        Pos2::new(outer_rect.right(), outer_rect.top() + header_height),
    );
    painter.rect_filled(
        header_rect,
        egui::CornerRadius::same(theme::RADIUS_SM),
        header_fill,
    );

    let mut y = outer_rect.top();
    render_table_row(
        ui,
        table,
        &table.headers,
        &column_widths,
        Rect::from_min_max(
            Pos2::new(outer_rect.left(), y),
            Pos2::new(outer_rect.right(), y + header_height),
        ),
        true,
        padding,
        mode,
        math,
    );
    y += header_height;

    for (row, row_height) in table.rows.iter().zip(body_heights.iter().copied()) {
        render_table_row(
            ui,
            table,
            row,
            &column_widths,
            Rect::from_min_max(
                Pos2::new(outer_rect.left(), y),
                Pos2::new(outer_rect.right(), y + row_height),
            ),
            false,
            padding,
            mode,
            math,
        );
        y += row_height;
    }

    let stroke = Stroke::new(1.0, border);
    let mut x = outer_rect.left();
    for width in column_widths.iter().take(columns.saturating_sub(1)) {
        x += *width;
        painter.line_segment(
            [
                Pos2::new(x, outer_rect.top()),
                Pos2::new(x, outer_rect.bottom()),
            ],
            stroke,
        );
    }

    let mut y = outer_rect.top() + header_height;
    painter.line_segment(
        [
            Pos2::new(outer_rect.left(), y),
            Pos2::new(outer_rect.right(), y),
        ],
        stroke,
    );
    for row_height in body_heights {
        y += row_height;
        painter.line_segment(
            [
                Pos2::new(outer_rect.left(), y),
                Pos2::new(outer_rect.right(), y),
            ],
            stroke,
        );
    }
}

fn render_table_row(
    ui: &Ui,
    table: &MarkdownTable,
    cells: &[Vec<InlineSpan>],
    column_widths: &[f32],
    row_rect: Rect,
    header: bool,
    padding: Vec2,
    mode: theme::ThemeMode,
    math: Option<&MathPaint<'_>>,
) {
    let mut x = row_rect.left();
    for (index, column_width) in column_widths.iter().enumerate() {
        let cell_rect = Rect::from_min_max(
            Pos2::new(x, row_rect.top()),
            Pos2::new(x + column_width, row_rect.bottom()),
        );
        render_table_cell(
            ui,
            cells.get(index).map(Vec::as_slice).unwrap_or(&[]),
            cell_rect,
            header,
            table_alignment(table, index),
            padding,
            mode,
            math,
        );
        x += column_width;
    }
}

fn render_table_cell(
    ui: &Ui,
    spans: &[InlineSpan],
    rect: Rect,
    header: bool,
    alignment: Align,
    padding: Vec2,
    mode: theme::ThemeMode,
    math: Option<&MathPaint<'_>>,
) {
    let mut spans = spans.to_vec();
    if header {
        for span in &mut spans {
            span.style.strong = true;
        }
    }

    let content_rect = rect.shrink2(padding);
    let (job, inline_math) = inline_layout_job(
        &spans,
        content_rect.width(),
        14.0,
        false,
        alignment,
        mode,
        ui,
        math,
    );
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let painter = ui.painter().with_clip_rect(rect);
    let text_pos = Pos2::new(
        content_rect.left(),
        content_rect.center().y - galley.size().y * 0.5,
    );
    painter.galley(text_pos, galley.clone(), theme::text_for(mode));
    if let Some(math) = math {
        math_inline::paint_struts(ui, &painter, math, text_pos, &galley, &inline_math.struts);
    }
}

fn table_column_count(table: &MarkdownTable) -> usize {
    table.headers.len()
}

fn table_column_widths(width: f32, columns: usize) -> Vec<f32> {
    if columns == 0 {
        return Vec::new();
    }

    let base = (width / columns as f32).floor().max(72.0);
    let mut widths = vec![base; columns];
    let used = base * columns as f32;
    if let Some(last) = widths.last_mut() {
        *last += (width - used).max(0.0);
    }
    widths
}

fn table_row_height(
    ui: &Ui,
    cells: &[Vec<InlineSpan>],
    column_widths: &[f32],
    header: bool,
    padding: Vec2,
    mode: theme::ThemeMode,
    math: Option<&MathPaint<'_>>,
) -> f32 {
    let content_height = column_widths
        .iter()
        .enumerate()
        .map(|(index, column_width)| {
            let mut spans = cells.get(index).cloned().unwrap_or_default();
            if header {
                for span in &mut spans {
                    span.style.strong = true;
                }
            }
            let inner_width = (*column_width - padding.x * 2.0).max(48.0);
            let (job, _) = inline_layout_job(
                &spans,
                inner_width,
                14.0,
                false,
                Align::LEFT,
                mode,
                ui,
                math,
            );
            ui.fonts_mut(|fonts| fonts.layout_job(job)).size().y
        })
        .fold(0.0, f32::max);

    (content_height + padding.y * 2.0).max(36.0)
}

fn table_alignment(table: &MarkdownTable, index: usize) -> Align {
    match table
        .alignments
        .get(index)
        .copied()
        .unwrap_or(TableAlignment::None)
    {
        TableAlignment::None | TableAlignment::Left => Align::LEFT,
        TableAlignment::Center => Align::Center,
        TableAlignment::Right => Align::RIGHT,
    }
}

fn table_alignment_from_pulldown(alignment: Alignment) -> TableAlignment {
    match alignment {
        Alignment::None => TableAlignment::None,
        Alignment::Left => TableAlignment::Left,
        Alignment::Center => TableAlignment::Center,
        Alignment::Right => TableAlignment::Right,
    }
}

/// 段落 / 标题的行内排版。含公式且有公式状态时先自己排出 galley（交给 `Label` 原样显示），
/// 再按 strut 位置叠画公式、给出错的公式源码挂悬停说明；否则照旧交给 `Label` 排版。
///
/// 示例：`a $x^2$ b` -> 一个 Label，`a ` 与 ` b` 之间画 `x^2`。
fn render_inline(
    ui: &mut Ui,
    spans: &[InlineSpan],
    width: f32,
    size: f32,
    heading: bool,
    alignment: Align,
    mode: theme::ThemeMode,
    math: Option<&MathPaint<'_>>,
) {
    if spans.is_empty() {
        return;
    }

    let (mut job, inline_math) =
        inline_layout_job(spans, width, size, heading, alignment, mode, ui, math);
    let references = spans.iter().any(|span| reference(span).is_some());
    if !has_typeset_math(spans, math) && !references {
        ui.add(Label::new(job).wrap());
        return;
    }
    // 与 `Label::new(job).wrap()` 在纵向布局里的排法相同：按可用宽度折行。
    job.wrap.max_width = ui.available_width();
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let label = Label::new(galley.clone());
    let response = ui.add(if references {
        label.sense(egui::Sense::click())
    } else {
        label
    });
    let origin = match galley.job.halign {
        Align::LEFT => response.rect.left_top(),
        Align::Center => response.rect.center_top(),
        Align::RIGHT => response.rect.right_top(),
    };
    if references
        && let Some(pointer) = response.hover_pos()
        && let Some(link) = reference_at(spans, &galley, pointer - origin)
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if response.clicked() {
            reference_link::click(ui.ctx(), link);
        }
    }
    if let Some(math) = math
        && ui.is_rect_visible(response.rect)
    {
        math_inline::paint_struts(ui, ui.painter(), math, origin, &galley, &inline_math.struts);
    }
    if let Some(pointer) = response.hover_pos()
        && let Some(note) = inline_math.note_at(galley.cursor_from_pos(pointer - origin).index.0)
    {
        response.on_hover_text_at_pointer(note.to_string());
    }
}

/// The reference gsdv opens itself that a span is, if it is one. Example: a link to "docs/x.md" ->
/// that; to "https://x" -> None.
fn reference(span: &InlineSpan) -> Option<&str> {
    let link = span.style.link.as_deref()?;
    markdoc::refs::opens(link).then_some(link)
}

/// The reference under `at` (from the text's origin). Example: over "docs/x.md" -> that.
fn reference_at<'a>(spans: &'a [InlineSpan], galley: &egui::Galley, at: Vec2) -> Option<&'a str> {
    // Beside a line's end the nearest cursor is still in the text: ask for the row's own extent.
    let row = galley
        .rows
        .iter()
        .find(|row| row.rect().contains(at.to_pos2()));
    row?;
    let index = galley.cursor_from_pos(at).index.0;
    let mut start = 0;
    spans.iter().find_map(|span| {
        let end = start + span.text.chars().count();
        let inside = (start..end).contains(&index);
        start = end;
        reference(span).filter(|_| inside)
    })
}

/// 这串行内段要不要按公式排（有公式段，且有公式状态可查）。
/// 示例：`a $x$`、有状态 -> `true`；没有状态（workflow 片段预览）-> `false`，公式显示源码。
fn has_typeset_math(spans: &[InlineSpan], math: Option<&MathPaint<'_>>) -> bool {
    math.is_some() && spans.iter().any(|span| span.math.is_some())
}

/// 行内段 -> `LayoutJob`，外加公式的 strut 与说明（见 `markdown_preview_math::append_math_span`）。
/// 含公式的段落里所有段 `valign = Center`、不 break_anywhere（strut 像一个词，不与后面的标点断开），
/// 正文里偶然出现的 strut 字符换成 U+FFFD，保证 strut 字形与公式一一对应。
fn inline_layout_job<'s>(
    spans: &'s [InlineSpan],
    width: f32,
    size: f32,
    heading: bool,
    alignment: Align,
    mode: theme::ThemeMode,
    ui: &Ui,
    math: Option<&MathPaint<'_>>,
) -> (LayoutJob, math::InlineMath<'s>) {
    let math_paragraph = has_typeset_math(spans, math);
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    job.wrap.break_anywhere = !math_paragraph && should_break_anywhere(spans);
    job.break_on_newline = true;
    job.halign = alignment;
    let mut inline_math = math::InlineMath::default();

    for span in spans {
        if let (Some(formula), Some(paint)) = (span.math, math) {
            math::append_math_span(
                &mut job,
                span,
                formula,
                paint,
                size,
                heading,
                mode,
                ui,
                &mut inline_math,
            );
            continue;
        }
        // 没有公式状态时公式段按行内代码显示源码。
        let code = span.style.code || span.math.is_some();
        let mut format = TextFormat {
            font_id: if code {
                FontId::new(
                    (size - 1.0).max(11.0),
                    span_font_family(ui, true, span.style.strong || heading),
                )
            } else {
                FontId::new(
                    size,
                    span_font_family(ui, false, span.style.strong || heading),
                )
            },
            color: if code && !(heading || span.style.link.is_some()) {
                inline_code_text_color(mode)
            } else {
                span_color(span, heading, mode)
            },
            italics: span.style.emphasis,
            background: if code {
                inline_code_background(mode, ui.visuals().code.bg_color)
            } else {
                Color32::TRANSPARENT
            },
            ..Default::default()
        };

        if span.style.link.is_some() {
            format.underline = Stroke::new(1.0, theme::primary_for(mode));
        }
        if span.style.strikethrough {
            format.strikethrough = Stroke::new(1.0, theme::muted_for(mode));
        }
        // Track changes: insertions green, deletions red with a line through them.
        if span.style.inserted {
            format.color = theme::success_for(mode);
        }
        if span.style.deleted {
            format.color = theme::danger_for(mode);
            format.strikethrough = Stroke::new(1.0, theme::danger_for(mode));
        }
        if math_paragraph {
            format.valign = Align::Center;
            job.append(
                &span.text.replace(math_inline::STRUT_CHAR, "\u{FFFD}"),
                0.0,
                format,
            );
        } else {
            job.append(&span.text, 0.0, format);
        }
    }

    (job, inline_math)
}

/// 行内段的字体族：代码用等宽，粗体 / 标题用粗体族；Markdown 字体族没装时退回 egui 内置族。
/// 示例：`(code: false, strong: true)` -> Markdown 粗体族。
fn span_font_family(ui: &Ui, code: bool, strong: bool) -> egui::FontFamily {
    let preferred = match (code, strong) {
        (true, true) => theme::markdown_strong_monospace_font_family(),
        (true, false) => theme::markdown_monospace_font_family(),
        (false, true) => theme::markdown_strong_font_family(),
        (false, false) => theme::markdown_body_font_family(),
    };
    available_font_family(
        ui,
        preferred,
        if code {
            egui::FontFamily::Monospace
        } else {
            egui::FontFamily::Proportional
        },
    )
}

/// 非代码行内段的文字颜色（公式也用它）：标题与链接主色，粗体偏主色，其余正文色。
/// 示例：标题里的段 -> `theme::primary_for(mode)`。
fn span_color(span: &InlineSpan, heading: bool, mode: theme::ThemeMode) -> Color32 {
    if heading || span.style.link.is_some() {
        theme::primary_for(mode)
    } else if span.style.strong {
        strong_text_color(mode)
    } else {
        theme::markdown_text_for(mode)
    }
}

fn strong_text_color(mode: theme::ThemeMode) -> Color32 {
    match mode {
        theme::ThemeMode::Light => mix_color(
            theme::markdown_text_for(mode),
            theme::primary_for(mode),
            0.16,
        ),
        theme::ThemeMode::Dark => mix_color(
            theme::markdown_text_for(mode),
            theme::primary_for(mode),
            0.18,
        ),
    }
}

fn inline_code_text_color(mode: theme::ThemeMode) -> Color32 {
    match mode {
        theme::ThemeMode::Light => mix_color(
            theme::markdown_text_for(mode),
            theme::primary_for(mode),
            0.22,
        ),
        theme::ThemeMode::Dark => mix_color(
            theme::markdown_text_for(mode),
            theme::primary_for(mode),
            0.24,
        ),
    }
}

fn inline_code_background(mode: theme::ThemeMode, fallback_code_bg: Color32) -> Color32 {
    let tint = match mode {
        theme::ThemeMode::Light => 0.08,
        theme::ThemeMode::Dark => 0.10,
    };
    mix_color(fallback_code_bg, theme::primary_for(mode), tint)
}

fn mix_color(from: Color32, to: Color32, amount: f32) -> Color32 {
    let amount = amount.clamp(0.0, 1.0);
    let inverse = 1.0 - amount;
    Color32::from_rgba_premultiplied(
        (from.r() as f32 * inverse + to.r() as f32 * amount).round() as u8,
        (from.g() as f32 * inverse + to.g() as f32 * amount).round() as u8,
        (from.b() as f32 * inverse + to.b() as f32 * amount).round() as u8,
        (from.a() as f32 * inverse + to.a() as f32 * amount).round() as u8,
    )
}

fn available_font_family(
    ui: &Ui,
    preferred: egui::FontFamily,
    fallback: egui::FontFamily,
) -> egui::FontFamily {
    match &preferred {
        egui::FontFamily::Name(_) => {
            let available = ui.fonts(|fonts| fonts.families().contains(&preferred));
            if available { preferred } else { fallback }
        }
        _ => preferred,
    }
}

fn should_break_anywhere(spans: &[InlineSpan]) -> bool {
    let text = spans
        .iter()
        .map(|span| span.text.as_str())
        .collect::<String>();
    let has_cjk = text.chars().any(is_cjk);
    let has_whitespace = text.chars().any(char::is_whitespace);
    has_cjk && !has_whitespace
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0x3040..=0x30FF
            | 0xAC00..=0xD7AF
    )
}

pub(crate) fn render_code_block(
    ui: &mut Ui,
    language: Option<&str>,
    text: &str,
    width: f32,
    mode: theme::ThemeMode,
) {
    Frame::new()
        .fill(ui.visuals().code.bg_color)
        .stroke(Stroke::new(
            1.0,
            theme::muted_for(mode).gamma_multiply(0.45),
        ))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_SM))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width((width - 20.0).max(80.0));
            if let Some(language) = language.filter(|language| !language.is_empty()) {
                ui.label(
                    RichText::new(language)
                        .font(FontId::new(11.0, theme::markdown_monospace_font_family()))
                        .size(11.0)
                        .color(theme::muted_for(mode)),
                );
                ui.add_space(4.0);
            }
            ui.add(
                Label::new(
                    RichText::new(text.trim_end_matches('\n'))
                        .font(FontId::new(13.0, theme::markdown_monospace_font_family()))
                        .size(13.0)
                        .color(theme::text_for(mode)),
                )
                .wrap(),
            );
        });
}

fn render_quote(
    ui: &mut Ui,
    children: &[MarkdownBlock],
    width: f32,
    mode: theme::ThemeMode,
    depth: usize,
    heading_offsets: &mut Vec<f32>,
    origin_y: f32,
    ctx: &mut PreviewRenderContext<'_, '_>,
) {
    ui.horizontal_top(|ui| {
        let marker_left = ui.cursor().left();
        ui.add_space(4.0);
        ui.add_space(10.0);
        let content = ui.vertical(|ui| {
            let child_width = (width - 14.0).max(80.0);
            ui.set_width(child_width);
            render_blocks(
                ui,
                children,
                child_width,
                mode,
                depth,
                heading_offsets,
                origin_y,
                ctx,
                None,
            );
        });
        let rect = quote_marker_rect(marker_left, content.response.rect);
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::same(2),
            theme::primary_for(mode).gamma_multiply(0.6),
        );
    });
}

fn quote_marker_rect(left: f32, content_rect: Rect) -> Rect {
    Rect::from_min_max(
        Pos2::new(left, content_rect.top()),
        Pos2::new(left + 4.0, content_rect.bottom()),
    )
}

fn render_footnote_definition(
    ui: &mut Ui,
    label: &str,
    blocks: &[MarkdownBlock],
    width: f32,
    mode: theme::ThemeMode,
    depth: usize,
    heading_offsets: &mut Vec<f32>,
    origin_y: f32,
    ctx: &mut PreviewRenderContext<'_, '_>,
) {
    ui.horizontal_top(|ui| {
        ui.add_sized(
            [34.0, ui.text_style_height(&egui::TextStyle::Body).max(18.0)],
            Label::new(
                RichText::new(format!("[^{label}]"))
                    .font(FontId::new(12.0, theme::markdown_monospace_font_family()))
                    .size(12.0)
                    .color(theme::muted_for(mode)),
            ),
        );
        ui.add_space(8.0);
        ui.vertical(|ui| {
            let child_width = (width - 42.0).max(80.0);
            ui.set_width(child_width);
            render_blocks(
                ui,
                blocks,
                child_width,
                mode,
                depth + 1,
                heading_offsets,
                origin_y,
                ctx,
                None,
            );
        });
    });
}

fn heading_size(level: u8) -> f32 {
    match level {
        1 => 25.0,
        2 => 21.0,
        3 => 18.0,
        4 => 16.0,
        _ => 15.0,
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

fn code_block_language(kind: CodeBlockKind<'_>) -> Option<String> {
    match kind {
        CodeBlockKind::Indented => None,
        CodeBlockKind::Fenced(language) => {
            let language = language.trim();
            (!language.is_empty()).then(|| language.to_string())
        }
    }
}

#[path = "markdown_preview_layout.rs"]
mod layout;

#[path = "markdown_preview_math.rs"]
mod math;
pub(crate) use math::{
    MathBlock, MathSource, MathSpan, collect_math, error_note, number_math_from, too_large_note,
};

#[path = "markdown_preview_tikz.rs"]
mod tikz;
pub(crate) use tikz::{TikzBlock, collect_tikz, number_tikz_from};

#[path = "markdown_preview_typst.rs"]
mod typst;
pub(crate) use typst::{TypstBlock, collect_typst, number_typst_from};

#[cfg(test)]
#[path = "markdown_preview_test.rs"]
mod markdown_preview_test;
