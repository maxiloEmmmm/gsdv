//! G6 的 `force`（@antv/layout `ForceLayout`）：库仑斥力 + 弹簧引力 + 重力 + 碰撞，
//! 带阻尼的速度积分，平均位移小于 `minMovement` 或到迭代上限时停。
//!
//! 每一步（与 @antv/layout 一致）：
//! - 斥力：加速度 `factor / coulombDisScale² × nodeStrength / d²`（沿连线向外），除以质量；
//!   节点多时用 Barnes–Hut（θ² = 0.81）；
//! - 引力：每条边 `(linkDistance - d) × edgeStrength` 按质量倒数分给两端；两端距离小于两者尺寸之和时不拉
//!   （G6 原样，防止压到一起）；
//! - 碰撞（`preventOverlap`）：重叠量 × `collideStrength` × 500；
//! - 重力：`gravity × (p - center) / mass`；聚类（`clustering`）：拉向同类节点的当前中心；
//! - 速度 `(v + a × interval) × damping`，限速 `maxSpeed`；位置 `+= v × interval`。
//!
//! 质量默认按度数：度数 < 5 为 1，否则 `度数 × 5`。

use super::{
    BARNES_HUT_MIN, ClusterPull, Param, degrees, finish, initial_positions, iteration_cap,
    node_sizes,
};
use crate::geom::Point;
use crate::graph::{Graph, Layout, LayoutError, Positions};
use crate::grid::pos_or;
use crate::place::finite;
use crate::quadtree::QuadTree;
use crate::rng::{Lcg, SEED};

/// G6 `force` 的参数（字段名对应 G6 选项）。
#[derive(Debug, Clone, PartialEq)]
pub struct ForceLayout {
    /// 视口宽（随机初值的范围、默认中心）。
    pub width: f64,
    /// 视口高。
    pub height: f64,
    /// 重力中心（`center`）；`None` 是视口中心。
    pub center: Option<Point>,
    /// 边的理想长度（`linkDistance`，逐边，默认 200）。
    pub link_distance: Param,
    /// 节点斥力强度（`nodeStrength`，逐节点，默认 1000）。
    pub node_strength: Param,
    /// 边的引力强度（`edgeStrength`，逐边，默认 50）。
    pub edge_strength: Param,
    /// 节点尺寸（`nodeSize`，逐节点；默认节点框的长边）。
    pub node_size: Param,
    /// 节点间距（`nodeSpacing`），加在尺寸上。
    pub node_spacing: f64,
    /// 质量（`getMass`，逐节点；默认按度数）。
    pub mass: Param,
    /// 防重叠（`preventOverlap`，默认开）。
    pub prevent_overlap: bool,
    /// 碰撞强度（`collideStrength`）。
    pub collide_strength: f64,
    /// 重力（`gravity`）。
    pub gravity: f64,
    /// 斥力系数（`factor`）。
    pub factor: f64,
    /// 库仑距离缩放（`coulombDisScale`）。
    pub coulomb_dis_scale: f64,
    /// 阻尼（`damping`）。
    pub damping: f64,
    /// 速度上限（`maxSpeed`）。
    pub max_speed: f64,
    /// 平均位移小于它时停（`minMovement`）。
    pub min_movement: f64,
    /// 积分步长（`interval`）。
    pub interval: f64,
    /// 迭代上限（`maxIteration`；实际还按图的大小封顶，见 [`iteration_cap`]）。
    pub max_iteration: usize,
    /// 聚类：每个节点的类别号（`clustering` + `nodeClusterBy`）；空表示不聚类。
    pub clusters: Vec<usize>,
    /// 聚类的拉力（`clusterNodeStrength`）。
    pub cluster_strength: f64,
    /// 向心力（`centripetalOptions` / `leafCluster`）；`None` 不加。
    pub centripetal: Option<Centripetal>,
    /// 初始位置（数据坐标或流水线上一个布局的结果）；非有限的项随机。
    pub init: Vec<Point>,
    /// 随机种子。
    pub seed: u64,
}

