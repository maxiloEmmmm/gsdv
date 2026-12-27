//! Live Panel 块的固有宽度：内容变化时由 model 测量一次，排版（[`super::canvas`]）只读结果。
//!
//! 单位是 spec px（8px = 1 终端列）：文字按显示列宽换算，TUI 与 GUI 用同一份结果。
//! 块的固有宽度是它可读所需的最小宽度；视口更窄时画布向右延伸，内容不被压缩。
//! md 要整篇解析，在后台跑 [`markdown_natural`]（结果经 `AppEvent` 写回）；其余块在 model 里同步测量，
//! log / table 追加只测新行。

use super::model::PanelBlock;
use super::protocol::BlockKind;
use super::sync::markdown_text;
use pulldown_cmark::{CodeBlockKind, Event, Tag, TagEnd};
use termframe::text::{ansi_display_width, display_width};

/// 一列文字对应的 px。
const PX_PER_COLUMN: u32 = super::canvas::PX_PER_COLUMN;
/// 段落的可读下限（px，40 列）：可以换行，但不窄于它。
pub const PROSE_MIN_PX: u32 = 320;
/// 逐行内容（代码、日志、步骤）参与宽度的最长行（列）：更长的行在块内换行 / 裁剪。
pub const LINE_MAX_COLUMNS: usize = 120;
/// 表格列间距（列）：table 块两列空格，Markdown 表格 ` │ `，取较宽的。
const TABLE_GAP_COLUMNS: usize = 3;
/// 没声明 `width` 的图表的可读下限（px）。
pub const CHART_MIN_PX: u32 = 320;
/// mermaid / g6 图的可读下限（px）：大图在视口里平移浏览。
pub const DIAGRAM_MIN_PX: u32 = 320;
/// 图片块的下限（px）。
pub const IMAGE_MIN_PX: u32 = 240;
/// 日志块的下限（px）。
pub const LOG_MIN_PX: u32 = 320;
/// 进度条的下限（px）。
pub const PROGRESS_MIN_PX: u32 = 160;
/// stat 卡片的下限（px）。
pub const STAT_MIN_PX: u32 = 120;
/// 卡片 / 代码框左右内边距与边框之和（px；GUI 小卡片左右各 12pt 加 1pt 边框，取整到 4 列）。
pub const FRAME_PAD_PX: u32 = 32;
/// 步骤图标与间距（列）。
const STEP_ICON_COLUMNS: usize = 4;
/// 进度百分比（`" 100%"`）的列数。
const PERCENT_COLUMNS: usize = 6;

/// 块内容的固有宽度。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlockMeasure {
    /// 最小可读宽度（spec px）；容器为 0，由 canvas 按子块推导。
    pub natural: u32,
}

/// 列数换成 px。示例：`40` -> 320。
fn px(columns: usize) -> u32 {
    u32::try_from(columns)
        .unwrap_or(u32::MAX)
        .saturating_mul(PX_PER_COLUMN)
}

/// 完整测量一个块（不含子块）；md 只给 O(1) 的下限，整篇测量见 [`markdown_job`]。
///
/// 适用场景：块创建、`set`。
/// 示例：两列表格 `["name","latency"]`、行 `["a","3"]` -> natural (4+3+7)*8+32 = 144；md `"hi"` -> 16。
pub fn measure(block: &PanelBlock) -> BlockMeasure {
    let natural = match &block.kind {
        // 后台结果回来之前的下限：按字节数估计，不超过段落下限。
        BlockKind::Md(md) => px(markdown_text(md, block).len()).min(PROSE_MIN_PX),
        BlockKind::Chart(chart) => chart
            .spec
            .get("width")
            .and_then(|width| width.as_f64())
            .filter(|width| width.is_finite() && *width > 0.0)
            .map_or(CHART_MIN_PX, spec_px),
        BlockKind::Progress(progress) => progress
            .label
            .as_deref()
            .map_or(0, |label| px(display_width(label) + PERCENT_COLUMNS))
            .max(PROGRESS_MIN_PX),
        BlockKind::Stat(stat) => {
            // 数值用大字号，按两倍列宽算。
            let value = display_width(&stat.value) * 2
                + stat
                    .delta
                    .as_deref()
                    .map_or(0, |delta| display_width(delta) + 2);
            let label = stat.label.as_deref().map_or(0, display_width);
            (px(value.max(label)) + FRAME_PAD_PX).max(STAT_MIN_PX)
        }
        BlockKind::Log(_) => log_natural(0, block_log_lines(block)),
        BlockKind::Table(table) => {
            let rows = std::iter::once(&table.columns).chain(table_rows(block));
            table_natural(0, rows)
        }
        BlockKind::Steps(steps) => steps
            .items
            .iter()
            .map(|item| px(display_width(&item.text).min(LINE_MAX_COLUMNS) + STEP_ICON_COLUMNS))
            .max()
            .unwrap_or(0),
        BlockKind::Image(_) => IMAGE_MIN_PX,
        BlockKind::Row(_) | BlockKind::Col(_) => 0,
    };
    BlockMeasure { natural }
}

