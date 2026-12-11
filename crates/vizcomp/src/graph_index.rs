//! 图的命中索引与拓扑（`graph::Topology` 的实现，画家共用：eguidiagram、termdiagram）：从几何建——节点 / combo 框、
//! 边折线；边的两端按折线首尾点落在哪个节点（或 combo）框上推出来，combo 的成员按"框在 combo 框里"推出。
//! mermaid 与 G6 的几何都适用，不依赖图模型。坐标是几何的单位（GUI 像素、终端格）。图例项（`Role::Legend`）的框
//! 从它的标记与文字图元并出来，成员取 `Geometry::legend`。

use crate::graph::{Elem, Pt, Topology};
use std::collections::HashMap;
use vizshape::geom::{self as g, Geometry, Prim, Role};

/// 命中网格的格子边长（内容单位）。
const CELL: f64 = 64.0;

/// 命中索引与拓扑（每张几何建一次）。
#[derive(Debug, Clone, Default)]
pub struct GraphIndex {
    /// 节点的形状框（第一个形状图元）。
    pub nodes: Vec<Option<g::Rect>>,
    /// 节点的命中框（形状与标签的并）。
    hit_nodes: Vec<Option<g::Rect>>,
    /// combo 框。
    pub combos: Vec<Option<g::Rect>>,
    /// combo 的父 combo（框套框推出）。
    pub combo_parent: Vec<Option<usize>>,
    /// 节点所在的最内层 combo。
    pub node_combo: Vec<Option<usize>>,
    /// 边：起点、终点、折线。
    pub edges: Vec<Option<(Elem, Elem, Vec<g::Point>)>>,
    /// 每个元素的相邻（边与对端）。
    adj: HashMap<Elem, Vec<Elem>>,
    /// 树节点可折叠（有出边的节点；G6 树图）。
    pub trees: bool,
    /// 已折叠的树节点（宿主标记：后代藏起来了、没有出边，仍可展开）。
    pub folded: Vec<usize>,
    /// 命中网格：格子 → 元素。
    grid: HashMap<(i32, i32), Vec<Elem>>,
    /// 图例项的框（标记与文字的并），按项下标。
    pub legend: Vec<Option<g::Rect>>,
    /// 图例项的成员元素，按项下标。
    legend_members: Vec<Vec<Elem>>,
}

/// 外接矩形的并。示例：`(0,0,10,10)` ∪ `(5,5,10,10)` -> `(0,0,15,15)`。
fn union(a: Option<g::Rect>, b: g::Rect) -> g::Rect {
    a.map_or(b, |a| a.union(&b))
}

/// 点到线段的距离。示例：`(5, 3)` 到 `(0,0)-(10,0)` -> `3`。
fn seg_dist(p: Pt, a: g::Point, b: g::Point) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((p.0 - a.x) * dx + (p.1 - a.y) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p.0 - a.x - t * dx).hypot(p.1 - a.y - t * dy)
}

/// 框覆盖的网格格子。示例：`(0,0,100,10)` -> `(0,0)`、`(1,0)`。
fn cells(r: g::Rect) -> impl Iterator<Item = (i32, i32)> {
    let (x0, y0) = ((r.x / CELL).floor() as i32, (r.y / CELL).floor() as i32);
    let (x1, y1) = (
        (r.right() / CELL).floor() as i32,
        (r.bottom() / CELL).floor() as i32,
    );
    // 极端大的框（坐标异常）只登记一个格子，免得网格爆掉。
    let (x1, y1) = if (x1 - x0) as i64 * (y1 - y0) as i64 > 4096 {
        (x0, y0)
    } else {
        (x1, y1)
    };
    (y0..=y1).flat_map(move |y| (x0..=x1).map(move |x| (x, y)))
}

