//! flowchart 布局：子图递归布局成"超级节点"，层内用 [`super::layered`]，边走正交折线。
//!
//! - 每个图（根或子图）单独做一次分层布局。子图在父图里是一个节点；跨子图边界的边在子图里
//!   接到边框上的端口（入口在 rank 起始一侧，出口在末尾一侧），父图里再从端口接出去。所以子图
//!   总是把成员框在一起、互不重叠。子图有边连到外面时沿用父图方向（与 mermaid 一致），
//!   否则可以有自己的 `direction`。
//! - 所有图在"层坐标系"（rank 向下、cross 向右）里排，最后按方向变换到屏幕坐标。
//! - 相邻两层之间是一条通道：每条边在通道里先竖直离开上层节点，在分配到的横向轨道上拐弯，
//!   再竖直进入下层节点。轨道分配是带竖向约束的左边算法（channel routing），所以平行的横线
//!   不会叠在一起；通道高度按轨道数决定。

use std::collections::HashMap;

use super::layered::{self, Kind, LEdge, LNode, Params};
use super::{Direction, EndRef, Flowchart};
use crate::LayoutOptions;
use crate::diag::Error;
use crate::geom::{
    Align, Font, Geometry, LineKind, NodeShape, Paint, Point, Prim, Rect, Role, ShapeKind, Stroke,
};
use crate::metrics::{Metrics, NodeBox, Size};
use crate::style::{Dash, StyleProps};
use crate::text::Label;

/// 图元素。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Elem {
    Node(usize),
    Cluster(usize),
    Port(usize),
}

/// 图 id：0 是根，`c + 1` 是子图 c。
type GraphId = usize;

/// 子图对外的端口需求。
#[derive(Debug, Clone, Copy)]
struct PortReq {
    edge: usize,
    /// 入口（在 rank 起始一侧）还是出口。
    inbound: bool,
}

/// 一段边：在某个图里的折线（屏幕坐标，按原边方向）。
#[derive(Debug, Clone)]
struct Seg {
    edge: usize,
    graph: GraphId,
    points: Vec<Point>,
}

/// 布局好的图（屏幕坐标，原点在左上角）。
#[derive(Debug, Clone, Default)]
struct Block {
    w: f64,
    h: f64,
    bg: Vec<Prim>,
    nodes: Vec<Prim>,
    texts: Vec<Prim>,
    segs: Vec<Seg>,
    /// 本图端口（边 id → 边框上的点）。
    ports: Vec<(usize, Point)>,
}

impl Block {
    fn translate(&mut self, dx: f64, dy: f64) {
        for list in [&mut self.bg, &mut self.nodes, &mut self.texts] {
            for p in list.iter_mut() {
                match p {
                    Prim::Shape { rect, .. } | Prim::Text { rect, .. } => {
                        rect.x += dx;
                        rect.y += dy;
                    }
                    Prim::Path { points, .. } => {
                        for pt in points {
                            pt.x += dx;
                            pt.y += dy;
                        }
                    }
                }
            }
        }
        for s in &mut self.segs {
            for pt in &mut s.points {
                pt.x += dx;
                pt.y += dy;
            }
        }
        for (_, pt) in &mut self.ports {
            pt.x += dx;
            pt.y += dy;
        }
    }
}

/// 边的分类。
#[derive(Debug, Clone)]
struct EdgeInfo {
    /// 起点一侧从内到外的图链 + LCA + 终点一侧从外到内（每段边在这些图里各有一段）。
    chain: Vec<GraphId>,
    lca: GraphId,
    skip: bool,
    self_loop: bool,
}

/// 方向相关的间距。
#[derive(Debug, Clone, Copy)]
struct DirSpacing {
    node_sep: f64,
    dummy_sep: f64,
    rank_gap: f64,
    track_sep: f64,
    arrow: f64,
}

struct Ctx<'a> {
    chart: &'a Flowchart,
    m: &'a dyn Metrics,
    grid: bool,
    boxes: Vec<NodeBox>,
    labels: Vec<Label>,
    edge_labels: Vec<Option<(Label, Size)>>,
    info: Vec<EdgeInfo>,
    /// 每个图的直接子元素。
    children: Vec<Vec<Elem>>,
    /// 节点 / 子图所在的图。
    node_graph: Vec<GraphId>,
    cluster_graph: Vec<GraphId>,
    /// 布局时还能用的分层节点数。
    budget: usize,
    /// 标签折行宽度。
    wrap: Option<f64>,
}

/// 布局。
pub fn layout(chart: &Flowchart, m: &dyn Metrics, opts: &LayoutOptions) -> Result<Geometry, Error> {
    let grid = m.spacing().grid;
    let font = Font::default();
    let measure = |s: &str| m.text_width(s, font);
    let wrap = |l: &Label| match opts.max_label_width {
        Some(w) => l.wrapped(w, &measure),
        None => l.clone(),
    };
    let labels: Vec<Label> = chart.nodes.iter().map(|n| wrap(&n.label)).collect();
    let boxes: Vec<NodeBox> = chart
        .nodes
        .iter()
        .zip(&labels)
        .map(|(n, l)| {
            let mut size = m.label_size(l, font);
            if grid {
                size.w = size.w.ceil();
            }
            m.node_box(n.shape, size)
        })
        .collect();
    let sp = m.spacing();
    let edge_labels: Vec<Option<(Label, Size)>> = chart
        .edges
        .iter()
        .map(|e| {
            let l = e.label.as_ref()?;
            if e.kind == LineKind::Invisible {
                return None;
            }
            let l = wrap(l);
            let s = m.label_size(&l, font);
            Some((
                l,
                Size::new(
                    m.snap(s.w + 2.0 * sp.edge_label_pad_x),
                    m.snap(s.h + 2.0 * sp.edge_label_pad_y),
                ),
            ))
        })
        .collect();
    let nc = chart.clusters.len();
    let mut children: Vec<Vec<Elem>> = vec![Vec::new(); nc + 1];
    let node_graph: Vec<GraphId> = chart
        .node_cluster
        .iter()
        .map(|c| c.map(|c| c + 1).unwrap_or(0))
        .collect();
    let cluster_graph: Vec<GraphId> = chart
        .clusters
        .iter()
        .map(|c| c.parent.map(|p| p + 1).unwrap_or(0))
        .collect();
    for (c, &g) in cluster_graph.iter().enumerate() {
        children[g].push(Elem::Cluster(c));
    }
    for (n, &g) in node_graph.iter().enumerate() {
        children[g].push(Elem::Node(n));
    }
    let mut ctx = Ctx {
        chart,
        m,
        grid,
        boxes,
        labels,
        edge_labels,
        info: Vec::new(),
        children,
        node_graph,
        cluster_graph,
        budget: opts.limits.max_layout_nodes,
        wrap: opts.max_label_width,
    };
    ctx.info = (0..chart.edges.len()).map(|i| ctx.classify(i)).collect();
    let mut root = ctx.lay(0, chart.direction, &[])?;
    // 组装。
    let mut geom = Geometry {
        width: root.w,
        height: root.h,
        prims: Vec::new(),
        curve: Default::default(),
    };
    geom.prims.append(&mut root.bg);
    let mut by_edge: HashMap<usize, Vec<Seg>> = HashMap::new();
    for s in root.segs.drain(..) {
        by_edge.entry(s.edge).or_default().push(s);
    }
    for (i, e) in chart.edges.iter().enumerate() {
        if e.kind == LineKind::Invisible {
            continue;
        }
        let Some(mut segs) = by_edge.remove(&i) else {
            continue;
        };
        let chain = &ctx.info[i].chain;
        segs.sort_by_key(|s| chain.iter().position(|&g| g == s.graph).unwrap_or(0));
        let mut points: Vec<Point> = Vec::new();
        for s in segs {
            for p in s.points {
                if points
                    .last()
                    .is_none_or(|q| (q.x - p.x).abs() > 1e-6 || (q.y - p.y).abs() > 1e-6)
                {
                    points.push(p);
                }
            }
        }
        let points = simplify(points);
        if points.len() < 2 {
            continue;
        }
        geom.prims.push(Prim::Path {
            points,
            stroke: edge_stroke(e.kind, &e.style),
            start: e.start,
            end: e.end,
            role: Role::Edge(i),
        });
    }
    geom.prims.append(&mut root.nodes);
    geom.prims.append(&mut root.texts);
    Ok(geom)
}

