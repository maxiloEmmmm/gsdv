//! 去重叠的后处理：把互相压住的框推开，位移尽量小。
//!
//! - [`separate`]：一组框（中心 + 宽高）两两推开到至少 `gap`。每轮按网格哈希找相交的对，沿中心连线
//!   推开到刚好不相交（两边各一半），所有位移攒齐后再一起应用（与顺序无关，结果确定）；
//!   轮数有上限，挤成一团时不保证完全分开。
//! - [`separate_nested`]：带子图（combo）的版本，由内向外：先在每个子图里分开它的直接成员
//!   （节点与子子图的整体框），再把子图当成刚体在父层分开，子图的所有后代跟着平移。
//! - [`separate_nested_by`]：同上，节点与子图的框由画框的一方（[`Frames`]）给，平移可按格子取整。
//!
//! 力导向布局的 `preventOverlap` 之外、终端每档换算后的节点框，以及 combo 之间都用它。

use crate::geom::{Point, Rect};
use crate::graph::Graph;
use std::collections::HashMap;

/// [`separate`] 默认的最多轮数。
pub const ROUNDS: usize = 60;

/// 把 `centers` 处、尺寸 `sizes`（宽, 高）的框两两推开到间距至少 `gap`；`pinned[i]` 为真的不动
/// （空切片表示都能动）。返回是否已经没有重叠。
///
/// 示例：两个 10×10 的框，中心 `(0,0)` 与 `(4,0)`，gap 0 -> 中心变成 `(-3,0)` 与 `(7,0)`，返回 true。
pub fn separate(
    centers: &mut [Point],
    sizes: &[(f64, f64)],
    gap: f64,
    pinned: &[bool],
    rounds: usize,
) -> bool {
    let n = centers.len().min(sizes.len());
    if n < 2 {
        return true;
    }
    let fin = |v: f64| if v.is_finite() { v.max(0.0) } else { 0.0 };
    let gap = fin(gap);
    let sz: Vec<(f64, f64)> = sizes[..n].iter().map(|&(w, h)| (fin(w), fin(h))).collect();
    // 网格边长取最大的框（加间距）：相交的两个框中心一定在相邻的格子里。
    let cell = sz.iter().map(|&(w, h)| w.max(h)).fold(0.0f64, f64::max) + gap;
    if cell <= 0.0 {
        return true;
    }
    let is_pinned = |i: usize| pinned.get(i).copied().unwrap_or(false);
    // 格子边长取中位的框：大框（combo、长标签）跨多个格子登记。只取最大的框时，几个大框会让所有点挤进
    // 同一个格子，退化成 O(n²)。
    let mut dims: Vec<f64> = sz.iter().map(|&(w, h)| w.max(h)).collect();
    dims.sort_by(f64::total_cmp);
    let cell = cell.min(dims[n / 2] + gap).max(1e-6);
    // 一个框（四周各加半个间距）覆盖的格子范围，太大的框最多登记 64×64 个格子。
    let range = |c: Point, (w, h): (f64, f64)| {
        let k = |v: f64| (v / cell).floor().clamp(-1.0e15, 1.0e15) as i64;
        let (x0, x1) = (k(c.x - w / 2.0 - gap / 2.0), k(c.x + w / 2.0 + gap / 2.0));
        let (y0, y1) = (k(c.y - h / 2.0 - gap / 2.0), k(c.y + h / 2.0 + gap / 2.0));
        (x0, x1.min(x0 + 63), y0, y1.min(y0 + 63))
    };
    let mut moves = vec![Point::default(); n];
    let mut ranges = vec![(0i64, 0i64, 0i64, 0i64); n];
    for _ in 0..rounds {
        let mut grid: HashMap<(i64, i64), Vec<u32>> = HashMap::with_capacity(n);
        for (i, c) in centers[..n].iter().enumerate() {
            let r = range(*c, sz[i]);
            ranges[i] = r;
            for gx in r.0..=r.1 {
                for gy in r.2..=r.3 {
                    grid.entry((gx, gy)).or_default().push(i as u32);
                }
            }
        }
        moves.iter_mut().for_each(|m| *m = Point::default());
        let mut any = false;
        // 格子按键排序后遍历：HashMap 的顺序不确定，攒位移的加法顺序要确定。
        let mut keys: Vec<(i64, i64)> = grid.keys().copied().collect();
        keys.sort_unstable();
        for key in keys {
            let bucket = &grid[&key];
            for (a, &i) in bucket.iter().enumerate() {
                let i = i as usize;
                for &j in &bucket[a + 1..] {
                    let j = j as usize;
                    let (ri, rj) = (ranges[i], ranges[j]);
                    // 同一对可能在几个格子里相遇：只在两者范围交集的左上角那个格子里算一次。
                    if (ri.0.max(rj.0), ri.2.max(rj.2)) != key {
                        continue;
                    }
                    let (i, j) = (i.min(j), i.max(j));
                    let (a, b) = (centers[i], centers[j]);
                    let (mut dx, mut dy) = (b.x - a.x, b.y - a.y);
                    let sx = (sz[i].0 + sz[j].0) / 2.0 + gap;
                    let sy = (sz[i].1 + sz[j].1) / 2.0 + gap;
                    if dx.abs() >= sx || dy.abs() >= sy {
                        continue;
                    }
                    any = true;
                    if dx == 0.0 && dy == 0.0 {
                        // 完全重合：按下标给一个确定的方向（黄金角），不同的对散向不同方向。
                        let t = (i * 31 + j) as f64 * 2.399_963;
                        (dx, dy) = (t.cos() * 1e-6, t.sin() * 1e-6);
                    }
                    let len = (dx * dx + dy * dy).sqrt();
                    let (ux, uy) = (dx / len, dy / len);
                    // 沿连线移动 t 后在 x 或 y 方向分开，取两者中较小的。
                    let tx = if ux.abs() > 1e-12 {
                        (sx - dx.abs()) / ux.abs()
                    } else {
                        f64::INFINITY
                    };
                    let ty = if uy.abs() > 1e-12 {
                        (sy - dy.abs()) / uy.abs()
                    } else {
                        f64::INFINITY
                    };
                    let t = tx.min(ty).min(sx.max(sy) * 2.0);
                    let (pi, pj) = (is_pinned(i), is_pinned(j));
                    let (wi, wj) = match (pi, pj) {
                        (true, true) => continue,
                        (true, false) => (0.0, 1.0),
                        (false, true) => (1.0, 0.0),
                        (false, false) => (0.5, 0.5),
                    };
                    moves[i].x -= ux * t * wi;
                    moves[i].y -= uy * t * wi;
                    moves[j].x += ux * t * wj;
                    moves[j].y += uy * t * wj;
                }
            }
        }
        if !any {
            return true;
        }
        for (c, m) in centers[..n].iter_mut().zip(&moves) {
            c.x += m.x;
            c.y += m.y;
        }
    }
    false
}

