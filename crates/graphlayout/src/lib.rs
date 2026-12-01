//! graphlayout：纯图布局算法，只依赖 std，不认识文字、样式或渲染。
//!
//! - 通用入口：[`Graph`]（带尺寸的节点、边、可嵌套的子图）→ [`Layout::layout`] → [`Positions`]
//!   （节点框、边折线、标签框、子图框）。每种算法是一个实现 [`Layout`] 的参数结构，对应 @antv/layout：
//!   [`LayeredLayout`]（dagre）、[`GridLayout`]、[`CircularLayout`]、[`ConcentricLayout`]、[`RadialLayout`]；
//!   以后的 force 与树布局并列加进来。只算中心的布局经 [`place::from_centers`] 收尾。
//! - 分层算法的各个步骤在 [`layered`] 里公开（层坐标系里的 [`layered::rank`]、[`layered::build`]、
//!   [`layered::channel`] 通道走线），flowchart 布局（`diagram` crate）直接组合它们。
//! - [`direction`]：方向与层坐标 ↔ 屏幕坐标的变换；[`geom`]：点与矩形。
//!
//! 示例：两个 40×20 的节点、一条边 `0 → 1`，`LayeredLayout::default().layout(&g)`
//! -> `nodes[0]` 在上、`nodes[1]` 在下，`edges[0]` 是从 0 的中心到 1 的中心的折线。

#![warn(missing_docs)]

pub mod circular;
pub mod concentric;
pub mod direction;
pub mod geom;
pub mod graph;
pub mod grid;
pub mod layered;
pub mod order;
pub mod place;
pub mod radial;

pub use circular::CircularLayout;
pub use concentric::ConcentricLayout;
pub use direction::Direction;
pub use geom::{Point, Rect};
pub use graph::{Cluster, Edge, Graph, Layout, LayoutError, Node, Positions};
pub use grid::GridLayout;
pub use layered::LayeredLayout;
pub use order::{Order, SortKey};
pub use radial::{RadialLayout, RadialSort};