fn edge_stroke(kind: LineKind, style: &StyleProps) -> Stroke {
    let kind = match (kind, style.dash) {
        (LineKind::Solid, Some(Dash::Dashed)) => LineKind::Dotted,
        (k, _) => k,
    };
    let kind = match (kind, style.stroke_width) {
        (LineKind::Solid, Some(w)) if w >= 3.0 => LineKind::Thick,
        (k, _) => k,
    };
    Stroke {
        kind,
        color: style.stroke,
        width: style.stroke_width,
    }
}

fn paint(style: &StyleProps) -> Paint {
    Paint {
        fill: style.fill,
        no_fill: style.fill_none,
        stroke: style.stroke,
        stroke_width: style.stroke_width,
        dashed: style.dash == Some(Dash::Dashed),
        text: style.color,
    }
}

/// 去掉共线的中间点与重复点。
fn simplify(points: Vec<Point>) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(points.len());
    for p in points {
        if let Some(q) = out.last()
            && (q.x - p.x).abs() < 1e-6
            && (q.y - p.y).abs() < 1e-6
        {
            continue;
        }
        if out.len() >= 2 {
            let a = out[out.len() - 2];
            let b = out[out.len() - 1];
            let col_x = (a.x - b.x).abs() < 1e-6 && (b.x - p.x).abs() < 1e-6;
            let col_y = (a.y - b.y).abs() < 1e-6 && (b.y - p.y).abs() < 1e-6;
            if col_x || col_y {
                out.pop();
            }
        }
        out.push(p);
    }
    out
}

/// 左右两侧是尖角的形状（字符格里连接点只能接在中间一行）。
fn pointy(shape: NodeShape) -> bool {
    matches!(
        shape,
        NodeShape::Diamond
            | NodeShape::Hexagon
            | NodeShape::Circle
            | NodeShape::DoubleCircle
            | NodeShape::Stadium
            | NodeShape::Asymmetric
            | NodeShape::LeanRight
            | NodeShape::LeanLeft
            | NodeShape::Trapezoid
            | NodeShape::TrapezoidTop
            | NodeShape::Triangle
            | NodeShape::FlippedTriangle
    )
}

/// 层坐标 ↔ 屏幕坐标。`r_total` 是 rank 方向总长（BT / RL 翻转用）。
fn to_screen(dir: Direction, r_total: f64, c: f64, r: f64) -> Point {
    match dir {
        Direction::TB => Point::new(c, r),
        Direction::BT => Point::new(c, r_total - r),
        Direction::LR => Point::new(r, c),
        Direction::RL => Point::new(r_total - r, c),
    }
}

fn rect_to_screen(dir: Direction, r_total: f64, c0: f64, r0: f64, cw: f64, rh: f64) -> Rect {
    match dir {
        Direction::TB => Rect::new(c0, r0, cw, rh),
        Direction::BT => Rect::new(c0, r_total - r0 - rh, cw, rh),
        Direction::LR => Rect::new(r0, c0, rh, cw),
        Direction::RL => Rect::new(r_total - r0 - rh, c0, rh, cw),
    }
}

/// 屏幕尺寸 → (cross, rank)。
fn frame_size(dir: Direction, w: f64, h: f64) -> (f64, f64) {
    if dir.horizontal() { (h, w) } else { (w, h) }
}

