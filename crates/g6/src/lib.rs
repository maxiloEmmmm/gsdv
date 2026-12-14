//! g6：AntV G6 v5 的前端——把 G6 的 options JSON 解析成 `diagram` 的节点-边图模型
//! （[`diagram::network::Network`]），布局与绘制交给 `diagram` / `graphlayout` / 画家。
//!
//! ```text
//! options JSON ──parse──▶ Parsed { diagram: Network, warnings }
//!     ──diagram::layout / diagram::term::TermDiagram / eguidiagram::layout::layout──▶ vizshape Geometry
//! ```
//!
//! - 支持的选项、映射与偏离见 `docs/g6-design.md` 与 crate 的 README。
//! - 回调写成表达式（`{"expr": "d.data.cluster === 'a' ? 'red' : 'blue'"}`，`d` 是元素数据，
//!   `i` 是下标），语言同 ```chart 块（`termchart::expr`）。JS 源码回调（`{"__fn": …}`）不执行，警告后用默认值。
//! - 动画：`animation`（图级与 `node` / `edge` / `combo` 级的过渡选项，见 [`animation`] 模块）→ `Network::motion`；
//!   边流动（`ant-line` 类型、样式键 `flow`）与节点循环动效（`breathing-circle` / `ripple-circle` 类型、样式键
//!   `breathe` / `ripple`）→ `NetEdge::flow` / `NetNode::pulses`；元素 id（边没写时是 G6 的 `source-target`）
//!   供过渡配对。
//! - 不可信输入：源码大小、节点 / 边 / combo 数、combo 嵌套深度、标签长度都有上限（[`Limits`]）；
//!   不认识或不支持的选项给出警告并降级，不会 panic。
//!
//! 示例：`g6::parse(r#"{"data":{"nodes":[{"id":"a"},{"id":"b"}],"edges":[{"source":"a","target":"b"}]}}"#)`
//! -> 两个节点、一条边的 `Parsed`（没有布局与坐标时按网格排，带一条警告）。

mod animation;
mod color;
mod combo;
mod edge;
mod edge_key;
mod flow;
mod force;
mod interaction;
mod layout;
mod limits;
pub mod locate;
mod minimap;
mod node;
mod parse;
mod plugins;
mod pulse;
mod style;
mod theme;
mod tree;
mod tree_data;
#[cfg(feature = "validate")]
pub mod validate;
mod value;
mod warn;

pub use interaction::{
    GridLine, Interaction, Plugins, collapsible_trees, interaction, migrate, migrate_legend,
    toggle_collapse,
};
pub use limits::Limits;
pub use parse::{Overrides, parse, parse_state, parse_with};
