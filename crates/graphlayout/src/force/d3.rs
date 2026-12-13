//! G6 的 `d3-force`：d3-force 的 `forceSimulation` 移植——`link`、`manyBody`（Barnes–Hut）、`center`、
//! `collide`、`x`、`y`、`radial` 几种力，alpha 冷却。
//!
//! 与 d3 一致：没有初值的节点按叶序（phyllotaxis）螺旋排开（确定，不随机）；每一步
//! `alpha += (alphaTarget - alpha) × alphaDecay`，各力按 link → manyBody → center → collide → x → y → radial
//! 的顺序作用到速度上，再 `x += vx *= 1 - velocityDecay`；`alpha < alphaMin` 时停（默认 300 步）。
//! 抖动用 d3 的固定种子 LCG。`alphaTarget ≥ alphaMin` 时 d3 会一直跑（浏览器里的动画），这里按默认的
//! 冷却步数封顶。

use super::d3_many_body::{ManyBodyParams, ManyBodyTree};
use super::{ClusterPull, Param, finish, iteration_cap, node_sizes};
use crate::geom::Point;
use crate::graph::{Graph, Layout, LayoutError, Positions};
use crate::grid::pos_or;
use crate::place::finite;
use crate::quadtree::QuadTree;
use crate::rng::{Lcg, SEED};

/// `forceX` / `forceY` / `forceRadial` 的目标与强度。
#[derive(Debug, Clone, PartialEq)]
pub struct Axis {
    /// 目标坐标（x 力的 x、y 力的 y；径向力的半径），逐节点。
    pub target: Param,
    /// 强度（逐节点，默认 0.1）。
    pub strength: Param,
}

/// `d3-force` 的参数。各力为 `None` 时不加（对应 G6 选项里的 `false` / 未给出）。
#[derive(Debug, Clone, PartialEq)]
pub struct D3ForceLayout {
    /// 视口宽（默认中心）。
    pub width: f64,
    /// 视口高。
    pub height: f64,
    /// `center` 力的中心；`None` 是视口中心。
    pub center: Option<Point>,
    /// `center` 力（默认开）与强度（d3 默认 1）。
    pub center_strength: Option<f64>,
    /// `link` 力（默认开，有边时）。
    pub link: Option<Link>,
    /// `manyBody` 力（默认开）。
    pub many_body: Option<ManyBody>,
    /// `collide` 力（`preventOverlap` 或给了 `collide` 时开）。
    pub collide: Option<Collide>,
    /// `x` 力。
    pub x: Option<Axis>,
    /// `y` 力。
    pub y: Option<Axis>,
    /// `radial` 力（`target` 是半径）。
    pub radial: Option<Axis>,
    /// 初始 alpha（`alpha`）。
    pub alpha: f64,
    /// 停止阈值（`alphaMin`）。
    pub alpha_min: f64,
    /// 冷却速率（`alphaDecay`）。
    pub alpha_decay: f64,
    /// 目标 alpha（`alphaTarget`）。
    pub alpha_target: f64,
    /// 速度衰减（`velocityDecay`）。
    pub velocity_decay: f64,
    /// 步数上限（`iterations`；默认按冷却算，实际还按图的大小封顶）。
    pub iterations: Option<usize>,
    /// 初始位置；非有限的项按叶序排。
    pub init: Vec<Point>,
    /// 抖动的随机种子。
    pub seed: u64,
}

/// `link` 力。
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    /// 理想长度（逐边，d3 默认 30）。
    pub distance: Param,
    /// 强度（逐边，d3 默认 `1 / min(两端度数)`）。
    pub strength: Param,
    /// 每步迭代次数（`iterations`，默认 1）。
    pub iterations: usize,
}

