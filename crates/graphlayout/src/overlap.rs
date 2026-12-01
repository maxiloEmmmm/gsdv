//! 去重叠的后处理：把互相压住的框推开，位移尽量小。
//!
//! - [`separate`]：一组框（中心 + 宽高）两两推开到至少 `gap`。每轮按网格哈希找相交的对，沿中心连线
//!   推开到刚好不相交（两边各一半），所有位移攒齐后再一起应用（与顺序无关，结果确定）；
//!   轮数有上限，挤成一团时不保证完全分开。
//! - [`separate_nested`]：带子图（combo）的版本，由内向外：先在每个子图里分开它的直接成员
//!   （节点与子子图的整体框），再把子图当成刚体在父层分开，子图的所有后代跟着平移。
//!
//! 力导向布局的 `preventOverlap` 之外、终端每档换算后的节点框，以及 combo 之间都用它。

use crate::geom::Point;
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

/// 带子图的去重叠：由内向外，每个子图（与顶层）里把直接成员——节点框与子子图的整体框（成员框加
/// `padding`）——推开到至少 `gap`；子图整体移动时它的所有后代节点一起平移。
///
/// 示例：两个子图各含一个节点、两个子图的框相交 -> 两个子图连同成员被推开，框不再相交。
pub fn separate_nested(graph: &Graph, centers: &mut [Point], sizes: &[(f64, f64)], gap: f64) {
    separate_nested_with(graph, centers, sizes, gap, &[]);
}

/// 同 [`separate_nested`]，子图的整体框再加 `margins[c]`（上、右、下、左，px）：combo 的标签在框外，
/// 不算进去时两个 combo 的标签会压在对方的框上。子图框由内向外按"成员节点框 ∪ 子子图的整体框"
/// 加内边距与外沿求出（嵌套的内边距逐层累加，与画出来的框一致）。
///
/// 示例：两个子图各含一个节点、下方各有一行 20px 高的标签、上下挨着 -> 推开后上面子图的标签不压住
/// 下面的子图。
pub fn separate_nested_with(
    graph: &Graph,
    centers: &mut [Point],
    sizes: &[(f64, f64)],
    gap: f64,
    margins: &[[f64; 4]],
) {
    let n = graph.nodes.len().min(centers.len()).min(sizes.len());
    let nc = graph.clusters.len();
    if nc == 0 {
        separate(&mut centers[..n], &sizes[..n], gap, &[], ROUNDS);
        return;
    }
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
        while let Some(k) = c {
            descendants[k].push(i);
            c = ok(graph.clusters[k].parent);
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
        let mut unit_c: Vec<Point> = nodes.iter().map(|&i| centers[i]).collect();
        let mut unit_s: Vec<(f64, f64)> = nodes.iter().map(|&i| sizes[i]).collect();
        let mut sub_used: Vec<usize> = Vec::new();
        let boxes = cluster_boxes(graph, centers, sizes, margins, &order);
        for &c in subs {
            let Some((x0, y0, x1, y1)) = boxes[c] else {
                continue;
            };
            unit_c.push(Point::new((x0 + x1) / 2.0, (y0 + y1) / 2.0));
            unit_s.push((x1 - x0, y1 - y0));
            sub_used.push(c);
        }
        let before = unit_c.clone();
        separate(&mut unit_c, &unit_s, gap, &[], ROUNDS);
        for (k, &i) in nodes.iter().enumerate() {
            centers[i] = unit_c[k];
        }
        for (k, &c) in sub_used.iter().enumerate() {
            let u = nodes.len() + k;
            let (dx, dy) = (unit_c[u].x - before[u].x, unit_c[u].y - before[u].y);
            if dx != 0.0 || dy != 0.0 {
                for &i in &descendants[c] {
                    centers[i].x += dx;
                    centers[i].y += dy;
                }
            }
        }
    }
}

/// 每个子图的整体框 `(x0, y0, x1, y1)`：直接成员节点框与子子图整体框的并，加内边距与 `margins[c]`
/// （上、右、下、左）；`order` 是由深到浅的子图顺序（大于等于子图数的项跳过）。没有成员的子图为 `None`。
///
/// 示例：子图 0 含一个 10×10 的节点（中心原点）、padding 5、margins `[0, 0, 20, 0]` -> `(-10, -10, 10, 30)`。
fn cluster_boxes(
    graph: &Graph,
    centers: &[Point],
    sizes: &[(f64, f64)],
    margins: &[[f64; 4]],
    order: &[usize],
) -> Vec<Option<(f64, f64, f64, f64)>> {
    let nc = graph.clusters.len();
    let fin = |v: f64| if v.is_finite() { v.max(0.0) } else { 0.0 };
    let union = |a: Option<(f64, f64, f64, f64)>, b: (f64, f64, f64, f64)| {
        Some(match a {
            None => b,
            Some(o) => (o.0.min(b.0), o.1.min(b.1), o.2.max(b.2), o.3.max(b.3)),
        })
    };
    let mut inner: Vec<Option<(f64, f64, f64, f64)>> = vec![None; nc];
    let n = graph.nodes.len().min(centers.len()).min(sizes.len());
    for (i, nd) in graph.nodes[..n].iter().enumerate() {
        if let Some(c) = nd.cluster.filter(|&c| c < nc) {
            let (p, (w, h)) = (centers[i], sizes[i]);
            inner[c] = union(
                inner[c],
                (p.x - w / 2.0, p.y - h / 2.0, p.x + w / 2.0, p.y + h / 2.0),
            );
        }
    }
    let mut out: Vec<Option<(f64, f64, f64, f64)>> = vec![None; nc];
    for &c in order.iter().filter(|&&c| c < nc) {
        let Some(b) = inner[c] else { continue };
        let p = fin(graph.clusters[c].padding);
        let [mt, mr, mb, ml] = margins.get(c).copied().unwrap_or([0.0; 4]).map(fin);
        let full = (b.0 - p - ml, b.1 - p - mt, b.2 + p + mr, b.3 + p + mb);
        out[c] = Some(full);
        if let Some(parent) = graph.clusters[c].parent.filter(|&q| q < nc) {
            inner[parent] = union(inner[parent], full);
        }
    }
    out
}