/// 去重叠时节点与子图实际占多大。由画框的一方提供（框的度量只有一个所有者），去重叠只按它推：
/// 布局自己猜的框（尺寸加内边距）与画出来的框（字符格里框线至少一格、标签在框外、取整到格子）不一致时，
/// 嵌套的每层误差会累加，相邻子图互相压住。
pub trait Frames {
    /// 节点 `i` 的中心在 `c` 时占的框（含框外的标签）。
    ///
    /// 示例：10×10 的节点、中心 `(5, 5)`、下方一行 4 高的标签 -> `(0, 0, 10, 14)`。
    fn node(&self, i: usize, c: Point) -> Rect;
    /// 子图 `c` 的直接成员（节点框与子子图的整体框）的并是 `inner` 时，画出来的整体框（框线、内边距、标签）。
    ///
    /// 示例：内边距 5、`inner (0, 0, 10, 10)` -> `(-5, -5, 20, 20)`。
    fn cluster(&self, c: usize, inner: Rect) -> Rect;
}

/// 只按尺寸与内边距的度量：节点框以中心为中心、大小 `sizes[i]`，子图框是成员并四周加 `Cluster::padding`。
struct Padded<'a> {
    /// 图（子图的内边距）。
    graph: &'a Graph,
    /// 节点框的宽高（缺的当 0）。
    sizes: &'a [(f64, f64)],
}

