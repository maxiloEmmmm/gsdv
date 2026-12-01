//! graphlayout：纯图布局算法，只依赖 std，不认识文字、样式或渲染。
//!
//! - 通用入口：[`Graph`]（带尺寸的节点、边、可嵌套的子图）→ [`Layout::layout`] → [`Positions`]
//!   （节点框、边折线、标签框、子图框）。每种算法是一个实现 [`Layout`] 的参数结构，对应 @antv/layout：
//!   [`LayeredLayout`]（dagre）、[`GridLayout`]、[`CircularLayout`]、[`ConcentricLayout`]、[`RadialLayout`]、
//!   力导向族 [`force`]（[`ForceLayout`]、[`D3ForceLayout`]、[`FruchtermanLayout`]、[`ForceAtlas2Layout`]）、
//!   [`MdsLayout`]、组合布局 [`ComboCombinedLayout`]、树布局 [`tree`]（[`TreeLayout`]：compact-box / dendrogram /
//!   indented / mindmap，[`FishboneLayout`]、[`SnakeLayout`]）。只算中心的布局经
//!   [`place::from_centers`] 收尾。力导向用固定种子（[`rng`]）、按大小封顶的迭代次数与 Barnes–Hut 四叉树
//!   （[`quadtree`]），确定且时间有界；[`overlap`] 是去重叠的后处理。
//! - 分层算法的各个步骤在 [`layered`] 里公开（层坐标系里的 [`layered::rank`]、[`layered::build`]、
//!   [`layered::channel`] 通道走线），flowchart 布局（`diagram` crate）直接组合它们。
//! - [`direction`]：方向与层坐标 ↔ 屏幕坐标的变换；[`geom`]：点与矩形。
//!
//! 示例：两个 40×20 的节点、一条边 `0 → 1`，`LayeredLayout::default().layout(&g)`
//! -> `nodes[0]` 在上、`nodes[1]` 在下，`edges[0]` 是从 0 的中心到 1 的中心的折线。

#![warn(missing_docs)]

pub mod circular;
pub mod combined;
pub mod concentric;
pub mod direction;
pub mod force;
pub mod geom;
pub mod graph;
pub mod grid;
pub mod layered;
pub mod mds;
pub mod order;
pub mod overlap;
pub mod place;
pub mod quadtree;
pub mod radial;
pub mod rng;
pub mod tree;

pub use circular::CircularLayout;
pub use combined::ComboCombinedLayout;
pub use concentric::ConcentricLayout;
pub use direction::Direction;
pub use force::{D3ForceLayout, ForceAtlas2Layout, ForceLayout, FruchtermanLayout, Param};
pub use geom::{Point, Rect};
pub use graph::{Cluster, Edge, Graph, Layout, LayoutError, Node, Positions};
pub use grid::GridLayout;
pub use layered::LayeredLayout;
pub use mds::MdsLayout;
pub use order::{Order, SortKey};
pub use radial::{RadialLayout, RadialSort};
pub use tree::{FishboneLayout, Forest, Side, SnakeLayout, TreeDirection, TreeKind, TreeLayout};