/// `manyBody` 力。
#[derive(Debug, Clone, PartialEq)]
pub struct ManyBody {
    /// 强度（逐节点，默认 -30；负数相斥）。
    pub strength: Param,
    /// Barnes–Hut 参数（`theta`，默认 0.9）。
    pub theta: f64,
    /// 最小距离（`distanceMin`，默认 1）。
    pub distance_min: f64,
    /// 最大距离（`distanceMax`，默认无穷）。
    pub distance_max: f64,
}

/// `collide` 力。
#[derive(Debug, Clone, PartialEq)]
pub struct Collide {
    /// 半径（逐节点；默认 `nodeSize / 2`，`nodeSize` 默认节点框长边）。
    pub radius: Param,
    /// 强度（默认 1）。
    pub strength: f64,
    /// 每步迭代次数（默认 1）。
    pub iterations: usize,
}

/// G6 的 d3-force 默认：link（d3 默认）、manyBody -30、center 在视口中心，无碰撞、无 x/y。
impl Default for D3ForceLayout {
    fn default() -> D3ForceLayout {
        D3ForceLayout {
            width: 300.0,
            height: 300.0,
            center: None,
            center_strength: Some(1.0),
            link: Some(Link::default()),
            many_body: Some(ManyBody::default()),
            collide: None,
            x: None,
            y: None,
            radial: None,
            alpha: 1.0,
            alpha_min: 0.001,
            alpha_decay: 1.0 - 0.001f64.powf(1.0 / 300.0),
            alpha_target: 0.0,
            velocity_decay: 0.4,
            iterations: None,
            init: Vec::new(),
            seed: SEED,
        }
    }
}

/// d3 默认的 link：长度 30、强度按度数、每步 1 次。
impl Default for Link {
    fn default() -> Link {
        Link {
            distance: Param::Const(30.0),
            strength: Param::Default,
            iterations: 1,
        }
    }
}

/// d3 默认的 manyBody：-30、θ 0.9、最小距离 1、无最大距离。
impl Default for ManyBody {
    fn default() -> ManyBody {
        ManyBody {
            strength: Param::Const(-30.0),
            theta: 0.9,
            distance_min: 1.0,
            distance_max: f64::INFINITY,
        }
    }
}

/// d3 默认的 collide：半径按节点尺寸、强度 1、每步 1 次。
impl Default for Collide {
    fn default() -> Collide {
        Collide {
            radius: Param::Default,
            strength: 1.0,
            iterations: 1,
        }
    }
}

/// 节点少于这个数时碰撞按 d3 的顺序逐个处理，更多时分到线程上（每个节点按同一份快照累加）。
const SEQUENTIAL_COLLIDE_MAX: usize = 500;

/// 叶序初值的半径单位（d3 `initialRadius`）。
const INITIAL_RADIUS: f64 = 10.0;

/// 步数的硬上限（不可信输入里的 `alphaDecay: 0` 之类）。
const MAX_TICKS: usize = 3000;

impl D3ForceLayout {
    /// 冷却到 `alphaMin` 需要的步数（alphaTarget ≥ alphaMin 时按默认的 300 步）。
    ///
    /// 示例：默认参数 -> 300。
    pub fn ticks(&self) -> usize {
        let a0 = finite(self.alpha).max(0.0);
        let min = finite(self.alpha_min).max(1e-9);
        let decay = finite(self.alpha_decay).clamp(0.0, 1.0);
        let target = finite(self.alpha_target);
        let n = if target >= min || decay <= 0.0 || a0 <= min {
            if a0 <= min && target < min { 0 } else { 300 }
        } else if decay >= 1.0 {
            1
        } else {
            // alpha_k = target + (a0 - target)(1 - decay)^k < min
            (((min - target) / (a0 - target)).ln() / (1.0 - decay).ln()).ceil() as usize
        };
        self.iterations.unwrap_or(n).min(MAX_TICKS)
    }
}

impl D3ForceLayout {
    /// `center` 力的中心（没给时是视口中心）。示例：默认 300×300 -> `(150, 150)`。
    fn center_point(&self) -> Point {
        let (w, h) = (pos_or(self.width, 300.0), pos_or(self.height, 300.0));
        self.center
            .map(|p| Point::new(finite(p.x), finite(p.y)))
            .unwrap_or(Point::new(w / 2.0, h / 2.0))
    }

