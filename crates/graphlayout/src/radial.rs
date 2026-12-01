//! 径向布局（@antv/layout `radial`）：焦点在圆心，其他节点按到焦点的最短路距离放在同心圆上。
//!
//! 与 @antv/layout 的差别（有意，见 docs/g6-design.md）：
//! - 初始位置不用 MDS（O(n³)），而是按 BFS 树分扇区：每个子树占的角度与它的叶子数成正比，
//!   同一子树的节点挨着，子树之间不交叉。
//! - 之后与 G6 一样做带半径约束的应力迭代（`run`），但总计算量有上限：`n² × 迭代数 ≤`
//!   [`STRESS_BUDGET`]，大图（几千个节点）直接用扇区结果，保证时间有界。
//! - 防重叠不用力导向，而是在每个圆上按角度顺序把相邻节点推开到至少（尺寸 + 间距）的弧长；
//!   不论 `preventOverlap` 都做（关时间距 [`MIN_GAP`]）；整圈放不下时把这一圈放大到刚好放下，
//!   外面的圈跟着外移：读得清比与 G6 叠在一起更重要。

use crate::geom::Point;
use crate::graph::{Graph, Layout, LayoutError, Positions};
use crate::grid::pos_or;
use crate::order::SortKey;
use crate::place::{finite, from_centers};
use std::collections::VecDeque;
use std::f64::consts::PI;

/// 应力迭代的计算量上限（`节点数² × 迭代数`）：55 个节点以内跑满 G6 默认的 1000 次，
/// 少于 [`STRESS_MIN_ITERS`] 次（约 245 个节点以上；终端排版每档都要重新布局，一张图最多布局 6 次）时不迭代：几次迭代改不了多少，却要先算全源最短路。
pub const STRESS_BUDGET: f64 = 3.0e6;

/// 应力迭代的最少次数，算出的次数更少时直接用扇区结果。
pub const STRESS_MIN_ITERS: usize = 50;

/// `preventOverlap` 关时同圆相邻节点之间至少留的间距（px）。
pub const MIN_GAP: f64 = 4.0;

/// 同一圆上节点的排序方式（`sortBy`）。
#[derive(Debug, Clone, PartialEq, Default)]
pub enum RadialSort {
    /// 不排序（G6 默认）：同圆上的理想距离是 `linkDistance`。
    #[default]
    None,
    /// `sortBy: 'data'`：按输入顺序，下标差越大越远。
    Data,
    /// 按每个节点的键：键差越大越远（字符串取首字符的码点，与 G6 一致）。
    Keys(Vec<SortKey>),
}

/// 径向布局的参数（字段名对应 G6 的选项）。
#[derive(Debug, Clone, PartialEq)]
pub struct RadialLayout {
    /// 视口宽（默认半径与圆心）。
    pub width: f64,
    /// 视口高。
    pub height: f64,
    /// 圆心（`center`）；`None` 是视口中心。
    pub center: Option<Point>,
    /// 焦点节点下标（`focusNode`，默认第一个）。
    pub focus: usize,
    /// 每一圈的半径差（`unitRadius`）；`None` 让最外圈贴到视口边上。
    pub unit_radius: Option<f64>,
    /// 边的理想长度（`linkDistance`）。
    pub link_distance: f64,
    /// 应力迭代次数上限（`maxIteration`）。
    pub max_iteration: usize,
    /// 防重叠（`preventOverlap`）。
    pub prevent_overlap: bool,
    /// 统一的节点尺寸（`nodeSize`）；`None` 用节点自己的尺寸（取较大者）。
    pub node_size: Option<f64>,
    /// 节点间距（`nodeSpacing`）。
    pub node_spacing: f64,
    /// 同圆排序（`sortBy`）。
    pub sort: RadialSort,
    /// 排序的强度（`sortStrength`）。
    pub sort_strength: f64,
}