impl Ctx<'_> {
    fn spacing(&self, dir: Direction) -> DirSpacing {
        let s = self.m.spacing();
        if dir.horizontal() {
            DirSpacing {
                node_sep: s.node_sep_lr,
                dummy_sep: s.dummy_sep_lr,
                rank_gap: s.rank_gap_lr,
                track_sep: s.track_sep_lr,
                arrow: s.arrow_lr,
            }
        } else {
            DirSpacing {
                node_sep: s.node_sep_tb,
                dummy_sep: s.dummy_sep_tb,
                rank_gap: s.rank_gap_tb,
                track_sep: s.track_sep_tb,
                arrow: s.arrow_tb,
            }
        }
    }

    /// 端点从内到外经过的图。
    fn path(&self, e: EndRef) -> Vec<GraphId> {
        let mut g = match e {
            EndRef::Node(n) => self.node_graph[n],
            EndRef::Cluster(c) => self.cluster_graph[c],
        };
        let mut out = vec![g];
        while g != 0 && out.len() <= self.chart.clusters.len() + 1 {
            g = self.cluster_graph[g - 1];
            out.push(g);
        }
        out
    }

    fn classify(&self, i: usize) -> EdgeInfo {
        let e = &self.chart.edges[i];
        let skip = EdgeInfo {
            chain: Vec::new(),
            lca: 0,
            skip: true,
            self_loop: false,
        };
        if e.from == e.to {
            return match e.from {
                EndRef::Node(n) => EdgeInfo {
                    chain: vec![self.node_graph[n]],
                    lca: self.node_graph[n],
                    skip: false,
                    self_loop: true,
                },
                EndRef::Cluster(_) => skip,
            };
        }
        let pa = self.path(e.from);
        let pb = self.path(e.to);
        // 端点是子图时，另一端不能在它里面。
        for (end, other) in [(e.from, &pb), (e.to, &pa)] {
            if let EndRef::Cluster(c) = end
                && other.contains(&(c + 1))
            {
                return skip;
            }
        }
        let Some(lca) = pa.iter().copied().find(|g| pb.contains(g)) else {
            return skip;
        };
        let ia = pa.iter().position(|&g| g == lca).expect("在里面");
        let ib = pb.iter().position(|&g| g == lca).expect("在里面");
        let mut chain: Vec<GraphId> = pa[..ia].to_vec();
        chain.push(lca);
        chain.extend(pb[..ib].iter().rev());
        EdgeInfo {
            chain,
            lca,
            skip: false,
            self_loop: false,
        }
    }

    /// 端点在图 g 里的代表元素（g 的直接子元素）。
    fn rep(&self, g: GraphId, e: EndRef) -> Option<Elem> {
        let mut cur = match e {
            EndRef::Node(n) => {
                if self.node_graph[n] == g {
                    return Some(Elem::Node(n));
                }
                self.node_graph[n]
            }
            EndRef::Cluster(c) => {
                if self.cluster_graph[c] == g {
                    return Some(Elem::Cluster(c));
                }
                self.cluster_graph[c]
            }
        };
        let mut guard = 0;
        while cur != 0 && guard <= self.chart.clusters.len() {
            let parent = self.cluster_graph[cur - 1];
            if parent == g {
                return Some(Elem::Cluster(cur - 1));
            }
            cur = parent;
            guard += 1;
        }
        None
    }

    fn cluster_box_frame(&self) -> (f64, f64, f64) {
        let s = self.m.spacing();
        (s.cluster_pad, s.cluster_pad_top, s.cluster_pad)
    }

    /// 布局图 g。
    fn lay(&mut self, g: GraphId, dir: Direction, ports: &[PortReq]) -> Result<Block, Error> {
        let ds = self.spacing(dir);
        let grid = self.grid;
        let m = self.m;
        let line_w = if grid { 1.0 } else { 0.0 };
        // ---- 元素与边 ----
        let mut elems: Vec<Elem> = self.children[g].clone();
        for (k, _) in ports.iter().enumerate() {
            elems.push(Elem::Port(k));
        }
        let index: HashMap<Elem, usize> = elems.iter().enumerate().map(|(i, &e)| (e, i)).collect();
        // (输入边, 原边 id, 原边方向是否与 LEdge 相反)
        let mut ledges: Vec<LEdge> = Vec::new();
        // (原边 id, 原边方向是否与 LEdge 相反, LEdge 起点 / 终点对应的原端点)
        let mut owners: Vec<(usize, bool)> = Vec::new();
        let mut owner_ends: Vec<(Option<EndRef>, Option<EndRef>)> = Vec::new();
        let mut loops: Vec<(usize, usize)> = Vec::new(); // (元素, 边)
        for (i, info) in self.info.iter().enumerate() {
            if info.skip || info.lca != g {
                continue;
            }
            let e = &self.chart.edges[i];
            if info.self_loop {
                if let EndRef::Node(n) = e.from {
                    loops.push((index[&Elem::Node(n)], i));
                }
                continue;
            }
            let (Some(a), Some(b)) = (self.rep(g, e.from), self.rep(g, e.to)) else {
                continue;
            };
            let (a, b) = (index[&a], index[&b]);
            if a == b {
                continue;
            }
            ledges.push(LEdge {
                from: a,
                to: b,
                minlen: 2 * e.length.max(1),
                label: self.edge_labels[i]
                    .as_ref()
                    .map(|(_, s)| odd_cross(grid, frame_size(dir, s.w, s.h))),
            });
            owners.push((i, false));
            owner_ends.push((Some(e.from), Some(e.to)));
        }
        for (k, p) in ports.iter().enumerate() {
            let e = &self.chart.edges[p.edge];
            // 内侧端点：本图在起点一侧时是起点。
            let info = &self.info[p.edge];
            let pos = info.chain.iter().position(|&x| x == g).unwrap_or(0);
            let lca_pos = info.chain.iter().position(|&x| x == info.lca).unwrap_or(0);
            let source_side = pos < lca_pos;
            let inner = if source_side { e.from } else { e.to };
            let Some(r) = self.rep(g, inner) else {
                continue;
            };
            let (pi, ri) = (index[&Elem::Port(k)], index[&r]);
            if p.inbound {
                ledges.push(LEdge {
                    from: pi,
                    to: ri,
                    minlen: 1,
                    label: None,
                });
                owner_ends.push((None, Some(inner)));
            } else {
                ledges.push(LEdge {
                    from: ri,
                    to: pi,
                    minlen: 1,
                    label: None,
                });
                owner_ends.push((Some(inner), None));
            }
            // LEdge 方向（层序）与原边方向是否相反。
            owners.push((
                p.edge,
                (source_side && p.inbound) || (!source_side && !p.inbound),
            ));
        }
        let kinds: Vec<LNode> = elems
            .iter()
            .map(|e| LNode {
                cross: 0.0,
                rank: 0.0,
                kind: match e {
                    Elem::Port(k) if ports[*k].inbound => Kind::InPort,
                    Elem::Port(_) => Kind::OutPort,
                    _ => Kind::Real,
                },
            })
            .collect();
        let ranking = layered::rank(&kinds, &ledges);
        // ---- 子图递归 ----
        let mut child_blocks: HashMap<usize, (Block, Direction)> = HashMap::new();
        for (ei, &el) in elems.iter().enumerate() {
            let Elem::Cluster(c) = el else { continue };
            let mut reqs = Vec::new();
            for (li, le) in ledges.iter().enumerate() {
                let (edge, _) = owners[li];
                if le.from != ei && le.to != ei {
                    continue;
                }
                // 端点就是这个子图本身：接在边框上，不进子图。
                let end = if le.from == ei {
                    owner_ends[li].0
                } else {
                    owner_ends[li].1
                };
                if end == Some(EndRef::Cluster(c)) {
                    continue;
                }
                let tail = if ranking.reversed[li] { le.to } else { le.from };
                reqs.push(PortReq {
                    edge,
                    inbound: tail != ei,
                });
            }
            // 与 mermaid 一致：子图与外面没有任何边相连时单独布局，方向用自己的 `direction`，
            // 没写时与父图交替（父图 TB → LR，其余 → TB）；有边进出时沿用父图方向。
            let connected = ledges.iter().any(|le| le.from == ei || le.to == ei);
            let cdir = if connected {
                dir
            } else {
                self.chart.clusters[c]
                    .direction
                    .unwrap_or(if dir == Direction::TB {
                        Direction::LR
                    } else {
                        Direction::TB
                    })
            };
            let block = self.lay(c + 1, cdir, &reqs)?;
            child_blocks.insert(ei, (block, cdir));
        }
        // ---- 尺寸 ----
        let mut loop_extra = vec![0.0; elems.len()];
        for &(el, i) in &loops {
            let lw = self.edge_labels[i]
                .as_ref()
                .map(|(_, s)| frame_size(dir, s.w, s.h).0)
                .unwrap_or(0.0);
            loop_extra[el] += m.spacing().self_loop + lw;
        }
        // 字符格、左右方向：一侧连了多条边的节点加高，让连接点能分开。
        let mut side_deg = vec![[0usize; 2]; elems.len()];
        for (li, le) in ledges.iter().enumerate() {
            let (t, h) = if ranking.reversed[li] {
                (le.to, le.from)
            } else {
                (le.from, le.to)
            };
            side_deg[t][1] += 1;
            side_deg[h][0] += 1;
        }
        let lnodes: Vec<LNode> = elems
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let (c, r) = match e {
                    Elem::Node(n) => {
                        let s = self.boxes[*n].size;
                        let (mut c, r) = frame_size(dir, s.w, s.h);
                        // 字符格：cross 尺寸取奇数，中心落在格子中央，竖线不用错位。
                        if grid && dir.horizontal() && !pointy(self.chart.nodes[*n].shape) {
                            let deg = side_deg[i][0].max(side_deg[i][1]) as f64;
                            c = c.max(2.0 * deg + 1.0);
                        }
                        if grid && (c as i64) % 2 == 0 {
                            c += 1.0;
                        }
                        (c, r)
                    }
                    Elem::Cluster(_) => {
                        let (b, _) = &child_blocks[&i];
                        frame_size(dir, b.w, b.h)
                    }
                    Elem::Port(_) => (line_w, 0.0),
                };
                LNode {
                    cross: c + loop_extra[i],
                    rank: r,
                    kind: kinds[i].kind,
                }
            })
            .collect();
        let params = Params {
            node_sep: ds.node_sep,
            dummy_sep: ds.dummy_sep,
            grid,
            order_iters: if elems.len() > 400 { 8 } else { 24 },
        };
        let budget = self.budget;
        let Some(lay) = layered::build(lnodes, &ledges, ranking, &params, budget) else {
            return Err(Error::at(0, 0, "diagram is too large to lay out")
                .hint("split it into smaller diagrams, or shorten long edges"));
        };
        self.budget = self.budget.saturating_sub(lay.nodes.len());
        let n_all = lay.nodes.len();
        let nl = lay.layers.len();
        // 节点框在 cross 方向的左边界（自环占的空间在右侧）。
        let left_of = |v: usize| lay.pos[v] - lay.nodes[v].cross / 2.0;
        let body_cross =
            |v: usize| lay.nodes[v].cross - if v < elems.len() { loop_extra[v] } else { 0.0 };
        // ---- 端口位置（cross 坐标）----
        // 每条链的每一对相邻节点：(上端 cross, 下端 cross)。
        let mut pin_top: Vec<Vec<f64>> = Vec::with_capacity(lay.chains.len());
        let mut pin_bot: Vec<Vec<f64>> = Vec::with_capacity(lay.chains.len());
        for ch in &lay.chains {
            pin_top.push(vec![0.0; ch.nodes.len().saturating_sub(1)]);
            pin_bot.push(vec![0.0; ch.nodes.len().saturating_sub(1)]);
        }
        // 节点的每一侧：(链, 段下标, 是上端, 对端节点)。
        let mut sides: Vec<[Vec<(usize, usize, f64)>; 2]> = vec![[Vec::new(), Vec::new()]; n_all];
        for (ci, ch) in lay.chains.iter().enumerate() {
            for (k, w) in ch.nodes.windows(2).enumerate() {
                // w[0] 的下侧（1），w[1] 的上侧（0）。
                sides[w[0]][1].push((ci, k, lay.pos[w[1]]));
                sides[w[1]][0].push((ci, k, lay.pos[w[0]]));
            }
        }
        for v in 0..n_all {
            for (side, list) in sides[v].iter_mut().enumerate() {
                if list.is_empty() {
                    continue;
                }
                list.sort_by(|a, b| a.2.total_cmp(&b.2));
                let xs: Vec<f64> = if v < elems.len() {
                    match elems[v] {
                        // 字符格左右方向：尖角形状的左右两侧只有中间一行是尖，连接点都汇到那里。
                        Elem::Node(n)
                            if grid && dir.horizontal() && pointy(self.chart.nodes[n].shape) =>
                        {
                            vec![self.m.snap_mid(left_of(v) + body_cross(v) / 2.0); list.len()]
                        }
                        Elem::Node(n) => self.spread(
                            left_of(v),
                            body_cross(v),
                            list.len(),
                            Some(self.chart.nodes[n].shape),
                        ),
                        Elem::Cluster(_) => {
                            // 进出子图内部的边用子图的端口；接在子图本身的边均匀分布。
                            let (b, _) = &child_blocks[&v];
                            let fixed: HashMap<usize, f64> = b
                                .ports
                                .iter()
                                .map(|(e, p)| (*e, if dir.horizontal() { p.y } else { p.x }))
                                .collect();
                            let spread = self.spread(left_of(v), body_cross(v), list.len(), None);
                            list.iter()
                                .enumerate()
                                .map(|(j, &(ci, _, _))| {
                                    let edge = self.chain_edge(ci, &owners);
                                    fixed
                                        .get(&edge)
                                        .map(|off| left_of(v) + off)
                                        .unwrap_or(spread[j])
                                })
                                .collect()
                        }
                        Elem::Port(_) => vec![lay.pos[v]; list.len()],
                    }
                } else {
                    vec![lay.pos[v]; list.len()]
                };
                for (j, &(ci, k, _)) in list.iter().enumerate() {
                    if side == 1 {
                        pin_top[ci][k] = xs[j];
                    } else {
                        pin_bot[ci][k] = xs[j];
                    }
                }
            }
        }
        // ---- 拉直长边：虚拟节点链能对齐到起点或终点的连接点就对齐 ----
        let new_pos = straighten(&lay, &mut pin_top, &mut pin_bot, ds.dummy_sep);
        let lay = layered::Layered {
            pos: new_pos,
            ..lay
        };
        let left_of = |v: usize| lay.pos[v] - lay.nodes[v].cross / 2.0;
        let body_cross =
            |v: usize| lay.nodes[v].cross - if v < elems.len() { loop_extra[v] } else { 0.0 };
        // ---- 通道（层 i 与 i+1 之间，外加最后一层之后给自环用）----
        let mut layer_h = vec![0.0f64; nl];
        for v in 0..n_all {
            let r = lay.rank[v];
            layer_h[r] = layer_h[r].max(lay.nodes[v].rank);
        }
        let mut channels: Vec<Channel> = (0..nl).map(|_| Channel::default()).collect();
        for (ci, ch) in lay.chains.iter().enumerate() {
            for (k, w) in ch.nodes.windows(2).enumerate() {
                let r = lay.rank[w[0]];
                let solid = |v: usize| {
                    (v < elems.len() && matches!(elems[v], Elem::Node(_) | Elem::Cluster(_)))
                        || lay.nodes[v].kind == Kind::Label
                };
                let into_real =
                    w[1] < elems.len() && matches!(elems[w[1]], Elem::Node(_) | Elem::Cluster(_));
                channels[r].add(
                    w[0],
                    pin_top[ci][k],
                    w[1],
                    pin_bot[ci][k],
                    (ci, k),
                    into_real,
                );
                if solid(w[0]) || solid(w[1]) {
                    channels[r].touches = true;
                }
            }
        }
        // 自环：在节点所在层下方的通道里占一条轨道。
        let mut loop_geom: Vec<(usize, usize, f64, f64, f64)> = Vec::new(); // (元素, 边, 出发 cross, 环外侧 cross, 回来 cross)
        let mut loop_count = vec![0usize; elems.len()];
        for &(el, i) in &loops {
            let k = loop_count[el];
            loop_count[el] += 1;
            let right = left_of(el) + body_cross(el);
            let outer = m.snap_mid(right + m.spacing().self_loop * 0.6 + k as f64 * ds.track_sep);
            let back = m.snap_mid(
                right - if grid { 1.5 } else { body_cross(el) / 4.0 } - k as f64 * ds.track_sep,
            );
            let r = lay.rank[el];
            channels[r].add_loop(el, back, outer, (usize::MAX - i, 0));
            loop_geom.push((el, i, right, outer, back));
        }
        let mut gaps = vec![0.0f64; nl];
        for (r, ch) in channels.iter_mut().enumerate() {
            let exists_next = r + 1 < nl;
            if !exists_next && ch.nets.is_empty() {
                continue;
            }
            ch.assign();
            let t = ch.tracks as f64;
            let lead = if grid { 0.5 } else { ds.track_sep };
            let mut need = if ch.tracks > 0 {
                lead + (t - 1.0) * ds.track_sep + if grid { 0.5 } else { ds.track_sep }
            } else {
                0.0
            };
            if ch.arrows {
                need += ds.arrow;
            }
            if ch.touches {
                // 贴着节点或标签的通道至少留一条线的长度。
                need = need.max(ds.track_sep);
            }
            if grid {
                need = need.ceil();
            }
            gaps[r] = need;
        }
        // 相邻两个"真实节点层"之间至少 rank_gap。
        let is_real_layer = |r: usize| {
            lay.layers[r]
                .iter()
                .any(|&v| v < elems.len() && !matches!(elems[v], Elem::Port(_)))
        };
        let mut last_real: Option<usize> = None;
        for r in 0..nl {
            if is_real_layer(r) {
                if let Some(lr) = last_real {
                    let mut dist = 0.0;
                    for q in lr..r {
                        dist += gaps[q];
                        if q > lr {
                            dist += layer_h[q];
                        }
                    }
                    if dist < ds.rank_gap {
                        gaps[r - 1] += m.snap(ds.rank_gap - dist);
                    }
                }
                last_real = Some(r);
            }
        }
        // ---- rank 坐标 ----
        let mut top = vec![0.0f64; nl];
        let mut y = 0.0;
        for r in 0..nl {
            top[r] = y;
            y += layer_h[r] + gaps[r];
        }
        let r_total = y;
        let node_top =
            |v: usize| top[lay.rank[v]] + m.snap((layer_h[lay.rank[v]] - lay.nodes[v].rank) / 2.0);
        let node_bot = |v: usize| node_top(v) + lay.nodes[v].rank;
        // 竖直穿过的节点（虚拟、标签、端口）上下端取整层。
        let exit_r = |v: usize| {
            if v < elems.len() && !matches!(elems[v], Elem::Port(_)) {
                node_bot(v)
            } else {
                top[lay.rank[v]] + layer_h[lay.rank[v]]
            }
        };
        let entry_r = |v: usize| {
            if v < elems.len() && !matches!(elems[v], Elem::Port(_)) {
                node_top(v)
            } else {
                top[lay.rank[v]]
            }
        };
        let track_r = |r: usize, t: usize| {
            let base = top[r] + layer_h[r];
            if grid {
                base + 0.5 + t as f64
            } else {
                base + ds.track_sep * (t as f64 + 1.0)
            }
        };
        // ---- 生成图元（层坐标 → 屏幕坐标）----
        let mut block = Block::default();
        let sc = |c: f64, r: f64| to_screen(dir, r_total, c, r);
        for (v, &el) in elems.iter().enumerate() {
            let (fc, fr) = (body_cross(v), lay.nodes[v].rank);
            let rect = rect_to_screen(dir, r_total, left_of(v), node_top(v), fc, fr);
            match el {
                Elem::Node(n) => {
                    let node = &self.chart.nodes[n];
                    let bx = &self.boxes[n];
                    let p = paint(&node.style);
                    block.nodes.push(Prim::Shape {
                        rect,
                        kind: ShapeKind::Node(node.shape),
                        paint: p,
                        role: Role::Node(n),
                    });
                    if !self.labels[n].is_empty() && bx.text.w > 0.0 {
                        let font = Font {
                            bold: node.style.bold.unwrap_or(false),
                            ..Font::default()
                        };
                        block.texts.push(Prim::Text {
                            rect: Rect::new(
                                rect.x + bx.text_dx,
                                rect.y + bx.text_dy,
                                bx.text.w + (rect.w - bx.size.w).max(0.0),
                                bx.text.h + (rect.h - bx.size.h).max(0.0),
                            ),
                            label: self.labels[n].clone(),
                            align: Align::Center,
                            font,
                            color: node.style.color,
                            background: false,
                            role: Role::Node(n),
                        });
                    }
                }
                Elem::Cluster(_) => {
                    let (mut b, _) = child_blocks.remove(&v).expect("算过");
                    b.translate(rect.x, rect.y);
                    block.bg.append(&mut b.bg);
                    block.nodes.append(&mut b.nodes);
                    block.texts.append(&mut b.texts);
                    block.segs.append(&mut b.segs);
                }
                Elem::Port(_) => {}
            }
        }
        // 边标签。
        for (li, ch) in lay.chains.iter().enumerate() {
            let Some(lv) = ch.label else { continue };
            let (edge, _) = owners[li];
            let Some((label, _)) = &self.edge_labels[edge] else {
                continue;
            };
            let rect = rect_to_screen(
                dir,
                r_total,
                left_of(lv),
                node_top(lv),
                lay.nodes[lv].cross,
                lay.nodes[lv].rank,
            );
            let style = &self.chart.edges[edge].style;
            block.texts.push(Prim::Text {
                rect,
                label: label.clone(),
                align: Align::Center,
                font: Font::default(),
                color: style.color,
                background: true,
                role: Role::EdgeLabel(edge),
            });
        }
        // 边段。
        for (ci, ch) in lay.chains.iter().enumerate() {
            if ch.nodes.len() < 2 {
                continue;
            }
            let (edge, flip) = owners[ci];
            let mut pts: Vec<Point> = Vec::new();
            for (k, w) in ch.nodes.windows(2).enumerate() {
                let (a, b) = (w[0], w[1]);
                let (xa, xb) = (pin_top[ci][k], pin_bot[ci][k]);
                let r = lay.rank[a];
                pts.push(sc(xa, exit_r(a)));
                if (xa - xb).abs() > 1e-6 {
                    let t = channels[r].track_of((ci, k));
                    let tr = track_r(r, t);
                    pts.push(sc(xa, tr));
                    pts.push(sc(xb, tr));
                }
                pts.push(sc(xb, entry_r(b)));
            }
            // 原边方向与层序相反时倒过来。
            let reversed = ch.reversed ^ flip;
            if reversed {
                pts.reverse();
            }
            block.segs.push(Seg {
                edge,
                graph: g,
                points: pts,
            });
        }
        // 自环。
        for &(el, i, right, outer, back) in &loop_geom {
            let r = lay.rank[el];
            let t = channels[r].track_of((usize::MAX - i, 0));
            let tr = track_r(r, t);
            let cy = m.snap_mid(node_top(el) + lay.nodes[el].rank / 2.0);
            let pts = vec![
                sc(right, cy),
                sc(outer, cy),
                sc(outer, tr),
                sc(back, tr),
                sc(back, node_bot(el)),
            ];
            block.segs.push(Seg {
                edge: i,
                graph: g,
                points: pts,
            });
            if let Some((label, size)) = &self.edge_labels[i] {
                let (lc, lr) = frame_size(dir, size.w, size.h);
                let rect = rect_to_screen(
                    dir,
                    r_total,
                    outer + if grid { 0.5 } else { 2.0 },
                    cy - lr / 2.0,
                    lc,
                    lr,
                );
                block.texts.push(Prim::Text {
                    rect: Rect::new(m.snap(rect.x), m.snap(rect.y), rect.w, rect.h),
                    label: label.clone(),
                    align: Align::Left,
                    font: Font::default(),
                    color: self.chart.edges[i].style.color,
                    background: true,
                    role: Role::EdgeLabel(i),
                });
            }
        }
        // 本图端口（屏幕坐标，稍后贴到边框上）。
        let mut port_pts: Vec<(usize, Point, bool)> = Vec::new();
        for (v, el) in elems.iter().enumerate() {
            if let Elem::Port(k) = el {
                let p = sc(lay.pos[v], top[lay.rank[v]]);
                port_pts.push((ports[*k].edge, p, ports[*k].inbound));
            }
        }
        // ---- 外框 ----
        let bbox = content_bbox(&block, &port_pts, grid);
        let (pad, pad_top, pad_bottom) = self.cluster_box_frame();
        if g == 0 {
            let (x0, y0) = (bbox.x, bbox.y);
            block.translate(-x0, -y0);
            block.w = bbox.w;
            block.h = bbox.h;
            return Ok(block);
        }
        let c = g - 1;
        let cluster = &self.chart.clusters[c];
        let font = Font::default();
        let title = match self.max_wrap() {
            Some(w) => cluster.title.wrapped(w, &|s| m.text_width(s, font)),
            None => cluster.title.clone(),
        };
        let ts = m.label_size(&title, font);
        let on_border = m.spacing().cluster_title_on_border;
        let content_empty = bbox.w <= 0.0 && bbox.h <= 0.0;
        let bbox = if content_empty {
            Rect::new(0.0, 0.0, 0.0, 0.0)
        } else {
            bbox
        };
        let mut x0 = bbox.x - pad;
        let mut y0 = bbox.y - pad_top;
        let mut x1 = bbox.right() + pad;
        let mut y1 = bbox.bottom() + pad_bottom;
        if on_border {
            // 标题写在上边框上：框至少能放下 ` 标题 ` 加两个角。
            let need = (ts.w + 4.0).ceil();
            if x1 - x0 < need {
                let extra = need - (x1 - x0);
                x0 -= (extra / 2.0).floor();
                x1 = x0 + need;
            }
            if content_empty {
                y1 = y0 + pad_top + pad_bottom + 1.0;
            }
        } else {
            let need = ts.w + 2.0 * pad;
            if x1 - x0 < need {
                let extra = need - (x1 - x0);
                x0 -= extra / 2.0;
                x1 += extra / 2.0;
            }
            if content_empty {
                y1 = y0 + ts.h + pad_top + pad_bottom;
            }
        }
        if grid {
            x0 = x0.floor();
            y0 = y0.floor();
            x1 = x1.ceil();
            y1 = y1.ceil();
        }
        let frame = Rect::new(x0, y0, x1 - x0, y1 - y0);
        // 端口贴到边框上。
        for (edge, p, inbound) in &port_pts {
            let border = match (dir, inbound) {
                (Direction::TB, true) | (Direction::BT, false) => Point::new(p.x, frame.y),
                (Direction::TB, false) | (Direction::BT, true) => Point::new(p.x, frame.bottom()),
                (Direction::LR, true) | (Direction::RL, false) => Point::new(frame.x, p.y),
                (Direction::LR, false) | (Direction::RL, true) => Point::new(frame.right(), p.y),
            };
            for s in block
                .segs
                .iter_mut()
                .filter(|s| s.edge == *edge && s.graph == g)
            {
                for q in [0, s.points.len() - 1] {
                    let pt = s.points[q];
                    if (pt.x - p.x).abs() < 1e-6 && (pt.y - p.y).abs() < 1e-6 {
                        s.points[q] = border;
                    }
                }
            }
            block.ports.push((*edge, border));
        }
        block.bg.insert(
            0,
            Prim::Shape {
                rect: frame,
                kind: ShapeKind::Cluster,
                paint: paint(&cluster.style),
                role: Role::Cluster(c),
            },
        );
        if !title.is_empty() {
            let rect = if on_border {
                let w = ts.w + 2.0;
                Rect::new(m.snap(frame.x + (frame.w - w) / 2.0), frame.y, w, 1.0)
            } else {
                Rect::new(frame.x, frame.y + (pad_top - ts.h) / 2.0, frame.w, ts.h)
            };
            block.texts.push(Prim::Text {
                rect,
                label: title,
                align: Align::Center,
                font,
                color: cluster.style.color,
                background: on_border,
                role: Role::Cluster(c),
            });
        }
        block.translate(-frame.x, -frame.y);
        block.w = frame.w;
        block.h = frame.h;
        Ok(block)
    }

    fn max_wrap(&self) -> Option<f64> {
        self.wrap
    }

    /// 链对应的原边。
    fn chain_edge(&self, ci: usize, owners: &[(usize, bool)]) -> usize {
        owners[ci].0
    }

    /// 一侧 n 个连接点的位置（cross 坐标）。
    fn spread(&self, left: f64, width: f64, n: usize, shape: Option<NodeShape>) -> Vec<f64> {
        let m = self.m;
        let center = m.snap_mid(left + width / 2.0);
        if n == 1 {
            return vec![center];
        }
        let pointy = matches!(
            shape,
            Some(
                NodeShape::Diamond
                    | NodeShape::Circle
                    | NodeShape::DoubleCircle
                    | NodeShape::SmallCircle
                    | NodeShape::FilledCircle
                    | NodeShape::FramedCircle
                    | NodeShape::CrossCircle
            )
        );
        let inset = if self.grid { 1.5 } else { width * 0.1 };
        let (lo, hi) = if pointy {
            (left + width / 3.0, left + width * 2.0 / 3.0)
        } else {
            (left + inset, left + width - inset)
        };
        let range = (hi - lo).max(0.0);
        let sep = m.spacing().port_sep;
        let step = (range / (n - 1) as f64).min(sep);
        let mut out: Vec<f64> = (0..n)
            .map(|i| {
                let x = center + (i as f64 - (n - 1) as f64 / 2.0) * step;
                m.snap_mid(x.clamp(lo.min(center), hi.max(center)))
            })
            .collect();
        // 取整后重复的位置自然合并成同一个端口。
        out.iter_mut().for_each(|x| *x = m.snap_mid(*x));
        out
    }
}