/// G6 `force` 的向心力（/layout `forceCentripetal`）：按节点类别拉向一个中心，加速度
/// `强度 × (p - 中心) / 质量`。类别：孤点（度 0）用 `single`，只有入边或只有出边的节点用 `leaf`，其余 `others`。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Centripetal {
    /// 叶子的强度（`leaf`，逐节点，默认 2）。
    pub leaf: Param,
    /// 孤点的强度（`single`，逐节点，默认 2）。
    pub single: Param,
    /// 其余节点的强度（`others`，逐节点，默认 1）。
    pub others: Param,
    /// 中心（`center`）；`None` 是布局中心。
    pub center: Option<Point>,
    /// `leafCluster` 模式：每个节点的类别号（`nodeClusterBy`）；非空时按 G6 的叶子聚类规则：度为 1 的节点
    /// 拉向同一个核心节点下同类叶子的初始平均位置（强度 `clusterNodeStrength`，同类即全部时 1），孤点以
    /// 强度 100 拉向中心，其余不受力。
    pub leaf_cluster: Vec<usize>,
}

/// 默认值同 @antv/layout `force`（视口 300×300）。
impl Default for ForceLayout {
    fn default() -> ForceLayout {
        ForceLayout {
            width: 300.0,
            height: 300.0,
            center: None,
            link_distance: Param::Const(200.0),
            node_strength: Param::Const(1000.0),
            edge_strength: Param::Const(50.0),
            node_size: Param::Default,
            node_spacing: 0.0,
            mass: Param::Default,
            prevent_overlap: true,
            collide_strength: 1.0,
            gravity: 10.0,
            factor: 1.0,
            coulomb_dis_scale: 0.005,
            damping: 0.9,
            max_speed: 200.0,
            min_movement: 0.4,
            interval: 0.02,
            max_iteration: 500,
            clusters: Vec::new(),
            cluster_strength: 20.0,
            centripetal: None,
            init: Vec::new(),
            seed: SEED,
        }
    }
}

/// 碰撞力的放大系数（@antv/layout `COLLIDE_SCALE`）。
const COLLIDE_SCALE: f64 = 500.0;

/// Barnes–Hut 的 θ（格子边长 < θ × 距离时合成）：G6 的判据是 `边长² × 0.81 < 距离²`，即 θ = 1 / 0.9。
const THETA: f64 = 1.0 / 0.9;