/// 默认：300×300 视口、第一个节点为焦点、linkDistance 50、最多 1000 次迭代（@antv/layout 的默认值）。
impl Default for RadialLayout {
    fn default() -> RadialLayout {
        RadialLayout {
            width: 300.0,
            height: 300.0,
            center: None,
            focus: 0,
            unit_radius: None,
            link_distance: 50.0,
            max_iteration: 1000,
            prevent_overlap: false,
            node_size: None,
            node_spacing: 0.0,
            sort: RadialSort::None,
            sort_strength: 10.0,
        }
    }
}

/// 无向邻接表（去掉自环与越界的边）。示例：边 `0 → 1` -> `[[1], [0]]`。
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

/// 从 `src` 出发的 BFS 距离（不可达为 `usize::MAX`）。示例：链 `0-1-2`，`src = 0` -> `[0, 1, 2]`。
fn bfs(adj: &[Vec<usize>], src: usize) -> Vec<usize> {
    let mut d = vec![usize::MAX; adj.len()];
    let mut q = VecDeque::new();
    d[src] = 0;
    q.push_back(src);
    while let Some(v) = q.pop_front() {
        for &u in &adj[v] {
            if d[u] == usize::MAX {
                d[u] = d[v] + 1;
                q.push_back(u);
            }
        }
    }
    d
}

/// 到焦点的距离与 BFS 树的父节点。不可达的连通分量按 G6 的 `handleInfinity` 接到焦点上：
/// 分量里输入顺序最靠前的节点距离是"可达部分的最大距离 + 1"，其余在它的基础上加分量内距离。
///
/// 示例：`0-1`、孤立节点 `2`，焦点 0 -> 距离 `[0, 1, 2]`，父节点 `[None, Some(0), Some(0)]`。
fn focus_tree(adj: &[Vec<usize>], focus: usize) -> (Vec<f64>, Vec<Option<usize>>) {
    let n = adj.len();
    let mut dist = vec![f64::INFINITY; n];
    let mut parent = vec![None; n];
    let mut q = VecDeque::new();
    let visit = |root: usize,
                 base: f64,
                 dist: &mut Vec<f64>,
                 parent: &mut Vec<Option<usize>>,
                 q: &mut VecDeque<usize>| {
        dist[root] = base;
        q.push_back(root);
        while let Some(v) = q.pop_front() {
            for &u in &adj[v] {
                if dist[u].is_infinite() {
                    dist[u] = dist[v] + 1.0;
                    parent[u] = Some(v);
                    q.push_back(u);
                }
            }
        }
    };
    visit(focus, 0.0, &mut dist, &mut parent, &mut q);
    let step = dist
        .iter()
        .filter(|d| d.is_finite())
        .fold(0.0, |a: f64, &b| a.max(b))
        + 1.0;
    for v in 0..n {
        if dist[v].is_infinite() {
            parent[v] = Some(focus);
            visit(v, step, &mut dist, &mut parent, &mut q);
        }
    }
    (dist, parent)
}