impl GraphIndex {
    /// 从几何建索引。`trees`：有出边的节点可折叠（树图）。
    ///
    /// 示例：两个节点一条边 -> `edges[0] == Some((Node(0), Node(1), 折线))`，`adjacent(Node(0)) == [Edge(0), Node(1)]`。
    pub fn of(geom: &Geometry, trees: bool) -> GraphIndex {
        let mut ix = GraphIndex {
            trees,
            ..GraphIndex::default()
        };
        let grow = |v: &mut Vec<Option<g::Rect>>, i: usize| {
            if v.len() <= i {
                v.resize(i + 1, None);
            }
        };
        let mut paths: Vec<Option<Vec<g::Point>>> = Vec::new();
        for p in &geom.prims {
            match (p, p.role()) {
                (Prim::Shape { rect, .. }, Role::Node(i)) => {
                    grow(&mut ix.nodes, i);
                    grow(&mut ix.hit_nodes, i);
                    if ix.nodes[i].is_none() {
                        ix.nodes[i] = Some(*rect);
                    }
                    ix.hit_nodes[i] = Some(union(ix.hit_nodes[i], *rect));
                }
                (Prim::Text { rect, .. }, Role::Node(i)) => {
                    grow(&mut ix.hit_nodes, i);
                    ix.hit_nodes[i] = Some(union(ix.hit_nodes[i], *rect));
                }
                (Prim::Shape { rect, .. }, Role::Cluster(c)) => {
                    grow(&mut ix.combos, c);
                    if ix.combos[c].is_none() {
                        ix.combos[c] = Some(*rect);
                    }
                }
                (Prim::Shape { rect, .. } | Prim::Text { rect, .. }, Role::Legend(k)) => {
                    grow(&mut ix.legend, k);
                    ix.legend[k] = Some(union(ix.legend[k], *rect));
                }
                (Prim::Path { points, .. }, Role::Legend(k)) => {
                    grow(&mut ix.legend, k);
                    if let Some(r) = points_box(points) {
                        ix.legend[k] = Some(union(ix.legend[k], r));
                    }
                }
                (Prim::Path { points, .. }, Role::Edge(i)) if points.len() >= 2 => {
                    if paths.len() <= i {
                        paths.resize(i + 1, None);
                    }
                    if paths[i].is_none() {
                        paths[i] = Some(points.clone());
                    }
                }
                _ => {}
            }
        }
        ix.legend_members = geom
            .legend
            .iter()
            .map(|m| m.iter().filter_map(|r| GraphIndex::elem(*r)).collect())
            .collect();
        ix.nodes
            .resize(ix.hit_nodes.len().max(ix.nodes.len()), None);
        ix.hit_nodes.resize(ix.nodes.len(), None);
        for (i, r) in ix.hit_nodes.iter().enumerate() {
            if let Some(r) = r {
                for c in cells(*r) {
                    ix.grid.entry(c).or_default().push(Elem::Node(i));
                }
            }
        }
        // combo 的父：包住它的最小的另一个 combo；节点所在：包住它中心的最小 combo。
        let smallest =
            |combos: &[Option<g::Rect>], skip: Option<usize>, inside: &dyn Fn(&g::Rect) -> bool| {
                combos
                    .iter()
                    .enumerate()
                    .filter(|(c, r)| Some(*c) != skip && r.as_ref().is_some_and(inside))
                    .min_by(|a, b| {
                        let area = |r: &Option<g::Rect>| r.map_or(f64::MAX, |r| r.w * r.h);
                        area(a.1).total_cmp(&area(b.1))
                    })
                    .map(|(c, _)| c)
            };
        ix.combo_parent = (0..ix.combos.len())
            .map(|c| {
                let r = ix.combos[c]?;
                smallest(&ix.combos, Some(c), &|o| {
                    o.contains_rect(&r) && o.w * o.h > r.w * r.h
                })
            })
            .collect();
        ix.node_combo = ix
            .nodes
            .iter()
            .map(|r| {
                let c = (*r)?.center();
                smallest(&ix.combos, None, &|o| o.contains(c))
            })
            .collect();
        // 边的两端：折线首尾点落在的节点框（外扩 8），否则 combo 框。
        let end_of = |ix: &GraphIndex, q: g::Point| -> Option<Elem> {
            let key = ((q.x / CELL).floor() as i32, (q.y / CELL).floor() as i32);
            let mut best: Option<(f64, Elem)> = None;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    for &e in ix.grid.get(&(key.0 + dx, key.1 + dy)).into_iter().flatten() {
                        let Elem::Node(i) = e else { continue };
                        let Some(r) = ix.nodes[i] else { continue };
                        let c = r.center();
                        // 端点可能停在框外一点（箭头、标签）：外扩 8（终端里框只有两三格，最多外扩短边）。
                        let m = 8.0f64.min(r.w.min(r.h));
                        let ex = g::Rect::new(r.x - m, r.y - m, r.w + 2.0 * m, r.h + 2.0 * m);
                        if ex.contains(q) {
                            let d = (q.x - c.x).hypot(q.y - c.y);
                            if best.is_none_or(|(b, _)| d < b) {
                                best = Some((d, e));
                            }
                        }
                    }
                }
            }
            best.map(|b| b.1).or_else(|| {
                smallest(&ix.combos, None, &|o| {
                    g::Rect::new(o.x - 8.0, o.y - 8.0, o.w + 16.0, o.h + 16.0).contains(q)
                })
                .map(Elem::Combo)
            })
        };
        ix.edges = paths
            .into_iter()
            .map(|p| {
                let p = p?;
                let (a, b) = (end_of(&ix, p[0])?, end_of(&ix, p[p.len() - 1])?);
                Some((a, b, p))
            })
            .collect();
        for (i, e) in ix.edges.iter().enumerate() {
            let Some((a, b, pts)) = e else { continue };
            let me = Elem::Edge(i);
            ix.adj.entry(*a).or_default().extend([me, *b]);
            if a != b {
                ix.adj.entry(*b).or_default().extend([me, *a]);
            }
            ix.adj.entry(me).or_default().extend([*a, *b]);
            for w in pts.windows(2) {
                // 沿线段走格子，不按外接框：长斜线的外接框有上千格（5000 节点的图建索引要 300ms）。
                for c in segment_cells(w[0], w[1]) {
                    let v = ix.grid.entry(c).or_default();
                    if v.last() != Some(&me) {
                        v.push(me);
                    }
                }
            }
        }
        for (c, r) in ix.combos.iter().enumerate() {
            if let Some(r) = r {
                for cell in cells(*r) {
                    ix.grid.entry(cell).or_default().push(Elem::Combo(c));
                }
            }
        }
        ix
    }

    /// 命中：图例项（摆在内容外面，不与元素重叠）> 节点（命中框里面积最小的）> 边（离折线 `tol` 内最近的）>
    /// combo（最小的）。
    ///
    /// 示例：点在节点 3 框里 -> `Some(Node(3))`；在边旁 2px、`tol 4` -> `Some(Edge(i))`；在图例第 1 项上 ->
    /// `Some(Legend(1))`；空白 -> `None`。
    pub fn hit(&self, p: Pt, tol: f64) -> Option<Elem> {
        let q = g::Point::new(p.0, p.1);
        if let Some(k) = self
            .legend
            .iter()
            .position(|r| r.is_some_and(|r| r.contains(q)))
        {
            return Some(Elem::Legend(k));
        }
        let key = ((p.0 / CELL).floor() as i32, (p.1 / CELL).floor() as i32);
        let list = self.grid.get(&key)?;
        let node = list
            .iter()
            .filter_map(|&e| match e {
                Elem::Node(i) => {
                    let r = self.hit_nodes.get(i).copied().flatten()?;
                    r.contains(q).then_some((r.w * r.h, e))
                }
                _ => None,
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, e)) = node {
            return Some(e);
        }
        let edge = list
            .iter()
            .filter_map(|&e| match e {
                Elem::Edge(i) => {
                    let (_, _, pts) = self.edges.get(i)?.as_ref()?;
                    let d = pts
                        .windows(2)
                        .map(|w| seg_dist(p, w[0], w[1]))
                        .fold(f64::MAX, f64::min);
                    (d <= tol).then_some((d, e))
                }
                _ => None,
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, e)) = edge {
            return Some(e);
        }
        list.iter()
            .filter_map(|&e| match e {
                Elem::Combo(c) => {
                    let r = self.combos.get(c).copied().flatten()?;
                    r.contains(q).then_some((r.w * r.h, e))
                }
                _ => None,
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| x.1)
    }

    /// 元素 → 几何里的 Role。示例：`Combo(2)` -> `Cluster(2)`。
    pub fn role(e: Elem) -> Role {
        match e {
            Elem::Node(i) => Role::Node(i),
            Elem::Edge(i) => Role::Edge(i),
            Elem::Combo(c) => Role::Cluster(c),
            Elem::Legend(k) => Role::Legend(k),
        }
    }

    /// Role → 元素（边标签算边；图例项是 `Legend`；其他 Role 不是图元素）。
    ///
    /// 示例：`EdgeLabel(1)` -> `Some(Edge(1))`；`Legend(0)` -> `Some(Legend(0))`；`Title` -> `None`。
    pub fn elem(role: Role) -> Option<Elem> {
        match role {
            Role::Node(i) => Some(Elem::Node(i)),
            Role::Edge(i) | Role::EdgeLabel(i) => Some(Elem::Edge(i)),
            Role::Cluster(c) => Some(Elem::Combo(c)),
            Role::Legend(k) => Some(Elem::Legend(k)),
            _ => None,
        }
    }
}