impl Layout for ForceLayout {
    /// 力导向布局。示例：一条边的两个节点 -> 两个节点相距约 `linkDistance`，中点在视口中心附近。
    fn layout(&self, graph: &Graph) -> Result<Positions, LayoutError> {
        graph.validate()?;
        let n = graph.nodes.len();
        let (w, h) = (pos_or(self.width, 300.0), pos_or(self.height, 300.0));
        let c = self
            .center
            .map(|p| Point::new(finite(p.x), finite(p.y)))
            .unwrap_or(Point::new(w / 2.0, h / 2.0));
        let sizes = node_sizes(graph, &self.node_size, self.node_spacing);
        let mut rng = Lcg::new(self.seed);
        let mut pos = initial_positions(n, &self.init, w, h, &mut rng);
        if n == 0 {
            return Ok(finish(graph, pos, &sizes, false, 0.0, c));
        }
        let deg = degrees(graph);
        let mass: Vec<f64> = (0..n)
            .map(|i| {
                let d = if deg[i] < 5 { 1.0 } else { deg[i] as f64 * 5.0 };
                self.mass.get(i, d).max(1e-6)
            })
            .collect();
        let cds = finite(self.coulomb_dis_scale);
        let weight_param = if cds != 0.0 {
            finite(self.factor) / (cds * cds)
        } else {
            0.0
        };
        let charge: Vec<f64> = (0..n)
            .map(|i| weight_param * self.node_strength.get(i, 1000.0))
            .collect();
        let edges: Vec<(usize, usize, f64, f64)> = graph
            .edges
            .iter()
            .enumerate()
            .filter(|(_, e)| e.source != e.target)
            .map(|(k, e)| {
                (
                    e.source,
                    e.target,
                    self.link_distance.get(k, 200.0),
                    self.edge_strength.get(k, 50.0),
                )
            })
            .collect();
        let mut pull = ClusterPull::new(graph);
        let clustering = self.clusters.len() == n && n > 0;
        let n_clusters = if clustering {
            self.clusters.iter().max().map_or(0, |m| m + 1)
        } else {
            0
        };
        // 向心力（聚类开着时由聚类负责，与 G6 一样覆盖它）：每个节点的 (强度, 中心)。
        let pulls: Vec<Option<(f64, Point)>> = match &self.centripetal {
            Some(cp) if !clustering => {
                centripetal_pulls(graph, cp, &pos, c, finite(self.cluster_strength))
            }
            _ => Vec::new(),
        };
        let mut vel = vec![Point::default(); n];
        let mut acc = vec![Point::default(); n];
        let iters = iteration_cap(self.max_iteration, n);
        let (interval, damping, max_speed) = (
            finite(self.interval),
            finite(self.damping),
            finite(self.max_speed),
        );
        let radii: Vec<f64> = sizes.iter().map(|s| s / 2.0).collect();
        for it in 0..iters {
            acc.iter_mut().for_each(|a| *a = Point::default());
            // 节点多时建一棵树，斥力（远场）与碰撞（近邻）共用。
            let tree = (n >= BARNES_HUT_MIN).then(|| {
                let xs: Vec<f64> = pos.iter().map(|p| p.x).collect();
                let ys: Vec<f64> = pos.iter().map(|p| p.y).collect();
                QuadTree::build(&xs, &ys, &charge, &radii)
            });
            // 斥力。
            if let Some(tree) = &tree {
                let rep = super::par_map(n, |i| {
                    let (mut ax, mut ay) = (0.0, 0.0);
                    tree.far_field(i, pos[i].x, pos[i].y, THETA, |dx, dy, q| {
                        let (dx, dy) = (
                            if dx == 0.0 { 0.1 } else { dx },
                            if dy == 0.0 { 0.1 } else { dy },
                        );
                        let l2 = dx * dx + dy * dy;
                        let p = q / (l2 * l2.sqrt());
                        ax -= dx * p;
                        ay -= dy * p;
                    });
                    Point::new(ax / mass[i], ay / mass[i])
                });
                for (a, r) in acc.iter_mut().zip(rep) {
                    a.x += r.x;
                    a.y += r.y;
                }
            } else {
                for i in 0..n {
                    for j in (i + 1)..n {
                        let dx = pos[i].x - pos[j].x;
                        let dy = pos[i].y - pos[j].y;
                        let (dx, dy) = (
                            if dx == 0.0 { 0.1 } else { dx },
                            if dy == 0.0 { 0.1 } else { dy },
                        );
                        let l2 = dx * dx + dy * dy;
                        let l3 = l2 * l2.sqrt();
                        let (pi, pj) = (charge[j] / l3, charge[i] / l3);
                        acc[i].x += dx * pi / mass[i];
                        acc[i].y += dy * pi / mass[i];
                        acc[j].x -= dx * pj / mass[j];
                        acc[j].y -= dy * pj / mass[j];
                    }
                }
            }
            // 引力。
            for &(s, t, dist, strength) in &edges {
                let (mut vx, mut vy) = (pos[t].x - pos[s].x, pos[t].y - pos[s].y);
                if vx == 0.0 && vy == 0.0 {
                    (vx, vy) = (0.01, 0.01);
                }
                let len = (vx * vx + vy * vy).sqrt();
                if len < sizes[s] + sizes[t] {
                    continue;
                }
                let p = (dist - len) * strength;
                let (dx, dy) = (vx / len * p, vy / len * p);
                acc[s].x -= dx / mass[s];
                acc[s].y -= dy / mass[s];
                acc[t].x += dx / mass[t];
                acc[t].y += dy / mass[t];
            }
            // 碰撞。
            if self.prevent_overlap && self.collide_strength > 0.0 {
                collide(
                    &pos,
                    &sizes,
                    &mass,
                    self.collide_strength,
                    tree.as_ref(),
                    &mut acc,
                );
            }
            // 重力。
            let g = finite(self.gravity);
            if g != 0.0 {
                for i in 0..n {
                    acc[i].x -= g * (pos[i].x - c.x) / mass[i];
                    acc[i].y -= g * (pos[i].y - c.y) / mass[i];
                }
            }
            // 聚类：拉向同类节点的当前中心（G6 用初始化前的中心，全在原点；这里用实时中心）。
            if clustering {
                let mut centers = vec![(0.0, 0.0, 0usize); n_clusters];
                for (i, &k) in self.clusters.iter().enumerate() {
                    centers[k].0 += pos[i].x;
                    centers[k].1 += pos[i].y;
                    centers[k].2 += 1;
                }
                let s = finite(self.cluster_strength);
                for (i, &k) in self.clusters.iter().enumerate() {
                    let (cx, cy, m) = centers[k];
                    let (cx, cy) = (cx / m as f64, cy / m as f64);
                    acc[i].x -= s * (pos[i].x - cx) / mass[i];
                    acc[i].y -= s * (pos[i].y - cy) / mass[i];
                }
            }
            // 向心力。
            for (i, p) in pulls.iter().enumerate() {
                if let Some((s, t)) = p {
                    acc[i].x -= s * (pos[i].x - t.x) / mass[i];
                    acc[i].y -= s * (pos[i].y - t.y) / mass[i];
                }
            }
            // combo：拉向所在子图的中心（G6 的 force 不感知 combo；拉在一起 combo 才不散）。
            if let Some(pull) = pull.as_mut() {
                pull.update(&pos);
                let s = finite(self.cluster_strength).max(g * 2.0);
                for i in 0..n {
                    for (t, wgt) in pull.targets(i) {
                        acc[i].x -= s * wgt * (pos[i].x - t.x) / mass[i];
                        acc[i].y -= s * wgt * (pos[i].y - t.y) / mass[i];
                    }
                }
            }
            // 积分。
            let mut moved = 0.0;
            for i in 0..n {
                let mut vx = (vel[i].x + acc[i].x * interval) * damping;
                let mut vy = (vel[i].y + acc[i].y * interval) * damping;
                let vl = (vx * vx + vy * vy).sqrt();
                if vl > max_speed && vl > 0.0 {
                    vx *= max_speed / vl;
                    vy *= max_speed / vl;
                }
                if !(vx.is_finite() && vy.is_finite()) {
                    (vx, vy) = (0.0, 0.0);
                }
                vel[i] = Point::new(vx, vy);
                let (dx, dy) = (vx * interval, vy * interval);
                pos[i].x += dx;
                pos[i].y += dy;
                moved += (dx * dx + dy * dy).sqrt();
            }
            if it > 0 && moved / n as f64 <= self.min_movement {
                break;
            }
        }
        Ok(finish(graph, pos, &sizes, self.prevent_overlap, 0.0, c))
    }
}