/// 扇区初始位置（相对焦点）：BFS 树里每个子树按叶子数分角度，节点在自己子树扇区的中线上。
///
/// 示例：焦点 0 有两个叶子 1、2，半径 `[0, 50, 50]` -> 1 在角度 π/2、2 在 3π/2（各占半圈的中线）。
fn sectors(
    parent: &[Option<usize>],
    radii: &[f64],
    focus: usize,
    keys: Option<&[SortKey]>,
) -> Vec<Point> {
    let n = parent.len();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (v, p) in parent.iter().enumerate() {
        if let Some(p) = *p
            && v != focus
        {
            children[p].push(v);
        }
    }
    if let Some(keys) = keys {
        for c in &mut children {
            c.sort_by(|&a, &b| keys[a].compare(&keys[b]));
        }
    }
    // 叶子数：按 BFS 序的逆序累加（父节点在子节点之前出现）。
    let mut order = Vec::with_capacity(n);
    let mut stack = vec![focus];
    while let Some(v) = stack.pop() {
        order.push(v);
        stack.extend(children[v].iter().rev().copied());
    }
    let mut leaves = vec![0.0f64; n];
    for &v in order.iter().rev() {
        let s: f64 = children[v].iter().map(|&c| leaves[c]).sum();
        leaves[v] = s.max(1.0);
    }
    let mut pos = vec![Point::default(); n];
    let mut range = vec![(0.0f64, 2.0 * PI); n];
    for &v in &order {
        let (a0, a1) = range[v];
        let total = children[v].iter().map(|&c| leaves[c]).sum::<f64>().max(1.0);
        let mut a = a0;
        for &c in &children[v] {
            let span = (a1 - a0) * leaves[c] / total;
            range[c] = (a, a + span);
            let mid = a + span / 2.0;
            pos[c] = Point::new(radii[c] * mid.cos(), radii[c] * mid.sin());
            a += span;
        }
    }
    pos
}

impl RadialLayout {
    /// 同圆上节点 i 的排序值（[`RadialSort::Keys`]）。示例：`Num(3) -> 3`；`Str("b") -> 98`。
    fn key_value(&self, i: usize) -> f64 {
        match &self.sort {
            RadialSort::Keys(k) => match k.get(i) {
                Some(SortKey::Num(v)) => finite(*v),
                Some(SortKey::Str(s)) => s.chars().next().map_or(0.0, |c| c as u32 as f64),
                None => 0.0,
            },
            _ => 0.0,
        }
    }

    /// G6 的带半径约束的应力迭代（`RadialLayout.run`），原地更新 `xs` / `ys`（相对焦点）。
    ///
    /// 示例：三个节点、半径 `[0, 50, 50]` -> 迭代后两个外圈节点仍在半径 50 附近、彼此分开。
    fn stress(
        &self,
        adj: &[Vec<usize>],
        d_focus: &[f64],
        radii: &[f64],
        unit: f64,
        pos: &mut [Point],
    ) {
        let n = adj.len();
        let iters = ((STRESS_BUDGET / (n * n) as f64) as usize).min(self.max_iteration);
        if iters < STRESS_MIN_ITERS.min(self.max_iteration).max(1) || n < 3 {
            return;
        }
        // 全源最短路；不可达对用 |d_f(i) - d_f(j)|（0 时取 1），与 G6 handleInfinity 一致。
        let mut ideal = vec![0.0f64; n * n];
        let base_link = (self.link_distance + unit) / 2.0;
        for i in 0..n {
            let row = if i == self.focus {
                None
            } else {
                Some(bfs(adj, i))
            };
            let ri_scale = if radii[i] / unit == 0.0 || !(radii[i] / unit).is_finite() {
                1.0
            } else {
                radii[i] / unit
            };
            for j in 0..n {
                if i == j {
                    continue;
                }
                let v = match &row {
                    None => d_focus[j],
                    Some(r) if r[j] != usize::MAX => r[j] as f64,
                    Some(_) => {
                        let m = (d_focus[i] - d_focus[j]).abs();
                        if m == 0.0 { 1.0 } else { m }
                    }
                };
                ideal[i * n + j] = if radii[i] == radii[j] {
                    match &self.sort {
                        RadialSort::None => v * self.link_distance / ri_scale,
                        RadialSort::Data => {
                            v * (i as f64 - j as f64).abs() * self.sort_strength / ri_scale
                        }
                        RadialSort::Keys(_) => {
                            v * (self.key_value(i) - self.key_value(j)).abs() * self.sort_strength
                                / ri_scale
                        }
                    }
                } else {
                    v * base_link
                };
            }
        }
        let weight = |i: usize, j: usize| {
            let d = ideal[i * n + j];
            if d != 0.0 { 1.0 / (d * d) } else { 0.0 }
        };
        for it in 0..=iters {
            let param = it as f64 / iters as f64;
            let vparam = 1.0 - param;
            for i in 0..n {
                if i == self.focus {
                    continue;
                }
                let (vx, vy) = (pos[i].x, pos[i].y);
                let od = (vx * vx + vy * vy).sqrt();
                let reci_o = if od == 0.0 { 0.0 } else { 1.0 / od };
                let (mut xm, mut ym, mut den) = (0.0, 0.0, 0.0);
                for j in 0..n {
                    if i == j {
                        continue;
                    }
                    let (ux, uy) = (pos[j].x, pos[j].y);
                    let ed = ((vx - ux).powi(2) + (vy - uy).powi(2)).sqrt();
                    let reci_e = if ed == 0.0 { 0.0 } else { 1.0 / ed };
                    let id = ideal[j * n + i];
                    let w = weight(i, j);
                    den += w;
                    xm += w * (ux + id * (vx - ux) * reci_e);
                    ym += w * (uy + id * (vy - uy) * reci_e);
                }
                let reci_r = if radii[i] == 0.0 { 0.0 } else { 1.0 / radii[i] };
                den = den * vparam + param * reci_r * reci_r;
                xm = xm * vparam + param * reci_r * vx * reci_o;
                ym = ym * vparam + param * reci_r * vy * reci_o;
                if den != 0.0 && (xm / den).is_finite() && (ym / den).is_finite() {
                    pos[i] = Point::new(xm / den, ym / den);
                }
            }
        }
    }

