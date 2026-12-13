//! termchart：按 AntV G2 图形语法实现的终端图表库。
//!
//! 流程：spec（G2 兼容 JSON 或 Rust 构造）→ [`prepare`]（与尺寸无关，可在后台线程）→
//! [`layout`]（按尺寸布局）→ [`render`]（光栅化成字符格画布 [`Raster`]）。
//! 交互状态 [`ChartState`] 归宿主所有，控制器只产生 [`Action`]。设计见仓库 `docs/termchart-design.md`。

#![warn(missing_docs)]
// 数值代码（矩阵、多数组同下标）用下标循环更清楚；let-else 循环与带否定的条件保持原写法。
#![allow(
    clippy::needless_range_loop,
    clippy::nonminimal_bool,
    clippy::while_let_loop,
    clippy::type_complexity
)]

#[cfg(feature = "termframe")]
pub mod adapter;
pub mod animate;
pub mod bigtext;
pub mod canvas;
pub mod chart;
pub mod check;
pub mod color;
pub mod coord;
pub mod data;
pub mod expr;
mod facet_circle;
pub mod format;
pub mod geo;
pub mod graph;
mod guide;
pub mod image;
pub mod interaction;
#[cfg(feature = "json")]
pub mod json;
pub mod keyframe;
pub mod layout;
pub mod mark;
pub mod metrics;
pub mod model;
pub mod opts;
pub mod palette;
mod pointer;
pub mod prepare;
pub mod raster;
pub mod render;
pub mod row_style;
pub mod scale;
pub mod shape;
#[cfg(feature = "json")]
pub mod source;
pub mod stat;
pub mod state;
pub mod texture;
pub mod theme;
pub mod three;
pub mod ticks;
pub mod time;
pub mod transform;
pub mod venn;

pub use chart::Chart;
pub use data::{Column, Table, Value};
pub use interaction::{Input, Key};
pub use opts::Opt;
pub use prepare::SpecError;
pub use raster::{Raster, ScaledText};
pub use state::{Action, ChartState, PointMove};
pub use theme::Theme;