/// md 块需要后台测量的文本：内联文本或已读到的文件内容；空文本、文件还没读到时为 `None`。
///
/// 适用场景：md 内容变化后派发后台测量。示例：`text: "# Plan"` -> `Some("# Plan")`。
pub fn markdown_job(block: &PanelBlock) -> Option<String> {
    let BlockKind::Md(md) = &block.kind else {
        return None;
    };
    let text = match (&md.file, &block.file_text) {
        (Some(_), Some(text)) => text,
        (Some(_), None) => return None,
        (None, _) => &md.text,
    };
    (!text.is_empty()).then(|| text.clone())
}

/// 追加后增量加宽：log 只看新行、table 只看新行（被挤出缓冲的旧行不收窄，下次完整测量时更新）；
/// md 保持上一次的宽度，等后台测量结果。
///
/// 适用场景：`append` 的高频路径。示例：log 新增一行 200 列 -> natural 升到 120 列上限。
pub fn widen_after_append(block: &mut PanelBlock, appended: usize) {
    match &block.kind {
        BlockKind::Log(_) => {
            let lines = block_log_lines(block);
            let skip = lines.len().saturating_sub(appended);
            let natural = log_natural(block.measure.natural, lines.skip(skip));
            block.measure.natural = natural;
        }
        BlockKind::Table(_) => {
            let rows = table_rows(block);
            let skip = rows.len().saturating_sub(appended);
            block.measure.natural = table_natural(block.measure.natural, rows.skip(skip));
        }
        BlockKind::Md(_) => {}
        _ => block.measure = measure(block),
    }
}

/// spec 声明的 px 夹到块宽上限。示例：`640.4` -> 640。
fn spec_px(width: f64) -> u32 {
    (width.round() as u32).clamp(1, super::canvas::MAX_BLOCK_WIDTH_PX)
}

/// log 缓冲的行（不是 log 块时为空）。
fn block_log_lines(block: &PanelBlock) -> std::collections::vec_deque::Iter<'_, String> {
    static EMPTY: std::collections::VecDeque<String> = std::collections::VecDeque::new();
    match &block.buffer {
        super::model::BlockBuffer::Log(lines) => lines.iter(),
        _ => EMPTY.iter(),
    }
}

/// table 缓冲的行（不是 table 块时为空）。
fn table_rows(block: &PanelBlock) -> std::collections::vec_deque::Iter<'_, Vec<String>> {
    static EMPTY: std::collections::VecDeque<Vec<String>> = std::collections::VecDeque::new();
    match &block.buffer {
        super::model::BlockBuffer::Table(rows) => rows.iter(),
        _ => EMPTY.iter(),
    }
}

/// log 宽度：最长行（去掉 ANSI，夹到上限）加内边距，不低于下限。
///
/// 示例：已有 320、新行 60 列 -> 60*8+32 = 512。
fn log_natural<'a>(current: u32, lines: impl Iterator<Item = &'a String>) -> u32 {
    let longest = lines
        .map(|line| ansi_display_width(line).min(LINE_MAX_COLUMNS))
        .max()
        .unwrap_or(0);
    current.max(px(longest) + FRAME_PAD_PX).max(LOG_MIN_PX)
}

/// table 块宽度：最宽的一行加内边距，不超过段落下限：放不下时单元格折行，和段落一样不把画布撑宽。
///
/// 示例：已有 0、行 `["a", "3"]` -> (1+3+1)*8+32 = 72；一格 90 列 -> [`PROSE_MIN_PX`]。
fn table_natural<'a>(current: u32, rows: impl Iterator<Item = &'a Vec<String>>) -> u32 {
    let widest = rows.filter(|row| !row.is_empty()).map(|row| {
        let text = row.iter().map(|cell| display_width(cell)).sum::<usize>();
        px(text + TABLE_GAP_COLUMNS * (row.len() - 1)) + FRAME_PAD_PX
    });
    widest.max().unwrap_or(0).max(current).min(PROSE_MIN_PX)
}