    /// 跑 `ticks` 步模拟，返回每个节点中心的原始坐标（不收尾、不平移）。[`Layout::layout`] 按图的大小封顶
    /// 步数后调它；G2 `forceGraph`（termchart）照 d3 跑满 [`D3ForceLayout::ticks`] 步，坐标原样用。
    ///
    /// 示例：两个节点一条边、`ticks()` 步 -> 两点相距约 30，均值在 `center`。
    pub fn simulate(&self, graph: &Graph, ticks: usize) -> Result<Vec<Point>, LayoutError> {
        graph.validate()?;
        let n = graph.nodes.len();
        let c = self.center_point();
        let sizes = node_sizes(graph, &Param::Default, 0.0);
        // 叶序初值（d3 `initializeNodes`），以原点为中心；有初值的节点原样。
        let golden = std::f64::consts::PI * (3.0 - 5f64.sqrt());
        let mut pos: Vec<Point> = (0..n)
            .map(|i| match self.init.get(i) {
                Some(p) if p.x.is_finite() && p.y.is_finite() => *p,
                _ => {
                    let r = INITIAL_RADIUS * (0.5 + i as f64).sqrt();
                    let a = i as f64 * golden;
                    Point::new(r * a.cos(), r * a.sin())
                }
            })
            .collect();
        if n == 0 {
            return Ok(pos);
        }
        let mut vel = vec![Point::default(); n];
        let mut rng = Lcg::new(self.seed);
        let links = self.link.as_ref().map(|l| LinkState::new(graph, l));
        let collide_r: Vec<f64> = self
            .collide
            .as_ref()
            .map(|col| {
                (0..n)
                    .map(|i| col.radius.get(i, sizes[i] / 2.0).max(0.0))
                    .collect()
            })
            .unwrap_or_default();
        let charge: Vec<f64> = self
            .many_body
            .as_ref()
            .map(|m| (0..n).map(|i| m.strength.get(i, -30.0)).collect())
            .unwrap_or_default();
        let axis_vals = |a: &Option<Axis>, default_target: f64| -> Option<(Vec<f64>, Vec<f64>)> {
            a.as_ref().map(|a| {
                (
                    (0..n).map(|i| a.target.get(i, default_target)).collect(),
                    (0..n).map(|i| a.strength.get(i, 0.1)).collect(),
                )
            })
        };
        let fx = axis_vals(&self.x, c.x);
        let fy = axis_vals(&self.y, c.y);
        let fr = axis_vals(&self.radial, 100.0);
        let mut pull = ClusterPull::new(graph);
        let natural = self.ticks();
        let mut alpha = finite(self.alpha);
        let target = finite(self.alpha_target);
        let mut decay = finite(self.alpha_decay).clamp(0.0, 1.0);
        // 步数被封顶时加快冷却：仍在最后一步降到 alphaMin（模拟退火压缩到更少的步数），而不是停在半热的状态。
        let min = finite(self.alpha_min).max(1e-9);
        if ticks < natural && ticks > 0 && target < min && alpha > min {
            decay = decay.max(1.0 - ((min - target) / (alpha - target)).powf(1.0 / ticks as f64));
        }
        let keep = 1.0 - finite(self.velocity_decay).clamp(0.0, 1.0);
        for tick in 0..ticks {
            alpha += (target - alpha) * decay;
            if let (Some(l), Some(st)) = (&self.link, &links) {
                for _ in 0..l.iterations.clamp(1, 50) {
                    st.apply(&pos, &mut vel, alpha, &mut rng);
                }
            }
            if let Some(m) = &self.many_body {
                many_body(m, &charge, &pos, &mut vel, alpha, (tick, &mut rng));
            }
            if let Some(s) = self.center_strength {
                // d3 forceCenter：整体平移，使平均位置落在中心（直接改位置，不改速度）。
                let (mut sx, mut sy) = (0.0, 0.0);
                for p in &pos {
                    sx += p.x;
                    sy += p.y;
                }
                let (dx, dy) = (
                    (sx / n as f64 - c.x) * finite(s),
                    (sy / n as f64 - c.y) * finite(s),
                );
                for p in &mut pos {
                    p.x -= dx;
                    p.y -= dy;
                }
            }
            if let Some(col) = &self.collide {
                for _ in 0..col.iterations.clamp(1, 50) {
                    collide(&collide_r, finite(col.strength), &pos, &mut vel, tick);
                }
            }
            if let Some((t, s)) = &fx {
                for i in 0..n {
                    vel[i].x += (t[i] - pos[i].x) * s[i] * alpha;
                }
            }
            if let Some((t, s)) = &fy {
                for i in 0..n {
                    vel[i].y += (t[i] - pos[i].y) * s[i] * alpha;
                }
            }
            if let Some((r, s)) = &fr {
                for i in 0..n {
                    let (dx, dy) = (pos[i].x - c.x, pos[i].y - c.y);
                    let (dx, dy) = (if dx == 0.0 { 1e-6 } else { dx }, dy);
                    let d = (dx * dx + dy * dy).sqrt();
                    let k = (r[i] - d) * s[i] * alpha / d;
                    vel[i].x += dx * k;
                    vel[i].y += dy * k;
                }
            }
            // combo：成员拉向所在子图的中心（d3 不感知 combo），像 forceX/Y 一样随 alpha 衰减。
            if let Some(pull) = pull.as_mut() {
                pull.update(&pos);
                for i in 0..n {
                    for (t, wgt) in pull.targets(i) {
                        vel[i].x += (t.x - pos[i].x) * 0.1 * wgt * alpha;
                        vel[i].y += (t.y - pos[i].y) * 0.1 * wgt * alpha;
                    }
                }
            }
            for i in 0..n {
                vel[i].x *= keep;
                vel[i].y *= keep;
                if !(vel[i].x.is_finite() && vel[i].y.is_finite()) {
                    vel[i] = Point::default();
                }
                pos[i].x += vel[i].x;
                pos[i].y += vel[i].y;
            }
        }
        Ok(pos)
    }
}

