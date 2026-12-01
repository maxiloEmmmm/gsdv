//! 图交互的画家一侧（`docs/g6-design.md` §9.7）：从几何建命中索引与拓扑（[`GraphIndex`]，实现
//! `vizcomp::graph::Topology`），交互状态的外观（[`Look`]、[`looks`]，GPU 状态样式与 CPU 降级路径共用一份），
//! CPU 路径按状态改 egui 形状（[`restyle`]）。
//!
//! 几何里没有边的起止：按边折线的首尾点落在哪个节点（或 combo）框上推出来；combo 的成员按"框在 combo 框里"推出。
//! mermaid 与 G6 的几何都适用，不依赖图模型。

use egui::epaint::{ColorMode, Mesh};
use egui::{Color32, Shape};
use std::collections::HashMap;
use vizcomp::graph::{Elem, Pt, Topology};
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
                    .filter(|(c, r)| Some(*c) != skip && r.as_ref().is_some_and(|r| inside(r)))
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
                        let ex = g::Rect::new(r.x - 8.0, r.y - 8.0, r.w + 16.0, r.h + 16.0);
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

    /// 命中：节点（命中框里面积最小的）> 边（离折线 `tol` 内最近的）> combo（最小的）。
    ///
    /// 示例：点在节点 3 框里 -> `Some(Node(3))`；在边旁 2px、`tol 4` -> `Some(Edge(i))`；空白 -> `None`。
    pub fn hit(&self, p: Pt, tol: f64) -> Option<Elem> {
        let key = ((p.0 / CELL).floor() as i32, (p.1 / CELL).floor() as i32);
        let list = self.grid.get(&key)?;
        let q = g::Point::new(p.0, p.1);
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
        }
    }

    /// Role → 元素（边标签算边；其他 Role 不是图元素）。示例：`EdgeLabel(1)` -> `Some(Edge(1))`。
    pub fn elem(role: Role) -> Option<Elem> {
        match role {
            Role::Node(i) => Some(Elem::Node(i)),
            Role::Edge(i) | Role::EdgeLabel(i) => Some(Elem::Edge(i)),
            Role::Cluster(c) => Some(Elem::Combo(c)),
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
            Elem::Edge(_) => false,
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
        }
    }
}

/// 一种交互状态的外观：填充 / 描边透明度倍数、描边覆盖色、线宽覆盖（内容单位）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// 填充（与文字）透明度倍数。
    pub fill_k: f32,
    /// 描边透明度倍数。
    pub stroke_k: f32,
    /// 描边覆盖色。
    pub stroke: Option<Color32>,
    /// 线宽覆盖（内容单位）。
    pub width: Option<f32>,
}

impl Look {
    /// 不改变。
    pub const IDENTITY: Look = Look {
        fill_k: 1.0,
        stroke_k: 1.0,
        stroke: None,
        width: None,
    };
}

/// 状态外观表：`[元素类][状态]`，元素类 = 节点、边、combo、其他；状态 = active、inactive、selected、unselected。
/// 取自 G6 主题的状态样式（`themes/base.ts`）；光晕画不出来，active 用强调色描边表示。
///
/// - 节点：selected 线宽 4、描边 = 墨色；active 墨色、线宽 2（强调色在蓝色节点上看不出来）；inactive × 0.25。
/// - 边：selected 线宽 3；active 强调色、线宽 2.5；inactive 描边 × 0.08、标签 × 0.25。
/// - combo：selected 线宽 4；active 强调色、线宽 2；inactive × 0.65。其他同节点。
///
/// `dim_unselected`（click-select 的 `unselectedState`）：unselected 用 inactive 的外观。
///
/// 示例：`looks(false, false)[0][2].width` -> `Some(4.0)`。
pub fn looks(dark: bool, dim_unselected: bool) -> [[Look; 4]; 4] {
    let ink = if dark { Color32::WHITE } else { Color32::BLACK };
    let accent = Color32::from_rgb(0x17, 0x83, 0xFF);
    let l = |fill_k, stroke_k, stroke, width| Look {
        fill_k,
        stroke_k,
        stroke,
        width,
    };
    let id = Look::IDENTITY;
    let node = [
        l(1.0, 1.0, Some(ink), Some(2.0)),
        l(0.25, 0.25, None, None),
        l(1.0, 1.0, Some(ink), Some(4.0)),
        id,
    ];
    let edge = [
        l(1.0, 1.0, Some(accent), Some(2.5)),
        l(0.25, 0.08, None, None),
        l(1.0, 1.0, None, Some(3.0)),
        id,
    ];
    let combo = [
        l(1.0, 1.0, Some(accent), Some(2.0)),
        l(0.65, 0.65, None, None),
        l(1.0, 1.0, None, Some(4.0)),
        id,
    ];
    let mut t = [node, edge, combo, node];
    if dim_unselected {
        for row in &mut t {
            row[3] = row[1];
        }
    }
    t
}