/// 长边的虚拟节点（含标签节点）整条链对齐到起点出口或终点入口的 cross 坐标——只要不挤到同层
/// 邻居。返回新的 cross 坐标，并同步改链上的连接点。
fn straighten(
    lay: &layered::Layered,
    pin_top: &mut [Vec<f64>],
    pin_bot: &mut [Vec<f64>],
    gap: f64,
) -> Vec<f64> {
    let mut pos = lay.pos.clone();
    let mut slot = vec![0usize; pos.len()];
    for l in &lay.layers {
        for (i, &v) in l.iter().enumerate() {
            slot[v] = i;
        }
    }
    let movable = |v: usize| matches!(lay.nodes[v].kind, Kind::Dummy | Kind::Label);
    for (ci, ch) in lay.chains.iter().enumerate() {
        let k = ch.nodes.len();
        if k < 3 || !ch.nodes[1..k - 1].iter().all(|&v| movable(v)) {
            continue;
        }
        let candidates = [pin_top[ci][0], pin_bot[ci][k - 2]];
        for x in candidates {
            let fits = ch.nodes[1..k - 1].iter().all(|&v| {
                let layer = &lay.layers[lay.rank[v]];
                let i = slot[v];
                let half = lay.nodes[v].cross / 2.0;
                let left_ok = i == 0 || {
                    let u = layer[i - 1];
                    pos[u] + lay.nodes[u].cross / 2.0 + gap <= x - half + 1e-9
                };
                let right_ok = i + 1 >= layer.len() || {
                    let u = layer[i + 1];
                    pos[u] - lay.nodes[u].cross / 2.0 - gap >= x + half - 1e-9
                };
                left_ok && right_ok
            });
            if fits {
                for (j, &v) in ch.nodes.iter().enumerate().take(k - 1).skip(1) {
                    pos[v] = x;
                    pin_bot[ci][j - 1] = x;
                    pin_top[ci][j] = x;
                }
                break;
            }
        }
    }
    pos
}

