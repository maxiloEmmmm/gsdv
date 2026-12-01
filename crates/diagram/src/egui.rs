//! egui 布局（feature `egui`）：用 egui 的字形测量排版，再把边端点裁到形状的真实轮廓上。
//! 绘制交给 `eguidiagram`（`eguidiagram::paint`）。
//!
//! 布局与缩放、配色无关；宿主可以在后台线程调用（只在测量时短暂锁字体）并缓存结果。

use crate::diag::Error;
use crate::geom::Geometry;
use crate::metrics::{Measured, PixelMetrics};
use crate::{Diagram, LayoutOptions, Parsed};
use eguidiagram::{EguiMetrics, Style};

/// flowchart 标签自动折行宽度（mermaid 的 `wrappingWidth` 默认 200px，按 16px 字号）。
pub const WRAP_WIDTH: f64 = 200.0;

/// 布局（GUI 用）：字宽用 egui 字形测量，间距与形状内边距是 [`PixelMetrics`]（mermaid 默认配置），
/// flowchart 标签按 [`WRAP_WIDTH`] 折行，布局后把边端点裁到节点真实轮廓上。`ctx` 为 `None`
/// 时用估算的字宽（测试）。
///
/// 示例：`layout(&mermaid::parse("flowchart LR\nA-->B")?, Some(ctx), &Style::mermaid())` -> 两个节点
/// 一条边、端点在框上的几何。
pub fn layout(
    parsed: &Parsed,
    ctx: Option<&egui::Context>,
    style: &Style,
) -> Result<Geometry, Error> {
    let text = EguiMetrics::new(ctx, style);
    let base = PixelMetrics::new(f64::from(text.style().font_size));
    let metrics = Measured {
        text: &text,
        base: &base,
        fonts: text.style().fonts(),
    };
    let options = LayoutOptions {
        max_label_width: matches!(parsed.diagram, Diagram::Flowchart(_)).then_some(WRAP_WIDTH),
        ..LayoutOptions::default()
    };
    let mut geom = crate::layout(parsed, &metrics, &options)?;
    // 节点-边图的端点已经裁到真实轮廓（[`crate::network`]），折线拐点来自布局，不再做 flowchart 的台阶拉直。
    if !matches!(parsed.diagram, Diagram::Network(_)) {
        eguidiagram::outline::clip_edges(&mut geom);
    }
    Ok(geom)
}