impl Layout for D3ForceLayout {
    /// d3-force 模拟（步数按图的大小封顶，[`iteration_cap`]），再收尾成节点框。示例：两个节点一条边 ->
    /// 两点相距约 30，均值在视口中心。
    fn layout(&self, graph: &Graph) -> Result<Positions, LayoutError> {
        let pos = self.simulate(graph, iteration_cap(self.ticks(), graph.nodes.len()))?;
        let sizes = node_sizes(graph, &Param::Default, 0.0);
        let sep: Vec<f64> = match &self.collide {
            Some(col) => (0..pos.len())
                .map(|i| col.radius.get(i, sizes[i] / 2.0).max(0.0) * 2.0)
                .collect(),
            None => sizes,
        };
        Ok(finish(graph, pos, &sep, false, 0.0, self.center_point()))
    }
}

/// link 力的预计算：每条边的两端、长度、强度与偏置（d3 `forceLink.initialize`）。
struct LinkState {
    /// (起点, 终点, 长度, 强度, 偏置)。
    edges: Vec<(usize, usize, f64, f64, f64)>,
}

impl LinkState {
    /// 由图与参数建立。示例：边 `0-1`，两端度数都是 1 -> 强度 1、偏置 0.5。
    fn new(graph: &Graph, l: &Link) -> LinkState {
        let n = graph.nodes.len();
        let mut count = vec![0usize; n];
        for e in &graph.edges {
            count[e.source] += 1;
            count[e.target] += 1;
        }
        // 自环与 d3 一样保留（两端是同一个点，抖动后的推拉互相抵消，但会消耗抖动序列）。
        let edges = graph
            .edges
            .iter()
            .enumerate()
            .map(|(k, e)| {
                let (cs, ct) = (count[e.source] as f64, count[e.target] as f64);
                let strength = l.strength.get(k, 1.0 / cs.min(ct).max(1.0));
                (
                    e.source,
                    e.target,
                    l.distance.get(k, 30.0),
                    strength,
                    cs / (cs + ct),
                )
            })
            .collect();
        LinkState { edges }
    }

