//! 多维缩放（G6 `mds`）：让两点的欧氏距离接近最短路距离 × `linkDistance`。
//!
//! - 小图（≤ [`FULL_MAX`] 个节点）：经典 MDS——全源最短路（BFS），不可达的对取最大的有限距离（G6 原样），
//!   双中心化后取前两个特征向量 × √特征值。
//! - 大图：pivot MDS（Brandes & Pich 2006）——只算到 [`PIVOTS`] 个枢纽节点（最远点采样）的距离，
//!   内存 O(n × k)，时间 O(k (n + m))；G6 的 O(n³) SVD 在几千个节点时太慢、太占内存。
//!
//! 特征向量用幂迭代（确定的初值，第二个向量对第一个正交化），符号按"绝对值最大的分量为正"固定，
//! 结果不随实现而翻转（G6 的翻转取决于 SVD 库）。

use crate::geom::Point;
use crate::graph::{Graph, Layout, LayoutError, Positions};
use crate::grid::pos_or;
use crate::place::finite;
use std::collections::VecDeque;

/// 全量经典 MDS 的节点数上限，再多用 pivot MDS。
pub const FULL_MAX: usize = 300;

/// pivot MDS 的枢纽数。
pub const PIVOTS: usize = 64;

/// 幂迭代的最多次数。
const POWER_ITERS: usize = 300;

/// `mds` 的参数。
#[derive(Debug, Clone, PartialEq)]
pub struct MdsLayout {
    /// 视口宽（默认中心）。
    pub width: f64,
    /// 视口高。
    pub height: f64,
    /// 中心（`center`）；`None` 是视口中心。
    pub center: Option<Point>,
    /// 每一跳的理想距离（`linkDistance`，默认 50）。
    pub link_distance: f64,
}

/// 默认值同 @antv/layout `mds`（中心取视口中心，与 G6 运行时一致）。
impl Default for MdsLayout {
    fn default() -> MdsLayout {
        MdsLayout {
            width: 300.0,
            height: 300.0,
            center: None,
            link_distance: 50.0,
        }
    }
}

/// 无向邻接表（去掉自环）。示例：边 `0 → 1` -> `[[1], [0]]`。
fn adjacency(graph: &Graph) -> Vec<Vec<usize>> {
    let n = graph.nodes.len();
    let mut adj = vec![Vec::new(); n];
    for e in &graph.edges {
        if e.source < n && e.target < n && e.source != e.target {
            adj[e.source].push(e.target);
            adj[e.target].push(e.source);
        }
    }
    adj
}

/// 从 `src` 出发的跳数（不可达为无穷）。示例：链 `0-1-2`、`src = 0` -> `[0, 1, 2]`。
fn bfs(adj: &[Vec<usize>], src: usize, out: &mut [f64], q: &mut VecDeque<usize>) {
    out.iter_mut().for_each(|d| *d = f64::INFINITY);
    out[src] = 0.0;
    q.clear();
    q.push_back(src);
    while let Some(v) = q.pop_front() {
        for &u in &adj[v] {
            if out[u].is_infinite() {
                out[u] = out[v] + 1.0;
                q.push_back(u);
            }
        }
    }
}

