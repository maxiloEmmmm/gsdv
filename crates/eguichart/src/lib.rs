//! eguichart：termchart 的像素后端——在 egui 里按 AntV G2 v5 的语义与默认外观画图表。
//!
//! spec（G2 兼容 JSON 或 `opt!` 构造）、数据、数据变换、mark 变换、比例尺推断、mark 几何与视觉映射
//! 全部来自 termchart 的共享核心；这里负责像素布局（移植 G2 `computeLayout`）、组件与图元的绘制
//! （egui `Mesh` 批量细分、抗锯齿、alpha、渐变）、动画与交互。设计见仓库 `docs/eguichart-design.md`。
//!
//! ```no_run
//! # fn demo(ui: &mut egui::Ui, state: &mut eguichart::ChartState) {
//! let mut chart = eguichart::Chart::from_json(r#"{
//!   "type": "interval",
//!   "data": [{"genre": "Sports", "sold": 275}, {"genre": "Strategy", "sold": 115}],
//!   "encode": {"x": "genre", "y": "sold", "color": "genre"}
//! }"#).unwrap();
//! let r = chart.show(ui, egui::vec2(640.0, 480.0), state);
//! for a in r.actions {
//!     state.apply(a); // gsdv 里应作为 AppEvent 投递
//! }
//! # }
//! ```

#![warn(missing_docs)]
#![allow(
    clippy::too_many_arguments,
    clippy::needless_range_loop,
    clippy::type_complexity
)]

pub mod animate;
pub mod axis;
pub mod build;
pub mod canvas;
pub mod chart;
pub mod facet;
pub mod field;
pub mod fill;
#[cfg(feature = "gpu")]
pub mod gpu;
pub mod gtree;
pub mod image;
pub mod index;
pub mod interact;
pub mod label;
pub mod layout;
pub mod legend;
pub mod liquid;
#[cfg(feature = "offscreen")]
pub mod offscreen;
pub mod paint;
pub mod path;
pub mod plan;
pub(crate) mod raster;
pub mod scene;
pub mod shape;
pub mod style;
pub mod text;
pub mod theme;
pub mod tip_text;
pub mod tooltip;

pub use build::{ChartScene, SceneJob, SceneParams, SceneTimings};
pub use chart::{Chart, ChartResponse, DEFAULT_SYNC_BUDGET};
pub use termchart::{Action, ChartState, Input, Key, Opt, Table, Value, opt};
pub use text::TextMetrics;

/// 坐标轴刻度：（值，比例尺上的位置（带中心），文字）——termchart 的 `tick_labels`，不截断。
pub(crate) fn layout_ticks(
    s: &termchart::scale::Scale,
    style: &termchart::opts::Opt,
) -> Vec<(termchart::data::Value, f64, String)> {
    termchart::layout::tick_labels(s, style, i32::MAX)
}
