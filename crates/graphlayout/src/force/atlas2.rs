//! G6 的 `force-atlas2`（ForceAtlas2，Jacomy 等 2014）：度数加权的斥力 `kr (deg+1)(deg'+1) / d`、
//! 线性引力、强度 `kg (deg+1)` 的常数重力，自适应全局速度（摆动 / 牵引比）。
//!
//! 与 @antv/layout 一致：节点多于 250 时斥力用 Barnes–Hut（θ = 0.5），多于 100 时先剪掉叶子
//! （`prune`：叶子不参与，结束后放到邻居上再精调 100 步）；`maxIteration: 0` 按节点数自动取步数。
//! `preventOverlap` 时引力与斥力按"减去两端尺寸"的距离算，压在一起的节点用强斥力 `100 (deg+1)(deg'+1)`。
//! 有意的差别：剪枝后的精调也用 Barnes–Hut（G6 退回 O(n²)），步数按图的大小封顶。

use super::{ClusterPull, Param, degrees, finish, initial_positions, iteration_cap, node_sizes};
use crate::geom::Point;
use crate::graph::{Graph, Layout, LayoutError, Positions};
use crate::grid::pos_or;
use crate::place::finite;
use crate::quadtree::QuadTree;
use crate::rng::{Lcg, SEED};

/// `force-atlas2` 的参数。
#[derive(Debug, Clone, PartialEq)]
pub struct ForceAtlas2Layout {
    /// 视口宽。
    pub width: f64,
    /// 视口高。
    pub height: f64,
    /// 重力中心（`center`）；`None` 是视口中心。
    pub center: Option<Point>,
    /// 斥力系数（`kr`，默认 5）。
    pub kr: f64,
    /// 重力系数（`kg`，默认 1）。
    pub kg: f64,
    /// 速度系数（`ks`，默认 0.1）。
    pub ks: f64,
    /// 单步上限（`ksmax`，默认 10）。
    pub ks_max: f64,
    /// 容忍度（`tao`，默认 0.1）。
    pub tao: f64,
    /// `mode: 'linlog'`：引力取 `ln(1 + d)`。
    pub linlog: bool,
    /// `dissuadeHubs`：引力除以度数。
    pub dissuade_hubs: bool,
    /// 防重叠（`preventOverlap`）。
    pub prevent_overlap: bool,
    /// 节点尺寸（`nodeSize`，逐节点；默认节点框长边）。
    pub node_size: Param,
    /// 节点间距（`nodeSpacing`）。
    pub node_spacing: f64,
    /// 步数（`maxIteration`；0 按节点数自动）。
    pub max_iteration: usize,
    /// Barnes–Hut（`barnesHut`；`None` 按节点数自动）。
    pub barnes_hut: Option<bool>,
    /// 剪叶子（`prune`；`None` 按节点数自动）。
    pub prune: Option<bool>,
    /// 初始位置；非有限的项随机。
    pub init: Vec<Point>,
    /// 随机种子。
    pub seed: u64,
}

/// 默认值同 @antv/layout `force-atlas2`。
impl Default for ForceAtlas2Layout {
    fn default() -> ForceAtlas2Layout {
        ForceAtlas2Layout {
            width: 300.0,
            height: 300.0,
            center: None,
            kr: 5.0,
            kg: 1.0,
            ks: 0.1,
            ks_max: 10.0,
            tao: 0.1,
            linlog: false,
            dissuade_hubs: false,
            prevent_overlap: false,
            node_size: Param::Default,
            node_spacing: 0.0,
            max_iteration: 0,
            barnes_hut: None,
            prune: None,
            init: Vec::new(),
            seed: SEED,
        }
    }
}

/// Barnes–Hut 的 θ。G6 用 0.5；这里取 0.8（每步的相互作用约少一半，布局肉眼看不出差别），见 docs/g6-design.md 的偏离表。
const THETA: f64 = 0.8;

/// 一次模拟的不变量。
struct Sim<'a> {
    /// 参数。
    p: &'a ForceAtlas2Layout,
    /// 图。
    graph: &'a Graph,
    /// 度数。
    deg: Vec<usize>,
    /// 尺寸。
    sizes: Vec<f64>,
    /// 中心。
    center: Point,
    /// combo 拉力。
    pull: Option<ClusterPull>,
}

