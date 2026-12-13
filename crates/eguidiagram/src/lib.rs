//! egui 后端：把 [`vizshape`] 几何 IR 画成 egui 矢量图形，不认识 mermaid 或图模型。
//!
//! - 度量：[`EguiMetrics`] 用 egui 的字形测量（实现 `vizshape::metrics::Metrics`）；布局在 `diagram`，
//!   [`layout::layout`] 用它测量 `diagram` 的图，再把边端点裁到形状轮廓。
//! - 轮廓：形状的真实轮廓在 `vizshape::outline`，[`outline::clip_edges`] 把边端点从外接矩形裁到轮廓上。
//! - 绘制：[`paint`] / [`shapes`] 把图元转成 egui 形状：真实的菱形、圆柱、六边形……；边按 `curve`
//!   （默认 `basis`）画平滑曲线与箭头；子图框；序列图的生命线、激活条、便签、片段。
//!   配色由 [`Palette`] 决定（[`Palette::mermaid_default`] 与 mermaid 默认主题一致），图元自带的
//!   填充 / 描边 / 文字颜色与 `theme_variables` 照用。
//! - 动画：[`motion::Animator`] 是时间线；没有 GPU 时 [`cpu_anim::CpuAnim`] 持有它并按 [`motion::paint_frame`]
//!   画每一帧（GPU 缓存场景没就绪时的 CPU 帧也走它），所以有没有 GPU 过渡都一样播。
//! - 离屏（feature `offscreen`）：[`offscreen::Offscreen`] 跑一帧 egui、软件光栅出 PNG，对照工具
//!   （`examples/compare.rs`）与快照测试用。
//!
//! ```no_run
//! # fn demo(ui: &egui::Ui, geom: &vizshape::geom::Geometry) {
//! let style = eguidiagram::Style::mermaid();
//! let tf = eguidiagram::Transform { origin: ui.min_rect().min, scale: 1.0 };
//! eguidiagram::paint(ui.painter(), geom, tf, &style);
//! # }
//! ```

#![warn(missing_docs)]

#[cfg(feature = "offscreen")]
pub mod compare;
pub mod cpu_anim;
pub mod curve;
pub mod dash;
#[cfg(feature = "gpu")]
pub mod gpu;
pub mod graph_view;
pub mod interact;
pub mod layout;
pub mod metrics;
pub mod motion;
#[cfg(feature = "offscreen")]
pub mod offscreen;
pub mod outline;
pub mod paint;
pub mod pulse;
#[cfg(feature = "offscreen")]
mod raster;
pub mod style;
pub mod view;

pub use metrics::EguiMetrics;
pub use paint::{Transform, fill_polygon, paint, shapes, triangulate};
pub use style::{BaseColors, Palette, Style};