    /// 防重叠用的节点直径：`nodeSize`（或节点框长边）加间距；`preventOverlap` 关时间距至少 [`MIN_GAP`]。
    ///
    /// 示例：32px 的节点、间距 0、关 -> 36；开 -> 32。
    fn ring_size(&self, graph: &Graph, v: usize) -> f64 {
        let nd = &graph.nodes[v];
        let gap = if self.prevent_overlap {
            finite(self.node_spacing)
        } else {
            finite(self.node_spacing).max(MIN_GAP)
        };
        finite(self.node_size.unwrap_or(nd.width.max(nd.height))) + gap
    }

    /// 防重叠：每个圆上按角度排序，相邻节点的弧长至少是两者尺寸（含间距）的平均；
    /// 整圈放不下时把这一圈的半径放大到刚好放下（外圈同量外移）。示例：两个节点挤在同一角度 -> 分开到弧长 ≥ 尺寸。
    fn spread(&self, graph: &Graph, radii: &[f64], pos: &mut [Point]) {
        let n = pos.len();
        let size = |v: usize| self.ring_size(graph, v);
        let mut rings: Vec<(f64, Vec<usize>)> = Vec::new();
        let mut by_r: Vec<usize> = (0..n).filter(|&v| radii[v] > 0.0).collect();
        by_r.sort_by(|&a, &b| radii[a].total_cmp(&radii[b]));
        for v in by_r {
            match rings.last_mut() {
                Some((r, vs)) if *r == radii[v] => vs.push(v),
                _ => rings.push((radii[v], vec![v])),
            }
        }
        // 内圈放大后外圈整体外移的量（圈与圈的间距不变）。
        let mut extra = 0.0;
        for (r0, mut vs) in rings {
            let mut r = r0 + extra;
            let angle = |p: Point| p.y.atan2(p.x).rem_euclid(2.0 * PI);
            if vs.len() < 2 {
                if let (Some(&v), true) = (vs.first(), extra > 0.0) {
                    let a = angle(pos[v]);
                    pos[v] = Point::new(r * a.cos(), r * a.sin());
                }
                continue;
            }
            vs.sort_by(|&a, &b| angle(pos[a]).total_cmp(&angle(pos[b])));
            let k = vs.len();
            // 整圈需要的弧长超过周长时放大半径（有意偏离：G6 让节点叠在一起）。
            let arc: f64 = (0..k)
                .map(|i| (size(vs[i]) + size(vs[(i + 1) % k])) / 2.0)
                .sum();
            if arc > 2.0 * PI * r {
                let grown = arc / (2.0 * PI);
                extra += grown - r;
                r = grown;
            }
            let gaps: Vec<f64> = (0..k)
                .map(|i| (size(vs[i]) + size(vs[(i + 1) % k])) / 2.0 / r)
                .collect();
            let total: f64 = gaps.iter().sum();
            let mut th: Vec<f64> = vs.iter().map(|&v| angle(pos[v])).collect();
            if total >= 2.0 * PI {
                let scale = 2.0 * PI / total;
                for i in 1..k {
                    th[i] = th[i - 1] + gaps[i - 1] * scale;
                }
            } else {
                // 前推后保持平均角度不变；首尾跨圈仍挤时退回按比例均分。
                let mean0: f64 = th.iter().sum::<f64>() / k as f64;
                for i in 1..k {
                    th[i] = th[i].max(th[i - 1] + gaps[i - 1]);
                }
                let shift = mean0 - th.iter().sum::<f64>() / k as f64;
                th.iter_mut().for_each(|t| *t += shift);
                if th[k - 1] + gaps[k - 1] > th[0] + 2.0 * PI {
                    let scale = 2.0 * PI / total;
                    for i in 1..k {
                        th[i] = th[i - 1] + gaps[i - 1] * scale;
                    }
                }
            }
            for (i, &v) in vs.iter().enumerate() {
                pos[v] = Point::new(r * th[i].cos(), r * th[i].sin());
            }
        }
    }
}