/// 碰撞：重叠的两个节点（半径 = 尺寸 / 2）沿连线推开，力 = 重叠量 × 强度 × 500 / 质量。
/// 节点多时用四叉树找近邻。
///
/// 示例：两个尺寸 20 的节点相距 10 -> 各受 `10 × 500` 的反向加速度。
fn collide(
    pos: &[Point],
    sizes: &[f64],
    mass: &[f64],
    strength: f64,
    tree: Option<&QuadTree>,
    acc: &mut [Point],
) {
    let n = pos.len();
    // 节点 i 受 j 的推力（对称：j 受到的正好相反）；重合时按下标给方向（G6 原样）。
    let push = |i: usize, j: usize| -> Option<Point> {
        let (mut dx, mut dy) = (pos[i].x - pos[j].x, pos[i].y - pos[j].y);
        let mut dist = (dx * dx + dy * dy).sqrt();
        let min = (sizes[i] + sizes[j]) / 2.0;
        if dist >= min {
            return None;
        }
        if dist < 1e-6 {
            let e = if i < j { 1e-6 } else { -1e-6 };
            (dx, dy, dist) = (e, 0.0, 1e-6);
        }
        let f = (min - dist) * strength * COLLIDE_SCALE / dist;
        Some(Point::new(dx * f, dy * f))
    };
    let Some(tree) = tree else {
        for i in 0..n {
            for j in (i + 1)..n {
                if let Some(p) = push(i, j) {
                    acc[i].x += p.x / mass[i];
                    acc[i].y += p.y / mass[i];
                    acc[j].x -= p.x / mass[j];
                    acc[j].y -= p.y / mass[j];
                }
            }
        }
        return;
    };
    // 每个节点各自累加它受的推力（与逐对加减的结果相同），可以并行。
    let got = super::par_map(n, |i| {
        let mut a = Point::default();
        tree.near(pos[i].x, pos[i].y, sizes[i] / 2.0, |j| {
            if j != i
                && let Some(p) = push(i, j)
            {
                a.x += p.x;
                a.y += p.y;
            }
        });
        Point::new(a.x / mass[i], a.y / mass[i])
    });
    for (a, g) in acc.iter_mut().zip(got) {
        a.x += g.x;
        a.y += g.y;
    }
}