/// 元素类下标（[`looks`] 的第一维）。示例：`Edge(_)` -> `1`。
pub fn class_of(e: Elem) -> usize {
    match e {
        Elem::Node(_) => 0,
        Elem::Edge(_) => 1,
        Elem::Combo(_) => 2,
    }
}

/// 一个元素在交互状态里的外观（逐元素规则，与 GPU 的逐元素模式相同）：选中 > active > inactive（有激活
/// 且 `dim_others`）> unselected（有选中）；都不是返回 `None`。
///
/// 示例：选中了节点 1 -> `look_of(state, Node(1), ..)` 是 selected 外观，`Node(2)` 是 unselected（恒等）。
pub fn look_of(state: &vizcomp::graph::State, e: Elem, table: &[[Look; 4]; 4]) -> Option<Look> {
    let row = &table[class_of(e)];
    if state.selected.contains(&e) {
        Some(row[2])
    } else if state.active.contains(&e) {
        Some(row[0])
    } else if state.dim_others && !state.active.is_empty() {
        Some(row[1])
    } else if !state.selected.is_empty() {
        Some(row[3])
    } else {
        None
    }
}

/// 颜色乘透明度。示例：`k(WHITE, 0.5)` -> 半透明白。
fn k(c: Color32, k: f32) -> Color32 {
    if k == 1.0 { c } else { c.gamma_multiply(k) }
}

/// CPU 路径：按外观改一个 egui 形状（`scale` 是当前缩放，线宽覆盖乘它）。
///
/// 示例：inactive（× 0.25）的节点填充多边形 -> 填充色透明度 × 0.25；selected 的描边 -> 线宽 4 × scale。
pub fn restyle(s: &mut Shape, look: &Look, scale: f32) {
    let width = |w: f32| look.width.map_or(w, |v| v * scale.max(0.6));
    match s {
        Shape::Vec(v) => {
            for s in v {
                restyle(s, look, scale);
            }
        }
        Shape::Path(p) => {
            p.fill = k(p.fill, look.fill_k);
            // 没有描边的节点轮廓（G6 默认 lineWidth 0）：线宽覆盖时也要画出描边。
            if p.stroke.width > 0.0 || (p.closed && look.width.is_some() && look.stroke.is_some()) {
                p.stroke.width = width(p.stroke.width);
                if let ColorMode::Solid(c) = p.stroke.color {
                    p.stroke.color = ColorMode::Solid(look.stroke.unwrap_or(k(c, look.stroke_k)));
                }
            }
        }
        Shape::LineSegment { stroke, .. } => {
            stroke.width = width(stroke.width);
            stroke.color = look.stroke.unwrap_or(k(stroke.color, look.stroke_k));
        }
        Shape::Rect(r) => {
            r.fill = k(r.fill, look.fill_k);
            if r.stroke.width > 0.0 {
                r.stroke.width = width(r.stroke.width);
                r.stroke.color = look.stroke.unwrap_or(k(r.stroke.color, look.stroke_k));
            }
        }
        Shape::Circle(c) => {
            c.fill = k(c.fill, look.fill_k);
            if c.stroke.width > 0.0 {
                c.stroke.width = width(c.stroke.width);
                c.stroke.color = look.stroke.unwrap_or(k(c.stroke.color, look.stroke_k));
            }
        }
        Shape::Text(t) => t.opacity_factor *= look.fill_k,
        Shape::Mesh(m) => {
            if look.fill_k != 1.0 {
                let mut mm: Mesh = (**m).clone();
                for v in &mut mm.vertices {
                    v.color = k(v.color, look.fill_k);
                }
                *m = std::sync::Arc::new(mm);
            }
        }
        _ => {}
    }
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
