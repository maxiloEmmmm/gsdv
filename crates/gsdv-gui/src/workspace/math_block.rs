//! 块公式（`$$…$$`、```` ```math ````）在预览里的显示：排好的居中画（比内容宽时可横向滚动），
//! 排版中 / 未写完显示淡色源码，出错或太大（像素超上限）显示错误框（标题是消息，源码从出错位置起加下划线）。

use crate::workspace::figure_click;
use crate::workspace::markdown_math::MathView;
use crate::workspace::markdown_preview::{
    MathBlock, error_note, render_code_block, too_large_note,
};
use crate::workspace::math_paint::{self, Formula, FormulaSource, MathPaint};
use crate::workspace::math_raster;
use crate::workspace::theme;
use eframe::egui::{
    self, Color32, FontId, Frame, Label, Margin, Pos2, RichText, Sense, Stroke, TextFormat, Ui,
    Vec2, text::LayoutJob,
};
use std::sync::Arc;
use texmath::MathError;

/// 块公式上下各留的空白（point）。
const DISPLAY_PADDING: f32 = 4.0;

/// texmath 排块公式的行宽（TeX pt）：导言区 `article` 10pt 的 `\linewidth`。TeX 在这一行里居中公式、
/// 把编号放到行的右端；盒子的宽只到公式（或编号）的右端，所以居中的是这一行而不是盒子。
const DISPLAY_LINE_WIDTH_PT: f32 = 345.0;

/// 画一个块公式；`size` 是正文字号（每 TeX pt = `size / 10` point），`math` 为 `None` 时按代码块显示源码。
/// 示例：排好的 `\int_0^1 f` -> 在 `width` 内水平居中的公式。
pub(crate) fn render_math_block(
    ui: &mut Ui,
    block: &MathBlock,
    size: f32,
    width: f32,
    mode: theme::ThemeMode,
    math: Option<&MathPaint<'_>>,
) {
    let Some(math) = math else {
        render_code_block(ui, Some("math"), &block.source, width, mode);
        return;
    };
    match math.state.view(block.ordinal) {
        MathView::Ready(formula) => {
            let natural = formula.size(1.0);
            let (_, ink) = ink_of(natural.width);
            let natural = Vec2::new(ink, natural.height + natural.depth);
            let scale = math.scale(size / 10.0, natural);
            let ppp = ui.ctx().pixels_per_point();
            match math_raster::too_large(formula.size(scale), ppp, math.max_side) {
                Some(pixels) => render_error(
                    ui,
                    &block.source,
                    &too_large_note(pixels),
                    0,
                    None,
                    width,
                    mode,
                ),
                None => render_display(ui, math, block, formula, scale, width, mode),
            }
        }
        MathView::Pending => render_source(ui, &block.source, "", width, mode),
        MathView::Failed(MathError::Incomplete(_)) => {
            render_source(ui, &block.source, "…", width, mode)
        }
        MathView::Failed(error) => {
            let diagnostic = error.diagnostic();
            render_error(
                ui,
                &block.source,
                &diagnostic.message,
                diagnostic.position,
                Some(error_note(error)),
                width,
                mode,
            )
        }
        MathView::Unavailable(reason) => egui_antd::hint(
            render_source(ui, &block.source, "", width, mode),
            &format!("formula rendering unavailable: {reason}"),
        ),
    };
}

/// Where the formula begins in the line it was set in and how wide it is, from the width of its box
/// (which ends at the formula's right end), in TeX pt. Example: 202 -> (143, 59); wider than the line
/// -> (0, all of it).
fn ink_of(width: f32) -> (f32, f32) {
    let indent = (DISPLAY_LINE_WIDTH_PT - width).clamp(0.0, (width - 1.0).max(0.0));
    (indent, width - indent)
}

