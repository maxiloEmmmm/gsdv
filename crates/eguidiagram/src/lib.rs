//! egui 渲染 mermaid 图：[`termdiagram`] 几何 IR 的矢量后端。
//!
//! - 度量：[`EguiMetrics`] 用 egui 的字形测量，间距与形状内边距沿用 `termdiagram::metrics::PixelMetrics`
//!   （默认值与 mermaid 的默认配置一致）。
//! - 布局：[`layout`] = 解析 + 布局 + 把边端点裁到节点真实轮廓（`termdiagram::outline::clip_edges`）。
//!   布局与缩放、配色无关；宿主可以在后台线程调用（只在测量时短暂锁字体）并缓存结果。
//! - 绘制：[`paint`] / [`shapes`] 把图元转成 egui 形状：真实的菱形、圆柱、六边形……；边按 `curve`
//!   （默认 mermaid 的 `basis`）画平滑曲线与箭头；子图框；序列图的生命线、激活条、便签、片段。
//!   配色由 [`Palette`] 决定（[`Palette::mermaid_default`] 与 mermaid 默认主题一致），`style` / `classDef` /
//!   `linkStyle` 与 `themeVariables` 的颜色照用。
//! - 离屏（feature `offscreen`）：[`offscreen::Offscreen`] 跑一帧 egui、软件光栅出 PNG，对照工具
//!   （`examples/compare.rs`）与快照测试用。
//!
//! ```no_run
//! # fn demo(ui: &egui::Ui) {
//! let style = eguidiagram::Style::mermaid();
//! let geom = eguidiagram::layout("flowchart LR\nA --> B", Some(ui.ctx()), &style).unwrap();
//! let tf = eguidiagram::Transform { origin: ui.min_rect().min, scale: 1.0 };
//! eguidiagram::paint(ui.painter(), &geom, tf, &style);
//! # }
//! ```

#![warn(missing_docs)]

#[cfg(feature = "offscreen")]
pub mod compare;
pub mod curve;
pub mod metrics;
#[cfg(feature = "offscreen")]
pub mod offscreen;
pub mod paint;
#[cfg(feature = "offscreen")]
mod raster;
pub mod style;

pub use metrics::EguiMetrics;
pub use paint::{Transform, fill_polygon, paint, shapes, triangulate};
pub use style::{BaseColors, Palette, Style};

use termdiagram::diag::Error;
use termdiagram::geom::Geometry;

/// flowchart 标签自动折行宽度（mermaid 的 `wrappingWidth` 默认 200px，按 16px 字号）。
pub const WRAP_WIDTH: f64 = 200.0;

/// 解析并布局（GUI 用）：flowchart 标签按 [`WRAP_WIDTH`] 折行，布局后把边端点裁到节点
/// 真实轮廓上。`ctx` 为 `None` 时用估算的字宽（测试）。
///
/// 示例：`flowchart LR\nA-->B` -> 两个节点一条边；`flowchart LR\nA[x` -> 带行列的错误。
pub fn layout(source: &str, ctx: Option<&egui::Context>, style: &Style) -> Result<Geometry, Error> {
    let parsed = termdiagram::parse(source)?;
    layout_parsed(&parsed, ctx, style)
}

/// 同 [`layout`]，输入已解析好的图。
pub fn layout_parsed(
    parsed: &termdiagram::Parsed,
    ctx: Option<&egui::Context>,
    style: &Style,
) -> Result<Geometry, Error> {
    let metrics = EguiMetrics::new(ctx, style);
    let options = termdiagram::LayoutOptions {
        max_label_width: matches!(parsed.diagram, termdiagram::Diagram::Flowchart(_))
            .then_some(WRAP_WIDTH),
        ..termdiagram::LayoutOptions::default()
    };
    let mut geom = termdiagram::layout(parsed, &metrics, &options)?;
    termdiagram::outline::clip_edges(&mut geom);
    Ok(geom)
}
