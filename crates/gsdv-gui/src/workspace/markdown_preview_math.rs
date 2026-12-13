//! 预览里的公式：解析时把 `$…$` / `$$…$$` / ```` ```math ```` 变成公式段与公式块并编号，
//! 收集交给排版服务的公式，行内排版时把公式段变成 strut（排好的）或源码（排版中、出错）。
//!
//! 编号只在 [`number_math`] 一处决定（文档顺序）；[`collect_math`] 按编号排序，与遍历顺序无关。

use super::{
    BlockContext, InlineSpan, InlineStyle, MarkdownBlock, append_block, append_span,
    paragraph_or_image, span_color, span_font_family,
};
use crate::workspace::markdown_math::MathView;
use crate::workspace::math_inline::{self, Strut};
use crate::workspace::math_paint::{FormulaSource, MathPaint};
use crate::workspace::math_raster::{self, MAX_FORMULA_PIXELS};
use crate::workspace::theme;
use eframe::egui::{Align, Color32, FontId, TextFormat, Ui, text::LayoutJob};
use std::ops::Range;
use texmath::{MathError, Mode};

/// 公式段：行内公式，或放在行内的块公式（标题、表格单元格里的 `$$…$$`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MathSpan {
    /// 文档内公式序号（[`number_math`]）。
    pub(crate) ordinal: usize,
    /// 来自 `$$…$$`：以 `\displaystyle` 行内排。
    pub(crate) display: bool,
}

/// 公式块（独占一块、居中）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MathBlock {
    /// 文档内公式序号（[`number_math`]）。
    pub(crate) ordinal: usize,
    /// LaTeX 源码。
    pub(crate) source: String,
}

/// 交给排版服务的一条公式。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MathSource {
    /// 文档内公式序号。
    pub(crate) ordinal: usize,
    /// texmath 的输入（行内的块公式已加 `\displaystyle `）。
    pub(crate) source: String,
    /// 行内或块。
    pub(crate) mode: Mode,
}

/// 解析到一条公式：行内公式、以及放不下块的位置（标题、表格单元格）里的块公式成为公式段；
/// 其余块公式成为 [`MarkdownBlock::Math`]，出现在段落中间时段落在此断开、后文另起段落。
/// 示例：`前文 $$\frac{a}{b}$$ 后文` -> 段落 `前文 ` + 公式块 + 段落 ` 后文`；`面积 $x^2$` -> 段落里的公式段。
pub(super) fn append_math(
    stack: &mut Vec<BlockContext>,
    source: &str,
    display: bool,
    inline_style: &InlineStyle,
) {
    let block_parent = matches!(
        stack.last(),
        Some(
            BlockContext::Paragraph(_)
                | BlockContext::Document(_)
                | BlockContext::Item(_)
                | BlockContext::Quote(_)
                | BlockContext::FootnoteDefinition { .. }
        )
    );
    if !display || !block_parent {
        append_span(
            stack,
            InlineSpan {
                text: source.to_string(),
                style: inline_style.clone(),
                math: Some(MathSpan {
                    ordinal: 0,
                    display,
                }),
            },
        );
        return;
    }
    let block = math_block(source.to_string());
    // 段落里的块公式：先收起前文段落，块之后为后文开一个新段落（结束时为空则不输出）。
    if let Some(BlockContext::Paragraph(_)) = stack.last() {
        if let Some(BlockContext::Paragraph(spans)) = stack.pop()
            && !spans.is_empty()
        {
            append_block(stack, paragraph_or_image(spans));
        }
        append_block(stack, block);
        stack.push(BlockContext::Paragraph(Vec::new()));
    } else {
        append_block(stack, block);
    }
}

/// 还没编号的公式块。示例：`math_block("x".into())` -> `Math(MathBlock { ordinal: 0, source: "x" })`。
pub(super) fn math_block(source: String) -> MarkdownBlock {
    MarkdownBlock::Math(MathBlock { ordinal: 0, source })
}

/// ```` ```math ```` 围栏是公式块。示例：`"math"` -> `true`；`"mathematica"` -> `false`。
pub(super) fn is_math_fence(info: &str) -> bool {
    info.split_whitespace().next() == Some("math")
}

/// 按文档顺序给全部公式（段与块，含列表、表格、引用、脚注、布局里的）编号 0、1、2……
/// 示例：`$a$` 段落 + `$$b$$` 块 -> 段 0、块 1。
pub(crate) fn number_math(blocks: &mut [MarkdownBlock]) {
    number_math_from(blocks, 0);
}