impl Frames for Padded<'_> {
    /// 示例：`sizes[i] = (10, 10)`、`c (5, 5)` -> `(0, 0, 10, 10)`。
    fn node(&self, i: usize, c: Point) -> Rect {
        let fin = |v: f64| if v.is_finite() { v.max(0.0) } else { 0.0 };
        let (w, h) = self
            .sizes
            .get(i)
            .map_or((0.0, 0.0), |&(w, h)| (fin(w), fin(h)));
        Rect::new(c.x - w / 2.0, c.y - h / 2.0, w, h)
    }

    /// 示例：padding 5、`inner (0, 0, 10, 10)` -> `(-5, -5, 20, 20)`。
    fn cluster(&self, c: usize, inner: Rect) -> Rect {
        let p = self.graph.clusters.get(c).map_or(0.0, |k| k.padding);
        let p = if p.is_finite() { p.max(0.0) } else { 0.0 };
        Rect::new(
            inner.x - p,
            inner.y - p,
            inner.w + 2.0 * p,
            inner.h + 2.0 * p,
        )
    }
}

/// 带子图的去重叠：由内向外，每个子图（与顶层）里把直接成员——节点框与子子图的整体框（成员框加
/// `padding`）——推开到至少 `gap`；子图整体移动时它的所有后代节点一起平移。
///
/// 示例：两个子图各含一个节点、两个子图的框相交 -> 两个子图连同成员被推开，框不再相交。
pub fn separate_nested(graph: &Graph, centers: &mut [Point], sizes: &[(f64, f64)], gap: f64) {
    separate_nested_by(graph, centers, &Padded { graph, sizes }, (gap, gap), None);
}

