//! flowchart 布局：分层与通道走线用 [`graphlayout::layered`]，边走正交折线。
//!
//! - 子图分两类（与 mermaid 一致）：没有边跨过边框的**原子子图**单独递归布局（自己的或交替的
//!   `direction`），在所在的图里是一个超级节点；有边跨过边框的**复合子图**把成员留在所在的图里
//!   一起分层，框横跨成员所在的层（见 `graphlayout::layered`）。接在复合子图本身的边接到它里面的
//!   锚点成员上，画的时候在框上截断。
//! - 所有图在"层坐标系"（rank 向下、cross 向右）里排，最后按方向变换到屏幕坐标。
//! - 相邻两层之间是一条通道：每条边在通道里先竖直离开上层节点，在分配到的横向轨道上拐弯，
//!   再竖直进入下层节点。轨道分配是带竖向约束的左边算法（channel routing），所以平行的横线
//!   不会叠在一起；通道高度按轨道数决定。

use std::collections::HashMap;

use graphlayout::layered::channel::Channel;
use graphlayout::layered::{self, Group, Kind, LEdge, LNode, Params};

use super::{Direction, EndRef, Flowchart};
use crate::LayoutOptions;
use crate::diag::Error;
use crate::geom::{
    Align, Font, Geometry, Keys, LineKind, Paint, Point, Prim, Rect, Role, ShapeKind, Stroke,
    Symbol,
};
use crate::metrics::{LayoutMetrics, NodeBox, Size};
use crate::style::{Dash, StyleProps};
use crate::text::{Label, Wrap};

/// 图元素。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Elem {
    Node(usize),
    Cluster(usize),
}

/// 图 id：0 是根，`c + 1` 是子图 c。
type GraphId = usize;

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
                    Prim::Path { points, .. } | Prim::Polygon { points, .. } => {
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
    m: &'a dyn LayoutMetrics,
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
    /// 子图是否有边跨过它的边框（端点在里面、另一端在外面）：有就是复合子图，成员留在父图的
    /// 分层图里；没有就是原子子图，单独布局成父图里的一个超级节点（mermaid 的 extractor 同样）。
    open: Vec<bool>,
    /// 布局时还能用的分层节点数。
    budget: usize,
    /// 标签折行宽度。
    wrap: Option<f64>,
}

/// 布局。
pub fn layout(
    chart: &Flowchart,
    m: &dyn LayoutMetrics,
    opts: &LayoutOptions,
) -> Result<Geometry, Error> {
    let grid = m.spacing().grid;
    let font = Font::regular(m.fonts().normal);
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
        open: vec![false; nc],
        budget: opts.limits.max_layout_nodes,
        wrap: opts.max_label_width,
    };
    ctx.info = (0..chart.edges.len()).map(|i| ctx.classify(i)).collect();
    for i in 0..chart.edges.len() {
        if ctx.info[i].skip || ctx.info[i].self_loop {
            continue;
        }
        let e = &chart.edges[i];
        let (pa, pb) = (ctx.path(e.from), ctx.path(e.to));
        for (p, q) in [(&pa, &pb), (&pb, &pa)] {
            for &h in p.iter().filter(|h| **h != 0 && !q.contains(h)) {
                ctx.open[h - 1] = true;
            }
        }
    }
    let mut root = ctx.lay(0, chart.direction)?;
    // 组装。
    let mut geom = Geometry {
        width: root.w,
        height: root.h,
        prims: Vec::new(),
        ..Default::default()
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
    dodge_titles(&mut geom, m);
    animate(&mut geom, chart, grid);
    Ok(geom)
}

/// 把模型里的动画放进几何：元素 id（Role 下标就是模型下标）、边流动（不可见的边不流动；字符格按
/// [`crate::motion::MERMAID_PX_PER_COL`] 换算到格）与过渡配置。
///
/// 示例：`A e1@--> B`、`e1@{ animate: true }`、像素度量 -> `keys.edges = ["e1"]`、
/// `flows = [(0, Flow { dash: [9, 5], speed: 45 })]`。
fn animate(geom: &mut Geometry, chart: &Flowchart, grid: bool) {
    let key = |s: &str| std::sync::Arc::<str>::from(s);
    geom.keys = Keys {
        nodes: chart.nodes.iter().map(|n| key(&n.id)).collect(),
        edges: chart.edges.iter().map(|e| key(&e.id)).collect(),
        clusters: chart.clusters.iter().map(|c| key(&c.id)).collect(),
    };
    geom.flows = chart
        .flows
        .iter()
        .filter(|(i, _)| {
            chart
                .edges
                .get(*i)
                .is_some_and(|e| e.kind != LineKind::Invisible)
        })
        .map(|&(i, f)| {
            let f = if grid {
                crate::motion::flow_cells(f, crate::motion::MERMAID_PX_PER_COL)
            } else {
                f
            };
            (i, f)
        })
        .collect();
    geom.motion = chart.motion.clone();
}