/// 排好的块公式：TeX 排它的那一行（[`DISPLAY_LINE_WIDTH_PT`]，公式已在行内居中）在 `width` 内居中；
/// 比 `width` 宽时放进横向滚动区，左对齐。
/// 示例：正文 15pt（行宽 517.5）、`width` 800 -> 行左端距左边 141.25。
fn render_display(
    ui: &mut Ui,
    math: &MathPaint<'_>,
    block: &MathBlock,
    formula: &Arc<Formula>,
    scale: f32,
    width: f32,
    mode: theme::ThemeMode,
) -> egui::Response {
    let box_size = formula.size(scale);
    let height = box_size.height + box_size.depth + 2.0 * DISPLAY_PADDING;
    // Enlarged, the line it was set in is wider than the screen: center what is on it.
    let (indent, ink) = ink_of(box_size.width / scale);
    let line_width = match math.full {
        Some(_) => ink * scale,
        None => (DISPLAY_LINE_WIDTH_PT * scale).max(box_size.width),
    };
    let indent = match math.full {
        Some(full) => {
            ui.add_space(((full.y - height) * 0.5).max(0.0));
            indent * scale
        }
        None => 0.0,
    };
    let color = theme::markdown_text_for(mode);
    let source = FormulaSource {
        ordinal: block.ordinal,
        source: &block.source,
        display: true,
    };
    let paint = |ui: &mut Ui, area_width: f32| {
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(area_width, height), Sense::click());
        if response.clicked() && math.full.is_none() {
            figure_click::note_fence(ui.ctx(), "math", &block.source);
        }
        if ui.is_rect_visible(rect) {
            let left = rect.left() + ((area_width - line_width) * 0.5).max(0.0) - indent;
            let baseline = rect.top() + DISPLAY_PADDING + box_size.height;
            math_paint::paint_formula(
                ui,
                ui.painter(),
                math,
                formula,
                Pos2::new(left, baseline),
                scale,
                color,
                source,
            );
        }
        response
    };
    if line_width <= width {
        return paint(ui, width);
    }
    egui_antd::AntScrollArea::horizontal()
        .id_salt(("markdown-math-display", block.ordinal))
        .max_width(width)
        .show(ui, |ui| paint(ui, line_width))
        .inner
}

/// 淡色等宽源码块（排版中、未写完、资源不可用），`suffix` 接在源码后面（未写完时是 `…`）。
/// 示例：`render_source(ui, "\\frac{a}{", "…", 600, mode)` -> 一块淡色的 `\frac{a}{…`。
fn render_source(
    ui: &mut Ui,
    source: &str,
    suffix: &str,
    width: f32,
    mode: theme::ThemeMode,
) -> egui::Response {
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
            ui.add(
                Label::new(
                    RichText::new(format!("{}{suffix}", source.trim_end_matches('\n')))
                        .font(FontId::new(13.0, theme::markdown_monospace_font_family()))
                        .color(theme::muted_for(mode)),
                )
                .wrap(),
            );
        })
        .response
}

/// 出错（或太大）的块公式：错误框，标题 `formula error · 消息`，等宽源码从 `position` 起加下划线；
/// 有 `note` 时悬停显示（帮助与列号）。
/// 示例：`\frac{a}{b}}` -> 标题 `formula error · Too many }'s`，最后的 `}` 带下划线。
fn render_error(
    ui: &mut Ui,
    source: &str,
    message: &str,
    position: usize,
    note: Option<String>,
    width: f32,
    mode: theme::ThemeMode,
) -> egui::Response {
    let danger = theme::danger_for(mode);
    let response = Frame::new()
        .fill(danger.gamma_multiply(0.08))
        .stroke(Stroke::new(1.0, danger.gamma_multiply(0.45)))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_SM))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width((width - 22.0).max(60.0));
            ui.add(
                Label::new(
                    RichText::new(format!("formula error · {message}"))
                        .font(FontId::new(11.0, theme::markdown_monospace_font_family()))
                        .color(danger.gamma_multiply(0.8)),
                )
                .truncate(),
            );
            ui.add_space(4.0);
            ui.add(
                Label::new(underlined_source(
                    source,
                    position,
                    theme::text_for(mode),
                    danger,
                ))
                .wrap(),
            );
        })
        .response;
    match note {
        Some(note) => egui_antd::hint(response, &note),
        None => response,
    }
}

/// 源码排版：`position`（字符偏移，TeX 读到的位置）之后的部分加红色下划线；
/// 位置在末尾时给最后一个字符加。
/// 示例：`("a}b", 2)` -> `a}` 普通，`b` 下划线。
fn underlined_source(source: &str, position: usize, color: Color32, danger: Color32) -> LayoutJob {
    let source = source.trim_end_matches('\n');
    let chars = source.chars().count();
    let split = position.min(chars.saturating_sub(1));
    let at = source
        .char_indices()
        .nth(split)
        .map_or(source.len(), |(index, _)| index);
    let font = FontId::new(13.0, theme::markdown_monospace_font_family());
    let mut job = LayoutJob::default();
    job.append(&source[..at], 0.0, TextFormat::simple(font.clone(), color));
    job.append(
        &source[at..],
        0.0,
        TextFormat {
            font_id: font,
            color: danger,
            underline: Stroke::new(1.0, danger),
            ..Default::default()
        },
    );
    job
}