impl Sim<'_> {
    /// 跑 `iters` 步（`prune` 时叶子不动、不参与）。示例：见 [`ForceAtlas2Layout`]。
    fn run(&mut self, pos: &mut [Point], iters: usize, bh: bool, prune: bool) {
        let n = pos.len();
        let active: Vec<bool> = (0..n).map(|i| !(prune && self.deg[i] <= 1)).collect();
        let mut force = vec![Point::default(); n];
        let mut prev = vec![Point::default(); n];
        let mut sg = 0.0f64;
        let (kr, kg) = (finite(self.p.kr), finite(self.p.kg));
        let kr_prime = 100.0;
        for _ in 0..iters {
            std::mem::swap(&mut force, &mut prev);
            force.iter_mut().for_each(|f| *f = Point::default());
            // 引力。
            for e in &self.graph.edges {
                let (s, t) = (e.source, e.target);
                if s == t || !active[s] || !active[t] {
                    continue;
                }
                let (dx, dy) = (pos[t].x - pos[s].x, pos[t].y - pos[s].y);
                let d = (dx * dx + dy * dy).sqrt().max(1e-4);
                let (nx, ny) = (dx / d, dy / d);
                let eff = if self.p.prevent_overlap {
                    (d - self.sizes[s] - self.sizes[t]).max(0.0)
                } else {
                    d
                };
                let (mut fs, mut ft) = (eff, eff);
                if self.p.linlog {
                    fs = (1.0 + eff).ln();
                    ft = fs;
                }
                if self.p.dissuade_hubs {
                    fs = eff / self.deg[s].max(1) as f64;
                    ft = eff / self.deg[t].max(1) as f64;
                }
                force[s].x += fs * nx;
                force[s].y += fs * ny;
                force[t].x -= ft * nx;
                force[t].y -= ft * ny;
            }
            // 斥力。
            if bh && !self.p.prevent_overlap {
                let idx: Vec<usize> = (0..n).filter(|&i| active[i]).collect();
                let xs: Vec<f64> = idx.iter().map(|&i| pos[i].x).collect();
                let ys: Vec<f64> = idx.iter().map(|&i| pos[i].y).collect();
                let q: Vec<f64> = idx.iter().map(|&i| (self.deg[i] + 1) as f64).collect();
                let tree = QuadTree::build(&xs, &ys, &q, &[]);
                let deg = &self.deg;
                let pos_ro: &[Point] = pos;
                let rep = super::par_map(idx.len(), |k| {
                    let i = idx[k];
                    let di = (deg[i] + 1) as f64;
                    let (mut fx, mut fy) = (0.0, 0.0);
                    tree.far_field(k, pos_ro[i].x, pos_ro[i].y, THETA, |dx, dy, mass| {
                        let d2 = (dx * dx + dy * dy).max(1e-8);
                        let f = kr * di * mass / d2;
                        fx += f * dx;
                        fy += f * dy;
                    });
                    Point::new(fx, fy)
                });
                for (&i, r) in idx.iter().zip(rep) {
                    force[i].x -= r.x;
                    force[i].y -= r.y;
                }
            } else {
                for i in 0..n {
                    if !active[i] {
                        continue;
                    }
                    let di = (self.deg[i] + 1) as f64;
                    for j in (i + 1)..n {
                        if !active[j] {
                            continue;
                        }
                        let dj = (self.deg[j] + 1) as f64;
                        let (dx, dy) = (pos[j].x - pos[i].x, pos[j].y - pos[i].y);
                        let d = (dx * dx + dy * dy).sqrt().max(1e-4);
                        let (nx, ny) = (dx / d, dy / d);
                        let fr = if self.p.prevent_overlap {
                            let gap = d - self.sizes[i] - self.sizes[j];
                            if gap < 0.0 {
                                kr_prime * di * dj
                            } else if gap == 0.0 {
                                0.0
                            } else {
                                kr * di * dj / gap
                            }
                        } else {
                            kr * di * dj / d
                        };
                        force[i].x -= fr * nx;
                        force[i].y -= fr * ny;
                        force[j].x += fr * nx;
                        force[j].y += fr * ny;
                    }
                }
            }
            // 重力。
            for i in 0..n {
                if !active[i] {
                    continue;
                }
                let (gx, gy) = (pos[i].x - self.center.x, pos[i].y - self.center.y);
                let d = (gx * gx + gy * gy).sqrt().max(1e-4);
                let fg = kg * (self.deg[i] + 1) as f64;
                force[i].x -= fg * gx / d;
                force[i].y -= fg * gy / d;
            }
            // combo：成员拉向所在子图的中心（常数大小，同重力）。
            if let Some(pull) = self.pull.as_mut() {
                pull.update(pos);
                for i in 0..n {
                    let fg = (kg.max(1.0) * 4.0) * (self.deg[i] + 1) as f64;
                    for (t, wgt) in pull.targets(i) {
                        let (gx, gy) = (pos[i].x - t.x, pos[i].y - t.y);
                        let d = (gx * gx + gy * gy).sqrt().max(1e-4);
                        force[i].x -= fg * wgt * gx / d;
                        force[i].y -= fg * wgt * gy / d;
                    }
                }
            }
            // 自适应速度。
            let (mut swg_g, mut tra_g) = (0.0, 0.0);
            let mut swg = vec![0.0; n];
            for i in 0..n {
                if !active[i] {
                    continue;
                }
                let (mx, my) = (force[i].x - prev[i].x, force[i].y - prev[i].y);
                let (ax, ay) = (force[i].x + prev[i].x, force[i].y + prev[i].y);
                swg[i] = (mx * mx + my * my).sqrt();
                let tra = (ax * ax + ay * ay).sqrt() / 2.0;
                let dw = (self.deg[i] + 1) as f64;
                swg_g += dw * swg[i];
                tra_g += dw * tra;
            }
            let pre = sg;
            if swg_g <= 0.0 {
                sg = if pre > 0.0 { pre } else { 1.0 };
            } else {
                sg = finite(self.p.tao) * tra_g / swg_g;
                if pre != 0.0 && sg > 1.5 * pre {
                    sg = 1.5 * pre;
                }
            }
            for i in 0..n {
                if !active[i] {
                    continue;
                }
                let mut sn = finite(self.p.ks) * sg / (1.0 + sg * swg[i].sqrt());
                let f = (force[i].x * force[i].x + force[i].y * force[i].y)
                    .sqrt()
                    .max(1e-4);
                sn = sn.min(finite(self.p.ks_max) / f);
                let (dx, dy) = (sn * force[i].x, sn * force[i].y);
                if dx.is_finite() && dy.is_finite() {
                    pos[i].x += dx;
                    pos[i].y += dy;
                }
            }
        }
    }
}

