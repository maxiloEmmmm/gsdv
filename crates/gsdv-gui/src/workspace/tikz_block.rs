//! ```` ```tikz ```` 图块在预览里的显示：排好的图按 TeX 盒子的大小居中（比内容宽时可横向滚动），由
//! [`paint_picture`] 一处绘制；排版中、未写完、资源不可用显示源码代码块；出错、太大（像素超上限）显示
//! 错误框（与 chart 共用 `render_error_box`）加源码代码块。
//!
//! 尺寸与公式同一缩放：每 TeX pt = 正文字号 / 10 point，图里的文字与正文一样大。
//!
//! 颜色：图按原作画（TikZ 的黑线仍是黑的），不重新着色。TikZ 的图是为白纸画的（texpaint 的图像在透明底上，
//! 叠在白底上才是 PDF 阅读器里的样子），所以每张图都放在一张白色“纸”卡片上（四周留 [`PAPER_PAD`]），
//! 亮色主题里它与页面几乎一样，暗色主题里它像一张插图：黑线、黑字照样可读，彩色也不被暗底改变。

use crate::workspace::markdown_chart::render_error_box;
use crate::workspace::markdown_math::MathView;
use crate::workspace::markdown_preview::{TikzBlock, render_code_block};
use crate::workspace::math_paint::{MathPaint, raster_note};
use crate::workspace::math_raster::{
    MAX_PICTURE_PIXELS, Raster, RasterItem, RasterKey, RasterParams, too_large_for,
};
use crate::workspace::theme;
use crate::workspace::tikz_picture::Picture;
use eframe::egui::{
    self, Color32, CursorIcon, FontId, Pos2, Rect, RichText, Role, ScrollArea, Sense, Ui, Vec2,
    WidgetInfo, epaint::FontColorTransferFunction,
};
use std::sync::Arc;
use texmath::MathError;

/// 错误框标题。
const ERROR_TITLE: &str = "tikz error";

/// 无障碍标签：图的区域（TeX 盒子）按它查找。
pub(crate) const PICTURE_LABEL: &str = "TikZ picture";

/// 纸卡片在盒子四周多出的边（point）。
pub(crate) const PAPER_PAD: f32 = 8.0;

/// 纸的颜色：白纸（图是为白纸画的）。
pub(crate) const PAPER: Color32 = Color32::WHITE;

