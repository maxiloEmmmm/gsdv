//! 力导向族（@antv/layout 的 `force`、`d3-force`、`fruchterman`、`force-atlas2`）与共用的部件。
//!
//! 共同约定（与 G6 的差别见 docs/g6-design.md）：
//! - 确定：随机初始位置与抖动都来自固定种子的 [`crate::rng::Lcg`]，同样的输入总得到同样的坐标；
//! - 时间有界：迭代次数按图的大小封顶（[`iteration_cap`]），斥力在节点多时用 Barnes–Hut 四叉树；
//! - 纯函数：输入 [`Graph`]、输出 [`Positions`]，不碰线程与时钟，宿主放到哪个线程上跑都行；
//! - 有子图（combo）时额外把成员拉向所在子图的中心，结束后按子图由内向外去重叠
//!   （[`crate::overlap::separate_nested`]），combo 不互相压住。

pub mod atlas2;
pub mod d3;
pub mod fruchterman;
pub mod g6force;

pub use atlas2::ForceAtlas2Layout;
pub use d3::D3ForceLayout;
pub use fruchterman::FruchtermanLayout;
pub use g6force::ForceLayout;

use crate::geom::Point;
use crate::graph::{Graph, Positions};
use crate::overlap::separate_nested;
use crate::place::{finite, from_centers};
use crate::rng::Lcg;

/// 每个元素（节点或边）的数值参数：默认值、统一的常数，或逐个给出（G6 的回调求值后）。
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Param {
    /// 用算法自己的默认（可能依赖节点尺寸、度数等）。
    #[default]
    Default,
    /// 所有元素同一个值。
    Const(f64),
    /// 逐个给出（下标同 [`Graph::nodes`] / [`Graph::edges`]）；长度不够的部分用默认。
    Each(Vec<f64>),
}

impl Param {
    /// 第 `i` 个元素的值；没有给出或不是有限数时用 `default`。
    ///
    /// 示例：`Const(3).get(5, 1.0)` -> 3；`Each([2]).get(1, 1.0)` -> 1；`Default.get(0, 7.0)` -> 7。
    pub fn get(&self, i: usize, default: f64) -> f64 {
        let v = match self {
            Param::Default => None,
            Param::Const(v) => Some(*v),
            Param::Each(vs) => vs.get(i).copied(),
        };
        v.filter(|v| v.is_finite()).unwrap_or(default)
    }

    /// 是否给出了值（不是 [`Param::Default`]）。示例：`Const(1).is_set()` -> true。
    pub fn is_set(&self) -> bool {
        !matches!(self, Param::Default)
    }
}

/// 迭代次数的计算量预算（`节点数 × 迭代数`）：1000 个节点约 200 次，小图跑满请求的次数。
pub const WORK_BUDGET: f64 = 2.0e5;

/// 最少迭代次数（大图也至少跑这么多，否则还没展开）。
pub const MIN_ITERATIONS: usize = 60;

/// 按图的大小封顶的迭代次数：`min(请求, max(预算 / 节点数, 最少次数))`。
///
/// 示例：请求 500、100 个节点 -> 500；请求 500、5000 个节点 -> 60；请求 500、1000 个节点 -> 200。
pub fn iteration_cap(requested: usize, n: usize) -> usize {
    let by_size = (WORK_BUDGET / n.max(1) as f64) as usize;
    requested.min(by_size.max(MIN_ITERATIONS))
}

/// 节点多于这个数时斥力用 Barnes–Hut 四叉树，少时逐对精确计算（与 G6 的小图结果更接近）。
pub const BARNES_HUT_MIN: usize = 200;

/// 节点多于这个数时，逐节点的斥力分到多个线程上算（每步几十万次相互作用，CPU 密集）。
pub const PARALLEL_MIN: usize = 128;

/// 最多用几个线程。
const MAX_THREADS: usize = 4;

/// 逐节点求值 `f(i)`（`0..n`），节点多时按块分到作用域线程上。每个节点的结果只取决于 `i`，
/// 与分块、线程数无关，所以结果确定。
///
/// 示例：`par_map(3, |i| Point::new(i as f64, 0.0))` -> `[(0,0), (1,0), (2,0)]`。
pub fn par_map(n: usize, f: impl Fn(usize) -> Point + Sync) -> Vec<Point> {
    let threads = std::thread::available_parallelism()
        .map_or(1, |p| p.get())
        .min(MAX_THREADS);
    if n < PARALLEL_MIN || threads < 2 {
        return (0..n).map(f).collect();
    }
    let mut out = vec![Point::default(); n];
    let chunk = n.div_ceil(threads);
    std::thread::scope(|s| {
        for (k, part) in out.chunks_mut(chunk).enumerate() {
            let f = &f;
            s.spawn(move || {
                for (j, slot) in part.iter_mut().enumerate() {
                    *slot = f(k * chunk + j);
                }
            });
        }
    });
    out
}