/// 对称矩阵（`n × n`，行优先，`mul(v, out)` 算 `M v`）的前两个特征对（幂迭代 + 正交化）。
///
/// 示例：`diag(3, 1)` -> 特征值 `[3, 1]`、向量 `e1`、`e2`。
fn top2(n: usize, mul: &dyn Fn(&[f64], &mut [f64])) -> [(f64, Vec<f64>); 2] {
    let mut out: [(f64, Vec<f64>); 2] = [(0.0, vec![0.0; n]), (0.0, vec![0.0; n])];
    let mut tmp = vec![0.0; n];
    for k in 0..2 {
        // 确定的、与常向量不平行的初值。
        let mut v: Vec<f64> = (0..n)
            .map(|i| ((i * (k + 3) + 1) as f64 * 0.618_034).fract() - 0.5)
            .collect();
        let mut lambda = 0.0;
        for _ in 0..POWER_ITERS {
            if k == 1 {
                let dot: f64 = v.iter().zip(&out[0].1).map(|(a, b)| a * b).sum();
                v.iter_mut().zip(&out[0].1).for_each(|(a, b)| *a -= dot * b);
            }
            let norm = v.iter().map(|a| a * a).sum::<f64>().sqrt();
            if norm < 1e-300 || !norm.is_finite() {
                break;
            }
            v.iter_mut().for_each(|a| *a /= norm);
            mul(&v, &mut tmp);
            let next: f64 = v.iter().zip(&tmp).map(|(a, b)| a * b).sum();
            std::mem::swap(&mut v, &mut tmp);
            let done = (next - lambda).abs() <= 1e-10 * next.abs().max(1.0);
            lambda = next;
            if done {
                break;
            }
        }
        if k == 1 {
            let dot: f64 = v.iter().zip(&out[0].1).map(|(a, b)| a * b).sum();
            v.iter_mut().zip(&out[0].1).for_each(|(a, b)| *a -= dot * b);
        }
        let norm = v.iter().map(|a| a * a).sum::<f64>().sqrt();
        if norm > 0.0 && norm.is_finite() {
            v.iter_mut().for_each(|a| *a /= norm);
        } else {
            v.iter_mut().for_each(|a| *a = 0.0);
        }
        // 固定符号：绝对值最大的分量为正。
        let big = v
            .iter()
            .copied()
            .fold(0.0f64, |m, a| if a.abs() > m.abs() { a } else { m });
        if big < 0.0 {
            v.iter_mut().for_each(|a| *a = -*a);
        }
        out[k] = (lambda, v);
    }
    out
}

/// 平方距离矩阵按行列双中心化：`B = -½ (D² - 行均值 - 列均值 + 总均值)`（原地，`rows × cols`）。
///
/// 示例：两点距离 2 -> `[[1, -1], [-1, 1]]`。
fn double_center(d2: &mut [f64], rows: usize, cols: usize) {
    let mut rm = vec![0.0; rows];
    let mut cm = vec![0.0; cols];
    let mut total = 0.0;
    for i in 0..rows {
        for j in 0..cols {
            let v = d2[i * cols + j];
            rm[i] += v;
            cm[j] += v;
            total += v;
        }
    }
    rm.iter_mut().for_each(|v| *v /= cols as f64);
    cm.iter_mut().for_each(|v| *v /= rows as f64);
    total /= (rows * cols) as f64;
    for i in 0..rows {
        for j in 0..cols {
            let v = &mut d2[i * cols + j];
            *v = -0.5 * (*v - rm[i] - cm[j] + total);
        }
    }
}