impl Topology for GraphIndex {
    /// 示例：节点 0 有一条边连节点 1 -> `[Edge(0), Node(1)]`。
    fn adjacent(&self, e: Elem) -> Vec<Elem> {
        self.adj.get(&e).cloned().unwrap_or_default()
    }

    /// 示例：combo 0 里有节点 1、2 -> `[Node(1), Node(2)]`。
    fn descendants(&self, combo: usize) -> Vec<Elem> {
        let under = |mut c: Option<usize>| {
            let mut steps = 0;
            while let Some(x) = c {
                if x == combo {
                    return true;
                }
                c = self.combo_parent.get(x).copied().flatten();
                steps += 1;
                if steps > self.combos.len() {
                    break;
                }
            }
            false
        };
        let mut out: Vec<Elem> = (0..self.nodes.len())
            .filter(|&i| under(self.node_combo.get(i).copied().flatten()))
            .map(Elem::Node)
            .collect();
        out.extend(
            (0..self.combos.len())
                .filter(|&c| c != combo && under(Some(c)))
                .map(Elem::Combo),
        );
        out
    }

    /// combo 总可折叠；树图里有出边的节点可折叠。示例：树根 -> `true`；叶子 -> `false`。
    fn collapsible(&self, e: Elem) -> bool {
        match e {
            Elem::Combo(_) => true,
            Elem::Node(i) if self.folded.contains(&i) => true,
            Elem::Node(i) => {
                self.trees
                    && self
                        .edges
                        .iter()
                        .flatten()
                        .any(|(a, b, _)| *a == Elem::Node(i) && *b != Elem::Node(i))
            }
            Elem::Edge(_) | Elem::Legend(_) => false,
        }
    }