/// Markdown 的固有宽度：段落与表格取 min(最长的一行, 下限)（都会折行），代码块取最长行，
/// ```` ```chart ```` 取 spec `width`（没有时取图表下限），mermaid / g6 取图下限。
/// 公式与 TUI 一致按占位 `[公式@gui]` 计宽：行内公式在行内，块公式独占一行（标题、单元格里按行内）；
/// ```` ```tikz ```` 图块、```` ```typst ```` 块同理按独占一行的占位 `[TikZ@gui]` / `[Typst@gui]` 计宽
/// （`markdoc::fence::gui_only_placeholder`）。
/// GUI 排好的公式宽度不回写：测量只归 model 一处（TUI / GUI 共用，排版结果是 GUI 的派生状态）；
/// 行内公式在 GUI 里像单词一样折行，段落贡献本来就夹在 [`PROSE_MIN_PX`]；比块宽的块公式在块内横向滚动。
///
/// 整篇解析，只在后台调用。示例：一段短文字 `"hi"` -> 16；带 `"width": 640` 的 ```` ```chart ```` -> 640；
/// `"$x$"` -> 10 列 = 80。
pub fn markdown_natural(text: &str) -> u32 {
    let mut prose = 0_usize;
    let mut inline = 0_usize;
    let mut figures = 0_u32;
    let mut code: Option<(String, String)> = None;
    // 在表格里：这一行已有的宽度（列）；单元格都会折行，按行计入段落。
    let mut row: Option<usize> = None;
    // 在标题里：块公式按行内计宽（与 TUI 渲染一致）。
    let mut in_heading = false;
    let math = display_width(markdoc::math::MATH_PLACEHOLDER);
    for event in markdoc::parse::events(text) {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                let info = match kind {
                    CodeBlockKind::Fenced(info) => info.to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                code = Some((info, String::new()));
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((info, source)) = code.take() {
                    if let Some(placeholder) = markdoc::fence::gui_only_placeholder(&info) {
                        prose = prose.max(display_width(placeholder));
                    } else {
                        figures = figures.max(fence_natural(&info, &source));
                    }
                }
            }
            Event::Text(text) if code.is_some() => {
                if let Some((_, source)) = code.as_mut() {
                    source.push_str(&text);
                }
            }
            Event::Start(Tag::TableHead | Tag::TableRow) => row = Some(0),
            Event::End(TagEnd::TableHead | TagEnd::TableRow) => {
                prose = prose.max(row.take().unwrap_or(0));
            }
            Event::End(TagEnd::TableCell) => {
                if let Some(width) = &mut row {
                    *width += std::mem::take(&mut inline) + TABLE_GAP_COLUMNS;
                }
            }
            Event::Text(text) | Event::Code(text) => inline += display_width(&text),
            // 脚注引用按渲染出的 `[^label]` 计宽，脚注定义按行首前缀 `[^label]: ` 计宽。
            Event::FootnoteReference(label) => inline += display_width(&label) + 3,
            Event::Start(Tag::FootnoteDefinition(label)) => inline += display_width(&label) + 5,
            Event::Start(Tag::Heading { .. }) => in_heading = true,
            Event::InlineMath(_) => inline += math,
            Event::DisplayMath(_) if in_heading || row.is_some() => inline += math,
            Event::DisplayMath(_) => {
                prose = prose.max(inline).max(math);
                inline = 0;
            }
            Event::SoftBreak => inline += 1,
            Event::End(TagEnd::Heading(_)) => {
                prose = prose.max(inline);
                inline = 0;
                in_heading = false;
            }
            Event::HardBreak | Event::End(TagEnd::Paragraph | TagEnd::Item) => {
                prose = prose.max(inline);
                inline = 0;
            }
            _ => {}
        }
    }
    prose = prose.max(inline);
    px(prose).min(PROSE_MIN_PX).max(figures)
}

/// 围栏块的宽度：chart 按 spec `width`，mermaid / g6 按图下限，其余按最长行（夹到上限）加内边距。
///
/// 示例：`("rust", "fn main() {}\n")` -> 12*8+32 = 128。
fn fence_natural(info: &str, source: &str) -> u32 {
    if crate::chart_block::is_chart_fence(info) {
        return crate::chart_block::spec_size_hint(source)
            .width
            .filter(|width| *width > 0.0)
            .map_or(CHART_MIN_PX, spec_px);
    }
    if crate::diagram_block::is_diagram_fence(info) {
        return DIAGRAM_MIN_PX;
    }
    let longest = source
        .lines()
        .map(|line| {
            // 制表符按 4 列算（display_width 把控制字符记为 0 列）。
            let tabs = line.bytes().filter(|byte| *byte == b'\t').count();
            (display_width(line) + tabs * 4).min(LINE_MAX_COLUMNS)
        })
        .max()
        .unwrap_or(0);
    px(longest) + FRAME_PAD_PX
}