/// 确定的小抖动（代替 d3 的随机 `jiggle`，可在线程里用）：由节点、步数与序号散列，绝对值 ≤ 5e-7。
///
/// 示例：`jiggle(3, 10, 0)` 每次都得到同一个数。
pub fn jiggle(i: usize, tick: usize, k: usize) -> f64 {
    let mut h = (i as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add((tick as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9))
        .wrapping_add(k as u64);
    h ^= h >> 31;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 29;
    ((h >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 1e-6
}

/// 初始位置：`init` 里有限的坐标原样用（G6 把数据里的 `x/y` 交给布局当初值），其余在视口内随机
/// （G6 `initNodePosition`，这里用固定种子）。
///
/// 示例：`init = []`、视口 100×100 -> 每个节点在 `[0,100)²` 里的确定位置。
pub fn initial_positions(
    n: usize,
    init: &[Point],
    width: f64,
    height: f64,
    rng: &mut Lcg,
) -> Vec<Point> {
    (0..n)
        .map(|i| {
            let (rx, ry) = (rng.next_f64() * width, rng.next_f64() * height);
            match init.get(i) {
                Some(p) if p.x.is_finite() && p.y.is_finite() => *p,
                _ => Point::new(rx, ry),
            }
        })
        .collect()
}

/// 每个节点的无向度数（自环不算，与 graphlib 的 `degree` 对多重边一样计数）。
///
/// 示例：边 `0-1`、`0-2` -> `[2, 1, 1]`。
pub fn degrees(graph: &Graph) -> Vec<usize> {
    let n = graph.nodes.len();
    let mut d = vec![0; n];
    for e in &graph.edges {
        if e.source < n && e.target < n && e.source != e.target {
            d[e.source] += 1;
            d[e.target] += 1;
        }
    }
    d
}

/// 每个节点的"尺寸"（直径，px）：`size` 给出时用它，否则用节点框的长边，再加 `spacing`。
///
/// 示例：节点 40×20、`Default`、spacing 10 -> 50。
pub fn node_sizes(graph: &Graph, size: &Param, spacing: f64) -> Vec<f64> {
    graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, nd)| {
            let own = finite(nd.width).max(finite(nd.height));
            (size.get(i, own).max(0.0) + finite(spacing)).min(1.0e5)
        })
        .collect()
}

/// 子图的拉力目标：每个节点所在的最内层子图，以及每个子图当前所有后代节点的中心。
/// 没有子图时为空。
#[derive(Debug, Clone, Default)]
pub struct ClusterPull {
    /// 每个节点的最内层子图（`None` 是顶层）。
    of: Vec<Option<usize>>,
    /// 每个子图的父子图。
    parent: Vec<Option<usize>>,
    /// 每个子图的当前中心。
    pub centers: Vec<Point>,
    /// 每个子图的后代节点数。
    counts: Vec<usize>,
}

impl ClusterPull {
    /// 由图的子图结构建立；没有子图时返回 `None`。示例：一个子图含节点 0、1 -> `Some`。
    pub fn new(graph: &Graph) -> Option<ClusterPull> {
        let nc = graph.clusters.len();
        if nc == 0 {
            return None;
        }
        let ok = |c: Option<usize>| c.filter(|&c| c < nc);
        Some(ClusterPull {
            of: graph.nodes.iter().map(|nd| ok(nd.cluster)).collect(),
            parent: graph.clusters.iter().map(|c| ok(c.parent)).collect(),
            centers: vec![Point::default(); nc],
            counts: vec![0; nc],
        })
    }

    /// 按当前位置重算每个子图的中心（后代节点的平均位置）。示例：成员在 `(0,0)`、`(10,0)` -> `(5,0)`。
    pub fn update(&mut self, pos: &[Point]) {
        let nc = self.centers.len();
        self.centers.iter_mut().for_each(|c| *c = Point::default());
        self.counts.iter_mut().for_each(|c| *c = 0);
        for (i, p) in pos.iter().enumerate() {
            let mut c = self.of.get(i).copied().flatten();
            let mut steps = 0;
            while let Some(k) = c {
                self.centers[k].x += p.x;
                self.centers[k].y += p.y;
                self.counts[k] += 1;
                c = self.parent[k];
                steps += 1;
                if steps > nc {
                    break;
                }
            }
        }
        for (c, &k) in self.centers.iter_mut().zip(&self.counts) {
            if k > 0 {
                c.x /= k as f64;
                c.y /= k as f64;
            }
        }
    }

    /// 节点 `i` 被拉向的目标：(子图中心, 权重)，最内层权重 1，每往外一层减半。
    ///
    /// 示例：节点在子图 1、子图 1 在子图 0 里 -> `[(中心1, 1.0), (中心0, 0.5)]`。
    pub fn targets(&self, i: usize) -> Vec<(Point, f64)> {
        let mut out = Vec::new();
        let mut c = self.of.get(i).copied().flatten();
        let mut w = 1.0;
        while let Some(k) = c {
            out.push((self.centers[k], w));
            c = self.parent[k];
            w *= 0.5;
            if out.len() > self.parent.len() {
                break;
            }
        }
        out
    }
}

/// 收尾：坐标非有限的换成 `fallback`，有子图（或 `separate` 为真）时由内向外去重叠，再交给
/// [`from_centers`]。`sizes` 是去重叠用的直径（px），`gap` 是最小间距。
///
/// 示例：两个子图压在一起 -> 子图被推开后再算框。
pub fn finish(
    graph: &Graph,
    mut pos: Vec<Point>,
    sizes: &[f64],
    separate: bool,
    gap: f64,
    fallback: Point,
) -> Positions {
    for p in &mut pos {
        if !(p.x.is_finite() && p.y.is_finite()) || p.x.abs() > 1.0e7 || p.y.abs() > 1.0e7 {
            *p = fallback;
        }
    }
    if separate || !graph.clusters.is_empty() {
        let boxes: Vec<(f64, f64)> = graph
            .nodes
            .iter()
            .zip(sizes)
            .map(|(nd, &s)| {
                if separate {
                    (s.max(finite(nd.width)), s.max(finite(nd.height)))
                } else {
                    (finite(nd.width), finite(nd.height))
                }
            })
            .collect();
        separate_nested(graph, &mut pos, &boxes, gap);
    }
    from_centers(graph, &pos)
}