/// 内容外接矩形（节点、子图框、标签、边段；端口点也算进去）。
fn content_bbox(b: &Block, ports: &[(usize, Point, bool)], grid: bool) -> Rect {
    // 字符格：折线点画在它所在的格子里，外接矩形按整格算。
    let pt_rect = |p: &Point| {
        if grid {
            Rect::new(p.x.floor(), p.y.floor(), 1.0, 1.0)
        } else {
            Rect::new(p.x, p.y, 0.0, 0.0)
        }
    };
    let mut r: Option<Rect> = None;
    let mut add = |x: Rect| {
        r = Some(match r {
            Some(o) => o.union(&x),
            None => x,
        })
    };
    for p in b.bg.iter().chain(&b.nodes).chain(&b.texts) {
        match p {
            Prim::Shape { rect, .. } | Prim::Text { rect, .. } => add(*rect),
            Prim::Path { .. } => {}
        }
    }
    for s in &b.segs {
        for pt in &s.points {
            // 端点在边框上（整数坐标）时不额外占格子。
            let on_grid_line = grid && (pt.x.fract() == 0.0 || pt.y.fract() == 0.0);
            add(if on_grid_line {
                Rect::new(pt.x, pt.y, 0.0, 0.0)
            } else {
                pt_rect(pt)
            });
        }
    }
    for (_, pt, _) in ports {
        add(Rect::new(pt.x, pt.y, 0.0, 0.0));
    }
    let mut r = r.unwrap_or_default();
    // 线画在格子中心：折线点所在的格子也要包进去。
    if r.w > 0.0 || r.h > 0.0 {
        r.w = r.w.max(0.0);
        r.h = r.h.max(0.0);
    }
    r
}