    /// 一次 link 迭代（d3 `forceLink.force`）。示例：两点距离大于长度 -> 速度互相靠近。
    fn apply(&self, pos: &[Point], vel: &mut [Point], alpha: f64, rng: &mut Lcg) {
        for &(s, t, dist, strength, bias) in &self.edges {
            let mut x = pos[t].x + vel[t].x - pos[s].x - vel[s].x;
            let mut y = pos[t].y + vel[t].y - pos[s].y - vel[s].y;
            if x == 0.0 {
                x = rng.jiggle();
            }
            if y == 0.0 {
                y = rng.jiggle();
            }
            let l = (x * x + y * y).sqrt();
            let k = (l - dist) / l * alpha * strength;
            x *= k;
            y *= k;
            vel[t].x -= x * bias;
            vel[t].y -= y * bias;
            vel[s].x += x * (1.0 - bias);
            vel[s].y += y * (1.0 - bias);
        }
    }
}

/// manyBody 力（d3 `forceManyBody`，Barnes–Hut，[`ManyBodyTree`] 与 d3 的树逐句相同）：`v += Δ × 强度 × alpha / d²`，
/// `d² < distanceMin²` 时按 `sqrt(distanceMin² × d²)`，超过 `distanceMax` 的不算。
///
/// 小图（< [`super::PARALLEL_MIN`]）与 d3 一样逐个节点算，重合时的抖动取模拟共用的 LCG（`rng`，与 link 力同一个
/// 序列），结果与 d3 逐点相同；大图每个节点分到线程上算（树只读，每个节点从自己的速度开始逐项累加，浮点顺序
/// 不变），抖动换成确定的散列（[`super::jiggle`]）——只在两点坐标恰好重合时才用得到。
///
/// 示例：两个强度 -30 的节点相距 10 -> 各自向外 `10 × 30 × alpha / 100`。
fn many_body(
    m: &ManyBody,
    charge: &[f64],
    pos: &[Point],
    vel: &mut [Point],
    alpha: f64,
    (tick, rng): (usize, &mut Lcg),
) {
    let n = pos.len();
    let theta = if m.theta.is_finite() && m.theta > 0.0 {
        m.theta
    } else {
        0.9
    };
    let params = ManyBodyParams {
        alpha,
        theta2: theta * theta,
        distance_min2: finite(m.distance_min).powi(2).max(0.0),
        distance_max2: if m.distance_max.is_finite() {
            m.distance_max.powi(2)
        } else {
            f64::INFINITY
        },
    };
    let xs: Vec<f64> = pos.iter().map(|p| p.x).collect();
    let ys: Vec<f64> = pos.iter().map(|p| p.y).collect();
    let tree = ManyBodyTree::build(&xs, &ys, charge);
    if n < super::PARALLEL_MIN {
        for (i, v) in vel.iter_mut().enumerate() {
            let mut acc = (v.x, v.y);
            tree.apply(i, (&xs, &ys), charge, params, &mut acc, &mut || {
                rng.jiggle()
            });
            *v = Point::new(acc.0, acc.1);
        }
        return;
    }
    let start: Vec<Point> = vel.to_vec();
    let out = super::par_map(n, |i| {
        let mut acc = (start[i].x, start[i].y);
        let mut k = 0usize;
        let mut jiggle = || {
            k += 1;
            super::jiggle(i, tick, k)
        };
        tree.apply(i, (&xs, &ys), charge, params, &mut acc, &mut jiggle);
        Point::new(acc.0, acc.1)
    });
    vel.copy_from_slice(&out);
}