/// 从 `first` 起给全部公式重新编号，返回下一个序号：多份解析结果拼成一份公式文档时用
/// （Live Panel 的 md 块按面板顺序接着编号）。
/// 示例：两条公式的块、`first = 3` -> 序号 3、4，返回 5。
pub(crate) fn number_math_from(blocks: &mut [MarkdownBlock], first: usize) -> usize {
    let mut next = first;
    number_blocks(blocks, &mut next);
    next
}

/// [`number_math`] 的递归部分。
fn number_blocks(blocks: &mut [MarkdownBlock], next: &mut usize) {
    for block in blocks {
        match block {
            MarkdownBlock::Paragraph(spans) | MarkdownBlock::Heading { spans, .. } => {
                number_spans(spans, next)
            }
            MarkdownBlock::Table(table) => {
                for cell in table
                    .headers
                    .iter_mut()
                    .chain(table.rows.iter_mut().flatten())
                {
                    number_spans(cell, next);
                }
            }
            MarkdownBlock::Math(block) => block.ordinal = take_ordinal(next),
            MarkdownBlock::List(list) => {
                for item in &mut list.items {
                    number_blocks(&mut item.blocks, next);
                }
            }
            MarkdownBlock::Quote(children)
            | MarkdownBlock::FootnoteDefinition {
                blocks: children, ..
            } => number_blocks(children, next),
            MarkdownBlock::Layout(layout) => {
                for children in layout.children_mut() {
                    number_blocks(children, next);
                }
            }
            MarkdownBlock::CodeBlock { .. }
            | MarkdownBlock::Image { .. }
            | MarkdownBlock::Chart(_)
            | MarkdownBlock::Diagram(_)
            | MarkdownBlock::Tikz(_)
            | MarkdownBlock::Typst(_)
            | MarkdownBlock::Rule => {}
        }
    }
}

/// 给一串行内段里的公式段编号。
fn number_spans(spans: &mut [InlineSpan], next: &mut usize) {
    for span in spans {
        if let Some(math) = &mut span.math {
            math.ordinal = take_ordinal(next);
        }
    }
}

/// 取下一个序号。示例：`next = 2` -> 返回 2，`next` 变成 3。
fn take_ordinal(next: &mut usize) -> usize {
    *next += 1;
    *next - 1
}

/// 全部公式，按编号排序（排版服务按这个顺序在同一个 LaTeX 文档里排）。
/// 示例：`# $$a$$` 标题 + `$b$` -> `[("\displaystyle a", Inline), ("b", Inline)]`。
pub(crate) fn collect_math(blocks: &[MarkdownBlock]) -> Vec<MathSource> {
    let mut out = Vec::new();
    collect_blocks(blocks, &mut out);
    out.sort_by_key(|source| source.ordinal);
    out
}

/// [`collect_math`] 的递归部分。
fn collect_blocks(blocks: &[MarkdownBlock], out: &mut Vec<MathSource>) {
    for block in blocks {
        match block {
            MarkdownBlock::Paragraph(spans) | MarkdownBlock::Heading { spans, .. } => {
                collect_spans(spans, out)
            }
            MarkdownBlock::Table(table) => {
                for cell in table.headers.iter().chain(table.rows.iter().flatten()) {
                    collect_spans(cell, out);
                }
            }
            MarkdownBlock::Math(block) => out.push(MathSource {
                ordinal: block.ordinal,
                source: block.source.clone(),
                mode: Mode::Display,
            }),
            MarkdownBlock::List(list) => {
                for item in &list.items {
                    collect_blocks(&item.blocks, out);
                }
            }
            MarkdownBlock::Quote(children)
            | MarkdownBlock::FootnoteDefinition {
                blocks: children, ..
            } => collect_blocks(children, out),
            MarkdownBlock::Layout(layout) => {
                for children in layout.children() {
                    collect_blocks(children, out);
                }
            }
            MarkdownBlock::CodeBlock { .. }
            | MarkdownBlock::Image { .. }
            | MarkdownBlock::Chart(_)
            | MarkdownBlock::Diagram(_)
            | MarkdownBlock::Tikz(_)
            | MarkdownBlock::Typst(_)
            | MarkdownBlock::Rule => {}
        }
    }
}

/// 收集一串行内段里的公式段。
fn collect_spans(spans: &[InlineSpan], out: &mut Vec<MathSource>) {
    for span in spans {
        if let Some(math) = span.math {
            out.push(MathSource {
                ordinal: math.ordinal,
                source: if math.display {
                    format!("\\displaystyle {}", span.text)
                } else {
                    span.text.clone()
                },
                mode: Mode::Inline,
            });
        }
    }
}

