//! G6 的 `fruchterman`（Fruchterman–Reingold）：斥力 `k² / d`、引力 `d² / k`、指向中心的重力，
//! 每步位移不超过 `√面积 / 10 × speed / 800`。
//!
//! `k² = 面积 / (n + 1)`；重力 `0.01 × k × gravity × (p - center)`；聚类（`clustering`）时再加
//! 指向同类节点中心、大小 `k × clusterGravity` 的力。G6 默认跑满 `maxIteration`（1000）步；这里按图的大小
//! 封顶，节点多时斥力用 Barnes–Hut。

use super::{ClusterPull, finish, initial_positions, iteration_cap};
use crate::geom::Point;
use crate::graph::{Graph, Layout, LayoutError, Positions};
use crate::grid::pos_or;
use crate::place::finite;
use crate::quadtree::QuadTree;
use crate::rng::{Lcg, SEED};

/// `fruchterman` 的参数。
#[derive(Debug, Clone, PartialEq)]
pub struct FruchtermanLayout {
    /// 视口宽（面积、随机初值范围）。
    pub width: f64,
    /// 视口高。
    pub height: f64,
    /// 重力中心（`center`）；`None` 是视口中心。
    pub center: Option<Point>,
    /// 迭代次数（`maxIteration`，默认 1000）。
    pub max_iteration: usize,
    /// 重力（`gravity`，默认 10）。
    pub gravity: f64,
    /// 速度（`speed`，默认 5）。
    pub speed: f64,
    /// 聚类：每个节点的类别号（`clustering` + `nodeClusterBy`）；空表示不聚类。
    pub clusters: Vec<usize>,
    /// 聚类重力（`clusterGravity`，默认 10）。
    pub cluster_gravity: f64,
    /// 初始位置；非有限的项随机。
    pub init: Vec<Point>,
    /// 随机种子。
    pub seed: u64,
}

/// 默认值同 @antv/layout `fruchterman`。
impl Default for FruchtermanLayout {
    fn default() -> FruchtermanLayout {
        FruchtermanLayout {
            width: 300.0,
            height: 300.0,
            center: None,
            max_iteration: 1000,
            gravity: 10.0,
            speed: 5.0,
            clusters: Vec::new(),
            cluster_gravity: 10.0,
            init: Vec::new(),
            seed: SEED,
        }
    }
}

/// 速度的除数（@antv/layout `SPEED_DIVISOR`）。
const SPEED_DIVISOR: f64 = 800.0;

/// 节点多于这个数时斥力用 Barnes–Hut：fruchterman 的逐对斥力没有开方、很便宜，三百个节点以内逐对算更快。
const EXACT_MAX: usize = 300;

/// Barnes–Hut 的 θ（G6 的 fruchterman 逐对精确计算；大图这里近似，取与 G6 force 相同的精度）。
const THETA: f64 = 1.0 / 0.9;