/// 带子图的去重叠，框的度量由 `frames` 给：由内向外，每个子图（与顶层）里把直接成员——节点框与子子图的
/// 整体框——推开到横向至少 `gap.0`、纵向至少 `gap.1`；子图整体移动时它的所有后代节点一起平移。
/// `step` 给出时每次平移取整到它的倍数（字符格：一列、一行）：后代在格子里的相对位置不变，`frames` 取整后的
/// 框跟着整体平移，推开时用的框就是画出来的框；`gap` 不小于 `step` 时取整后也不会压住。
///
/// 示例：两个子图各含一个节点、下方各有一行标签（`frames` 算进整体框）、上下挨着、`gap (1, 1)`、
/// `step Some((1, 1))` -> 推开后两个整体框不再相交，平移都是整数。
pub fn separate_nested_by(
    graph: &Graph,
    centers: &mut [Point],
    frames: &dyn Frames,
    gap: (f64, f64),
    step: Option<(f64, f64)>,
) {
    let n = graph.nodes.len().min(centers.len());
    let nc = graph.clusters.len();
    let fin = |v: f64| if v.is_finite() { v.max(0.0) } else { 0.0 };
    let (gx, gy) = (fin(gap.0), fin(gap.1));
    // 纵向坐标乘 k 后两个方向的间距相同（[`separate`] 只认一个间距）。
    let k = if gx > 0.0 && gy > 0.0 { gx / gy } else { 1.0 };
    let g = gx.max(gy * k);
    let (qx, qy) = step.unwrap_or((0.0, 0.0));
    // 平移取整到步长的倍数（步长非正时不取整）。
    let quantize = |d: f64, q: f64| {
        if q > 0.0 && q.is_finite() {
            (d / q).round() * q
        } else {
            d
        }
    };
    let ok = |c: Option<usize>| c.filter(|&c| c < nc);
    // 每个子图（下标 nc 是顶层）的直接成员节点与子子图。
    let mut member_nodes: Vec<Vec<usize>> = vec![Vec::new(); nc + 1];
    let mut member_clusters: Vec<Vec<usize>> = vec![Vec::new(); nc + 1];
    for (i, nd) in graph.nodes[..n].iter().enumerate() {
        member_nodes[ok(nd.cluster).unwrap_or(nc)].push(i);
    }
    for (c, cl) in graph.clusters.iter().enumerate() {
        member_clusters[ok(cl.parent).unwrap_or(nc)].push(c);
    }
    // 每个子图的所有后代节点（平移用）。
    let mut descendants: Vec<Vec<usize>> = vec![Vec::new(); nc];
    for (i, nd) in graph.nodes[..n].iter().enumerate() {
        let mut c = ok(nd.cluster);
        let mut steps = 0;
        while let Some(q) = c {
            descendants[q].push(i);
            c = ok(graph.clusters[q].parent);
            steps += 1;
            if steps > nc {
                break;
            }
        }
    }
    let depth = |mut c: usize| {
        let mut d = 0;
        while let Some(p) = ok(graph.clusters[c].parent) {
            d += 1;
            c = p;
            if d > nc {
                break;
            }
        }
        d
    };
    let mut order: Vec<usize> = (0..nc).collect();
    order.sort_by_key(|&c| std::cmp::Reverse(depth(c)));
    order.push(nc);
    for &parent in &order {
        let nodes = &member_nodes[parent];
        let subs = &member_clusters[parent];
        if nodes.len() + subs.len() < 2 {
            continue;
        }
        let boxes = if subs.is_empty() {
            Vec::new()
        } else {
            cluster_frames(graph, &centers[..n], frames, &order)
        };
        // 这一层的单元：直接成员节点的框与子子图的整体框。
        let mut units: Vec<Rect> = nodes.iter().map(|&i| frames.node(i, centers[i])).collect();
        let mut sub_used: Vec<usize> = Vec::new();
        for &c in subs {
            if let Some(r) = boxes[c] {
                units.push(r);
                sub_used.push(c);
            }
        }
        let mut unit_c: Vec<Point> = units
            .iter()
            .map(|r| {
                let c = r.center();
                Point::new(c.x, c.y * k)
            })
            .collect();
        let unit_s: Vec<(f64, f64)> = units.iter().map(|r| (r.w, r.h * k)).collect();
        let before = unit_c.clone();
        separate(&mut unit_c, &unit_s, g, &[], ROUNDS);
        // 单元 u 的平移（换回原坐标、取整）。
        let delta = |u: usize| {
            (
                quantize(unit_c[u].x - before[u].x, qx),
                quantize((unit_c[u].y - before[u].y) / k, qy),
            )
        };
        for (u, &i) in nodes.iter().enumerate() {
            let (dx, dy) = delta(u);
            centers[i].x += dx;
            centers[i].y += dy;
        }
        for (s, &c) in sub_used.iter().enumerate() {
            let (dx, dy) = delta(nodes.len() + s);
            if dx != 0.0 || dy != 0.0 {
                for &i in &descendants[c] {
                    centers[i].x += dx;
                    centers[i].y += dy;
                }
            }
        }
    }
}

/// 每个子图的整体框：直接成员节点框（`frames.node`）与子子图整体框的并，交给 `frames.cluster`；`order` 是
/// 由深到浅的子图顺序（大于等于子图数的项跳过）。没有成员的子图为 `None`。
///
/// 示例：子图 0 含一个 10×10 的节点（中心原点）、`frames` 是 padding 5 -> `(-10, -10, 20, 20)`。
fn cluster_frames(
    graph: &Graph,
    centers: &[Point],
    frames: &dyn Frames,
    order: &[usize],
) -> Vec<Option<Rect>> {
    let nc = graph.clusters.len();
    let union = |a: Option<Rect>, b: Rect| Some(a.map_or(b, |o| o.union(&b)));
    let mut inner: Vec<Option<Rect>> = vec![None; nc];
    for (i, nd) in graph.nodes.iter().enumerate().take(centers.len()) {
        if let Some(c) = nd.cluster.filter(|&c| c < nc) {
            inner[c] = union(inner[c], frames.node(i, centers[i]));
        }
    }
    let mut out: Vec<Option<Rect>> = vec![None; nc];
    for &c in order.iter().filter(|&&c| c < nc) {
        let Some(b) = inner[c] else { continue };
        let full = frames.cluster(c, b);
        out[c] = Some(full);
        if let Some(parent) = graph.clusters[c].parent.filter(|&q| q < nc) {
            inner[parent] = union(inner[parent], full);
        }
    }
    out
}