/// 子图标题被边穿过时，沿框的上沿横向挪到最近的空处（居中能放就不动）。
///
/// 为什么需要：边从上方进子图时竖直穿过框顶的标题带（终端里标题直接写在上边框线上），落在
/// 标题的横向范围里就把字切开（语料 flowchart/188 的 "BAPA"、198 的 "B"）。连接点由节点位置
/// 决定，绕开标题要在框内多拐弯；挪标题只改文字位置、不影响布局，所以放在最后。找不到空处
/// （框不够宽）时保持居中。
///
/// 示例：框 x 0..300，标题宽 60 居中在 120..180，一条边竖直经过 x = 150
/// -> 标题挪到 x = 150 + 间隙 的右侧（或左侧对称位置，取离中心近的）。
fn dodge_titles(geom: &mut Geometry, m: &dyn LayoutMetrics) {
    let s = m.spacing();
    let grid = s.grid;
    // 标题与边之间至少留的横向距离；矢量后端还要盖住曲线圆角偏离折线的部分。
    let (gap, inset) = if grid {
        (1.0, 2.0)
    } else {
        (6.0, s.cluster_pad / 2.0)
    };
    let frames: HashMap<usize, Rect> = geom
        .prims
        .iter()
        .filter_map(|p| match p {
            Prim::Shape {
                rect,
                role: Role::Cluster(c),
                ..
            } => Some((*c, *rect)),
            _ => None,
        })
        .collect();
    let paths: Vec<Vec<Point>> = geom
        .prims
        .iter()
        .filter_map(|p| match p {
            Prim::Path {
                points,
                role: Role::Edge(_),
                ..
            } => Some(points.clone()),
            _ => None,
        })
        .collect();
    for p in &mut geom.prims {
        let Prim::Text {
            rect,
            label,
            font,
            role: Role::Cluster(c),
            ..
        } = p
        else {
            continue;
        };
        let Some(frame) = frames.get(c) else { continue };
        // 文字实际占的宽度：字符格的标题框本来就是文字宽；矢量后端的文字区域是整个框宽、居中。
        let tw = if s.cluster_title_on_border {
            rect.w
        } else {
            m.label_size(label, *font).w.min(rect.w)
        };
        // 字符格只看标题所在的那一行（边框线）；上下一行的横线不碰字。
        let (y0, y1) = if grid {
            (rect.y, rect.y)
        } else {
            (rect.y - gap, rect.bottom() + gap)
        };
        // 每条边在标题那几行里占的横向区间（放宽 gap）。
        let mut blocked: Vec<(f64, f64)> = Vec::new();
        for pts in &paths {
            for w in pts.windows(2) {
                let (a, b) = (w[0], w[1]);
                let (lo, hi) = (a.y.min(b.y), a.y.max(b.y));
                if hi < y0 || lo > y1 {
                    continue;
                }
                let x_at = |y: f64| {
                    if (b.y - a.y).abs() < 1e-9 {
                        a.x
                    } else {
                        a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y)
                    }
                };
                let (xa, xb) = if (b.y - a.y).abs() < 1e-9 {
                    (a.x, b.x)
                } else {
                    (x_at(lo.max(y0)), x_at(hi.min(y1)))
                };
                blocked.push((xa.min(xb) - gap, xa.max(xb) + gap));
            }
        }
        let free = |x: f64| {
            blocked
                .iter()
                .all(|&(a, b)| x + tw <= a + 1e-9 || x >= b - 1e-9)
        };
        let center = rect.x + (rect.w - tw) / 2.0;
        if free(center) {
            continue;
        }
        let (lo, hi) = (frame.x + inset, frame.right() - inset - tw);
        if hi < lo {
            continue;
        }
        let mut best: Option<f64> = None;
        let candidates = blocked
            .iter()
            .flat_map(|&(a, b)| [b, a - tw])
            .chain([lo, hi]);
        for x in candidates {
            // 字符格：左边界取整后只往外让（左侧候选向下取整、右侧候选向上取整都不会碰到边）。
            let x = if grid {
                if x < center { x.floor() } else { x.ceil() }
            } else {
                x
            };
            if x < lo - 1e-9 || x > hi + 1e-9 || !free(x) {
                continue;
            }
            if best.is_none_or(|b| (x - center).abs() < (b - center).abs()) {
                best = Some(x);
            }
        }
        if let Some(x) = best {
            *rect = Rect::new(x, rect.y, tw, rect.h);
        }
    }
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
fn pointy(shape: Symbol) -> bool {
    matches!(
        shape,
        Symbol::Diamond
            | Symbol::Hexagon
            | Symbol::Circle
            | Symbol::DoubleCircle
            | Symbol::Stadium
            | Symbol::Asymmetric
            | Symbol::LeanRight
            | Symbol::LeanLeft
            | Symbol::Trapezoid
            | Symbol::TrapezoidTop
            | Symbol::Triangle
            | Symbol::FlippedTriangle
    )
}

