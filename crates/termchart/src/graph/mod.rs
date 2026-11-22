//! 层级与关系布局算法：移植 d3-hierarchy（hierarchy / stratify / treemap / pack / tree / cluster）、
//! d3-sankey、d3-force 与 G2 的 arc 布局（MIT 许可，算法与参数保持一致）。
//!
//! 这些算法与尺寸无关（结果在 [0,1] 或虚拟像素空间），供复合 mark 在 `expand` 阶段调用。

pub mod arc;
pub mod force;
pub mod hierarchy;
pub mod sankey;

/// d3 的线性同余随机数（d3-hierarchy / d3-force 的 `lcg`），保证布局结果确定。
#[derive(Debug, Clone)]
pub struct Lcg(u64);

impl Default for Lcg {
    fn default() -> Self {
        Lcg(1)
    }
}

impl Lcg {
    /// 下一个 [0,1) 的随机数。
    pub fn next_f64(&mut self) -> f64 {
        const A: u64 = 1_664_525;
        const C: u64 = 1_013_904_223;
        const M: u64 = 4_294_967_296;
        self.0 = (A * self.0 + C) % M;
        self.0 as f64 / M as f64
    }
}

#[cfg(test)]
#[path = "graph_test.rs"]
mod tests;
