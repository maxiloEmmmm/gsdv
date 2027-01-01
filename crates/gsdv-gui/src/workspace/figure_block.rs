//! 纸卡片上的图块（```` ```tikz ```` 的 TikZ 图、```` ```typst ```` 的 Typst 块）共用的放置与绘制：
//! 图的区域在可用宽度内居中（比内容宽时横向滚动），[`paint_figure`] 一处绘制。
//!
//! 尺寸与公式同一缩放：每 TeX / Typst pt = 正文字号 / 10 point，图里的文字与正文一样大。
//!
//! 颜色：图按原作画（黑线仍是黑的），不重新着色。这两种图都是为白纸画的（光栅结果在透明底上，叠在白底上
//! 才是 PDF 里的样子），所以每张图都放在一张白色“纸”卡片上（四周留 [`PAPER_PAD`]），亮色主题里它与页面
//! 几乎一样，暗色主题里它像一张插图：黑线、黑字照样可读，彩色也不被暗底改变。

use crate::workspace::figure_click;
use crate::workspace::math_paint::{FormulaSize, MathPaint, raster_note};
use crate::workspace::math_raster::{
    MAX_PICTURE_PIXELS, Raster, RasterItem, RasterKey, RasterParams, too_large_for,
};
use crate::workspace::math_service::Typeset;
use crate::workspace::theme;
use eframe::egui::{
    self, Color32, CursorIcon, FontId, Pos2, Rect, RichText, Role, Sense, Ui, Vec2, WidgetInfo,
    epaint::FontColorTransferFunction,
};
use std::sync::Arc;

/// 纸卡片在图区域四周多出的边（point）。
pub(crate) const PAPER_PAD: f32 = 8.0;

/// 纸的颜色：白纸（图是为白纸画的）。
pub(crate) const PAPER: Color32 = Color32::WHITE;

/// 画在纸卡片上的一种图：区域大小、参考点、光栅项与悬停说明。
pub(crate) trait Figure: Typeset {
    /// 围栏名：源码代码块的语言、复制文本的围栏。示例：TikZ `"tikz"`。
    const FENCE: &'static str;
    /// 无障碍标签：图的区域按它查找。示例：TikZ `"TikZ picture"`。
    const LABEL: &'static str;

    /// 图区域的宽高（point），`scale` 是每 pt 的 point 数。示例：TikZ 盒子 57×20pt、`scale = 1.5` -> `(86, 30)`。
    fn extent(&self, scale: f32) -> Vec2;

    /// 纹理参考点在区域顶边以下多远（point）：TikZ 是盒子的基线（盒高），Typst 是左上角（0）。
    fn anchor(&self, scale: f32) -> f32;

    /// 交给光栅的项。示例：TikZ -> `RasterItem::Picture(p)`。
    fn raster_item(item: &Arc<Self>) -> RasterItem;

    /// 悬停时附在源码下面的说明（例如 Typst 的警告）；默认没有。
    fn hover_notes(&self) -> &[String] {
        &[]
    }
}

/// 图的光栅参数：缩放与像素比；颜色按原作，所以不含主题相关的 transfer function（固定 `Off`），
/// 换主题时不重光栅。示例：`(1.5, 2.0)` -> `RasterParams { scale: 1.5, ppp: 2.0, transfer: Off }`。
pub(crate) fn figure_params(scale: f32, ppp: f32) -> RasterParams {
    RasterParams {
        scale,
        ppp,
        transfer: FontColorTransferFunction::Off,
    }
}

/// 图太大时的错误说明：区域估算超过 [`MAX_PICTURE_PIXELS`] 或 GPU 纹理边长，或光栅结果说太大（墨迹
/// 超出区域时）/ 画失败。示例：100 cm 见方的图、ppp 1 -> `"picture too large: 18 237 … px (limit 16777216 px)"`。
pub(crate) fn too_large<T: Figure>(
    paint: &MathPaint<'_, T>,
    item: &T,
    params: RasterParams,
) -> Option<String> {
    let extent = item.extent(params.scale);
    let size = FormulaSize {
        width: extent.x,
        height: extent.y,
        depth: 0.0,
    };
    let estimate = too_large_for(size, params.ppp, paint.max_side, MAX_PICTURE_PIXELS);
    let pixels = match (estimate, paint.raster(&RasterKey::new(item.id(), params))) {
        (Some(pixels), _) | (None, Some(&Raster::TooLarge { pixels })) => pixels,
        (None, Some(Raster::Failed)) => return Some("picture could not be drawn".to_string()),
        _ => return None,
    };
    Some(format!(
        "picture too large: {pixels} px (limit {MAX_PICTURE_PIXELS} px)"
    ))
}