/// 层坐标 → 屏幕坐标。`r_total` 是 rank 方向总长（BT / RL 翻转用）。
///
/// 示例：`(BT, 10, c=2, r=3)` -> `(2, 7)`；`(LR, 10, 2, 3)` -> `(3, 2)`。
fn to_screen(dir: Direction, r_total: f64, c: f64, r: f64) -> Point {
    match dir {
        Direction::TB => Point::new(c, r),
        Direction::BT => Point::new(c, r_total - r),
        Direction::LR => Point::new(r, c),
        Direction::RL => Point::new(r_total - r, c),
    }
}

/// 层坐标里的矩形（左上角 `(c0, r0)`，cross 宽 `cw`、rank 高 `rh`）→ 屏幕矩形。
///
/// 示例：`(TB, 10, 1, 2, 4, 3)` -> `Rect(1, 2, 4, 3)`；`(LR, …)` -> `Rect(2, 1, 3, 4)`。
fn rect_to_screen(dir: Direction, r_total: f64, c0: f64, r0: f64, cw: f64, rh: f64) -> Rect {
    match dir {
        Direction::TB => Rect::new(c0, r0, cw, rh),
        Direction::BT => Rect::new(c0, r_total - r0 - rh, cw, rh),
        Direction::LR => Rect::new(r0, c0, rh, cw),
        Direction::RL => Rect::new(r_total - r0 - rh, c0, rh, cw),
    }
}