impl Layout for ForceAtlas2Layout {
    /// ForceAtlas2。示例：星形图 -> 中心节点在中间、叶子围成一圈。
    fn layout(&self, graph: &Graph) -> Result<Positions, LayoutError> {
        graph.validate()?;
        let n = graph.nodes.len();
        let (w, h) = (pos_or(self.width, 300.0), pos_or(self.height, 300.0));
        let c = self
            .center
            .map(|p| Point::new(finite(p.x), finite(p.y)))
            .unwrap_or(Point::new(w / 2.0, h / 2.0));
        let sizes = node_sizes(graph, &self.node_size, self.node_spacing);
        if n <= 1 {
            return Ok(finish(graph, vec![c; n], &sizes, false, 0.0, c));
        }
        let mut rng = Lcg::new(self.seed);
        let mut pos = initial_positions(n, &self.init, w, h, &mut rng);
        let bh = self.barnes_hut.unwrap_or(n > 250);
        let prune = self.prune.unwrap_or(n > 100);
        let auto = match (self.max_iteration, prune) {
            (0, false) if n > 200 => 1200,
            (0, false) if n > 100 => 1000,
            (0, false) => 250,
            (0, true) if n > 200 => 950,
            (0, true) if n > 100 => 500,
            (0, true) => 100,
            (m, _) => m,
        };
        let mut sim = Sim {
            p: self,
            graph,
            deg: degrees(graph),
            sizes: sizes.clone(),
            center: c,
            pull: ClusterPull::new(graph),
        };
        sim.run(&mut pos, iteration_cap(auto, n), bh, prune);
        if prune {
            // 叶子放到唯一的邻居上，再整体精调 100 步（G6 原样；精调也用 Barnes–Hut）。
            for e in &graph.edges {
                let (s, t) = (e.source, e.target);
                if sim.deg[s] <= 1 {
                    pos[s] = pos[t];
                } else if sim.deg[t] <= 1 {
                    pos[t] = pos[s];
                }
            }
            sim.run(&mut pos, iteration_cap(100, n), n > 250, false);
        }
        Ok(finish(graph, pos, &sizes, self.prevent_overlap, 0.0, c))
    }
}