/// 排好的图：区域加四周 [`PAPER_PAD`] 的纸卡片在 `width` 内水平居中；比 `width` 宽时放进横向滚动区、
/// 左对齐。`ordinal` 是图在文档里的序号，`source` 是围栏里的原文（悬停、复制）。
/// 示例：区域 86×43 point、`width = 600` -> 卡片 102×59，区域左边距约 257。
pub(crate) fn render_figure<T: Figure>(
    ui: &mut Ui,
    ordinal: usize,
    source: &str,
    item: &Arc<T>,
    paint: &MathPaint<'_, T>,
    params: RasterParams,
    width: f32,
) {
    let extent = item.extent(params.scale);
    let outer = extent + Vec2::splat(2.0 * PAPER_PAD);
    if let Some(full) = paint.full {
        ui.add_space(((full.y - outer.y) * 0.5).max(0.0));
    }
    let place = |ui: &mut Ui, area_width: f32| {
        let (row, _) = ui.allocate_exact_size(Vec2::new(area_width, outer.y), Sense::hover());
        let left = row.left() + ((area_width - outer.x) * 0.5).max(0.0) + PAPER_PAD;
        let rect = Rect::from_min_size(Pos2::new(left, row.top() + PAPER_PAD), extent);
        paint_figure(ui, rect, ordinal, source, item, paint, params);
    };
    if outer.x <= width {
        place(ui, width);
        return;
    }
    egui_antd::AntScrollArea::horizontal()
        .id_salt(("markdown-figure", T::FENCE, ordinal))
        .max_width(width)
        .show(ui, |ui| place(ui, outer.x));
}

/// 图的绘制入口（唯一）：`rect` 是图区域在屏幕上的位置（参考点在 `rect.top() + anchor`）。先画纸卡片
/// （区域外扩 [`PAPER_PAD`]），再在取整到物理像素的参考点画图的纹理（预乘 RGBA，不着色）；纹理还没有时
/// 请求光栅并沿用旧纹理（缩放、像素比变了时不闪空白）。区域是一个可点的控件：悬停显示块的源码（画不了的
/// 东西、警告附在下面），点击全屏显示；全屏里点击复制整个围栏块。
/// 示例：纹理就绪 -> 白卡片上的图；第一次可见 -> 一条光栅请求，本帧只有卡片。
pub(crate) fn paint_figure<T: Figure>(
    ui: &Ui,
    rect: Rect,
    ordinal: usize,
    source: &str,
    item: &Arc<T>,
    paint: &MathPaint<'_, T>,
    params: RasterParams,
) {
    let response = ui
        .interact(
            rect,
            ui.scope_id().with((T::FENCE, "figure", ordinal)),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, T::LABEL));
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
    let anchor = item.anchor(params.scale);
    let origin = Pos2::new(
        (rect.left() * ppp).round() / ppp,
        ((rect.top() + anchor) * ppp).round() / ppp,
    );
    let (_, raster) = paint.paint_item(
        painter,
        item.id(),
        || T::raster_item(item),
        params,
        origin,
        Color32::WHITE,
    );
    let full = paint.full.is_some();
    if response.clicked() && !full {
        figure_click::note_fence(ui.ctx(), T::FENCE, source);
    } else if response.clicked() && !ui.ctx().will_discard() {
        ui.ctx().copy_text(copy_text(T::FENCE, source));
    }
    egui_antd::hint_with(response, "", None, |ui| {
        ui.label(RichText::new(source.trim_end_matches('\n')).font(FontId::monospace(13.0)));
        for note in item.hover_notes().iter().take(3) {
            ui.label(RichText::new(note).small().weak());
        }
        if let Some(note) = raster.and_then(raster_note) {
            ui.label(RichText::new(note).small().weak());
        }
        let click = if full {
            "click to copy"
        } else {
            "click for full screen"
        };
        ui.label(RichText::new(click).small().weak());
    });
}

/// 复制到剪贴板的文本：整个围栏块。示例：`("tikz", "\\draw x;\n")` -> ```` "```tikz\n\\draw x;\n```" ````。
fn copy_text(fence: &str, source: &str) -> String {
    format!("```{fence}\n{}\n```", source.trim_end_matches('\n'))
}