/// 屏幕尺寸 → (cross, rank)。示例：`(LR, w=4, h=3)` -> `(3, 4)`；`(TB, 4, 3)` -> `(4, 3)`。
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

    fn cluster_box_frame(&self) -> (f64, f64, f64) {
        let s = self.m.spacing();
        (s.cluster_pad, s.cluster_pad_top, s.cluster_pad)
    }

    /// 把图 h 的子元素展开到 `elems`：原子子图与节点是元素，复合子图（`open`）展开成它的成员并记成
    /// 一个分组。
    fn expand(
        &self,
        h: GraphId,
        parent: Option<usize>,
        elems: &mut Vec<(Elem, Option<usize>)>,
        groups: &mut Vec<(usize, Option<usize>)>,
    ) {
        for &el in &self.children[h] {
            match el {
                Elem::Cluster(c) if self.open[c] => {
                    let gi = groups.len();
                    groups.push((c, parent));
                    self.expand(c + 1, Some(gi), elems, groups);
                }
                _ => elems.push((el, parent)),
            }
        }
    }

    /// 端点在本次布局（图 g 加上展开的复合子图，`flat` 是这些图）里的代表元素。复合子图本身作端点时
    /// 用它的锚点元素（与 mermaid 一样接到子图里的一个节点上，画的时候在子图边框处截断）。
    fn rep_flat(
        &self,
        flat: &HashMap<GraphId, Option<usize>>,
        index: &HashMap<Elem, usize>,
        anchor: &[Option<usize>],
        e: EndRef,
    ) -> Option<usize> {
        let mut cur = match e {
            EndRef::Node(n) => {
                if flat.contains_key(&self.node_graph[n]) {
                    return index.get(&Elem::Node(n)).copied();
                }
                self.node_graph[n]
            }
            EndRef::Cluster(c) => {
                if let Some(Some(gi)) = flat.get(&(c + 1)) {
                    return anchor[*gi];
                }
                if flat.contains_key(&self.cluster_graph[c]) {
                    return index.get(&Elem::Cluster(c)).copied();
                }
                self.cluster_graph[c]
            }
        };
        let mut guard = 0;
        while cur != 0 && guard <= self.chart.clusters.len() {
            let parent = self.cluster_graph[cur - 1];
            if flat.contains_key(&parent) {
                return index.get(&Elem::Cluster(cur - 1)).copied();
            }
            cur = parent;
            guard += 1;
        }
        None
    }

    /// 子图标题（折行后）与尺寸。
    fn cluster_title(&self, c: usize) -> (Label, Size) {
        let m = self.m;
        let font = Font::regular(self.m.fonts().normal);
        let cluster = &self.chart.clusters[c];
        let title = match self.max_wrap() {
            Some(w) => cluster.title.wrapped(w, &|s| m.text_width(s, font)),
            None => cluster.title.clone(),
        };
        let ts = m.label_size(&title, font);
        (title, ts)
    }

    /// 子图框至少要多宽（屏幕 x 方向）才放得下标题。
    fn title_need(&self, ts: Size) -> f64 {
        let s = self.m.spacing();
        if s.cluster_title_on_border {
            (ts.w + 4.0).ceil()
        } else {
            ts.w + 2.0 * s.cluster_pad
        }
    }

    /// 子图框与标题图元。
    fn frame_prims(&self, c: usize, frame: Rect) -> (Prim, Option<Prim>) {
        let m = self.m;
        let cluster = &self.chart.clusters[c];
        let (title, ts) = self.cluster_title(c);
        let s = m.spacing();
        let on_border = s.cluster_title_on_border;
        let shape = Prim::Shape {
            rect: frame,
            kind: ShapeKind::Cluster,
            paint: paint(&cluster.style),
            role: Role::Cluster(c),
        };
        if title.is_empty() {
            return (shape, None);
        }
        let rect = if on_border {
            let w = ts.w + 2.0;
            Rect::new(m.snap(frame.x + (frame.w - w) / 2.0), frame.y, w, 1.0)
        } else {
            Rect::new(
                frame.x,
                frame.y + (s.cluster_pad_top - ts.h) / 2.0,
                frame.w,
                ts.h,
            )
        };
        let text = Prim::Text {
            rect,
            label: title,
            align: Align::Center,
            font: Font::regular(self.m.fonts().normal),
            color: cluster.style.color,
            background: on_border,
            angle: 0.0,
            role: Role::Cluster(c),
        };
        (shape, Some(text))
    }

    /// 布局图 g（根或原子子图），连同展开到它里面的复合子图。
    fn lay(&mut self, g: GraphId, dir: Direction) -> Result<Block, Error> {
        let ds = self.spacing(dir);
        let grid = self.grid;
        let m = self.m;
        let line_w = if grid { 1.0 } else { 0.0 };
        // ---- 元素、复合子图与边 ----
        let mut flat_elems: Vec<(Elem, Option<usize>)> = Vec::new();
        let mut groups_c: Vec<(usize, Option<usize>)> = Vec::new();
        self.expand(g, None, &mut flat_elems, &mut groups_c);
        if !groups_c.is_empty() {
            // 与 mermaid 一样按节点第一次出现的顺序排（初始排序与平手时靠左的先出现）；原子子图
            // 按它里面最早出现的节点。
            let mut first = vec![usize::MAX; self.chart.clusters.len()];
            for (n, &c) in self.chart.node_cluster.iter().enumerate() {
                let mut cur = c;
                let mut guard = 0;
                while let Some(x) = cur
                    && guard <= first.len()
                {
                    first[x] = first[x].min(n);
                    cur = self.chart.clusters[x].parent;
                    guard += 1;
                }
            }
            flat_elems.sort_by_key(|&(e, _)| match e {
                Elem::Node(n) => n,
                Elem::Cluster(c) => first[c],
            });
        }
        let elems: Vec<Elem> = flat_elems.iter().map(|&(e, _)| e).collect();
        let elem_group: Vec<Option<usize>> = flat_elems.iter().map(|&(_, gr)| gr).collect();
        let mut flat: HashMap<GraphId, Option<usize>> = HashMap::new();
        flat.insert(g, None);
        for (gi, &(c, _)) in groups_c.iter().enumerate() {
            flat.insert(c + 1, Some(gi));
        }
        let index: HashMap<Elem, usize> = elems.iter().enumerate().map(|(i, &e)| (e, i)).collect();
        // 每个复合子图的锚点：优先是它直接包含的第一个节点，否则是最先出现的后代元素。
        let mut anchor: Vec<Option<usize>> = vec![None; groups_c.len()];
        for pass in 0..2 {
            for (i, &(el, gr)) in flat_elems.iter().enumerate() {
                if pass == 0 {
                    if let (Elem::Node(_), Some(x)) = (el, gr)
                        && anchor[x].is_none()
                    {
                        anchor[x] = Some(i);
                    }
                    continue;
                }
                let mut cur = gr;
                while let Some(x) = cur {
                    if anchor[x].is_none() {
                        anchor[x] = Some(i);
                    }
                    cur = groups_c[x].1;
                }
            }
        }
        let mut ledges: Vec<LEdge> = Vec::new();
        // (原边 id, 原边方向是否与 LEdge 相反)
        let mut owners: Vec<(usize, bool)> = Vec::new();
        // 两端若是复合子图：画的时候在它的边框处截断。
        let mut clips: Vec<(Option<usize>, Option<usize>)> = Vec::new();
        let mut loops: Vec<(usize, usize)> = Vec::new(); // (元素, 边)
        let open_group = |e: EndRef| match e {
            EndRef::Cluster(c) => flat.get(&(c + 1)).copied().flatten(),
            EndRef::Node(_) => None,
        };
        for (i, info) in self.info.iter().enumerate() {
            if info.skip || !flat.contains_key(&info.lca) {
                continue;
            }
            let e = &self.chart.edges[i];
            if info.self_loop {
                if let EndRef::Node(n) = e.from
                    && let Some(&v) = index.get(&Elem::Node(n))
                {
                    loops.push((v, i));
                }
                continue;
            }
            let (Some(a), Some(b)) = (
                self.rep_flat(&flat, &index, &anchor, e.from),
                self.rep_flat(&flat, &index, &anchor, e.to),
            ) else {
                continue;
            };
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
                groups: (open_group(e.from), open_group(e.to)),
            });
            owners.push((i, false));
            clips.push((open_group(e.from), open_group(e.to)));
        }
        // 复合子图：cross 方向内边距（标题在屏幕上方：TB / BT 是 rank 方向，LR / RL 是 cross 起始一侧）。
        let sp = m.spacing();
        let (pad, pad_top) = (sp.cluster_pad, sp.cluster_pad_top);
        let groups: Vec<Group> = groups_c
            .iter()
            .map(|&(c, parent)| {
                let (_, ts) = self.cluster_title(c);
                if dir.horizontal() {
                    Group {
                        parent,
                        pad: (pad_top, pad),
                        min_cross: pad_top + pad,
                    }
                } else {
                    Group {
                        parent,
                        pad: (pad, pad),
                        min_cross: self.title_need(ts),
                    }
                }
            })
            .collect();
        // rank 方向的内边距：(起始, 末尾)。
        let rank_pad = match dir {
            Direction::TB => (pad_top, pad),
            Direction::BT => (pad, pad_top),
            Direction::LR | Direction::RL => (pad, pad),
        };
        let kinds: Vec<LNode> = elem_group
            .iter()
            .map(|&gr| LNode {
                cross: 0.0,
                rank: 0.0,
                kind: Kind::Real,
                group: gr,
            })
            .collect();
        let ranking = layered::rank(&kinds, &ledges, &groups);
        // ---- 原子子图递归 ----
        // 与 mermaid 一致：原子子图单独布局，方向用自己的 `direction`，没写时与所在的图交替
        // （TB → LR，其余 → TB）。
        let mut child_blocks: HashMap<usize, (Block, Direction)> = HashMap::new();
        for (ei, &el) in elems.iter().enumerate() {
            let Elem::Cluster(c) = el else { continue };
            let cdir = self.chart.clusters[c]
                .direction
                .unwrap_or(if dir == Direction::TB {
                    Direction::LR
                } else {
                    Direction::TB
                });
            let block = self.lay(c + 1, cdir)?;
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
                };
                LNode {
                    cross: c + loop_extra[i],
                    rank: r,
                    kind: Kind::Real,
                    group: elem_group[i],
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
        let Some(lay) = layered::build(lnodes, &ledges, ranking, &groups, &params, budget) else {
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
        // 节点的这一侧是否把连接点汇到了中点（[上侧, 下侧]）；汇聚的边段走通道中线（见下面的边段）。
        let mut converged: Vec<[bool; 2]> = vec![[false, false]; n_all];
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
                        // 矢量后端的扇出 / 扇入：对端铺得比节点宽两倍以上时，连接点汇到中点（mermaid 的画法）。
                        // 为什么：分散的连接点各走一条通道轨道，横段上下错开、曲线互相穿过，
                        // 像一束缠在一起的线（语料 flowchart/257）；从一点发散的扇形一眼能看出"一对多"。
                        // 对端就在节点正下方（跨度不超过两倍节点宽）时仍分散，平行的竖线不会挤在一个箭头上。
                        // 字符格不汇聚：格子里多条线汇到一格就分不清了。
                        Elem::Node(_)
                            if !grid
                                && list.len() >= 3
                                && list.last().map_or(0.0, |l| l.2) - list[0].2
                                    > 2.0 * body_cross(v) =>
                        {
                            converged[v][side] = true;
                            vec![self.m.snap_mid(left_of(v) + body_cross(v) / 2.0); list.len()]
                        }
                        Elem::Node(n) => self.spread(
                            left_of(v),
                            body_cross(v),
                            list.len(),
                            Some(self.chart.nodes[n].shape),
                        ),
                        // 原子子图：接在它边框上的边均匀分布。
                        Elem::Cluster(_) => {
                            self.spread(left_of(v), body_cross(v), list.len(), None)
                        }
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
        // 矢量后端的子图标题写在框内顶部的标题带里，标题带正好是一条通道：TB 是上边框层下面那条，
        // BT（层坐标里的下边框在屏幕上方）是下边框层上面那条。字符格的标题在边框线上，不占通道。
        let mut bands = vec![false; lay.layers.len()];
        if !m.spacing().cluster_title_on_border {
            for (gi, &(top, bot)) in lay.span.iter().enumerate() {
                if self.chart.clusters[groups_c[gi].0].title.is_empty() {
                    continue;
                }
                match dir {
                    Direction::TB => bands[top] = true,
                    Direction::BT if bot > 0 => bands[bot - 1] = true,
                    _ => {}
                }
            }
        }
        let new_pos = straighten(
            &lay,
            (&mut pin_top, &mut pin_bot),
            ds.dummy_sep,
            &groups,
            &params,
            &bands,
        );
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
            // 回来的点留在节点里（自环很多、节点很窄时挤在一起）。
            let back = m.snap_mid(
                (right - if grid { 1.5 } else { body_cross(el) / 4.0 } - k as f64 * ds.track_sep)
                    .max(left_of(el) + if grid { 0.5 } else { body_cross(el) / 8.0 }),
            );
            let r = lay.rank[el];
            channels[r].add_loop(el, back, outer, (usize::MAX - i, 0));
            loop_geom.push((el, i, right, outer, back));
        }
        let mut gaps = vec![0.0f64; nl];
        for (r, ch) in channels.iter_mut().enumerate() {
            let exists_next = r + 1 < nl;
            if !exists_next && ch.is_empty() {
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
        // ---- 复合子图的上下边框层 ----
        // 框的上沿是上边框层的顶，下沿是下边框层的底：边框层的高度加上里侧的通道不小于内边距；
        // 框外侧的通道至少留 margin，外面的节点不贴着边框。
        let margin = m.snap(ds.rank_gap / 2.0).max(line_w);
        for &(t, b) in &lay.span {
            if t > 0 {
                gaps[t - 1] = gaps[t - 1].max(margin);
            }
            if b + 1 < nl {
                gaps[b] = gaps[b].max(margin);
            }
        }
        for &(t, b) in &lay.span {
            layer_h[t] = layer_h[t].max(line_w).max(rank_pad.0 - gaps[t]);
            layer_h[b] = layer_h[b].max(line_w).max(rank_pad.1 - gaps[b - 1]);
        }
        // 相邻两个"真实节点层"之间至少 rank_gap。
        let is_real_layer = |r: usize| lay.layers[r].iter().any(|&v| v < elems.len());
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
        let tops = |layer_h: &[f64]| {
            let mut top = vec![0.0f64; nl];
            let mut y = 0.0;
            for r in 0..nl {
                top[r] = y;
                y += layer_h[r] + gaps[r];
            }
            (top, y)
        };
        let (mut top, mut r_total) = tops(&layer_h);
        // 左右方向：标题沿 rank 方向写，框不够长时加长下边框层。
        if dir.horizontal() {
            let mut order: Vec<usize> = (0..groups_c.len()).collect();
            order.sort_by_key(|&gi| lay.span[gi].1);
            for gi in order {
                let (t, b) = lay.span[gi];
                let (_, ts) = self.cluster_title(groups_c[gi].0);
                let extent = top[b] + layer_h[b] - top[t];
                let need = self.title_need(ts);
                if extent < need {
                    layer_h[b] += if grid {
                        (need - extent).ceil()
                    } else {
                        need - extent
                    };
                    (top, r_total) = tops(&layer_h);
                }
            }
        }
        let (top, r_total) = (top, r_total);
        let node_top =
            |v: usize| top[lay.rank[v]] + m.snap((layer_h[lay.rank[v]] - lay.nodes[v].rank) / 2.0);
        let node_bot = |v: usize| node_top(v) + lay.nodes[v].rank;
        // 竖直穿过的节点（虚拟、标签）上下端取整层。
        let exit_r = |v: usize| {
            if v < elems.len() {
                node_bot(v)
            } else {
                top[lay.rank[v]] + layer_h[lay.rank[v]]
            }
        };
        let entry_r = |v: usize| {
            if v < elems.len() {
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
        // 复合子图框（外层在前）。
        let mut group_frames: Vec<Rect> = Vec::with_capacity(groups_c.len());
        for (gi, &(c, _)) in groups_c.iter().enumerate() {
            let (t, b) = lay.span[gi];
            let (lo, hi) = lay.group_cross[gi];
            let (r0, r1) = (top[t], top[b] + layer_h[b]);
            let frame = rect_to_screen(dir, r_total, lo, r0, hi - lo, r1 - r0);
            let (shape, text) = self.frame_prims(c, frame);
            block.bg.push(shape);
            block.texts.extend(text);
            group_frames.push(frame);
        }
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
                            size: self.m.fonts().normal,
                            bold: node.style.bold.unwrap_or(false),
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
                            angle: 0.0,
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
                font: Font::regular(self.m.fonts().normal),
                color: style.color,
                background: true,
                angle: 0.0,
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
                    // 从汇聚点出发（或汇入）的边都在两层之间的中线拐弯：曲线从汇聚点呈扇形散开。
                    // 走各自的轨道时横段贴在节点下方、高低错开，几条边像一束互相穿过的横线。
                    // 仍是横竖折线（布局自检要求），矢量后端按 `curve` 画成平滑曲线。
                    let tr = if converged[a][1] || converged[b][0] {
                        (exit_r(a) + entry_r(b)) / 2.0
                    } else {
                        track_r(r, channels[r].track_of((ci, k)))
                    };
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
            // 端点是复合子图：画到它的边框为止。
            let (clip_from, clip_to) = clips[ci];
            if let Some(x) = clip_from {
                pts = clip_start(pts, group_frames[x]);
            }
            if let Some(x) = clip_to {
                pts.reverse();
                pts = clip_start(pts, group_frames[x]);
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
                    font: Font::regular(self.m.fonts().normal),
                    color: self.chart.edges[i].style.color,
                    background: true,
                    angle: 0.0,
                    role: Role::EdgeLabel(i),
                });
            }
        }
        // ---- 外框 ----
        let bbox = content_bbox(&block, grid);
        let (pad, pad_top, pad_bottom) = self.cluster_box_frame();
        if g == 0 {
            let (x0, y0) = (bbox.x, bbox.y);
            block.translate(-x0, -y0);
            block.w = bbox.w;
            block.h = bbox.h;
            return Ok(block);
        }
        let c = g - 1;
        let (_, ts) = self.cluster_title(c);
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
        // 框至少能放下标题。
        let need = self.title_need(ts);
        if x1 - x0 < need {
            let extra = need - (x1 - x0);
            if on_border {
                x0 -= (extra / 2.0).floor();
                x1 = x0 + need;
            } else {
                x0 -= extra / 2.0;
                x1 += extra / 2.0;
            }
        }
        if content_empty {
            y1 = if on_border {
                y0 + pad_top + pad_bottom + 1.0
            } else {
                y0 + ts.h + pad_top + pad_bottom
            };
        }
        if grid {
            x0 = x0.floor();
            y0 = y0.floor();
            x1 = x1.ceil();
            y1 = y1.ceil();
        }
        let frame = Rect::new(x0, y0, x1 - x0, y1 - y0);
        let (shape, text) = self.frame_prims(c, frame);
        block.bg.insert(0, shape);
        block.texts.extend(text);
        block.translate(-frame.x, -frame.y);
        block.w = frame.w;
        block.h = frame.h;
        Ok(block)
    }

    fn max_wrap(&self) -> Option<f64> {
        self.wrap
    }

    /// 一侧 n 个连接点的位置（cross 坐标）。
    fn spread(&self, left: f64, width: f64, n: usize, shape: Option<Symbol>) -> Vec<f64> {
        let m = self.m;
        let center = m.snap_mid(left + width / 2.0);
        if n == 1 {
            return vec![center];
        }
        let pointy = matches!(
            shape,
            Some(
                Symbol::Diamond
                    | Symbol::Circle
                    | Symbol::DoubleCircle
                    | Symbol::SmallCircle
                    | Symbol::FilledCircle
                    | Symbol::FramedCircle
                    | Symbol::CrossCircle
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
/// 邻居。返回新的 cross 坐标，并同步改链上的连接点（`pins` = (pin_top, pin_bot)）。
///
/// 对齐到起点时拐弯在最后一条通道，对齐到终点时在第一条。`bands[i]` 标出层 i 与 i+1 之间的
/// 通道是子图的标题带：拐弯落在标题带里时横段正好穿过标题（语料 flowchart/065 的 "section"），
/// 所以最后一条通道是标题带、第一条不是时先试对齐到终点，拐弯移到框外。
///
/// 示例：链 `A(层 0) → 虚拟(层 1，子图上边框层) → B(层 2，子图里)`，层 1 下面是标题带
/// -> 虚拟节点对齐到 B 的入口，边在框外拐弯、竖直穿过标题带进 B。
fn straighten(
    lay: &layered::Layered,
    (pin_top, pin_bot): (&mut [Vec<f64>], &mut [Vec<f64>]),
    gap: f64,
    groups: &[Group],
    params: &Params,
    bands: &[bool],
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
        let band = |v: usize| bands.get(lay.rank[v]).copied().unwrap_or(false);
        let (first_band, last_band) = (band(ch.nodes[0]), band(ch.nodes[k - 2]));
        let candidates = if last_band && !first_band {
            [pin_bot[ci][k - 2], pin_top[ci][0]]
        } else {
            [pin_top[ci][0], pin_bot[ci][k - 2]]
        };
        for x in candidates {
            let fits = ch.nodes[1..k - 1].iter().all(|&v| {
                let layer = &lay.layers[lay.rank[v]];
                let i = slot[v];
                let half = lay.nodes[v].cross / 2.0;
                // 邻居是子图边框时按子图的内边距算。
                let left_ok = i == 0 || {
                    let u = layer[i - 1];
                    if lay.side[u].is_some() {
                        pos[u] + lay.min_dist(groups, params, u, v) <= x + 1e-9
                    } else {
                        pos[u] + lay.nodes[u].cross / 2.0 + gap <= x - half + 1e-9
                    }
                };
                let right_ok = i + 1 >= layer.len() || {
                    let u = layer[i + 1];
                    if lay.side[u].is_some() {
                        pos[u] - lay.min_dist(groups, params, v, u) >= x - 1e-9
                    } else {
                        pos[u] - lay.nodes[u].cross / 2.0 - gap >= x + half - 1e-9
                    }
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

/// 从折线起点（在矩形里）走到第一次离开矩形的地方，截掉前面那段：新起点落在矩形边框上。
/// 折线只有横竖线段；一直没离开就原样返回。
fn clip_start(points: Vec<Point>, r: Rect) -> Vec<Point> {
    let inside = |p: Point| {
        p.x >= r.x - 1e-6
            && p.x <= r.right() + 1e-6
            && p.y >= r.y - 1e-6
            && p.y <= r.bottom() + 1e-6
    };
    for i in 0..points.len().saturating_sub(1) {
        let (p, q) = (points[i], points[i + 1]);
        if !inside(p) || inside(q) {
            continue;
        }
        let hit = if (p.y - q.y).abs() < 1e-9 {
            Point::new(if q.x < r.x { r.x } else { r.right() }, p.y)
        } else {
            Point::new(p.x, if q.y < r.y { r.y } else { r.bottom() })
        };
        let mut out = vec![hit];
        out.extend_from_slice(&points[i + 1..]);
        return out;
    }
    points
}

/// 内容外接矩形（节点、子图框、标签、边段）。
fn content_bbox(b: &Block, grid: bool) -> Rect {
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
            Prim::Path { .. } | Prim::Polygon { .. } => {}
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
    let mut r = r.unwrap_or_default();
    // 线画在格子中心：折线点所在的格子也要包进去。
    if r.w > 0.0 || r.h > 0.0 {
        r.w = r.w.max(0.0);
        r.h = r.h.max(0.0);
    }
    r
}

/// 字符格：cross 尺寸取奇数，穿过中心的线落在格子中央。
fn odd_cross(grid: bool, (c, r): (f64, f64)) -> (f64, f64) {
    if grid && (c as i64) % 2 == 0 {
        (c + 1.0, r)
    } else {
        (c, r)
    }
}