/// 一条通道里的线网。
#[derive(Debug, Clone, Default)]
struct Net {
    tops: Vec<f64>,
    bots: Vec<f64>,
    lo: f64,
    hi: f64,
    track: Option<usize>,
}

#[derive(Debug, Clone, Default)]
struct Channel {
    nets: Vec<Net>,
    /// (链, 段) → 线网。
    seg_net: HashMap<(usize, usize), usize>,
    /// 引脚（节点, cross 取整键, 是上端）→ 线网。
    pin_net: HashMap<(usize, i64, bool), usize>,
    tracks: usize,
    arrows: bool,
    touches: bool,
}

fn key(x: f64) -> i64 {
    (x * 64.0).round() as i64
}

impl Channel {
    fn union(&mut self, a: usize, b: usize) -> usize {
        if a == b {
            return a;
        }
        let (keep, drop) = (a.min(b), a.max(b));
        let moved = std::mem::take(&mut self.nets[drop]);
        let k = &mut self.nets[keep];
        k.tops.extend(moved.tops);
        k.bots.extend(moved.bots);
        k.lo = k.lo.min(moved.lo);
        k.hi = k.hi.max(moved.hi);
        for v in self.seg_net.values_mut() {
            if *v == drop {
                *v = keep;
            }
        }
        for v in self.pin_net.values_mut() {
            if *v == drop {
                *v = keep;
            }
        }
        keep
    }