impl Layout for RadialLayout {
    /// 径向布局。示例：星形图，焦点是中心 -> 中心在圆心、叶子在第一圈上均匀分布。
    fn layout(&self, graph: &Graph) -> Result<Positions, LayoutError> {
        graph.validate()?;
        let n = graph.nodes.len();
        let (w, h) = (pos_or(self.width, 300.0), pos_or(self.height, 300.0));
        let c = self
            .center
            .map(|p| Point::new(finite(p.x), finite(p.y)))
            .unwrap_or(Point::new(w / 2.0, h / 2.0));
        if n <= 1 {
            return Ok(from_centers(graph, &vec![c; n]));
        }
        let focus = if self.focus < n { self.focus } else { 0 };
        let me = RadialLayout {
            focus,
            ..self.clone()
        };
        let adj = adjacency(graph);
        let (dist, parent) = focus_tree(&adj, focus);
        let max_d = dist.iter().fold(0.0f64, |a, &b| a.max(b));
        let max_radius = w.min(h) / 2.0;
        let unit = self
            .unit_radius
            .filter(|u| u.is_finite() && *u > 0.0)
            .unwrap_or(if max_d > 0.0 {
                max_radius / max_d
            } else {
                max_radius
            });
        let radii: Vec<f64> = dist.iter().map(|d| d * unit).collect();
        let keys = match &self.sort {
            RadialSort::Keys(k) if k.len() == n => Some(k.as_slice()),
            _ => None,
        };
        let mut pos = sectors(&parent, &radii, focus, keys);
        me.stress(&adj, &dist, &radii, unit, &mut pos);
        // 有意偏离：不论 `preventOverlap`，都在每个圆上按角度把节点推开（关时只留 [`MIN_GAP`]）。G6 关掉时节点
        // 常叠成一摞（应力迭代把同圆上理想距离相同的节点拉到同一角度），标签互相压住读不出来。
        // 圆周放不下时（半径太小）把这一圈放大到刚好放下，外面的圈跟着往外挪。
        me.spread(graph, &radii, &mut pos);
        let centers: Vec<Point> = pos
            .iter()
            .map(|p| Point::new(c.x + finite(p.x), c.y + finite(p.y)))
            .collect();
        Ok(from_centers(graph, &centers))
    }
}
