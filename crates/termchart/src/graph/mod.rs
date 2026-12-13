//! 层级与关系布局算法：移植 d3-hierarchy（hierarchy / stratify / treemap / pack / tree / cluster）、
//! d3-sankey 与 G2 的 arc 布局（MIT 许可，算法与参数保持一致）。d3-force 与 d3 的 LCG 在 graphlayout
//! （`graphlayout::force::d3`、`graphlayout::rng::Lcg`），forceGraph 与 pack 直接用。
//!
//! 这些算法与尺寸无关（结果在 [0,1] 或虚拟像素空间），供复合 mark 在 `expand` 阶段调用。

pub mod arc;
pub mod hierarchy;
pub mod sankey;

#[cfg(test)]
#[path = "graph_test.rs"]
mod tests;