    fn add(&mut self, a: usize, xa: f64, b: usize, xb: f64, seg: (usize, usize), into_real: bool) {
        if into_real {
            self.arrows = true;
        }
        let id = self.nets.len();
        self.nets.push(Net {
            tops: vec![xa],
            bots: vec![xb],
            lo: xa.min(xb),
            hi: xa.max(xb),
            track: None,
        });
        let mut net = id;
        if let Some(&other) = self.pin_net.get(&(a, key(xa), true)) {
            net = self.union(net, other);
        }
        if let Some(&other) = self.pin_net.get(&(b, key(xb), false)) {
            net = self.union(net, other);
        }
        self.pin_net.insert((a, key(xa), true), net);
        self.pin_net.insert((b, key(xb), false), net);
        self.seg_net.insert(seg, net);
    }

    /// 自环：两个引脚都在上端。
    fn add_loop(&mut self, a: usize, back: f64, outer: f64, seg: (usize, usize)) {
        let id = self.nets.len();
        self.nets.push(Net {
            tops: vec![back, outer],
            bots: Vec::new(),
            lo: back.min(outer),
            hi: back.max(outer),
            track: None,
        });
        let _ = a;
        self.seg_net.insert(seg, id);
    }

    fn track_of(&self, seg: (usize, usize)) -> usize {
        self.seg_net
            .get(&seg)
            .and_then(|&n| self.nets[n].track)
            .unwrap_or(0)
    }