impl Layout for FruchtermanLayout {
    /// Fruchterman–Reingold。示例：三角形 -> 三个节点大致等距地围在中心附近。
    fn layout(&self, graph: &Graph) -> Result<Positions, LayoutError> {
        graph.validate()?;
        let n = graph.nodes.len();
        let (w, h) = (pos_or(self.width, 300.0), pos_or(self.height, 300.0));
        let c = self
            .center
            .map(|p| Point::new(finite(p.x), finite(p.y)))
            .unwrap_or(Point::new(w / 2.0, h / 2.0));
        let sizes: Vec<f64> = graph
            .nodes
            .iter()
            .map(|nd| finite(nd.width).max(finite(nd.height)))
            .collect();
        if n <= 1 {
            return Ok(finish(graph, vec![c; n], &sizes, false, 0.0, c));
        }
        let mut rng = Lcg::new(self.seed);
        let mut pos = initial_positions(n, &self.init, w, h, &mut rng);
        let area = w * h;
        let k2 = area / (n as f64 + 1.0);
        let k = k2.sqrt();
        let iters = iteration_cap(self.max_iteration, n);
        // 迭代被封顶时按比例放大每步的位移上限：总行程与跑满时相当，大图不会还没展开就停。
        let boost = self.max_iteration.max(1) as f64 / iters.max(1) as f64;
        let step = area.sqrt() / 10.0 * finite(self.speed).max(0.0) / SPEED_DIVISOR * boost;
        let clustering = self.clusters.len() == n;
        let n_clusters = if clustering {
            self.clusters.iter().max().map_or(0, |m| m + 1)
        } else {
            0
        };
        let mut pull = ClusterPull::new(graph);
        let mut disp = vec![Point::default(); n];
        let gravity = 0.01 * k * finite(self.gravity);
        for _ in 0..iters {
            disp.iter_mut().for_each(|d| *d = Point::default());
            // 斥力 k² / d（沿连线向外）。
            if n >= EXACT_MAX {
                let xs: Vec<f64> = pos.iter().map(|p| p.x).collect();
                let ys: Vec<f64> = pos.iter().map(|p| p.y).collect();
                let tree = QuadTree::build(&xs, &ys, &[], &[]);
                let rep = super::par_map(n, |i| {
                    let (mut ax, mut ay) = (0.0, 0.0);
                    tree.far_field(i, pos[i].x, pos[i].y, THETA, |dx, dy, q| {
                        let (mut dx, mut dy, mut l2) = (dx, dy, dx * dx + dy * dy);
                        if l2 == 0.0 {
                            (dx, dy, l2) = (0.01, 0.01, 1.0);
                        }
                        let s = k2 * q / l2;
                        ax -= dx * s;
                        ay -= dy * s;
                    });
                    Point::new(ax, ay)
                });
                for (d, r) in disp.iter_mut().zip(rep) {
                    d.x += r.x;
                    d.y += r.y;
                }
            } else {
                for i in 0..n {
                    for j in (i + 1)..n {
                        let (mut vx, mut vy) = (pos[i].x - pos[j].x, pos[i].y - pos[j].y);
                        let mut l2 = vx * vx + vy * vy;
                        if l2 == 0.0 {
                            (vx, vy, l2) = (0.01, 0.01, 1.0);
                        }
                        let s = k2 / l2;
                        disp[i].x += vx * s;
                        disp[i].y += vy * s;
                        disp[j].x -= vx * s;
                        disp[j].y -= vy * s;
                    }
                }
            }
            // 引力 d² / k。
            for e in &graph.edges {
                let (s, t) = (e.source, e.target);
                if s == t {
                    continue;
                }
                let (vx, vy) = (pos[t].x - pos[s].x, pos[t].y - pos[s].y);
                let len = (vx * vx + vy * vy).sqrt();
                if len == 0.0 {
                    continue;
                }
                let m = len / k;
                disp[s].x += vx * m;
                disp[s].y += vy * m;
                disp[t].x -= vx * m;
                disp[t].y -= vy * m;
            }
            // 聚类重力：指向同类中心、大小 k × clusterGravity。
            if clustering && n_clusters > 0 {
                let mut cc = vec![(0.0, 0.0, 0usize); n_clusters];
                for (i, &q) in self.clusters.iter().enumerate() {
                    cc[q].0 += pos[i].x;
                    cc[q].1 += pos[i].y;
                    cc[q].2 += 1;
                }
                let g = k * finite(self.cluster_gravity);
                for (i, &q) in self.clusters.iter().enumerate() {
                    let (cx, cy) = (cc[q].0 / cc[q].2 as f64, cc[q].1 / cc[q].2 as f64);
                    let (vx, vy) = (pos[i].x - cx, pos[i].y - cy);
                    let d = (vx * vx + vy * vy).sqrt();
                    if d > 0.0 {
                        disp[i].x -= g * vx / d;
                        disp[i].y -= g * vy / d;
                    }
                }
            }
            // combo：同样的聚类重力，类别是节点所在的子图（G6 的 fruchterman 不感知 combo）。
            if let Some(pull) = pull.as_mut() {
                pull.update(&pos);
                let g = k * finite(self.cluster_gravity).max(1.0);
                for i in 0..n {
                    for (t, wgt) in pull.targets(i) {
                        let (vx, vy) = (pos[i].x - t.x, pos[i].y - t.y);
                        let d = (vx * vx + vy * vy).sqrt();
                        if d > 0.0 {
                            disp[i].x -= g * wgt * vx / d;
                            disp[i].y -= g * wgt * vy / d;
                        }
                    }
                }
            }
            // 重力。
            for i in 0..n {
                disp[i].x -= gravity * (pos[i].x - c.x);
                disp[i].y -= gravity * (pos[i].y - c.y);
            }
            // 限步长地移动。
            let mut max_move = 0.0f64;
            for i in 0..n {
                let d = (disp[i].x * disp[i].x + disp[i].y * disp[i].y).sqrt();
                if d == 0.0 || !d.is_finite() {
                    continue;
                }
                let lim = step.min(d);
                pos[i].x += disp[i].x * lim / d;
                pos[i].y += disp[i].y * lim / d;
                max_move = max_move.max(lim);
            }
            if max_move <= 0.0 {
                break;
            }
        }
        Ok(finish(graph, pos, &sizes, false, 0.0, c))
    }
}
