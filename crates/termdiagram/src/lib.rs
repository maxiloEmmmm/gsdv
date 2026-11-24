//! termdiagram：Mermaid 子集（`flowchart` / `graph` 与 `sequenceDiagram`）的解析、布局与终端渲染。
//!
//! 流程：
//!
//! ```text
//! 源码 ──parse──▶ Diagram（AST + 警告） ──layout(Metrics)──▶ Geometry（与后端无关的几何 IR）
//!                                                         └──render::draw──▶ Grid（字符格）
//! ```
//!
//! - 解析、布局、渲染全部自己实现，不依赖任何图表 / 布局库。
//! - [`metrics::Metrics`] 决定单位：[`metrics::CellMetrics`] 按字符格排（终端），
//!   [`metrics::PixelMetrics`]（或 GUI 自己的实现）按像素排。
//! - [`TermDiagram`] 解析一次、按宽度缓存布局与渲染结果，放不下时依次收紧间距、折行，
//!   仍放不下就返回需要的宽度（宿主可以横向滚动）。

pub mod diag;
pub mod flowchart;
pub mod geom;
pub mod grid;
pub mod metrics;
pub mod sequence;
pub mod style;
pub mod text;