    /// 带竖向约束的左边算法。
    fn assign(&mut self) {
        let live: Vec<usize> = (0..self.nets.len())
            .filter(|&i| {
                let n = &self.nets[i];
                !(n.tops.is_empty() && n.bots.is_empty()) && n.hi - n.lo > 1e-6
            })
            .collect();
        if live.is_empty() {
            self.tracks = 0;
            return;
        }
        // 竖向约束：A 的上引脚与 B 的下引脚同列 → A 在 B 上面。
        let mut above: HashMap<usize, Vec<usize>> = HashMap::new(); // b → 必须在它上面的 a
        for &a in &live {
            for &b in &live {
                if a == b {
                    continue;
                }
                let na = &self.nets[a];
                let nb = &self.nets[b];
                if na
                    .tops
                    .iter()
                    .any(|t| nb.bots.iter().any(|x| (x - t).abs() < 0.5))
                {
                    above.entry(b).or_default().push(a);
                }
            }
        }
        let mut done: Vec<bool> = vec![false; self.nets.len()];
        let mut remaining: Vec<usize> = live.clone();
        remaining.sort_by(|&a, &b| self.nets[a].lo.total_cmp(&self.nets[b].lo));
        let mut track = 0;
        let mut guard = 0;
        while !remaining.is_empty() && guard < live.len() * 2 + 4 {
            guard += 1;
            let mut placed: Vec<(f64, f64)> = Vec::new();
            let mut any = false;
            let mut next_remaining = Vec::new();
            for &n in &remaining {
                let ready = above.get(&n).is_none_or(|ps| {
                    ps.iter()
                        .all(|&p| done[p] && self.nets[p].track.is_some_and(|t| t < track))
                });
                let (lo, hi) = (self.nets[n].lo, self.nets[n].hi);
                let free = placed.iter().all(|&(a, b)| hi + 0.6 < a || lo > b + 0.6);
                if ready && free {
                    self.nets[n].track = Some(track);
                    placed.push((lo, hi));
                    any = true;
                } else {
                    next_remaining.push(n);
                }
            }
            if !any {
                // 约束成环：放第一个，忽略它的约束。
                let n = next_remaining.remove(0);
                self.nets[n].track = Some(track);
            }
            for &n in &remaining {
                if self.nets[n].track == Some(track) {
                    done[n] = true;
                }
            }
            remaining = next_remaining
                .into_iter()
                .filter(|&n| self.nets[n].track.is_none())
                .collect();
            track += 1;
        }
        for &n in &remaining {
            self.nets[n].track = Some(track);
            track += 1;
        }
        self.tracks = track;
    }
}

/// 字符格：cross 尺寸取奇数，穿过中心的线落在格子中央。
fn odd_cross(grid: bool, (c, r): (f64, f64)) -> (f64, f64) {
    if grid && (c as i64) % 2 == 0 {
        (c + 1.0, r)
    } else {
        (c, r)
    }
}