/// 每个节点的向心力（强度, 中心）；`None` 不受力。`init` 是初始位置（叶子聚类的中心按它算，与 G6 在
/// 初始化时算一次一样），`center` 是布局中心，`cluster_strength` 是 `clusterNodeStrength`。
///
/// 示例：普通模式、默认强度、节点 0 → 1 → 2 -> 0 与 2 是叶子（强度 2）、1 是其余（强度 1），中心都是布局中心；
/// 叶子聚类模式、核心 0 带三片同类叶子 -> 三片叶子各拉向三者初始位置的平均。
fn centripetal_pulls(
    graph: &Graph,
    cp: &Centripetal,
    init: &[Point],
    center: Point,
    cluster_strength: f64,
) -> Vec<Option<(f64, Point)>> {
    let n = graph.nodes.len();
    let (mut indeg, mut outdeg) = (vec![0usize; n], vec![0usize; n]);
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for e in graph.edges.iter().filter(|e| e.source != e.target) {
        outdeg[e.source] += 1;
        indeg[e.target] += 1;
        adj[e.source].push(e.target);
        adj[e.target].push(e.source);
    }
    let leafish = |i: usize| indeg[i] == 0 || outdeg[i] == 0;
    if cp.leaf_cluster.len() != n {
        let target = cp
            .center
            .map(|p| Point::new(finite(p.x), finite(p.y)))
            .unwrap_or(center);
        return (0..n)
            .map(|i| {
                let s = if adj[i].is_empty() {
                    cp.single.get(i, 2.0)
                } else if leafish(i) {
                    cp.leaf.get(i, 2.0)
                } else {
                    cp.others.get(i, 1.0)
                };
                (s != 0.0).then_some((finite(s), target))
            })
            .collect();
    }
    // leafCluster：G6 `getSameTypeLeafMap` + 叶子聚类的 centripetal 选项。
    let keys = &cp.leaf_cluster;
    let mut distinct = keys.clone();
    distinct.sort_unstable();
    distinct.dedup();
    (0..n)
        .map(|i| {
            if adj[i].is_empty() {
                // G6 拉向 (100, 100)（画布左上角附近）；这里拉向布局中心，孤点不跑到角落。
                return Some((100.0, center));
            }
            if adj[i].len() != 1 {
                return None;
            }
            let core = adj[i][0];
            let siblings: Vec<usize> = adj[core].iter().copied().filter(|&s| leafish(s)).collect();
            let same: Vec<usize> = siblings
                .iter()
                .copied()
                .filter(|&s| keys[s] == keys[i])
                .collect();
            if same.len() <= 1 {
                return None;
            }
            let s = if same.len() == siblings.len() || distinct.len() == 1 {
                1.0
            } else {
                cluster_strength
            };
            let k = same.len() as f64;
            let (sx, sy) = same.iter().fold((0.0, 0.0), |a, &j| {
                (a.0 + finite(init[j].x), a.1 + finite(init[j].y))
            });
            Some((s, Point::new(sx / k, sy / k)))
        })
        .collect()
}