/// collide 力（d3 `forceCollide`）：按"位置 + 速度"预测的位置找重叠的对，按半径平方的比例推开；不乘 alpha。
///
/// 与 d3 的差别：小图（< [`SEQUENTIAL_COLLIDE_MAX`]）与 d3 一样逐个节点处理（顺序相关）；大图每个节点按同一份
/// "位置 + 速度"快照累加它受的推力（与逐对加减的总量相同），再一起应用——可以分到多个线程上，结果确定。
/// 重合时的抖动用这一对的散列（两边方向相反）。
///
/// 示例：两个半径 5 的节点重合 -> 抖动后向两边推开。
fn collide(radii: &[f64], strength: f64, pos: &[Point], vel: &mut [Point], tick: usize) {
    let n = pos.len();
    if n < 2 || radii.len() != n {
        return;
    }
    let xs: Vec<f64> = (0..n).map(|i| pos[i].x + vel[i].x).collect();
    let ys: Vec<f64> = (0..n).map(|i| pos[i].y + vel[i].y).collect();
    let tree = QuadTree::build(&xs, &ys, &[], radii);
    if n < SEQUENTIAL_COLLIDE_MAX {
        // 小图按 d3 的顺序逐个处理（后面的节点看得到前面刚改的速度），与 d3 的结果更接近。
        let mut near = Vec::new();
        for i in 0..n {
            let ri = radii[i];
            let ri2 = ri * ri;
            let (xi, yi) = (pos[i].x + vel[i].x, pos[i].y + vel[i].y);
            near.clear();
            tree.near(xi, yi, ri, |j| {
                if j > i {
                    near.push(j);
                }
            });
            for &j in &near {
                let rj = radii[j];
                let r = ri + rj;
                let mut x = xi - pos[j].x - vel[j].x;
                let mut y = yi - pos[j].y - vel[j].y;
                let mut l = x * x + y * y;
                if l >= r * r {
                    continue;
                }
                if x == 0.0 {
                    x = super::jiggle(i * 65_537 + j, tick, 0);
                    l += x * x;
                }
                if y == 0.0 {
                    y = super::jiggle(i * 65_537 + j, tick, 1);
                    l += y * y;
                }
                let d = l.sqrt();
                let k = (r - d) / d * strength;
                let rr = rj * rj / (ri2 + rj * rj).max(1e-12);
                vel[i].x += x * k * rr;
                vel[i].y += y * k * rr;
                vel[j].x -= x * k * (1.0 - rr);
                vel[j].y -= y * k * (1.0 - rr);
            }
        }
        return;
    }
    let delta = super::par_map(n, |i| {
        let ri = radii[i];
        let ri2 = ri * ri;
        let (xi, yi) = (xs[i], ys[i]);
        let mut d = Point::default();
        tree.near(xi, yi, ri, |j| {
            if j == i {
                return;
            }
            let rj = radii[j];
            let r = ri + rj;
            let mut x = xi - xs[j];
            let mut y = yi - ys[j];
            let mut l = x * x + y * y;
            if l >= r * r {
                return;
            }
            let (lo, hi, sign) = if i < j { (i, j, 1.0) } else { (j, i, -1.0) };
            if x == 0.0 {
                x = super::jiggle(lo * 65_537 + hi, tick, 0) * sign;
                l += x * x;
            }
            if y == 0.0 {
                y = super::jiggle(lo * 65_537 + hi, tick, 1) * sign;
                l += y * y;
            }
            let dist = l.sqrt();
            let k = (r - dist) / dist * strength;
            let share = rj * rj / (ri2 + rj * rj).max(1e-12);
            d.x += x * k * share;
            d.y += y * k * share;
        });
        d
    });
    for (v, d) in vel.iter_mut().zip(delta) {
        v.x += d.x;
        v.y += d.y;
    }
}
