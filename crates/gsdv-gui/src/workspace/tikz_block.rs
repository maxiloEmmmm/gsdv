//! ```` ```tikz ```` 图块在预览里的显示：排好的图按 TeX 盒子的大小居中占位（比内容宽时可横向滚动），
//! 由 [`paint_picture`] 一处绘制；排版中、未写完、资源不可用显示源码代码块；出错显示错误框（与 chart
//! 共用 `render_error_box`，写明消息与块内行列）加源码代码块。
//!
//! 尺寸与公式同一缩放：每 TeX pt = 正文字号 / 10 point，图里的文字与正文一样大。

use crate::workspace::markdown_chart::render_error_box;
use crate::workspace::markdown_math::{MarkdownMath, MathView};
use crate::workspace::markdown_preview::{TikzBlock, render_code_block};
use crate::workspace::theme;
use crate::workspace::tikz_picture::Picture;
use eframe::egui::{
    self, Pos2, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};
use texmath::MathError;

/// 错误框标题。
const ERROR_TITLE: &str = "tikz error";

/// 无障碍标签：图的占位区域按它查找。
pub(crate) const PICTURE_LABEL: &str = "TikZ picture";

/// 画一个图块；`size` 是正文字号，`tikz` 为 `None` 时按代码块显示源码。
/// 示例：排好的 `\draw (0,0) rectangle (2,1);`（正文 15pt）-> 居中的约 86×43 point 区域。
pub(crate) fn render_tikz_block(
    ui: &mut Ui,
    block: &TikzBlock,
    size: f32,
    width: f32,
    mode: theme::ThemeMode,
    tikz: Option<&MarkdownMath<Picture>>,
) {
    let Some(tikz) = tikz else {
        render_code_block(ui, Some("tikz"), &block.source, width, mode);
        return;
    };
    match tikz.view(block.ordinal) {
        MathView::Ready(picture) => render_picture(ui, block, picture, size / 10.0, width, mode),
        MathView::Pending => render_code_block(ui, Some("tikz"), &block.source, width, mode),
        MathView::Failed(MathError::Incomplete(diagnostic)) => {
            let note = format!("incomplete: {}", diagnostic.message);
            ui.scope(|ui| render_code_block(ui, Some("tikz"), &block.source, width, mode))
                .response
                .on_hover_text(note);
        }
        MathView::Failed(error) => {
            render_error_box(ui, ERROR_TITLE, &error_message(block, error), width, mode);
            ui.add_space(4.0);
            render_code_block(ui, Some("tikz"), &block.source, width, mode);
        }
        MathView::Unavailable(reason) => {
            let note = format!("TikZ rendering unavailable: {reason}");
            ui.scope(|ui| render_code_block(ui, Some("tikz"), &block.source, width, mode))
                .response
                .on_hover_text(note);
        }
    }
}

/// 排好的图：盒子（宽 × 高+深，乘 `scale`）在 `width` 内水平居中；比 `width` 宽时放进横向滚动区、左对齐。
/// 示例：盒子 57.3×28.9 pt、`scale = 1.5`、`width = 600` -> 左边距约 257 的 86×43 区域。
fn render_picture(
    ui: &mut Ui,
    block: &TikzBlock,
    picture: &Picture,
    scale: f32,
    width: f32,
    mode: theme::ThemeMode,
) {
    let size = picture.size(scale);
    let extent = Vec2::new(size.width, size.height + size.depth);
    let place = |ui: &mut Ui, area_width: f32| {
        let (row, _) = ui.allocate_exact_size(Vec2::new(area_width, extent.y), Sense::hover());
        let left = row.left() + ((area_width - extent.x) * 0.5).max(0.0);
        let rect = Rect::from_min_size(Pos2::new(left, row.top()), extent);
        let response = ui.interact(
            rect,
            ui.scope_id().with(("tikz-picture", block.ordinal)),
            Sense::hover(),
        );
        response.widget_info(|| WidgetInfo::labeled(Role::Image, true, PICTURE_LABEL));
        if ui.is_rect_visible(rect) {
            paint_picture(ui, rect, picture, mode);
        }
    };
    if extent.x <= width {
        place(ui, width);
        return;
    }
    ScrollArea::horizontal()
        .id_salt(("markdown-tikz", block.ordinal))
        .max_width(width)
        .show(ui, |ui| place(ui, extent.x));
}

/// 图的绘制入口（唯一）：`rect` 是 TeX 盒子在屏幕上的位置（左上角 = 盒子左上角，基线在
/// `rect.top() + 高`）。现在画一个占位框：浅底加细边。
/// 示例：`paint_picture(ui, 86×43 的矩形, picture, mode)` -> 一个同样大小的占位框。
pub(crate) fn paint_picture(ui: &Ui, rect: Rect, _picture: &Picture, mode: theme::ThemeMode) {
    let painter = ui.painter();
    painter.rect(
        rect,
        egui::CornerRadius::same(theme::RADIUS_SM),
        ui.visuals().code.bg_color,
        Stroke::new(1.0, theme::muted_for(mode).gamma_multiply(0.45)),
        StrokeKind::Inside,
    );
}

/// 错误框正文：`! 消息`、帮助行、块内 `line L, col C`；Fatal 加上图文档定义已重置。
/// 示例：块体 `"\\draw (0,0) -- (1,0)\n\\foo;"` 里 `\foo` 未定义 -> `"! Undefined control sequence\n…\nline 2, col 5"`。
fn error_message(block: &TikzBlock, error: &MathError) -> String {
    let diagnostic = error.diagnostic();
    let mut text = format!("! {}", diagnostic.message);
    for line in diagnostic
        .help
        .iter()
        .filter(|line| !line.trim().is_empty())
    {
        text.push('\n');
        text.push_str(line);
    }
    let (line, column) = line_column(&block.source, block.tex.body_position(diagnostic.position));
    text.push_str(&format!("\nline {line}, col {column}"));
    if matches!(error, MathError::Fatal(_)) {
        text.push_str("\nTikZ document definitions were reset");
    }
    text
}

/// 字符位置 -> 1 起的行号与列号（位置超出末尾时取末尾）。
/// 示例：`("ab\ncd", 4)` -> `(2, 2)`。
fn line_column(text: &str, position: usize) -> (usize, usize) {
    let (mut line, mut column) = (1, 1);
    for ch in text.chars().take(position) {
        if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    (line, column)
}