/// 画一个图块；`size` 是正文字号，`tikz` 为 `None` 时按代码块显示源码。
/// 示例：排好的 `\draw (0,0) rectangle (2,1);`（正文 15pt）-> 白纸卡片上居中的约 86×43 point 的图。
pub(crate) fn render_tikz_block(
    ui: &mut Ui,
    block: &TikzBlock,
    size: f32,
    width: f32,
    mode: theme::ThemeMode,
    tikz: Option<&MathPaint<'_, Picture>>,
) {
    let Some(tikz) = tikz else {
        render_code_block(ui, Some("tikz"), &block.source, width, mode);
        return;
    };
    match tikz.state.view(block.ordinal) {
        MathView::Ready(picture) => {
            let scale = size / 10.0;
            let params = picture_params(scale, ui.ctx().pixels_per_point());
            match too_large(tikz, picture, params) {
                Some(note) => {
                    render_error_box(ui, ERROR_TITLE, &note, width, mode);
                    ui.add_space(4.0);
                    render_code_block(ui, Some("tikz"), &block.source, width, mode);
                }
                None => render_picture(ui, block, picture, tikz, params, width),
            }
        }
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

/// 图的光栅参数：缩放与像素比；颜色按原作，所以不含主题相关的 transfer function（固定 `Off`），
/// 换主题时不重光栅。示例：`(1.5, 2.0)` -> `RasterParams { scale: 1.5, ppp: 2.0, transfer: Off }`。
fn picture_params(scale: f32, ppp: f32) -> RasterParams {
    RasterParams {
        scale,
        ppp,
        transfer: FontColorTransferFunction::Off,
    }
}

/// 图太大时的错误说明：盒子估算超过 [`MAX_PICTURE_PIXELS`] 或 GPU 纹理边长，或光栅结果说太大（墨迹
/// 超出盒子时）/ 画失败。示例：100 cm 见方的图、ppp 1 -> `"picture too large: 18 237 … px (limit 16777216 px)"`。
fn too_large(
    tikz: &MathPaint<'_, Picture>,
    picture: &Picture,
    params: RasterParams,
) -> Option<String> {
    let estimate = too_large_for(
        picture.size(params.scale),
        params.ppp,
        tikz.max_side,
        MAX_PICTURE_PIXELS,
    );
    let pixels = match (estimate, tikz.raster(&RasterKey::new(picture.id, params))) {
        (Some(pixels), _) | (None, Some(&Raster::TooLarge { pixels })) => pixels,
        (None, Some(Raster::Failed)) => return Some("picture could not be drawn".to_string()),
        _ => return None,
    };
    Some(format!(
        "picture too large: {pixels} px (limit {MAX_PICTURE_PIXELS} px)"
    ))
}

/// 排好的图：盒子（宽 × 高+深）加四周 [`PAPER_PAD`] 的纸卡片在 `width` 内水平居中；比 `width` 宽时放进
/// 横向滚动区、左对齐。示例：盒子 86×43 point、`width = 600` -> 卡片 102×59，盒子左边距约 257。
fn render_picture(
    ui: &mut Ui,
    block: &TikzBlock,
    picture: &Arc<Picture>,
    tikz: &MathPaint<'_, Picture>,
    params: RasterParams,
    width: f32,
) {
    let size = picture.size(params.scale);
    let extent = Vec2::new(size.width, size.height + size.depth);
    let outer = extent + Vec2::splat(2.0 * PAPER_PAD);
    let place = |ui: &mut Ui, area_width: f32| {
        let (row, _) = ui.allocate_exact_size(Vec2::new(area_width, outer.y), Sense::hover());
        let left = row.left() + ((area_width - outer.x) * 0.5).max(0.0) + PAPER_PAD;
        let rect = Rect::from_min_size(Pos2::new(left, row.top() + PAPER_PAD), extent);
        paint_picture(ui, rect, block, picture, tikz, params);
    };
    if outer.x <= width {
        place(ui, width);
        return;
    }
    ScrollArea::horizontal()
        .id_salt(("markdown-tikz", block.ordinal))
        .max_width(width)
        .show(ui, |ui| place(ui, outer.x));
}

/// 图的绘制入口（唯一）：`rect` 是 TeX 盒子在屏幕上的位置（参考点 = 左边、基线在 `rect.top() + 高`）。
/// 先画纸卡片（盒子外扩 [`PAPER_PAD`]），再在取整到物理像素的参考点画图的纹理（`texpaint` 的预乘 RGBA，
/// 不着色）；纹理还没有时请求光栅并沿用旧纹理（缩放、像素比变了时不闪空白）。盒子是一个可点的控件：
/// 悬停显示块的源码（画不了的指令、缺字形附在下面），点击复制整个 ```` ```tikz ```` 块。
/// 示例：纹理就绪 -> 白卡片上的图；第一次可见 -> 一条光栅请求，本帧只有卡片。
pub(crate) fn paint_picture(
    ui: &Ui,
    rect: Rect,
    block: &TikzBlock,
    picture: &Arc<Picture>,
    tikz: &MathPaint<'_, Picture>,
    params: RasterParams,
) {
    let response = ui
        .interact(
            rect,
            ui.scope_id().with(("tikz-picture", block.ordinal)),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, PICTURE_LABEL));
    if !ui.is_rect_visible(rect.expand(PAPER_PAD)) {
        return;
    }
    let painter = ui.painter();
    painter.rect_filled(
        rect.expand(PAPER_PAD),
        egui::CornerRadius::same(theme::RADIUS_SM),
        PAPER,
    );
    let ppp = params.ppp;
    let height = picture.size(params.scale).height;
    let origin = Pos2::new(
        (rect.left() * ppp).round() / ppp,
        ((rect.top() + height) * ppp).round() / ppp,
    );
    let (_, raster) = tikz.paint_item(
        painter,
        picture.id,
        || RasterItem::Picture(picture.clone()),
        params,
        origin,
        Color32::WHITE,
    );
    if response.clicked() && !ui.ctx().will_discard() {
        ui.ctx().copy_text(copy_text(&block.source));
    }
    response.on_hover_ui(|ui| {
        ui.label(RichText::new(block.source.trim_end_matches('\n')).font(FontId::monospace(13.0)));
        if let Some(note) = raster.and_then(raster_note) {
            ui.label(RichText::new(note).small().weak());
        }
        ui.label(RichText::new("click to copy").small().weak());
    });
}

/// 复制到剪贴板的文本：整个 ```` ```tikz ```` 块。示例：`"\\draw x;\n"` -> ```` "```tikz\n\\draw x;\n```" ````。
fn copy_text(source: &str) -> String {
    format!("```tikz\n{}\n```", source.trim_end_matches('\n'))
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