    /// 节点、combo、边（按下标）。示例：2 节点 1 边 -> `[Node(0), Node(1), Edge(0)]`。
    fn elements(&self) -> Vec<Elem> {
        let mut v: Vec<Elem> = (0..self.nodes.len())
            .filter(|&i| self.nodes[i].is_some())
            .map(Elem::Node)
            .collect();
        v.extend(
            (0..self.combos.len())
                .filter(|&c| self.combos[c].is_some())
                .map(Elem::Combo),
        );
        v.extend(
            (0..self.edges.len())
                .filter(|&i| self.edges[i].is_some())
                .map(Elem::Edge),
        );
        v
    }

    /// 示例：节点框 `(0,0,10,20)` -> `(5, 10)`；边 -> 折线中段的点。
    fn center(&self, e: Elem) -> Option<Pt> {
        match e {
            Elem::Node(i) => self.nodes.get(i).copied().flatten().map(|r| {
                let c = r.center();
                (c.x, c.y)
            }),
            Elem::Combo(c) => self.combos.get(c).copied().flatten().map(|r| {
                let c = r.center();
                (c.x, c.y)
            }),
            Elem::Edge(i) => {
                let (_, _, p) = self.edges.get(i)?.as_ref()?;
                let m = p[p.len() / 2];
                Some((m.x, m.y))
            }
            Elem::Legend(k) => self.legend.get(k).copied().flatten().map(|r| {
                let c = r.center();
                (c.x, c.y)
            }),
        }
    }

    /// 示例：三个分类的图例 -> `3`。
    fn legend_len(&self) -> usize {
        self.legend.len()
    }

    /// 示例：分类 `core`（节点 1、2）-> `[Node(1), Node(2)]`；越界 -> `[]`。
    fn legend(&self, item: usize) -> Vec<Elem> {
        self.legend_members.get(item).cloned().unwrap_or_default()
    }
}

/// 点列的外接框（图例的线段标记）。示例：`(0,5)-(16,5)` -> `(0, 5, 16, 0)`；空 -> `None`。
fn points_box(points: &[g::Point]) -> Option<g::Rect> {
    let first = points.first()?;
    let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.x, first.y);
    for q in points {
        x0 = x0.min(q.x);
        y0 = y0.min(q.y);
        x1 = x1.max(q.x);
        y1 = y1.max(q.y);
    }
    Some(g::Rect::new(x0, y0, x1 - x0, y1 - y0))
}

/// 线段经过的网格格子（按半格步长采样，去掉连续重复）。示例：`(0,0)-(130,0)` -> `(0,0)`、`(1,0)`、`(2,0)`。
fn segment_cells(a: g::Point, b: g::Point) -> Vec<(i32, i32)> {
    let len = (b.x - a.x).hypot(b.y - a.y);
    let steps = if len.is_finite() {
        ((len / (CELL / 4.0)).ceil() as usize).clamp(1, 100_000)
    } else {
        1
    };
    let mut out: Vec<(i32, i32)> = Vec::with_capacity(steps + 1);
    for k in 0..=steps {
        let t = k as f64 / steps as f64;
        let c = (
            ((a.x + (b.x - a.x) * t) / CELL).floor() as i32,
            ((a.y + (b.y - a.y) * t) / CELL).floor() as i32,
        );
        if out.last() != Some(&c) {
            out.push(c);
        }
    }
    out
}