/// 行内排版里公式的产物：strut（按出现顺序）与源码段的悬停说明。
#[derive(Default)]
pub(crate) struct InlineMath<'s> {
    /// 每个 strut 对应的公式（与 galley 里 strut 字形的顺序一致）。
    pub(crate) struts: Vec<Strut<'s>>,
    /// 出错 / 不可用 / 太大的公式源码在 `job.text` 里的字符范围与说明。
    pub(crate) notes: Vec<(Range<usize>, String)>,
}

impl InlineMath<'_> {
    /// 字符下标 `index` 落在哪条说明里。示例：说明范围 `2..6`，`index = 3` -> 这条说明。
    pub(crate) fn note_at(&self, index: usize) -> Option<&str> {
        self.notes
            .iter()
            .find(|(range, _)| range.start <= index && index <= range.end)
            .map(|(_, text)| text.as_str())
    }
}

/// 把一个公式段加进行内排版：排好的成为 strut；排版中显示淡色源码，未写完再加 `…`；
/// 出错、太大（光栅超过像素上限）显示红色源码，不可用显示淡色源码，三者记下悬停说明。
/// 所有段 `valign = Center`。
/// 示例：排好的 `x^2`（正文 15pt）-> 一个宽 `wd × 1.5` 的 strut；`\frac{a}{` 未写完 -> `\frac{a}{…`。
pub(super) fn append_math_span<'s>(
    job: &mut LayoutJob,
    span: &'s InlineSpan,
    math: MathSpan,
    paint: &MathPaint<'_>,
    size: f32,
    heading: bool,
    mode: theme::ThemeMode,
    ui: &Ui,
    out: &mut InlineMath<'s>,
) {
    let source_format = |color: Color32| TextFormat {
        font_id: FontId::new(
            (size - 1.0).max(11.0),
            span_font_family(ui, true, span.style.strong || heading),
        ),
        color,
        background: super::inline_code_background(mode, ui.visuals().code.bg_color),
        valign: Align::Center,
        ..Default::default()
    };
    let muted = theme::muted_for(mode);
    let mut noted = |job: &mut LayoutJob, color: Color32, note: String| {
        let start = job.text.chars().count();
        job.append(&span.text, 0.0, source_format(color));
        let end = job.text.chars().count();
        out.notes.push((start..end, note));
    };
    match paint.state.view(math.ordinal) {
        MathView::Ready(formula) => {
            let scale = size / 10.0;
            let ppp = ui.ctx().pixels_per_point();
            if let Some(pixels) = math_raster::too_large(formula.size(scale), ppp, paint.max_side) {
                noted(job, theme::danger_for(mode), too_large_note(pixels));
                return;
            }
            let body_font = FontId::new(
                size,
                span_font_family(ui, false, span.style.strong || heading),
            );
            let strut = Strut {
                formula: formula.clone(),
                source: FormulaSource {
                    ordinal: math.ordinal,
                    source: &span.text,
                    display: math.display,
                },
                scale,
                body: math_inline::body_metrics(ui.ctx(), body_font),
                color: span_color(span, heading, mode),
            };
            math_inline::append_strut(job, &strut);
            out.struts.push(strut);
        }
        MathView::Pending => job.append(&span.text, 0.0, source_format(muted)),
        MathView::Failed(MathError::Incomplete(_)) => {
            job.append(&format!("{}…", span.text), 0.0, source_format(muted))
        }
        MathView::Failed(error) => noted(job, theme::danger_for(mode), error_note(error)),
        MathView::Unavailable(reason) => noted(
            job,
            muted,
            format!("formula rendering unavailable: {reason}"),
        ),
    }
}

/// 太大的公式的说明。示例：`20000000` -> `"formula too large: 20000000 px (limit 16777216 px)"`。
pub(crate) fn too_large_note(pixels: u64) -> String {
    format!("formula too large: {pixels} px (limit {MAX_FORMULA_PIXELS} px)")
}

/// 错误的悬停说明：`! 消息`、帮助行、`at col N`；Fatal 加上文档定义已重置。
/// 示例：Error `Undefined control sequence` 在 4 -> `"! Undefined control sequence\nat col 4"`。
pub(crate) fn error_note(error: &MathError) -> String {
    let diagnostic = error.diagnostic();
    let mut note = format!("! {}", diagnostic.message);
    for line in diagnostic
        .help
        .iter()
        .filter(|line| !line.trim().is_empty())
    {
        note.push('\n');
        note.push_str(line);
    }
    note.push_str(&format!("\nat col {}", diagnostic.position));
    if matches!(error, MathError::Fatal(_)) {
        note.push_str("\ndocument definitions were reset");
    }
    note
}