impl MdsLayout {
    /// 相对坐标（未加中心）。示例：链 `0-1`、linkDistance 50 -> 两点相距 50。
    fn coords(&self, graph: &Graph) -> Vec<Point> {
        let n = graph.nodes.len();
        let adj = adjacency(graph);
        let ld = finite(self.link_distance);
        let mut q = VecDeque::new();
        let full = n <= FULL_MAX;
        let k = if full { n } else { PIVOTS.min(n) };
        // 枢纽：全量时是所有节点；否则最远点采样（从节点 0 开始，每次取离已选枢纽最远的）。
        let mut pivots = Vec::with_capacity(k);
        let mut d = vec![0.0; n * k]; // d[i * k + p]：节点 i 到第 p 个枢纽
        let mut row = vec![0.0; n];
        let mut nearest = vec![f64::INFINITY; n];
        for p in 0..k {
            let src = if full {
                p
            } else if p == 0 {
                0
            } else {
                // 不可达的节点（无穷）最远，优先当枢纽，各连通分量都有枢纽。
                (0..n)
                    .max_by(|&a, &b| nearest[a].total_cmp(&nearest[b]).then(b.cmp(&a)))
                    .unwrap_or(0)
            };
            pivots.push(src);
            bfs(&adj, src, &mut row, &mut q);
            for i in 0..n {
                d[i * k + p] = row[i];
                nearest[i] = nearest[i].min(row[i]);
            }
        }
        // 不可达取最大的有限距离（G6 handleInfinity），再按 linkDistance 缩放、平方。
        let max = d
            .iter()
            .copied()
            .filter(|v| v.is_finite())
            .fold(0.0f64, f64::max);
        for v in &mut d {
            let x = if v.is_finite() { *v } else { max } * ld;
            *v = x * x;
        }
        double_center(&mut d, n, k);
        if full {
            let mul = |v: &[f64], out: &mut [f64]| {
                for i in 0..n {
                    out[i] = d[i * n..(i + 1) * n]
                        .iter()
                        .zip(v)
                        .map(|(a, b)| a * b)
                        .sum();
                }
            };
            let [(l0, v0), (l1, v1)] = top2(n, &mul);
            let (s0, s1) = (l0.max(0.0).sqrt(), l1.max(0.0).sqrt());
            return (0..n).map(|i| Point::new(v0[i] * s0, v1[i] * s1)).collect();
        }
        // pivot MDS：CᵀC（k × k）的特征向量 v，坐标 = C v / σ^¼。
        let mut ctc = vec![0.0; k * k];
        for i in 0..n {
            let r = &d[i * k..(i + 1) * k];
            for a in 0..k {
                for b in a..k {
                    ctc[a * k + b] += r[a] * r[b];
                }
            }
        }
        for a in 0..k {
            for b in 0..a {
                ctc[a * k + b] = ctc[b * k + a];
            }
        }
        let mul = |v: &[f64], out: &mut [f64]| {
            for a in 0..k {
                out[a] = ctc[a * k..(a + 1) * k]
                    .iter()
                    .zip(v)
                    .map(|(x, y)| x * y)
                    .sum();
            }
        };
        let [(l0, v0), (l1, v1)] = top2(k, &mul);
        let scale = |l: f64| if l > 0.0 { 1.0 / l.sqrt().sqrt() } else { 0.0 };
        let (s0, s1) = (scale(l0), scale(l1));
        (0..n)
            .map(|i| {
                let r = &d[i * k..(i + 1) * k];
                let x: f64 = r.iter().zip(&v0).map(|(a, b)| a * b).sum();
                let y: f64 = r.iter().zip(&v1).map(|(a, b)| a * b).sum();
                Point::new(x * s0, y * s1)
            })
            .collect()
    }
}

impl Layout for MdsLayout {
    /// MDS。示例：三个节点的链、linkDistance 50 -> 三点共线、相邻相距约 50，中点在视口中心。
    fn layout(&self, graph: &Graph) -> Result<Positions, LayoutError> {
        graph.validate()?;
        let n = graph.nodes.len();
        let (w, h) = (pos_or(self.width, 300.0), pos_or(self.height, 300.0));
        let c = self
            .center
            .map(|p| Point::new(finite(p.x), finite(p.y)))
            .unwrap_or(Point::new(w / 2.0, h / 2.0));
        let rel = if n <= 1 {
            vec![Point::default(); n]
        } else {
            self.coords(graph)
        };
        let centers: Vec<Point> = rel
            .iter()
            .map(|p| Point::new(c.x + finite(p.x), c.y + finite(p.y)))
            .collect();
        // 有意偏离：结束后把压在一起的节点推开（最短路距离相同的节点 MDS 坐标重合，G6 叠在一起读不清）；
        // 有 combo 时由内向外。
        let sizes: Vec<f64> = graph
            .nodes
            .iter()
            .map(|nd| finite(nd.width).max(finite(nd.height)))
            .collect();
        Ok(crate::force::finish(
            graph,
            centers,
            &sizes,
            true,
            crate::radial::MIN_GAP,
            c,
        ))
    }
}
